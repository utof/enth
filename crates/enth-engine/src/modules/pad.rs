//! The `pad` module (lane PAD, 2026-12-15; a hidden kind): a `PADsynth` generator. Two harmonic profiles (`spectrum`'s
//! levels and macros, at the same indices) are spread into narrow bands with random phases and baked into long
//! looping tables, so one voice per note sounds like an ensemble. The parameters and their meanings are
//! `enth-patch/src/catalogue/pad.rs`; the tables and the voice are `enth_dsp::pad`; `docs/dsp/pad.md` has the
//! algorithm and the measurements.
//!
//! - **The tables.** The profiles, the macros, `width`, `width_scale` and `seed` are structural: `new` builds (or
//!   finds in the compiling thread's cache) the module's [`Bank`] when the plan compiles, off the audio thread: 30
//!   to 90 ms for a bank of 5 to 15 tables of 2 MB in a release build, nothing when the same settings are already
//!   held. A retired plan is dropped on the main thread with its tables, so the audio thread never frees them.
//!   **Memory is chosen by the values**, within a bound: 2 MB per table, at most 15 tables (30 MB) per module, 4
//!   generators (120 MB) per patch, while `module.rs` asks for memory sized by the `PrepareCfg` alone (see
//!   `docs/dsp/pad.md`, "Memory").
//! - **Stereo.** A `pad` is a stereo generator ([`Pad::is_stereo`]): an enabled one sets the plan's stereo flag
//!   (`stereo::patch_needs_stereo`), and the right channel is the left turned towards its quadrature by
//!   `spread · 90°`. In a plan without the stereo path (`StereoMode::Off`) it writes the left channel alone; an
//!   audio route leaving it carries the left channel, which is that mono signal.
//! - **The start.** Each note starts reading at a position chosen by `phase_mode`: free (the voice seed), reset
//!   (`start`) or seeded (`seed`, the module key and the note index).
//! - **Pitch, level** as `spectrum` (pitch `pitch_cur + semi + fine/100`, glide and bends included, the frequency
//!   clamped to 0.45 of the sample rate; `level` ramped).
//! - **A structural edit** plays the new tables from the next sample at the same read position: the same seed and
//!   zone layout give the same bins and phases ([`Bank::texture`]), so a level or width edit changes the spectrum
//!   without a jump. A new texture (another seed, a new zone layout) is a different noise: the swap crossfades
//!   ([`Pad::texture`], `plan::copies_changed`).

use std::sync::Arc;

use enth_dsp::osc::{MAX_DT_PHASED, clamp_dt};
use enth_dsp::pad::{Bank, Segment, Settings, Voice, ceiling, position, random_position};
use enth_dsp::spectral::morph::{Description, HARMONICS, Phases};
use enth_dsp::util::math::midi_to_hz;
use enth_dsp::util::rng::Rng;
use enth_patch::catalogue::{PadParam, PhaseMode, SPECTRUM_HARMONICS, spectrum_level_param};

use crate::module::{Block, MAX_VOICES, PrepareCfg, RAMP, VoiceCx, VoiceProcessor, VoiceStart};
use crate::seed::seeded_voice_seed;

const _: () = assert!(
    HARMONICS == SPECTRUM_HARMONICS,
    "the DSP and the catalogue hold the same harmonics"
);

/// The `PADsynth` generator.
#[derive(Clone)]
pub struct Pad {
    sample_rate: f32,
    ceiling: f32,
    bank: Arc<Bank>,
    voice: [Voice; MAX_VOICES],
}

impl core::fmt::Debug for Pad {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Pad")
            .field("sample_rate", &self.sample_rate)
            .field("texture", &self.bank.texture())
            .finish_non_exhaustive()
    }
}

/// What a `pad` module's values describe: its profiles after the macros, its band law and its seed (a missing value
/// reads as its default). The levels are read through `spectrum`'s parameters, whose indices a `pad` shares.
#[must_use]
pub fn settings(values: &[f32]) -> Settings {
    let value = |p: PadParam| values.get(p.index()).copied().unwrap_or(p.spec().default);
    let levels = |b: bool| -> [f32; HARMONICS] {
        core::array::from_fn(|i| {
            spectrum_level_param(b, i + 1).map_or(-60.0, |p| {
                values.get(p.index()).copied().unwrap_or(p.spec().default)
            })
        })
    };
    let d = Description {
        a_db: levels(false),
        b_db: levels(true),
        tilt_db: value(PadParam::Tilt),
        odd_even: value(PadParam::OddEven) * 0.01,
        formant: value(PadParam::Formant),
        formant_gain_db: value(PadParam::FormantGain),
        // The phases are the table's own random ones; the profiles do not depend on this.
        phases: Phases::Sine,
    };
    Settings::new(
        &d,
        f64::from(value(PadParam::Width)),
        f64::from(value(PadParam::WidthScale)),
        value(PadParam::Seed) as u32,
    )
}

impl Pad {
    /// Prepare a `pad` generator: build (or find) its tables from the structural values.
    #[must_use]
    pub fn new(values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            sample_rate: cfg.sample_rate,
            ceiling: ceiling(cfg.sample_rate),
            bank: Arc::new(Bank::new(&settings(values))),
            voice: [Voice::new(0); MAX_VOICES],
        }
    }

    /// The tables this generator plays.
    #[must_use]
    pub fn bank(&self) -> &Bank {
        &self.bank
    }

    /// A `pad` always makes a stereo signal (its right channel is `spread` away from its left).
    #[must_use]
    pub fn is_stereo(&self) -> bool {
        true
    }

    /// The tables' bins and phases ([`Bank::texture`]): a change between two plans is a new noise, so the swap
    /// crossfades.
    #[must_use]
    pub fn texture(&self) -> u64 {
        self.bank.texture()
    }

    /// The note's frequency in Hz for a pitch in semitones, clamped as an oscillator's.
    fn hz(&self, pitch: f32) -> f32 {
        clamp_dt(midi_to_hz(pitch) / self.sample_rate, MAX_DT_PHASED) * self.sample_rate
    }
}

/// The read position one note starts at.
fn start_position(start: &VoiceStart<'_>) -> u64 {
    let p = &start.params;
    match PhaseMode::from_value(p.base(PadParam::PhaseMode)) {
        Some(PhaseMode::Seeded) => {
            let seed = p.base(PadParam::Seed) as u32;
            random_position(
                Rng::new(seeded_voice_seed(seed, start.module_key, start.note_index)).next_u64(),
            )
        }
        Some(PhaseMode::Reset) => position(f64::from(p.base(PadParam::Start)) * 0.01),
        Some(PhaseMode::Free) | None => random_position(Rng::new(start.seed).next_u64()),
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

impl VoiceProcessor for Pad {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        self.voice[start.voice] = Voice::new(start_position(start));
    }

    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        for &v in cx.voices {
            let pitch1 =
                cx.notes.pitch_cur[v] + p.cur(PadParam::Semi, v) + p.cur(PadParam::Fine, v) * 0.01;
            let pitch0 = cx.notes.pitch_prev[v]
                + p.prev(PadParam::Semi, v)
                + p.prev(PadParam::Fine, v) * 0.01;
            let hz1 = self.hz(pitch1);
            let hz0 = if pitch0.to_bits() == pitch1.to_bits() {
                hz1
            } else {
                self.hz(pitch0)
            };
            let seg = Segment {
                bank: &self.bank,
                sample_rate: self.sample_rate,
                ceiling: self.ceiling,
                hz: [hz0, hz1],
                morph: [
                    p.prev(PadParam::Morph, v) * 0.01,
                    p.cur(PadParam::Morph, v) * 0.01,
                ],
                spread: [
                    p.prev(PadParam::Spread, v) * 0.01,
                    p.cur(PadParam::Spread, v) * 0.01,
                ],
            };
            let (g0, g1) = (
                p.prev(PadParam::Level, v) * 0.01,
                p.cur(PadParam::Level, v) * 0.01,
            );
            let left = &mut cx.io[v];
            let mut right = cx.io_r.as_deref_mut().map(|io_r| &mut io_r[v]);
            self.voice[v].render(&seg, left, right.as_deref_mut());
            // An audio route leaves this module (lane RTE): it carries the left channel before the level ramp, the
            // signal a plan without the stereo path renders.
            if let Some(pre) = cx.pre_level.as_deref_mut() {
                pre[v] = *left;
            }
            apply_gain(left, g0, g1);
            if let Some(right) = right {
                apply_gain(right, g0, g1);
            }
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        // The read positions carry over; with the same texture the new tables continue the old ones' bins and phases.
        self.voice = other.voice;
    }

    fn subnormals(&self) -> usize {
        // A table read has no recursive state.
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enth_patch::ModuleKind;

    #[test]
    fn the_defaults_describe_a_saw_and_a_square_at_25_cents() {
        let s = settings(&ModuleKind::Pad.defaults());
        let spectrum = crate::modules::spectrum::description(&ModuleKind::Spectrum.defaults());
        let (a, b) = spectrum.amplitudes();
        assert_eq!(s.a, a);
        assert_eq!(s.b, b);
        assert_eq!(s.width, 25.0);
        assert_eq!(s.scale, 1.0);
        assert_eq!(s.seed, 0);
        // A short value table reads the defaults.
        assert_eq!(settings(&[]), s);
    }
}
