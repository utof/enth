//! The `vocal` module: a vowel filter per voice that shapes the pitched vowel, the breath and the consonant separately
//! (lane VOX, 2026-12-14). DSP core and equations: `enth_dsp::vocal` (which runs `formant`'s bank); notes:
//! `docs/dsp/vocal.md`.
//!
//! Per voice and segment, as `formant`:
//!
//! 1. The shape (`f1`, `f2`, `f3`, `shift`, `resonance`, `structure`, `bandwidth`, the three levels) and the
//!    consonant's band (`consonant_freq`, `consonant_width`) give the end-of-segment [`Tuning`], cached per voice and
//!    recomputed only when one of those twelve inputs changed, so a static vowel costs no transcendental.
//! 2. [`enth_dsp::vocal::process_block`] runs the 32 frames, ramping the coefficients, the weights, `mix`, `breath`
//!    and `consonant` from the end of the previous segment. In the parallel structure without breath and consonant it
//!    is `formant`'s block, so a `vocal` set as a `formant` renders `formant`'s bits.
//!
//! The noise stream of a note starts from [`VoiceStart::seed`] (the render seed, the module id and the note index), as
//! `noise`'s does, so no parameter ever reseeds it. A stereo plan runs the right channel's twin as a second `process`
//! (the trait's default pair) from the right channel's seed (`crate::stereo::channel_key`): there the breath and the
//! consonant are another noise stream than the left's, decorrelated as the stereo path intends for a seeded effect;
//! the voice through the formants stays the same on both channels.

use enth_dsp::vocal::{self, Bandwidth, Segment, Shape, State, Structure, Tuning};
use enth_patch::catalogue::{VocalBandwidth, VocalParam, VocalStructure};

use crate::module::{MAX_VOICES, PrepareCfg, VoiceCx, VoiceParams, VoiceProcessor, VoiceStart};

/// The inputs a voice's tuning was computed from: `f1`, `f2`, `f3`, `shift`, `resonance`, `structure`, `bandwidth`,
/// `level1`, `level2`, `level3`, `consonant_freq`, `consonant_width`. Equal inputs give equal tunings, so the cache is
/// exact.
type Key = [f32; 12];

/// The vocal filter.
#[derive(Clone, Debug)]
pub struct Vocal {
    sample_rate: f32,
    state: [State; MAX_VOICES],
    /// The tuning at the end of the previous segment.
    tuning: [Tuning; MAX_VOICES],
    key: [Key; MAX_VOICES],
    /// The voice has run a segment since `start_voice`: `tuning` and `key` are valid.
    valid: [bool; MAX_VOICES],
}

impl Vocal {
    /// Prepare a vocal filter (no allocation after this).
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        let idle = tuning(&KEY_PARAMS.map(|q| q.spec().default), cfg.sample_rate);
        Self {
            sample_rate: cfg.sample_rate,
            state: [State::new(0); MAX_VOICES],
            tuning: [idle; MAX_VOICES],
            key: [[0.0; 12]; MAX_VOICES],
            valid: [false; MAX_VOICES],
        }
    }

    /// The segment of voice `v`: where its tuning was and where it goes. Remembers the end for the next one.
    #[inline(always)]
    fn segment(&mut self, p: &VoiceParams<'_>, v: usize) -> Segment {
        let key: Key = KEY_PARAMS.map(|q| p.cur(q.index(), v));
        let first = !self.valid[v];
        let to = if first || key != self.key[v] {
            self.key[v] = key;
            tuning(&key, self.sample_rate)
        } else {
            self.tuning[v]
        };
        let from = if first { to } else { self.tuning[v] };
        self.tuning[v] = to;
        self.valid[v] = true;
        let pair = |q: VocalParam| [p.prev(q.index(), v) * 0.01, p.cur(q.index(), v) * 0.01];
        Segment {
            from,
            to,
            mix: pair(VocalParam::Mix),
            breath: pair(VocalParam::Breath),
            consonant: pair(VocalParam::Consonant),
        }
    }
}

/// The parameters of [`Key`], in its order.
const KEY_PARAMS: [VocalParam; 12] = [
    VocalParam::F1,
    VocalParam::F2,
    VocalParam::F3,
    VocalParam::Shift,
    VocalParam::Resonance,
    VocalParam::Structure,
    VocalParam::Bandwidth,
    VocalParam::Level1,
    VocalParam::Level2,
    VocalParam::Level3,
    VocalParam::ConsonantFreq,
    VocalParam::ConsonantWidth,
];

/// The tuning for a key (see [`Key`]).
fn tuning(key: &Key, sample_rate: f32) -> Tuning {
    let structure = match VocalStructure::from_value(key[5]) {
        Some(VocalStructure::Cascade) => Structure::Cascade,
        _ => Structure::Parallel,
    };
    let bandwidth = match VocalBandwidth::from_value(key[6]) {
        Some(VocalBandwidth::Speech) => Bandwidth::Speech,
        _ => Bandwidth::Relative,
    };
    let shape = Shape {
        f1: key[0],
        f2: key[1],
        f3: key[2],
        shift: key[3],
        resonance: key[4],
        structure,
        bandwidth,
        levels_db: [key[7], key[8], key[9]],
    };
    Tuning::new(&shape, key[10], key[11], sample_rate)
}

impl VoiceProcessor for Vocal {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        let v = start.voice;
        self.state[v] = State::new(start.seed);
        self.valid[v] = false;
    }

    // Kept out of `VoiceProcessorImpl::process`'s match, as `formant`'s is.
    #[inline(never)]
    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        for &v in cx.voices {
            let seg = self.segment(&p, v);
            vocal::process_block(&mut self.state[v], &seg, &mut cx.io[v]);
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        self.state = other.state;
        self.tuning = other.tuning;
        self.key = other.key;
        self.valid = other.valid;
    }

    fn subnormals(&self) -> usize {
        self.state.iter().filter(|s| s.has_subnormal()).count()
    }
}
