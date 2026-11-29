//! **Owner: lane G2** (ladder file; level 1 is lane MUS's). Pre-declared by lane S0e (R4/R5, freeze point F0e). The
//! reference is docs/ear.md, "The games" and "The chord, rhythm and progression ladders (lane G2)".
//!
//! The ladder of **Rhythm pattern** (listening only): a one-bar pattern, pick one of four, then mark it on the 16-step
//! grid. The syncopation index runs from low to high, then density and swing. Judged exactly, with no input timing.
//!
//! **The clip** (lane MUS): a bar of metronome clicks (a count-in) and then two bars of the pattern over the clicks,
//! at 100 bpm (a sixteenth is 150 ms), 8.2 s with its tail. The options are listed in draw order. To mark the pattern
//! on the grid, the expected mask is `options.ids[answer]`.
//!
//! **The ladder.** Four options at every level. *Syncopation* is the Longuet-Higgins and Lee measure
//! ([`crate::rhythm::syncopation`]); *apart* is the least number of grid steps at which two options differ (the
//! Hamming distance of their masks; [`Level::closest_steps`]); every pattern strikes the downbeat:
//!
//! | Level | Grid | Onsets | Syncopation | Apart | What moved |
//! | --- | --- | --- | --- | --- | --- |
//! | 1 | eighths | 3 to 6 | 0 or 1 | 3 or more | (lane MUS) |
//! | 2 | eighths | 3 to 6 | 0 to 2 | 2 or more | closer options |
//! | 3 | eighths | 3 to 6 | 2 to 4 | 2 or more | syncopated eighths |
//! | 4 | sixteenths | 4 to 8 | 0 to 2 | 3 or more | the sixteenth grid |
//! | 5 | sixteenths | 4 to 8 | 3 to 5 | 3 or more | syncopated sixteenths |
//! | 6 | sixteenths | 5 to 9 | 6 to 11 | 2 or more | high syncopation, more onsets, closer options |
//! | 7 | sixteenths | 4 to 8 | 3 to 8 | exactly 2 from the first | one onset moved by a sixteenth |
//! | 8 | sixteenths, swung 60 % | 4 to 8 | 3 to 8 | exactly 2 from the first | swing |
//!
//! **Near options** (levels 7 and 8). The first pattern is drawn by the rule; each of the other three is the first
//! with one of its onsets (never the downbeat) moved to the free step before or after it, so it differs from the
//! first at exactly 2 steps (one onset, 150 ms) and from another variant at 2 or 4. The answer is drawn uniformly
//! among the four afterwards, so the first pattern is the answer one time in four and being the one the others were
//! made from tells nothing. A variant keeps the onset count; its syncopation is whatever the move makes it.
//!
//! **`sound/1` does not measure this game** (docs/ear.md): its features are pooled over the clip, so it hears how
//! many onsets a pattern has (level 1's patterns of different sizes are 2.3 to 4.4 JND apart, which is the share of
//! plucks against clicks) and never when they fall, which is what the game asks. `ear-check` lists every pair as
//! *not measured*, and the levels' distances are stated in grid steps.
//!
//! **Draw order** (part of the frozen form): the four patterns, then the answer's index. A level with far options
//! draws [`crate::rhythm::draw_patterns`] (one `next_u32` per pattern, more if an attempt starts over); a level with
//! near options draws the first pattern (one `next_u32`), then three times an index among the variants left.

use crate::ear::{Answer, OptionKind, Options, Question, TAIL_MS, below, clip_length_ms, timbre};
use crate::rhythm::{self, Pattern, PatternRule};
use enth_dsp::util::rng::Rng;

/// One row of the ladder.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    /// The tempo in quarter notes per minute.
    pub bpm: u32,
    /// The swing, 50 straight ([`rhythm::SWING_STRAIGHT`]).
    pub swing_pct: u8,
    /// What each option pattern must satisfy.
    pub rule: PatternRule,
    /// How many patterns a question lists.
    pub options: usize,
    /// Bars of metronome alone before the pattern.
    pub count_in_bars: u32,
    /// Bars of the pattern.
    pub pattern_bars: u32,
    /// The timbre of the pattern and the clicks (the clicks sit at `click_key`, the pattern at `pattern_key`).
    pub timbre: u8,
    /// The pattern's key.
    pub pattern_key: u8,
    /// The metronome's key.
    pub click_key: u8,
    /// The pattern's velocity.
    pub velocity: u8,
    /// The metronome's velocity.
    pub click_velocity: u8,
    /// The pattern notes' hold, in ms.
    pub hold_ms: u32,
    /// The clicks' hold, in ms.
    pub click_hold_ms: u32,
    /// Whether the options after the first are the first with one onset moved by a step (module docs), or four
    /// separate draws of the rule.
    pub near: bool,
}

impl Level {
    /// The least number of grid steps at which two options of this level differ: 2 for near options (one onset
    /// moved), else the rule's `min_distance`.
    #[must_use]
    pub const fn closest_steps(&self) -> u32 {
        if self.near { 2 } else { self.rule.min_distance }
    }
}

/// The steps of the eighth-note grid.
const EIGHTHS: u16 = 0x5555;
/// Every step of the sixteenth grid.
const SIXTEENTHS: u16 = 0xFFFF;

/// A row in level 1's clip (lane MUS): 100 bpm, the downbeat struck, a pluck on C4 over clicks on C6.
const fn row(
    allowed: u16,
    density: (u8, u8),
    syncopation: (u32, u32),
    min_distance: u32,
    near: bool,
    swing_pct: u8,
) -> Level {
    Level {
        bpm: 100,
        swing_pct,
        rule: PatternRule {
            allowed,
            anchor: 0x0001,
            density,
            syncopation,
            min_distance,
        },
        options: 4,
        count_in_bars: 1,
        pattern_bars: 2,
        timbre: timbre::PLUCK,
        pattern_key: 60,
        click_key: 84,
        velocity: 100,
        click_velocity: 60,
        hold_ms: 100,
        click_hold_ms: 60,
        near,
    }
}

/// The swing of level 8: the off sixteenths at 60 % of their pair (180 ms after it starts, not 150).
pub const SWING: u8 = 60;

/// The ladder, level `n` at index `n - 1`.
pub const LEVELS: [Level; 8] = [
    row(EIGHTHS, (3, 6), (0, 1), 3, false, rhythm::SWING_STRAIGHT),
    row(EIGHTHS, (3, 6), (0, 2), 2, false, rhythm::SWING_STRAIGHT),
    row(EIGHTHS, (3, 6), (2, 4), 2, false, rhythm::SWING_STRAIGHT),
    row(SIXTEENTHS, (4, 8), (0, 2), 3, false, rhythm::SWING_STRAIGHT),
    row(SIXTEENTHS, (4, 8), (3, 5), 3, false, rhythm::SWING_STRAIGHT),
    row(
        SIXTEENTHS,
        (5, 9),
        (6, 11),
        2,
        false,
        rhythm::SWING_STRAIGHT,
    ),
    row(SIXTEENTHS, (4, 8), (3, 8), 2, true, rhythm::SWING_STRAIGHT),
    row(SIXTEENTHS, (4, 8), (3, 8), 2, true, SWING),
];

/// The number of levels.
pub const MAX_LEVEL: u8 = LEVELS.len() as u8;

/// The patterns that are `base` with one onset moved to the free step before or after it: the onset is not one of
/// `rule`'s anchors, the step it moves to is allowed, and no move wraps round the bar. In order of the onset moved,
/// the earlier step first. Each differs from `base` at exactly two steps and has as many onsets.
#[must_use]
pub fn variants(base: Pattern, rule: &PatternRule) -> Vec<Pattern> {
    let mut out = Vec::new();
    for s in base.steps() {
        if rule.anchor & (1 << s) != 0 {
            continue;
        }
        for to in [s.checked_sub(1), Some(s + 1).filter(|t| *t < rhythm::STEPS)]
            .into_iter()
            .flatten()
        {
            let bit = 1u16 << to;
            if rule.allowed & bit != 0 && base.0 & bit == 0 {
                out.push(Pattern((base.0 & !(1 << s)) | bit));
            }
        }
    }
    out
}

/// Draw `n` near options: a pattern meeting `rule`, then `n - 1` of its [`variants`], without replacement. A first
/// pattern with too few variants is thrown away and drawn again, up to [`rhythm::MAX_REDRAWS`] times; if none will
/// do (a rule the ladder's tests show never happens), the options are `n` separate draws of the rule.
fn draw_near(rng: &mut Rng, rule: &PatternRule, n: usize) -> Vec<Pattern> {
    for _ in 0..rhythm::MAX_REDRAWS {
        let Some(base) = rhythm::try_draw_pattern(rng, rule, &[]) else {
            break;
        };
        let mut rest = variants(base, rule);
        if rest.len() + 1 < n {
            continue;
        }
        let mut out = vec![base];
        while out.len() < n {
            out.push(rest.swap_remove(below(rng, rest.len())));
        }
        return out;
    }
    rhythm::draw_patterns(rng, rule, n)
}

/// A question at `level` (1 to [`MAX_LEVEL`]; the caller checks), drawing from `rng`.
pub fn question(level: u8, rng: &mut Rng) -> Question {
    let l = &LEVELS[usize::from(level.clamp(1, MAX_LEVEL)) - 1];
    let patterns = if l.near {
        draw_near(rng, &l.rule, l.options)
    } else {
        rhythm::draw_patterns(rng, &l.rule, l.options)
    };
    let answer = below(rng, patterns.len());
    let step_ms = rhythm::step_ms_for_bpm(l.bpm);
    let bar = rhythm::bar_ms(step_ms);
    let bars = l.count_in_bars + l.pattern_bars;
    let mut notes = rhythm::metronome(
        0,
        bars,
        step_ms,
        l.click_key,
        l.click_velocity,
        l.click_hold_ms,
    );
    for b in 0..l.pattern_bars {
        notes.extend(rhythm::bar_notes(
            patterns[answer],
            (l.count_in_bars + b) * bar,
            step_ms,
            l.swing_pct,
            l.pattern_key,
            l.velocity,
            l.hold_ms,
        ));
    }
    notes.sort_by_key(|n| n.start_ms);
    Question {
        timbre: l.timbre,
        length_ms: clip_length_ms(&notes).max(bars * bar + TAIL_MS),
        notes,
        post: None,
        answer: Answer::Choice(answer as u8),
        options: Options {
            kind: OptionKind::Pattern,
            ids: patterns.iter().map(|p| u32::from(p.0)).collect(),
        },
    }
}
