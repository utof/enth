//! **Owner: lane G3** (ladder file; level 1 is lane MUS's). Pre-declared by lane S0e (R4/R5, freeze point F0e). The
//! reference is docs/ear.md, "The games".
//!
//! The ladder of **Frequency finder**: a band in noise or a saw, and the question is which band it is. Two forms, the
//! svf form first: the source through the synth's own band-pass ([`EqKind::BandPass`]), then the EQ form, a peak that
//! boosts or cuts a band of the source on `enth-dsp`'s offline biquad ([`EqKind::Peak`], lane BQ). Every centre is an
//! octave band from 125 Hz to 8 kHz, so nothing is under 80 Hz (small monitors) and the game has seven Review skills.
//!
//! **Placed by measured distance.** A level's distance is its closest pair of options under `sound/1`, as
//! `cargo xtask ear-check --only frequency` measures it (docs/ear.md, "The Frequency finder's bands", holds every
//! level's numbers, the sources for the choices and what `sound/1` cannot rule on). The distance falls level by level,
//! and the options never get fewer:
//!
//! | Level | Form | Source | Band | Options | Spacing |
//! | --- | --- | --- | --- | --- | --- |
//! | 1 (lane MUS) | svf | noise | Q 8 | 2 of 125, 250, 500, 2k, 4k, 8k | three octaves or more |
//! | 2 | svf | noise | Q 8 | 3 of the seven octaves | two octaves or more |
//! | 3 | svf | noise | Q 2 | 125, 500, 2k, 8k, all four | two octaves |
//! | 4 | svf | saw, C2 | Q 2 | 4 of the seven octaves | an octave or more |
//! | 5 | EQ | noise | +9 dB, Q 1.4 | 1k, 2k, 4k, 8k, all four | an octave |
//! | 6 | EQ | noise | -9 dB, Q 1.4 | the same four | an octave |
//! | 7 | EQ | saw, C2 | +18 dB, Q 1.4 | all seven octaves | an octave |
//! | 8 | EQ | saw, C2 | +15 dB, Q 1.4 | all seven | an octave |
//! | 9 | EQ | saw, C2 | +13 dB, Q 0.7 | all seven | an octave |
//! | 10 | EQ | saw, C2 | -19 dB, Q 1.4 | all seven | an octave |
//!
//! Q 1.4 is a band an octave wide, Q 0.7 two octaves. Boosts come before cuts and cuts are deeper, because a peak is
//! heard more easily than a dip of the same size. The EQ form in noise keeps to 1 kHz and up, the saw's gains are
//! large, and there are no third-octave bands, no log slider and no patch or chord source yet: each is where `sound/1`
//! stops ruling, listed in docs/ear.md.
//!
//! **Level 1 (lane MUS): two bands three octaves apart or more, in the svf form.** Sustained pink noise
//! ([`timbre::NOISE`]) through the synth's band-pass (Q 8) at one of 125, 250, 500, 2000, 4000 or 8000 Hz, the
//! question naming which of two bands (at least a ratio of 8 apart) it is. The clip is one note held 2.5 s, the key
//! only a placeholder for the renderer. Options are the centres in ascending order.
//!
//! **Draw order** (part of the frozen form, the same at every level): the answer's band, then each distractor among
//! the bands at least `min_ratio` away from every option chosen so far, until the level's number of options.

use crate::ear::{
    Answer, EqBand, EqKind, OptionKind, Options, Question, below, clip_length_ms, note, pick,
    timbre,
};
use enth_dsp::util::rng::Rng;

/// One row of the ladder.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    /// The band centres in Hz the answer and the distractors come from.
    pub pool: &'static [u32],
    /// How many options a question lists.
    pub options: usize,
    /// The least ratio between any two options' centres (8 is three octaves).
    pub min_ratio: u32,
    /// The form of the band.
    pub kind: EqKind,
    /// The quality factor times 1000.
    pub q_milli: u16,
    /// The gain in hundredths of a dB (0 for the svf forms; above 0 a boost, below a cut).
    pub gain_cdb: i16,
    /// The source.
    pub timbre: u8,
    /// The key the source is held on (a placeholder for noise; C2 for the saw, so every band has partials in it).
    pub key: u8,
    /// How long the source is held, in ms.
    pub hold_ms: u32,
}

/// The seven octave bands, 125 Hz to 8 kHz.
pub const OCTAVES: [u32; 7] = [125, 250, 500, 1000, 2000, 4000, 8000];

/// The four octave bands from 1 kHz up: where `sound/1` can rule on a peak in noise (docs/ear.md, "The Frequency
/// finder's bands").
pub const UPPER_OCTAVES: [u32; 4] = [1000, 2000, 4000, 8000];

/// Four bands two octaves apart.
pub const FAR_FOUR: [u32; 4] = [125, 500, 2000, 8000];

/// The key the saw is held on: C2 (65 Hz), under the lowest band.
pub const SAW_KEY: u8 = 36;

/// A row with the fields every level shares: 2.5 s of the source.
const fn row(
    pool: &'static [u32],
    options: usize,
    min_ratio: u32,
    kind: EqKind,
    q_milli: u16,
    gain_cdb: i16,
    timbre: u8,
) -> Level {
    Level {
        pool,
        options,
        min_ratio,
        kind,
        q_milli,
        gain_cdb,
        timbre,
        key: if timbre == timbre::NOISE { 60 } else { SAW_KEY },
        hold_ms: 2500,
    }
}

/// The ladder, level `n` at index `n - 1`: the svf form ([`SVF_LEVELS`]), then the EQ form ([`EQ_LEVELS`]).
pub const LEVELS: [Level; 10] = [
    // Level 1 (lane MUS): noise, Q 8, two bands three octaves apart or more.
    row(
        &[125, 250, 500, 2000, 4000, 8000],
        2,
        8,
        EqKind::BandPass,
        8000,
        0,
        timbre::NOISE,
    ),
    // 2: three bands, two octaves apart or more.
    row(&OCTAVES, 3, 4, EqKind::BandPass, 8000, 0, timbre::NOISE),
    // 3: the four bands two octaves apart, on a wide band (Q 2).
    row(&FAR_FOUR, 4, 4, EqKind::BandPass, 2000, 0, timbre::NOISE),
    // 4: four bands an octave apart or more, on the saw.
    row(
        &OCTAVES,
        4,
        2,
        EqKind::BandPass,
        2000,
        0,
        timbre::SAW_LOW_PASS,
    ),
    // 5: the EQ form. A 9 dB boost an octave wide in noise, the four upper octaves.
    row(&UPPER_OCTAVES, 4, 2, EqKind::Peak, 1400, 900, timbre::NOISE),
    // 6: the same as a cut.
    row(
        &UPPER_OCTAVES,
        4,
        2,
        EqKind::Peak,
        1400,
        -900,
        timbre::NOISE,
    ),
    // 7: all seven octaves on the saw, an 18 dB boost.
    row(
        &OCTAVES,
        7,
        2,
        EqKind::Peak,
        1400,
        1800,
        timbre::SAW_LOW_PASS,
    ),
    // 8: a 15 dB boost.
    row(
        &OCTAVES,
        7,
        2,
        EqKind::Peak,
        1400,
        1500,
        timbre::SAW_LOW_PASS,
    ),
    // 9: a 13 dB boost two octaves wide.
    row(
        &OCTAVES,
        7,
        2,
        EqKind::Peak,
        700,
        1300,
        timbre::SAW_LOW_PASS,
    ),
    // 10: a 19 dB cut an octave wide.
    row(
        &OCTAVES,
        7,
        2,
        EqKind::Peak,
        1400,
        -1900,
        timbre::SAW_LOW_PASS,
    ),
];

/// The levels of the svf form (the synth's band-pass).
pub const SVF_LEVELS: core::ops::RangeInclusive<u8> = 1..=4;

/// The levels of the EQ form (a peak on `enth-dsp`'s biquad).
pub const EQ_LEVELS: core::ops::RangeInclusive<u8> = 5..=10;

/// The number of levels.
pub const MAX_LEVEL: u8 = LEVELS.len() as u8;

/// A question at `level` (1 to [`MAX_LEVEL`]; the caller checks), drawing from `rng`.
pub fn question(level: u8, rng: &mut Rng) -> Question {
    let l = &LEVELS[usize::from(level.clamp(1, MAX_LEVEL)) - 1];
    let band = pick(rng, l.pool);
    let mut chosen = vec![band];
    while chosen.len() < l.options {
        let candidates: Vec<u32> = l
            .pool
            .iter()
            .copied()
            .filter(|f| {
                chosen
                    .iter()
                    .all(|c| (*c).max(*f) >= l.min_ratio * (*c).min(*f))
            })
            .collect();
        if candidates.is_empty() {
            break;
        }
        chosen.push(candidates[below(rng, candidates.len())]);
    }
    chosen.sort_unstable();
    let index = chosen.iter().position(|f| *f == band).unwrap_or(0);
    let notes = vec![note(l.key, 100, 0, l.hold_ms)];
    Question {
        timbre: l.timbre,
        length_ms: clip_length_ms(&notes),
        notes,
        post: Some(EqBand {
            kind: l.kind,
            freq_hz: band as u16,
            gain_cdb: l.gain_cdb,
            q_milli: l.q_milli,
        }),
        answer: Answer::Choice(index as u8),
        options: Options {
            kind: OptionKind::Band,
            ids: chosen,
        },
    }
}
