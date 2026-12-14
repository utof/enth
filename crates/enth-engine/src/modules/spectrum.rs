//! The `spectrum` module (lane SPC, 2026-12-14; a hidden kind): an oscillator that morphs between two editable
//! harmonic spectra with one smooth, modulatable `morph`. The parameters and their meanings are
//! `enth-patch/src/catalogue/spectrum.rs`; the table is `enth_dsp::spectral::morph` (the spectral compiler, an
//! equal-power law baked into 13 frames); the voice is `wt`'s (`enth_dsp::wt::Voice`): mip level by pitch, a 4-point
//! Hermite read, a linear cross-fade between neighbouring frames. `docs/dsp/spectrum.md` has the measurements.
//!
//! - **The table.** Every harmonic level, macro and `phases` is structural: `new` compiles this module's own table
//!   (about 4 ms for sine phases, 7 ms with phases, in a release build) when the plan compiles, off the audio thread.
//!   The plan that held it is dropped on the main thread like every retired plan, so the audio thread never frees it.
//! - **Morph.** `morph` (0–100 %) ramps per sample from the previous segment's value to this one's and maps to the
//!   frame position 0–12, as `wt`'s `position`.
//! - **Pitch, level, phase modes** as `wt` (pitch `pitch_cur + semi + fine/100`, the increment clamped to 0.45 of
//!   the sample rate; `level` ramped; `free` by default, as `osc`).
//! - **Audio routes out.** When a route leaves this module the output before the `level` ramp is copied into it, so
//!   a `spectrum` at `level` 0 can be an FM modulator for a `wt`.

use std::sync::Arc;

use enth_dsp::osc::{MAX_DT_PHASED, clamp_dt};
use enth_dsp::spectral::morph::{Description, HARMONICS, Phases};
use enth_dsp::util::math::midi_to_hz;
use enth_dsp::util::rng::Rng;
use enth_dsp::wavetable::{FRAMES, alias_limit};
use enth_dsp::wt::{Segment, Table, Voice, Warp};
use enth_patch::catalogue::{
    PhaseMode, SPECTRUM_HARMONICS, SpectrumParam, SpectrumPhases, spectrum_level_param,
};

use crate::module::{Block, MAX_VOICES, PrepareCfg, RAMP, VoiceCx, VoiceProcessor, VoiceStart};
use crate::seed::seeded_voice_seed;

const _: () = assert!(
    HARMONICS == SPECTRUM_HARMONICS,
    "the DSP and the catalogue hold the same harmonics"
);

/// The spectrum oscillator.
#[derive(Clone)]
pub struct Spectrum {
    sample_rate: f32,
    alias_limit: f32,
    table: Arc<Table>,
    voice: [Voice; MAX_VOICES],
}

impl core::fmt::Debug for Spectrum {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Spectrum")
            .field("sample_rate", &self.sample_rate)
            .finish_non_exhaustive()
    }
}

/// What a `spectrum` module's values describe (a missing value reads as its default).
#[must_use]
pub fn description(values: &[f32]) -> Description {
    let value = |p: SpectrumParam| values.get(p.index()).copied().unwrap_or(p.spec().default);
    let levels = |b: bool| -> [f32; HARMONICS] {
        core::array::from_fn(|i| spectrum_level_param(b, i + 1).map_or(-60.0, value))
    };
    Description {
        a_db: levels(false),
        b_db: levels(true),
        tilt_db: value(SpectrumParam::Tilt),
        odd_even: value(SpectrumParam::OddEven) * 0.01,
        formant: value(SpectrumParam::Formant),
        formant_gain_db: value(SpectrumParam::FormantGain),
        phases: match SpectrumPhases::from_value(value(SpectrumParam::Phases)) {
            Some(SpectrumPhases::Soft) => Phases::Soft,
            Some(SpectrumPhases::Sine) | None => Phases::Sine,
        },
    }
}

impl Spectrum {
    /// Prepare a `spectrum` generator: compile its table from the structural values.
    #[must_use]
    pub fn new(values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            sample_rate: cfg.sample_rate,
            alias_limit: alias_limit(cfg.sample_rate),
            table: Arc::new(description(values).table()),
            voice: [Voice::new(0.0); MAX_VOICES],
        }
    }

    /// The table this oscillator plays.
    #[must_use]
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// Phase increment (cycles per sample) for a pitch in semitones.
    fn dt(&self, pitch: f32) -> f32 {
        clamp_dt(midi_to_hz(pitch) / self.sample_rate, MAX_DT_PHASED)
    }
}

/// Start phase in `[0, 1)` for one note.
fn start_phase(start: &VoiceStart<'_>) -> f32 {
    let p = &start.params;
    match PhaseMode::from_value(p.base(SpectrumParam::PhaseMode)) {
        Some(PhaseMode::Seeded) => {
            let seed = p.base(SpectrumParam::Seed) as u32;
            Rng::new(seeded_voice_seed(seed, start.module_key, start.note_index)).unit_f32()
        }
        Some(PhaseMode::Reset) => {
            let turns = p.base(SpectrumParam::Phase) / 360.0;
            if turns >= 1.0 { turns - 1.0 } else { turns }
        }
        Some(PhaseMode::Free) | None => Rng::new(start.seed).unit_f32(),
    }
}

/// `out[i] *= g0 + (g1 − g0)·RAMP[i]`, skipped when the gain is exactly 1 throughout.
#[inline(always)]
fn apply_gain(out: &mut Block, g0: f32, g1: f32) {
    if g0 == 1.0 && g1 == 1.0 {
        return;
    }
    let step = g1 - g0;
    for (o, r) in out.iter_mut().zip(RAMP) {
        *o *= g0 + step * r;
    }
}

impl VoiceProcessor for Spectrum {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        self.voice[start.voice] = Voice::new(start_phase(start));
    }

    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        let frame_scale = 0.01 * (FRAMES - 1) as f32;
        for &v in cx.voices {
            let pitch1 = cx.notes.pitch_cur[v]
                + p.cur(SpectrumParam::Semi, v)
                + p.cur(SpectrumParam::Fine, v) * 0.01;
            let pitch0 = cx.notes.pitch_prev[v]
                + p.prev(SpectrumParam::Semi, v)
                + p.prev(SpectrumParam::Fine, v) * 0.01;
            let dt1 = self.dt(pitch1);
            let dt0 = if pitch0.to_bits() == pitch1.to_bits() {
                dt1
            } else {
                self.dt(pitch0)
            };
            let seg = Segment {
                table: &self.table,
                limit: self.alias_limit,
                dt: [dt0, dt1],
                frame_pos: [
                    p.prev(SpectrumParam::Morph, v) * frame_scale,
                    p.cur(SpectrumParam::Morph, v) * frame_scale,
                ],
                warp: Warp::Off,
                warp_amount: [0.0, 0.0],
                pm: None,
                pm_gain: [0.0, 0.0],
                feedback: [0.0, 0.0],
            };
            let out = &mut cx.io[v];
            self.voice[v].render(&seg, out);
            // An audio route leaves this module (lane RTE): what travels is the output before the level ramp.
            if let Some(pre) = cx.pre_level.as_deref_mut() {
                pre[v] = *out;
            }
            apply_gain(
                out,
                p.prev(SpectrumParam::Level, v) * 0.01,
                p.cur(SpectrumParam::Level, v) * 0.01,
            );
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        // The phases carry over; a structural edit plays the new table from the next sample at the same phase.
        self.voice = other.voice;
    }

    fn subnormals(&self) -> usize {
        self.voice.iter().filter(|v| v.has_subnormal()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enth_patch::ModuleKind;

    #[test]
    fn the_defaults_describe_a_saw_and_a_square() {
        let d = description(&ModuleKind::Spectrum.defaults());
        assert_eq!(d.a_db[0], 0.0);
        assert_eq!(d.a_db[1], -6.0);
        assert_eq!(d.b_db[1], -60.0);
        assert_eq!(d.b_db[2], d.a_db[2]);
        assert_eq!(d.phases, Phases::Sine);
        assert_eq!(d.odd_even, 0.0);
        // A short value table reads the defaults.
        assert_eq!(description(&[]), d);
    }
}
