//! **Owner: lane G1** (ladder file; level 1 is lane MUS's). Pre-declared by lane S0e (R4/R5, freeze point F0e). The
//! reference is docs/ear.md, "The games" and "The interval and note-naming ladders (lane G1)".
//!
//! The ladder of **Interval stacks**: a two-oscillator stack, then a two-note phrase, naming the interval. P1 against
//! P8, then one interval at a time (P5, P4, M3, m3, and on); harmonic, then melodic with a roving root; timbre roving.
//! Accuracy per interval feeds the `ear.interval.*` skills.
//!
//! **The ladder.** Every level lists its whole pool as the options, so the buttons keep their places within a level
//! and the closest pair of options is the same for every item. *Closest* is the smallest difference between two
//! options' sizes, in semitones (one semitone is one step of `osc.semi`):
//!
//! | Level | Form | Pool | Options | Closest | What moved |
//! | --- | --- | --- | --- | --- | --- |
//! | 1 | stack | P1 P8 | 2 | 12 | (lane MUS) |
//! | 2 | stack | P1 P5 P8 | 3 | 5 | + P5 |
//! | 3 | stack | P1 P4 P5 P8 | 4 | 2 | + P4 |
//! | 4 | stack | P1 M3 P4 P5 P8 | 5 | 1 | + M3 |
//! | 5 | stack | P1 m3 M3 P4 P5 P8 | 6 | 1 | + m3 |
//! | 6 | stack or rising phrase | the same six | 6 | 1 | the form, the root (A2 to E5), five timbres |
//! | 7 | stack or rising phrase | + m6 M6 | 8 | 1 | + the sixths |
//! | 8 | stack or rising phrase | + M2 m7 | 10 | 1 | + M2 and m7 |
//! | 9 | stack or rising phrase | m2 to P8, all twelve | 12 | 1 | + m2, TT and M7; P1 leaves (twelve options at most) |
//! | 10 | stack, rising or falling phrase | all twelve | 12 | 1 | the direction |
//!
//! From level 4 the closest pair stays a semitone, and a level moves one of the other things a staircase may move
//! (docs/ear.md, "Difficulty and the staircase"): the number of categories, then the context (the form, the root's
//! range, the timbres, the direction).
//!
//! **The forms.** A *stack* is the harmonic form, the synth parameter `osc.semi`: a unison is *one* note (two
//! oscillators on one key), any other size is the root and the key that many semitones above it, struck together and
//! held `hold_ms`. A *phrase* is the melodic form: the root for `step_ms`, then the second note for `step_ms`, legato;
//! a rising phrase ends `size` semitones above the root and a falling one below it; a unison is the root twice.
//!
//! **`sound/1` does not measure this game** (measured by lane G1, docs/ear.md): it reads one pitch per clip. For a
//! stack that reading is the common subharmonic of the two notes (a fifth reads an octave under the root, a major third
//! two octaves under), so its distances jump with the tuning of the pair and not with what is heard, and an octave's
//! partials sit on the root's (0.8 JND). For a phrase the reading is the first note's, the root both options share
//! (an octave leap against a repeated note is 1.7 JND). `ear-check` lists every pair of this game as *not measured*
//! and the levels' distances are stated in semitones, here and in [`closest_semitones`].
//!
//! **Draw order** (part of the frozen form, docs/ear.md): `pick_options` (the answer, then the distractors), the root,
//! the timbre; then the form, on a level that roves it; then the direction, on a level that roves it (drawn for a
//! stack too, and unused). A level that roves the direction has no unison in its pool: a repeated note has no
//! direction, so `ladder::with_answer` could not tell which way its other options go. Add a level by adding a row to
//! [`LEVELS`] and bumping nothing else; the dispatcher in `ear.rs` reads [`MAX_LEVEL`].

use crate::ear::{
    Answer, NoteSpec, OptionKind, Options, Question, clip_length_ms, note, pick, pick_options,
    timbre,
};
use enth_dsp::util::rng::Rng;

/// How a level plays its two notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Harmonic: both notes struck together (a unison is one note).
    Stack,
    /// Melodic: the root, then the second note.
    Phrase,
    /// Either, drawn per item.
    Either,
}

/// Which way a phrase goes from its root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// The second note is above the root.
    Up,
    /// The second note is below the root.
    Down,
    /// Either, drawn per item (the pool must not hold a unison).
    Either,
}

/// One row of the ladder.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    /// The interval sizes in semitones the answer and the distractors come from.
    pub pool: &'static [u32],
    /// How many options a question lists.
    pub options: usize,
    /// The lowest and highest root key (inclusive); the other note must stay within C1 to C7.
    pub root: (u8, u8),
    /// The timbres the question rotates over.
    pub timbres: &'static [u8],
    /// How long a stack's notes are held, in ms.
    pub hold_ms: u32,
    /// The velocity.
    pub velocity: u8,
    /// Stack, phrase, or either.
    pub form: Form,
    /// Which way a phrase goes.
    pub direction: Direction,
    /// How long each note of a phrase is held, in ms; the second starts as the first ends.
    pub step_ms: u32,
}

/// Level 1's timbres (lane MUS): a saw, an organ and a pad.
const SUSTAINED: &[u8] = &[timbre::SAW_LOW_PASS, timbre::ORGAN, timbre::PAD];

/// The timbres from level 6: the sustained three, a pluck and a sine.
const ROVING: &[u8] = &[
    timbre::SAW_LOW_PASS,
    timbre::ORGAN,
    timbre::PAD,
    timbre::PLUCK,
    timbre::SINE,
];

/// A row of stacks on the level-1 roots and timbres.
const fn stack(pool: &'static [u32]) -> Level {
    Level {
        pool,
        options: pool.len(),
        root: (48, 72),
        timbres: SUSTAINED,
        hold_ms: 2000,
        velocity: 100,
        form: Form::Stack,
        direction: Direction::Up,
        step_ms: 800,
    }
}

/// A row that roves the form, the root over A2 to E5 and five timbres.
const fn roving(pool: &'static [u32], direction: Direction) -> Level {
    Level {
        pool,
        options: pool.len(),
        root: (45, 76),
        timbres: ROVING,
        hold_ms: 2000,
        velocity: 100,
        form: Form::Either,
        direction,
        step_ms: 800,
    }
}

/// The ladder, level `n` at index `n - 1` (the table in the module docs).
pub const LEVELS: [Level; 10] = [
    stack(&[0, 12]),
    stack(&[0, 7, 12]),
    stack(&[0, 5, 7, 12]),
    stack(&[0, 4, 5, 7, 12]),
    stack(&[0, 3, 4, 5, 7, 12]),
    roving(&[0, 3, 4, 5, 7, 12], Direction::Up),
    roving(&[0, 3, 4, 5, 7, 8, 9, 12], Direction::Up),
    roving(&[0, 2, 3, 4, 5, 7, 8, 9, 10, 12], Direction::Up),
    roving(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], Direction::Up),
    roving(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12], Direction::Either),
];

/// The number of levels.
pub const MAX_LEVEL: u8 = LEVELS.len() as u8;

/// The closest pair of options a question at `level` can list, in semitones (steps of `osc.semi`): the smallest
/// difference between two sizes of the level's pool. `None` for a level the ladder lacks. This is the distance
/// `ear-check` cannot measure for this game (the module docs say why).
#[must_use]
pub fn closest_semitones(level: u8) -> Option<u32> {
    let l = LEVELS.get(usize::from(level).checked_sub(1)?)?;
    let mut closest = None;
    for (i, a) in l.pool.iter().enumerate() {
        for b in &l.pool[i + 1..] {
            let d = a.abs_diff(*b);
            if closest.is_none_or(|c| d < c) {
                closest = Some(d);
            }
        }
    }
    closest
}

/// The notes of an interval of `size` semitones on `root`: a stack (`phrase_step` is `None`; a unison is one note
/// held `hold_ms`), or a phrase of two notes of `phrase_step` ms, the second `size` above the root or, `down`, below
/// it. `None` when the second key leaves the keyboard. `ladder::with_answer` builds every option's clip with it.
#[must_use]
pub fn interval_notes(
    root: u8,
    size: u32,
    velocity: u8,
    hold_ms: u32,
    phrase_step: Option<u32>,
    down: bool,
) -> Option<Vec<NoteSpec>> {
    let size = u8::try_from(size).ok()?;
    match phrase_step {
        None => {
            let mut notes = vec![note(root, velocity, 0, hold_ms)];
            if size > 0 {
                notes.push(note(root.checked_add(size)?, velocity, 0, hold_ms));
            }
            Some(notes)
        }
        Some(step) => {
            let second = if down {
                root.checked_sub(size)?
            } else {
                root.checked_add(size)?
            };
            Some(vec![
                note(root, velocity, 0, step),
                note(second, velocity, step, step),
            ])
        }
    }
}

/// A question at `level` (1 to [`MAX_LEVEL`]; the caller checks), drawing from `rng`.
pub fn question(level: u8, rng: &mut Rng) -> Question {
    let l = &LEVELS[usize::from(level.clamp(1, MAX_LEVEL)) - 1];
    let (ids, answer) = pick_options(rng, l.pool, l.options);
    let size = ids[usize::from(answer)];
    let span = u64::from(l.root.1 - l.root.0) + 1;
    let root = l.root.0 + rng.below(span) as u8;
    let timbre = pick(rng, l.timbres);
    let phrase = match l.form {
        Form::Stack => false,
        Form::Phrase => true,
        Form::Either => rng.below(2) == 1,
    };
    let down = match l.direction {
        Direction::Up => false,
        Direction::Down => true,
        Direction::Either => rng.below(2) == 1,
    };
    let notes = interval_notes(
        root,
        size,
        l.velocity,
        l.hold_ms,
        phrase.then_some(l.step_ms),
        down,
    )
    .unwrap_or_else(|| vec![note(root, l.velocity, 0, l.hold_ms)]);
    Question {
        timbre,
        length_ms: clip_length_ms(&notes),
        notes,
        post: None,
        answer: Answer::Choice(answer),
        options: Options {
            kind: OptionKind::Interval,
            ids,
        },
    }
}
