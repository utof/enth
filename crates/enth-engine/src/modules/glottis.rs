//! The `glottis` module (lane GLO, 2026-12-15; a hidden kind): a voiced source for the `vocal` filter, an LF glottal
//! pulse shaped by `rd` (pressed to breathy) with a tilt, pulsed breath and seeded cycle irregularity. The parameters
//! and their meanings are `enth-patch/src/catalogue/glottis.rs`; the DSP is `enth_dsp::glottis` (25 band-limited
//! pulse frames over `Rd` 0.3–2.7, built once per process and shared); `docs/dsp/glottis.md` has the measurements.
//!
//! - **The table** depends on no parameter: the first `glottis` a process prepares builds it (off the audio thread,
//!   at plan compile; about 2 MB) and every later one shares it.
//! - **Per segment.** `rd` ramps per sample from the previous segment's value to this one's (its frame position, log
//!   `Rd`); `tilt`, `breath` and `breath_pulse` ramp the same way; `flutter`, `jitter` and `shimmer` take the
//!   segment's value (the flutter is ramped inside the voice, the others act at each closure).
//! - **Pitch, level, phase modes** as `spectrum` (pitch `pitch_cur + semi + fine/100`, the increment clamped to 0.45
//!   of the sample rate before the flutter and jitter; `level` ramped; `free` by default). The phase mode also picks
//!   the seed of the voice's randomness: the note's voice seed (free, reset) or `seed` (seeded).
//! - **Audio routes out.** When a route leaves this module the output before the `level` ramp is copied into it.

use std::sync::Arc;

use enth_dsp::glottis::{
    Segment, Table, Voice, flutter_amount, flutter_steps, frame_pos, jitter_spread, shimmer_spread,
    tilt_cos, tilt_pole,
};
use enth_dsp::osc::{MAX_DT_PHASED, clamp_dt};
use enth_dsp::util::math::midi_to_hz;
use enth_dsp::util::rng::Rng;
use enth_dsp::wavetable::alias_limit;
use enth_patch::catalogue::{GlottisParam, PhaseMode};

use crate::module::{
    Block, MAX_VOICES, PrepareCfg, RAMP, SEG, VoiceCx, VoiceProcessor, VoiceStart,
};
use crate::seed::seeded_voice_seed;

/// The glottal source.
#[derive(Clone)]
pub struct Glottis {
    sample_rate: f32,
    alias_limit: f32,
    tilt_cos: f64,
    flutter_step: [f32; 3],
    table: Arc<Table>,
    voice: [Voice; MAX_VOICES],
}

impl core::fmt::Debug for Glottis {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Glottis")
            .field("sample_rate", &self.sample_rate)
            .finish_non_exhaustive()
    }
}

impl Glottis {
    /// Prepare a `glottis` generator (the shared table is built on the first call in a process).
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            sample_rate: cfg.sample_rate,
            alias_limit: alias_limit(cfg.sample_rate),
            tilt_cos: tilt_cos(cfg.sample_rate),
            flutter_step: flutter_steps(SEG, cfg.sample_rate),
            table: Table::shared(),
            voice: [Voice::new(0, 0.0); MAX_VOICES],
        }
    }

    /// The table this source plays.
    #[must_use]
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// Phase increment (cycles per sample) for a pitch in semitones.
    fn dt(&self, pitch: f32) -> f32 {
        clamp_dt(midi_to_hz(pitch) / self.sample_rate, MAX_DT_PHASED)
    }
}

/// The seed of one note's randomness and its start phase in `[0, 1)`.
fn start(start: &VoiceStart<'_>) -> (u64, f32) {
    let p = &start.params;
    match PhaseMode::from_value(p.base(GlottisParam::PhaseMode)) {
        Some(PhaseMode::Seeded) => {
            let seed = p.base(GlottisParam::Seed) as u32;
            let s = seeded_voice_seed(seed, start.module_key, start.note_index);
            (s, Rng::new(s).unit_f32())
        }
        Some(PhaseMode::Reset) => {
            let turns = p.base(GlottisParam::Phase) / 360.0;
            (start.seed, if turns >= 1.0 { turns - 1.0 } else { turns })
        }
        Some(PhaseMode::Free) | None => (start.seed, Rng::new(start.seed).unit_f32()),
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

/// `f(prev)` and `f(cur)`, calling `f` once when the two are the same value.
#[inline(always)]
fn both(prev: f32, cur: f32, f: impl Fn(f32) -> f32) -> [f32; 2] {
    let c = f(cur);
    let p = if prev.to_bits() == cur.to_bits() {
        c
    } else {
        f(prev)
    };
    [p, c]
}

impl VoiceProcessor for Glottis {
    fn start_voice(&mut self, s: &VoiceStart<'_>) {
        let (seed, phase) = start(s);
        self.voice[s.voice] = Voice::new(seed, phase);
    }

    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        for &v in cx.voices {
            let pitch1 = cx.notes.pitch_cur[v]
                + p.cur(GlottisParam::Semi, v)
                + p.cur(GlottisParam::Fine, v) * 0.01;
            let pitch0 = cx.notes.pitch_prev[v]
                + p.prev(GlottisParam::Semi, v)
                + p.prev(GlottisParam::Fine, v) * 0.01;
            let dt = both(pitch0, pitch1, |x| self.dt(x));
            let tc = self.tilt_cos;
            let seg = Segment {
                table: &self.table,
                limit: self.alias_limit,
                dt,
                frame_pos: both(
                    p.prev(GlottisParam::Rd, v),
                    p.cur(GlottisParam::Rd, v),
                    frame_pos,
                ),
                tilt: both(
                    p.prev(GlottisParam::Tilt, v),
                    p.cur(GlottisParam::Tilt, v),
                    |x| tilt_pole(x, tc),
                ),
                breath: [
                    p.prev(GlottisParam::Breath, v) * 0.01,
                    p.cur(GlottisParam::Breath, v) * 0.01,
                ],
                pulse: [
                    p.prev(GlottisParam::BreathPulse, v) * 0.01,
                    p.cur(GlottisParam::BreathPulse, v) * 0.01,
                ],
                flutter: flutter_amount(p.cur(GlottisParam::Flutter, v)),
                flutter_step: self.flutter_step,
                jitter: jitter_spread(p.cur(GlottisParam::Jitter, v)),
                shimmer: shimmer_spread(p.cur(GlottisParam::Shimmer, v)),
            };
            let out = &mut cx.io[v];
            self.voice[v].render(&seg, out);
            // An audio route leaves this module (lane RTE): what travels is the output before the level ramp.
            if let Some(pre) = cx.pre_level.as_deref_mut() {
                pre[v] = *out;
            }
            apply_gain(
                out,
                p.prev(GlottisParam::Level, v) * 0.01,
                p.cur(GlottisParam::Level, v) * 0.01,
            );
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        // The voices carry over: phase, cycle, tilt state and the seeded streams continue across a recompile.
        self.voice = other.voice;
    }

    fn subnormals(&self) -> usize {
        self.voice.iter().filter(|v| v.has_subnormal()).count()
    }
}
