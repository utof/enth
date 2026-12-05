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
//! | 9 | EQ | saw, C2 | -20 dB, Q 1.4 | all seven | an octave |
//! | 10 | EQ | saw, C2 | -19 dB, Q 1.4 | all seven | an octave |
//! | 11 (lane EUF) | EQ, **placed on a slider** | saw, C2 | -19 dB, Q 1.4 | none: a log slider, 88 Hz to 11.3 kHz | right within half an octave |
//!
//! **Level 11 is the slider form** ([`SLIDER_LEVELS`], docs/ear.md, "The games": "pick the band, later place it on a
//! log slider"): level 10's stimulus, drawn the same way, answered by a place on a logarithmic slider
//! ([`Answer::Value`]) instead of one of seven names. An answer is right within half an octave
//! ([`SLIDER_TOLERANCE_MILLI`]), which is being nearer to the band than to either neighbouring octave: the decision
//! level 10 asks, made by recall instead of recognition (memory load is the one thing the level moves). The slider
//! runs half an octave past the outer bands ([`SLIDER_MIN_HZ`], [`SLIDER_MAX_HZ`]), so no band sits at an end. Its
//! skill is the band's own (`ear.band.1k`), so the slider form shares the choice form's Review boxes. Its draw: the
//! band's centre from the pool, and nothing else.
//!
//! Q 1.4 is a band an octave wide. Boosts come before cuts and cuts are deeper, because a peak is heard more easily
//! than a dip of the same size. The EQ form in noise keeps to 1 kHz and up, the saw's gains are large, and there are
//! no third-octave bands and no patch or chord source yet: each is where `sound/1` stops ruling, listed
//! in docs/ear.md.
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

/// The ladder, level `n` at index `n - 1`: the svf form ([`SVF_LEVELS`]), the EQ form ([`EQ_LEVELS`]), then the EQ form
/// placed on a slider ([`SLIDER_LEVELS`]).
pub const LEVELS: [Level; 11] = [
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
    // 9: a 20 dB cut.
    row(
        &OCTAVES,
        7,
        2,
        EqKind::Peak,
        1400,
        -2000,
        timbre::SAW_LOW_PASS,
    ),
    // 10: a 19 dB cut.
    row(
        &OCTAVES,
        7,
        2,
        EqKind::Peak,
        1400,
        -1900,
        timbre::SAW_LOW_PASS,
    ),
    // 11 (lane EUF): level 10's row, placed on a slider: `options` is how many bands the place is one of, and only
    // the band is drawn.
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

/// The levels answered on a slider ([`Answer::Value`]): the band is placed, not named.
pub const SLIDER_LEVELS: core::ops::RangeInclusive<u8> = 11..=11;

/// The slider's low end in Hz: half an octave under the lowest band (125 / sqrt 2).
pub const SLIDER_MIN_HZ: u32 = 88;

/// The slider's high end in Hz: half an octave above the highest band (8000 * sqrt 2).
pub const SLIDER_MAX_HZ: u32 = 11_314;

/// How far from the band a slider answer is still right, in thousandths of an octave: half an octave, the point
/// midway (on the slider) to the neighbouring octave band.
pub const SLIDER_TOLERANCE_MILLI: u16 = 500;

/// The number of levels.
pub const MAX_LEVEL: u8 = LEVELS.len() as u8;

/// The octave band nearest to `hz` on a logarithmic axis (a tie goes to the lower band): the band a placed answer
/// trains.
#[must_use]
pub fn nearest_octave(hz: u32) -> u32 {
    // `hz` is nearer to `lo` than to `hi` when hz / lo <= hi / hz, that is hz * hz <= lo * hi (integers, no log).
    let hz = u64::from(hz);
    let mut best = OCTAVES[0];
    for pair in OCTAVES.windows(2) {
        if hz * hz > u64::from(pair[0]) * u64::from(pair[1]) {
            best = pair[1];
        }
    }
    best
}

/// **What a level asks the listener to resolve, in thousandths of an octave** (lane EUF; the physical axis of the
/// game's thresholds): the least spacing between two options on levels answered by a choice (`log2(min_ratio)`: 3, 2
/// or 1 octave), and twice the tolerance on a slider level (the window an answer must land in: 1 octave). `None`
/// above the ladder. Read from [`LEVELS`], so a new row needs nothing here.
#[must_use]
pub fn resolution_millioctaves(level: u8) -> Option<u32> {
    let l = LEVELS.get(usize::from(level).checked_sub(1)?)?;
    if SLIDER_LEVELS.contains(&level) {
        return Some(2 * u32::from(SLIDER_TOLERANCE_MILLI));
    }
    // Every `min_ratio` of the ladder is a power of two (tested), so its log is its trailing zeros.
    Some(l.min_ratio.trailing_zeros() * 1000)
}

/// A question at `level` (1 to [`MAX_LEVEL`]; the caller checks), drawing from `rng`.
pub fn question(level: u8, rng: &mut Rng) -> Question {
    let l = &LEVELS[usize::from(level.clamp(1, MAX_LEVEL)) - 1];
    let band = pick(rng, l.pool);
    let notes = vec![note(l.key, 100, 0, l.hold_ms)];
    let post = Some(EqBand {
        kind: l.kind,
        freq_hz: band as u16,
        gain_cdb: l.gain_cdb,
        q_milli: l.q_milli,
    });
    if SLIDER_LEVELS.contains(&level) {
        return Question {
            timbre: l.timbre,
            length_ms: clip_length_ms(&notes),
            notes,
            post,
            answer: Answer::Value {
                value: band,
                tolerance_milli: SLIDER_TOLERANCE_MILLI,
                min: SLIDER_MIN_HZ,
                max: SLIDER_MAX_HZ,
            },
            options: Options {
                kind: OptionKind::Band,
                ids: Vec::new(),
            },
        };
    }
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
    Question {
        timbre: l.timbre,
        length_ms: clip_length_ms(&notes),
        notes,
        post,
        answer: Answer::Choice(index as u8),
        options: Options {
            kind: OptionKind::Band,
            ids: chosen,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ear::{AnswerKind, Game, question as ask};

    /// Lane EUF: the slider level asks a value question on level 10's stimulus, and nothing below it changed kind.
    #[test]
    fn the_slider_level_asks_a_value_on_level_tens_stimulus() {
        let game = Game::FrequencyFinder;
        assert_eq!(game.max_level(), 11);
        for level in 1..=10 {
            assert_eq!(game.answer_kind(level), AnswerKind::Choice, "level {level}");
        }
        assert_eq!(game.answer_kind(11), AnswerKind::Value);
        let mut bands = std::collections::BTreeSet::new();
        for item in 0..200 {
            let q = ask(game, 11, 7, item).unwrap();
            q.validate().unwrap();
            let Answer::Value {
                value,
                tolerance_milli,
                min,
                max,
            } = q.answer
            else {
                panic!("level 11 asks a value");
            };
            assert_eq!(q.options.ids.len(), 0);
            assert_eq!((min, max), (SLIDER_MIN_HZ, SLIDER_MAX_HZ));
            assert_eq!(tolerance_milli, SLIDER_TOLERANCE_MILLI);
            assert!(OCTAVES.contains(&value));
            // The band that sounds is the band asked for, and the skill is that band's.
            let post = q.post.unwrap();
            assert_eq!(u32::from(post.freq_hz), value);
            assert_eq!(
                (post.kind, post.gain_cdb, post.q_milli, q.timbre),
                (
                    LEVELS[9].kind,
                    LEVELS[9].gain_cdb,
                    LEVELS[9].q_milli,
                    LEVELS[9].timbre
                )
            );
            assert_eq!(
                q.skill().unwrap(),
                format!("ear.band.{}", crate::ear::band_slug(value))
            );
            assert_eq!(q.answer_label().unwrap(), crate::ear::band_label(value));
            bands.insert(value);
        }
        assert_eq!(bands.len(), OCTAVES.len(), "every band is asked");
    }

    #[test]
    fn the_slider_ends_are_half_an_octave_past_the_outer_bands() {
        // 125 / sqrt 2 = 88.4 and 8000 * sqrt 2 = 11313.7: squared, against the band times its half-octave neighbour.
        const { assert!(SLIDER_MIN_HZ * SLIDER_MIN_HZ <= 125 * 125 / 2) };
        const { assert!((SLIDER_MIN_HZ + 1) * (SLIDER_MIN_HZ + 1) > 125 * 125 / 2) };
        let (max, top) = (u64::from(SLIDER_MAX_HZ), 8000_u64);
        assert!(max * max >= 2 * top * top);
        assert!((max - 1) * (max - 1) < 2 * top * top);
    }

    #[test]
    fn the_nearest_octave_is_the_nearer_on_a_log_axis() {
        for band in OCTAVES {
            assert_eq!(nearest_octave(band), band);
        }
        assert_eq!(nearest_octave(SLIDER_MIN_HZ), 125);
        assert_eq!(nearest_octave(SLIDER_MAX_HZ), 8000);
        // 1414 Hz is the midpoint of 1 kHz and 2 kHz: under it 1 kHz, over it 2 kHz.
        assert_eq!(nearest_octave(1400), 1000);
        assert_eq!(nearest_octave(1430), 2000);
        assert_eq!(nearest_octave(700), 500);
        assert_eq!(nearest_octave(720), 1000);
    }

    /// The physical axis of the game's thresholds is read off the ladder's own rows.
    #[test]
    fn each_level_resolves_its_own_spacing_in_octaves() {
        for l in &LEVELS {
            assert!(l.min_ratio.is_power_of_two(), "{}", l.min_ratio);
        }
        let got: Vec<u32> = (1..=MAX_LEVEL)
            .map(|l| resolution_millioctaves(l).unwrap())
            .collect();
        assert_eq!(
            got,
            [
                3000, 2000, 2000, 1000, 1000, 1000, 1000, 1000, 1000, 1000, 1000
            ]
        );
        assert!(got.windows(2).all(|w| w[1] <= w[0]), "never coarser");
        assert_eq!(resolution_millioctaves(0), None);
        assert_eq!(resolution_millioctaves(MAX_LEVEL + 1), None);
    }
}
