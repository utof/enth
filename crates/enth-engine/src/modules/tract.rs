//! The `tract` module: a vocal tract per voice whose pitched vowel, breath and consonant each pass through a filter of
//! their own (lane V3F, 2026-12-20). DSP core and equations: `enth_dsp::tract`; notes: `docs/dsp/tract.md`.
//!
//! Per voice and segment, as `vocal`:
//!
//! 1. The shape (`f1`–`f4`, `bw1`–`bw4`, `shift`, `breath_width`, the four breath levels and the two consonant bands)
//!    gives the end-of-segment [`Tuning`], cached per voice and recomputed only when one of those twenty inputs
//!    changed, so a static setting costs no transcendental.
//! 2. [`enth_dsp::tract::process_block`] runs the 32 frames, ramping the coefficients, the weights, `mix`, `voice`,
//!    `breath` and `consonant` from the end of the previous segment.
//!
//! The noise stream of a note starts from [`VoiceStart::seed`] (the render seed, the module id and the note index), as
//! `vocal`'s does, so no parameter ever reseeds it. A stereo plan runs the right channel's twin as a second `process`
//! (the trait's default pair) from the right channel's seed: there the breath and the consonant are another noise
//! stream than the left's, as `vocal`'s are; the vowel is the same on both channels.

use enth_dsp::tract::{self, BANDS, Band, FORMANTS, Segment, Shape, State, Tuning};
use enth_patch::catalogue::TractParam;

use crate::module::{MAX_VOICES, PrepareCfg, VoiceCx, VoiceParams, VoiceProcessor, VoiceStart};

/// The parameters a voice's tuning is computed from, in [`KEY_PARAMS`]' order. Equal inputs give equal tunings, so
/// the cache is exact.
type Key = [f32; KEYS];

/// How many parameters shape the tuning (every one but the four amounts `voice`, `breath`, `consonant` and `mix`).
const KEYS: usize = 20;

/// The parameters of [`Key`], in its order.
const KEY_PARAMS: [TractParam; KEYS] = [
    TractParam::F1,
    TractParam::F2,
    TractParam::F3,
    TractParam::F4,
    TractParam::Bw1,
    TractParam::Bw2,
    TractParam::Bw3,
    TractParam::Bw4,
    TractParam::Shift,
    TractParam::BreathWidth,
    TractParam::BreathLevel1,
    TractParam::BreathLevel2,
    TractParam::BreathLevel3,
    TractParam::BreathLevel4,
    TractParam::Cons1Freq,
    TractParam::Cons1Width,
    TractParam::Cons1Level,
    TractParam::Cons2Freq,
    TractParam::Cons2Width,
    TractParam::Cons2Level,
];

/// The vocal tract.
#[derive(Clone, Debug)]
pub struct Tract {
    sample_rate: f32,
    state: [State; MAX_VOICES],
    /// The tuning at the end of the previous segment.
    tuning: [Tuning; MAX_VOICES],
    key: [Key; MAX_VOICES],
    /// The voice has run a segment since `start_voice`: `tuning` and `key` are valid.
    valid: [bool; MAX_VOICES],
}

impl Tract {
    /// Prepare a vocal tract (no allocation after this).
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        let idle = tuning(&KEY_PARAMS.map(|q| q.spec().default), cfg.sample_rate);
        Self {
            sample_rate: cfg.sample_rate,
            state: [State::new(0); MAX_VOICES],
            tuning: [idle; MAX_VOICES],
            key: [[0.0; KEYS]; MAX_VOICES],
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
        let pair = |q: TractParam| [p.prev(q.index(), v) * 0.01, p.cur(q.index(), v) * 0.01];
        Segment {
            from,
            to,
            mix: pair(TractParam::Mix),
            voice: pair(TractParam::Voice),
            breath: pair(TractParam::Breath),
            consonant: pair(TractParam::Consonant),
        }
    }
}

/// The tuning for a key (see [`Key`]).
fn tuning(key: &Key, sample_rate: f32) -> Tuning {
    let band = |at: usize| Band {
        freq: key[at],
        width: key[at + 1],
        level_db: key[at + 2],
    };
    let shape = Shape {
        formants: [key[0], key[1], key[2], key[3]],
        widths: [key[4], key[5], key[6], key[7]],
        shift: key[8],
        breath_width: key[9],
        breath_db: [key[10], key[11], key[12], key[13]],
        bands: [band(14), band(17)],
    };
    Tuning::new(&shape, sample_rate)
}

// The key's layout above assumes four formants and two bands.
const _: () =
    assert!(FORMANTS == 4 && BANDS == 2 && KEYS == 2 * FORMANTS + 2 + FORMANTS + 3 * BANDS);

impl VoiceProcessor for Tract {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        let v = start.voice;
        self.state[v] = State::new(start.seed);
        self.valid[v] = false;
    }

    // Kept out of `VoiceProcessorImpl::process`'s match, as `vocal`'s is.
    #[inline(never)]
    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        for &v in cx.voices {
            let seg = self.segment(&p, v);
            tract::process_block(&mut self.state[v], &seg, &mut cx.io[v]);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The key lists every parameter but the four amounts, once each, so a change of any shaping control reaches the
    /// tuning and no amount recomputes it.
    #[test]
    fn the_key_is_every_parameter_but_the_amounts() {
        let amounts = [
            TractParam::Voice,
            TractParam::Breath,
            TractParam::Consonant,
            TractParam::Mix,
        ];
        let mut seen: Vec<usize> = KEY_PARAMS.iter().map(|q| q.index()).collect();
        seen.extend(amounts.iter().map(|q| q.index()));
        seen.sort_unstable();
        let all: Vec<usize> = (0..enth_patch::ModuleKind::Tract.params().len()).collect();
        assert_eq!(seen, all);
    }

    /// The defaults' tuning is the DSP's for the catalogue's defaults: the bands are read from the right slots.
    #[test]
    fn the_key_maps_onto_the_shape() {
        let key = KEY_PARAMS.map(|q| q.spec().default);
        let t = tuning(&key, 48_000.0);
        let (c1, w1) = tract::band(
            &Band {
                freq: 6_000.0,
                width: 4.0,
                level_db: 0.0,
            },
            48_000.0,
        );
        assert_eq!((t.bands[0], t.band_out[0]), (c1, w1));
        assert_eq!(t.band_out[1], 0.0, "the second band is off by default");
        assert_eq!(t.gain.to_bits(), tract::GAIN.to_bits());
    }
}
