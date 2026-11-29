//! **Owner: lane G1** (ladder file; level 1 is lane MUS's). Pre-declared by lane S0e (R4/R5, freeze point F0e). The
//! reference is docs/ear.md, "The games".
//!
//! R4b's **note naming**, opt-in and never in the default workout (Wong 2025's ladder). Honest copy only: "Most adults
//! who train for about 20 hours learn to name a handful of notes; a few learn all twelve; most stop sooner." No
//! content is gated on it.
//!
//! **The ladder** follows Wong et al. 2025 (*Learning fast and accurate absolute pitch judgment in adulthood*, Psychonomic Bulletin & Review, PMC12325523; read 2026-11-29): training starts at F and adds one pitch
//! class at a time, next to the set, from below and from above in turn (E, then F sharp, and on), over three octaves
//! so that the class and not the height is learned. Every level from 2 lists its whole set as the options (the
//! buttons keep their places), the octave roves over C3 to B5 and the timbre over four.
//!
//! | Level | Pitch classes | Options | Closest pair |
//! | --- | --- | --- | --- |
//! | 1 (lane MUS) | any two a fourth or more apart | 2 | 5 semitones |
//! | 2 | E F | 2 | 1 semitone |
//! | 3 | E F F# | 3 | 1 semitone |
//!
//! **Why it stops at 3 (a decision for the owner, docs/ear.md).** The next rows are written and wait in
//! [`WONG_ORDER`]: D#, G, D, G#, C#, A, C, A#, B, one per level up to all twelve at level 12. A ladder of four levels
//! or more is held to `ear-check`'s staircase simulation, whose listener is a *discriminator*: it is right when two
//! options are far enough apart under `sound/1`. Every pair here is a semitone or more, 4 JND or more, so that
//! listener is never wrong and has no threshold on the ladder. What makes note naming hard is memory for a pitch with
//! no reference, which the simulation does not model. Wong's own rule is mastery (90 % at a level before the next).
//! Two things of Wong's are not in ear generator v1 either: the *none of these* answer for notes outside the set, and
//! the answer deadline (the shell's).
//!
//! **Level 1 (lane MUS): two pitch classes far apart.** One note, name which of two pitch classes at least a fourth
//! apart on the circle of semitones (5 or more), the octave roving over C3 to B5 and the timbre over four. Options are
//! the two pitch classes in ascending order (C = 0).
//!
//! **Draw order** (part of the frozen form): the answer's pitch class, the distractor among the pitch classes at least
//! `min_gap` away, the octave, the timbre.

use crate::ear::timbre;
use crate::ear::{Answer, OptionKind, Options, Question, below, clip_length_ms, note, pick};
use enth_dsp::util::rng::Rng;

/// One row of the ladder.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    /// The pitch classes (0 = C) the answer and the distractors come from.
    pub pool: &'static [u8],
    /// How many options a question lists.
    pub options: usize,
    /// The least circular distance, in semitones, between any two options (6 is a tritone).
    pub min_gap: u8,
    /// The lowest and highest octave number (scientific pitch notation; C4 = 60), inclusive.
    pub octaves: (u8, u8),
    /// The timbres the question rotates over.
    pub timbres: &'static [u8],
    /// How long the note is held, in ms.
    pub hold_ms: u32,
    /// The velocity.
    pub velocity: u8,
}

/// The order Wong 2025 adds pitch classes in: F, then one next to the set from below and from above in turn. Level
/// `n` (from 2) is the first `n` of them.
pub const WONG_ORDER: [u8; 12] = [5, 4, 6, 3, 7, 2, 8, 1, 9, 0, 10, 11];

/// The four timbres every level roves over.
const TIMBRES: &[u8] = &[
    timbre::ORGAN,
    timbre::PLUCK,
    timbre::SAW_LOW_PASS,
    timbre::SINE,
];

/// A Wong row: the whole set listed, any two options a semitone or more apart.
const fn wong(pool: &'static [u8]) -> Level {
    Level {
        pool,
        options: pool.len(),
        min_gap: 1,
        octaves: (3, 5),
        timbres: TIMBRES,
        hold_ms: 1500,
        velocity: 100,
    }
}

/// The ladder, level `n` at index `n - 1`.
pub const LEVELS: [Level; 3] = [
    Level {
        pool: &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
        options: 2,
        min_gap: 5,
        octaves: (3, 5),
        timbres: TIMBRES,
        hold_ms: 1500,
        velocity: 100,
    },
    wong(&[4, 5]),
    wong(&[4, 5, 6]),
];

/// The number of levels.
pub const MAX_LEVEL: u8 = LEVELS.len() as u8;

/// The distance between two pitch classes around the octave, 0 to 6.
const fn circular(a: u8, b: u8) -> u8 {
    let d = a.abs_diff(b);
    if d > 6 { 12 - d } else { d }
}

/// A question at `level` (1 to [`MAX_LEVEL`]; the caller checks), drawing from `rng`.
pub fn question(level: u8, rng: &mut Rng) -> Question {
    let l = &LEVELS[usize::from(level.clamp(1, MAX_LEVEL)) - 1];
    let answer_pc = pick(rng, l.pool);
    let mut chosen = vec![answer_pc];
    while chosen.len() < l.options {
        let candidates: Vec<u8> = l
            .pool
            .iter()
            .copied()
            .filter(|pc| chosen.iter().all(|c| circular(*c, *pc) >= l.min_gap))
            .collect();
        if candidates.is_empty() {
            break;
        }
        chosen.push(candidates[below(rng, candidates.len())]);
    }
    let mut ids: Vec<u32> = chosen.iter().map(|pc| u32::from(*pc)).collect();
    ids.sort_unstable();
    let index = ids
        .iter()
        .position(|id| *id == u32::from(answer_pc))
        .unwrap_or(0);
    let octave = l.octaves.0 + rng.below(u64::from(l.octaves.1 - l.octaves.0) + 1) as u8;
    let timbre = pick(rng, l.timbres);
    let notes = vec![note(
        12 * (octave + 1) + answer_pc,
        l.velocity,
        0,
        l.hold_ms,
    )];
    Question {
        timbre,
        length_ms: clip_length_ms(&notes),
        notes,
        post: None,
        answer: Answer::Choice(index as u8),
        options: Options {
            kind: OptionKind::PitchClass,
            ids,
        },
    }
}
