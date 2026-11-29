//! **Owner: lane G2** (ladder file; level 1 is lane MUS's). Pre-declared by lane S0e (R4/R5, freeze point F0e). The
//! reference is docs/ear.md, "The games" and "The chord, rhythm and progression ladders (lane G2)".
//!
//! R4b's **progressions**: seeded phrases in Functional Ear Trainer's order, over the voice-leading tables of
//! `theory`.
//!
//! **The form** (lane MUS). A loop of `theory::PROGRESSIONS` in any of the 12 keys, voiced with small moves
//! ([`theory::voice_progression`]: the root in the bass, the upper voices above), each chord 1.2 s on a pad or an
//! organ. Options are listed in table order.
//!
//! **The ladder.** Every level lists its whole pool, so the buttons keep their places and the closest pair is the
//! same for every item. The functions arrive in the order a student meets them: I, IV and V, the relative minor
//! (vi), the supertonic (ii), the mediant (iii), then the minor loops and the seventh cadence. *Closest* is the
//! fewest places at which two options play a different chord ([`closest_chords`]):
//!
//! | Level | Pool | Options | Closest | What moved |
//! | --- | --- | --- | --- | --- |
//! | 1 | I-IV-V-I, I-V-vi-IV | 2 | 3 | (lane MUS) |
//! | 2 | + I-IV-I-V | 3 | 2 | the same three functions in another order |
//! | 3 | + I-vi-IV-V | 4 | 2 | vi in second place |
//! | 4 | + I-vi-ii-V, I-ii-V-I | 6 | 1 | ii, which shares two tones with IV |
//! | 5 | + I-iii-IV-V | 7 | 1 | iii, which shares two tones with I and with V |
//! | 6 | + i-iv-V-i, i-VI-III-VII, i-VII-VI-V, i-iv-VII-III | 11 | 1 | the minor loops |
//! | 7 | + ii7-V7-Imaj7, all twelve | 12 | 1 | the seventh cadence (three chords) |
//!
//! **`sound/1` does not measure this game** (measured by lane G2, docs/ear.md): its features are pooled over the
//! clip, and two loops in one key share most of their tones, so any two of the twelve are 0.4 JND apart at most on
//! its spectrum (the three-chord cadence excepted: 3.3, for its length). The pitch guard adds 48 JND between a major
//! and a minor loop, which is its reading of the first chord's subharmonic, not of the loop. `ear-check` lists every
//! pair as *not measured*, and the levels' distances are stated in chords, here and in [`closest_chords`].
//!
//! **Draw order** (part of the frozen form): `pick_options`, the key's pitch class, the timbre. Add a level by
//! adding a row to [`LEVELS`]; the dispatcher in `ear.rs` reads [`MAX_LEVEL`].

use crate::ear::{
    Answer, OptionKind, Options, Question, below, clip_length_ms, note, pick, pick_options, timbre,
};
use crate::theory;
use enth_dsp::util::rng::Rng;

/// One row of the ladder.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    /// The progressions (indices into [`theory::PROGRESSIONS`]) the answer and the distractors come from.
    pub pool: &'static [u32],
    /// How many options a question lists.
    pub options: usize,
    /// The timbres the question rotates over.
    pub timbres: &'static [u8],
    /// How long each chord sounds, in ms.
    pub chord_ms: u32,
    /// The velocity.
    pub velocity: u8,
}

/// The ladder, level `n` at index `n - 1`.
pub const LEVELS: [Level; 7] = [
    row(&[0, 1]),
    row(&[0, 1, 4]),
    row(&[0, 1, 2, 4]),
    row(&[0, 1, 2, 3, 4, 5]),
    row(&[0, 1, 2, 3, 4, 5, 6]),
    row(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]),
    row(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
];

/// A row in level 1's form (lane MUS): a pad or an organ, 1.2 s a chord.
const fn row(pool: &'static [u32]) -> Level {
    Level {
        pool,
        options: pool.len(),
        timbres: &[timbre::PAD, timbre::ORGAN],
        chord_ms: 1200,
        velocity: 90,
    }
}

/// At how many places the progressions `a` and `b` (indices into [`theory::PROGRESSIONS`]) play a different chord
/// (another root or another quality); a place only the longer one has counts. `None` for an unknown id.
#[must_use]
pub fn differing_chords(a: u32, b: u32) -> Option<u32> {
    let chords = |id: u32| Some(theory::progression(u8::try_from(id).ok()?)?.chords);
    let (x, y) = (chords(a)?, chords(b)?);
    let same = x.iter().zip(y.iter()).filter(|(p, q)| p == q).count();
    u32::try_from(x.len().max(y.len()) - same).ok()
}

/// The closest pair of options at `level`: the fewest differing chords of two progressions of its pool
/// ([`differing_chords`]). The level lists its whole pool, so this is every item's closest pair. `None` past the
/// ladder.
#[must_use]
pub fn closest_chords(level: u8) -> Option<u32> {
    let l = LEVELS.get(usize::from(level).checked_sub(1)?)?;
    let mut best = None;
    for (i, a) in l.pool.iter().enumerate() {
        for b in &l.pool[i + 1..] {
            let d = differing_chords(*a, *b)?;
            best = Some(best.map_or(d, |m: u32| m.min(d)));
        }
    }
    best
}

/// The number of levels.
pub const MAX_LEVEL: u8 = LEVELS.len() as u8;

/// A question at `level` (1 to [`MAX_LEVEL`]; the caller checks), drawing from `rng`.
pub fn question(level: u8, rng: &mut Rng) -> Question {
    let l = &LEVELS[usize::from(level.clamp(1, MAX_LEVEL)) - 1];
    let (ids, answer) = pick_options(rng, l.pool, l.options);
    let tonic_pc = below(rng, 12) as u8;
    let timbre = pick(rng, l.timbres);
    let id = ids[usize::from(answer)];
    let progression = theory::progression(id as u8).unwrap_or(&theory::PROGRESSIONS[0]);
    let mut notes = Vec::new();
    for (i, chord) in theory::voice_progression(tonic_pc, progression)
        .iter()
        .enumerate()
    {
        for key in chord {
            notes.push(note(*key, l.velocity, i as u32 * l.chord_ms, l.chord_ms));
        }
    }
    Question {
        timbre,
        length_ms: clip_length_ms(&notes),
        notes,
        post: None,
        answer: Answer::Choice(answer),
        options: Options {
            kind: OptionKind::Progression,
            ids,
        },
    }
}
