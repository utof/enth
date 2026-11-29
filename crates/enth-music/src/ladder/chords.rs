//! **Owner: lane G2** (ladder file; level 1 is lane MUS's). Pre-declared by lane S0e (R4/R5, freeze point F0e). The
//! reference is docs/ear.md, "The games" and "The chord, rhythm and progression ladders (lane G2)".
//!
//! The ladder of **Chord quality**: a chord on a pad, naming its quality. Major and minor first (with a note that some
//! people plateau), then diminished and augmented, sus, sevenths and inversions. No content is ever gated on it.
//!
//! **The ladder.** Every level lists its whole pool as the options, so the buttons keep their places within a level
//! and the closest pair of options is the same for every item. *Closest* is the fewest tones two options do not
//! share on one root ([`closest_tones`]): 2 is one tone moved (by a semitone, in every closest pair here: the third
//! of major against minor, the fifth of minor against diminished), 1 is one tone added (a triad against its seventh):
//!
//! | Level | Pool | Options | Closest | What moved |
//! | --- | --- | --- | --- | --- |
//! | 1 | maj min | 2 | 2 | (lane MUS) |
//! | 2 | maj min dim aug | 4 | 2 | + the diminished and augmented triads |
//! | 3 | maj min dim aug sus2 sus4 | 6 | 2 | + the suspended chords |
//! | 4 | the same six | 6 | 2 | the context: root G2 to G4, five timbres |
//! | 5 | + dom7 maj7 min7 | 9 | 1 | + three sevenths |
//! | 6 | + hdim7 dim7, all eleven | 11 | 1 | + the half-diminished and diminished sevenths |
//! | 7 | the nine without sus2 and sus4 | 9 | 1 | any inversion |
//!
//! The closest pair is a semitone on one tone from level 1 on (which is why major against minor is where many people
//! plateau), so a level moves one of the other things a staircase may move (docs/ear.md, "Difficulty and the
//! staircase"): the number of categories, then the context, then the voicing.
//!
//! **Inversions leave the suspended chords out.** A sus4 chord in first inversion holds the same keys as the sus2
//! chord a fourth above in root position (G C D against C D G), so with inversions the two names are one sound.
//! Level 7 asks the other nine. An augmented triad and a diminished seventh are their own inversions on another
//! root, which keeps the quality.
//!
//! **`sound/1` does not measure this game** (measured by lane G2, docs/ear.md): on eleven qualities, five roots and
//! five timbres its pooled spectrum puts any two qualities on one root at most 0.3 JND apart (median), and the rest
//! of its number is the pitch guard, which reads one pitch per clip: for a chord a subharmonic of its tones that
//! jumps by octaves with the quality, the root and the timbre (major against minor reads 48 JND at the median and
//! 0.1 at the least). `ear-check` lists every pair of this game as *not measured*, and the levels' distances are
//! stated in tones, here and in [`closest_tones`].
//!
//! **Draw order** (part of the frozen form): `pick_options`, the root, the timbre; then the inversion, on a level
//! that has them (one draw below 12, taken modulo the chord's size, so it is uniform for three and for four tones).
//! Add a level by adding a row to [`LEVELS`]; the dispatcher in `ear.rs` reads [`MAX_LEVEL`].

use crate::ear::{
    Answer, OptionKind, Options, Question, below, clip_length_ms, note, pick, pick_options, timbre,
};
use crate::theory::{
    self, AUGMENTED, DIMINISHED, DIMINISHED7, DOMINANT7, HALF_DIMINISHED7, MAJOR, MAJOR7, MINOR,
    MINOR7, SUS2, SUS4,
};
use enth_dsp::util::rng::Rng;

/// One row of the ladder.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    /// The chord qualities (indices into [`theory::CHORDS`]) the answer and the distractors come from.
    pub pool: &'static [u32],
    /// How many options a question lists.
    pub options: usize,
    /// The lowest and highest root key (inclusive).
    pub root: (u8, u8),
    /// The timbres the question rotates over.
    pub timbres: &'static [u8],
    /// How long the chord is held, in ms.
    pub hold_ms: u32,
    /// The velocity.
    pub velocity: u8,
    /// Whether the chord is played in any inversion (drawn per item) or in root position only.
    pub inversions: bool,
}

/// Level 1's timbres (lane MUS): a pad, an organ and a saw.
const SUSTAINED: &[u8] = &[timbre::PAD, timbre::ORGAN, timbre::SAW_LOW_PASS];

/// The timbres from level 4: the sustained three, a pluck and a sine.
const ROVING: &[u8] = &[
    timbre::PAD,
    timbre::ORGAN,
    timbre::SAW_LOW_PASS,
    timbre::PLUCK,
    timbre::SINE,
];

/// The triads of levels 3 and 4.
const TRIADS: &[u32] = &[
    MAJOR as u32,
    MINOR as u32,
    DIMINISHED as u32,
    AUGMENTED as u32,
    SUS2 as u32,
    SUS4 as u32,
];

/// A row in root position on level 1's roots (C3 to C4) and timbres.
const fn near(pool: &'static [u32]) -> Level {
    Level {
        pool,
        options: pool.len(),
        root: (48, 60),
        timbres: SUSTAINED,
        hold_ms: 2500,
        velocity: 90,
        inversions: false,
    }
}

/// A row with the roving context: root G2 to G4, five timbres.
const fn roving(pool: &'static [u32], inversions: bool) -> Level {
    Level {
        pool,
        options: pool.len(),
        root: (43, 67),
        timbres: ROVING,
        hold_ms: 2500,
        velocity: 90,
        inversions,
    }
}

/// The ladder, level `n` at index `n - 1`.
pub const LEVELS: [Level; 7] = [
    near(&[MAJOR as u32, MINOR as u32]),
    near(&[
        MAJOR as u32,
        MINOR as u32,
        DIMINISHED as u32,
        AUGMENTED as u32,
    ]),
    near(TRIADS),
    roving(TRIADS, false),
    roving(
        &[
            MAJOR as u32,
            MINOR as u32,
            DIMINISHED as u32,
            AUGMENTED as u32,
            SUS2 as u32,
            SUS4 as u32,
            DOMINANT7 as u32,
            MAJOR7 as u32,
            MINOR7 as u32,
        ],
        false,
    ),
    roving(
        &[
            MAJOR as u32,
            MINOR as u32,
            DIMINISHED as u32,
            AUGMENTED as u32,
            SUS2 as u32,
            SUS4 as u32,
            DOMINANT7 as u32,
            MAJOR7 as u32,
            MINOR7 as u32,
            HALF_DIMINISHED7 as u32,
            DIMINISHED7 as u32,
        ],
        false,
    ),
    roving(
        &[
            MAJOR as u32,
            MINOR as u32,
            DIMINISHED as u32,
            AUGMENTED as u32,
            DOMINANT7 as u32,
            MAJOR7 as u32,
            MINOR7 as u32,
            HALF_DIMINISHED7 as u32,
            DIMINISHED7 as u32,
        ],
        true,
    ),
];

/// The number of levels.
pub const MAX_LEVEL: u8 = LEVELS.len() as u8;

/// How many tones the qualities `a` and `b` (indices into [`theory::CHORDS`]) do not share when both stand in root
/// position on one root: 2 for one tone moved (major against minor), 1 for one tone added (major against its
/// dominant seventh). `None` for an unknown quality.
#[must_use]
pub fn unshared_tones(a: u32, b: u32) -> Option<u32> {
    let steps = |id: u32| Some(theory::chord(u8::try_from(id).ok()?)?.steps);
    let (x, y) = (steps(a)?, steps(b)?);
    let only = |p: &[u8], q: &[u8]| p.iter().filter(|s| !q.contains(s)).count();
    u32::try_from(only(x, y) + only(y, x)).ok()
}

/// The closest pair of options at `level`: the fewest unshared tones of two qualities of its pool
/// ([`unshared_tones`]). The level lists its whole pool, so this is every item's closest pair. `None` past the
/// ladder.
#[must_use]
pub fn closest_tones(level: u8) -> Option<u32> {
    let l = LEVELS.get(usize::from(level).checked_sub(1)?)?;
    let mut best = None;
    for (i, a) in l.pool.iter().enumerate() {
        for b in &l.pool[i + 1..] {
            let d = unshared_tones(*a, *b)?;
            best = Some(best.map_or(d, |m: u32| m.min(d)));
        }
    }
    best
}

/// A question at `level` (1 to [`MAX_LEVEL`]; the caller checks), drawing from `rng`.
pub fn question(level: u8, rng: &mut Rng) -> Question {
    let l = &LEVELS[usize::from(level.clamp(1, MAX_LEVEL)) - 1];
    let (ids, answer) = pick_options(rng, l.pool, l.options);
    let quality = ids[usize::from(answer)] as u8;
    let span = u64::from(l.root.1 - l.root.0) + 1;
    let root = l.root.0 + rng.below(span) as u8;
    let timbre = pick(rng, l.timbres);
    let inversion = if l.inversions {
        let size = theory::chord(quality).map_or(1, |c| c.steps.len());
        (below(rng, 12) % size) as u8
    } else {
        0
    };
    let keys = theory::chord_keys(root, quality, inversion).unwrap_or_else(|| vec![root]);
    let notes: Vec<_> = keys
        .iter()
        .map(|k| note(*k, l.velocity, 0, l.hold_ms))
        .collect();
    Question {
        timbre,
        length_ms: clip_length_ms(&notes),
        notes,
        post: None,
        answer: Answer::Choice(answer),
        options: Options {
            kind: OptionKind::Chord,
            ids,
        },
    }
}
