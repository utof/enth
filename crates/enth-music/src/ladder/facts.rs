//! **Owner: lane EUF** (the Ear view's open items, R4). The reference is docs/ear.md, "Workouts" and "The Ear view's
//! open items, as built".
//!
//! What the ladders and the tables say about themselves, for a shell that shows progress and feedback. Everything
//! here is **read from the ladder files' own rows and the theory tables**: no second table, so a level added to a
//! ladder file is covered the moment it lands.
//!
//! | Item | What | Read from |
//! | --- | --- | --- |
//! | [`physical`] | what each level of a game asks the listener to resolve, in a physical unit ("progress is thresholds per skill over time, in semitones, ms, cents or dB") | `intervals::closest_semitones`, `bands::resolution_millioctaves`, `pitch::LEVELS`' `min_gap` |
//! | [`confusable_skills`] | the pairs of skills that are easily confused (m3/M3), which the workout composer mixes only after each was met alone | `theory::INTERVALS` |
//! | [`about`] | words about the sound of a question's right answer ("feedback talks about the sound, never the person") | the question's own notes, band and options |
//!
//! **Games with no physical axis.** Chord quality's distance is tones not shared (2, then 1), Progressions' is chords
//! that differ, and Rhythm pattern's is grid steps, which do not fall with the level (3, 2, 2, 3, 3, 2, 2, 2: the
//! ladder trades closeness for the finer grid and the syncopation). None of them is a size a listener's threshold can
//! be stated in, so [`physical`] gives `None` and their thresholds stay in levels.

use crate::ear::{Answer, EqKind, Game, OptionKind, Question, band_label};
use crate::ladder::{bands, intervals, pitch};
use crate::rhythm::Pattern;
use crate::theory;

/// The unit of a ladder's physical axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Semitones between the two closest options (an interval's size, a note's pitch class).
    Semitones,
    /// Octaves between the two closest bands, or the width of the window a placed band must land in.
    Octaves,
}

/// The honest copy shown with the opt-in note naming game (docs/ear.md, "The games"; Wong 2025's training results).
pub const NOTE_NAMING_COPY: &str = "Most adults who train for about 20 hours learn to name a handful of notes; a few learn all twelve; most stop sooner";

/// **What each level of `game` asks the listener to resolve**, level 1 first, in thousandths of the axis' unit, or
/// `None` for a game with no physical axis (see the [module docs](self)).
///
/// | Game | Axis | A level's value |
/// | --- | --- | --- |
/// | Interval stacks | semitones | the closest pair of its pool (12, 5, 2, then 1) |
/// | Note naming | semitones | the least gap between two options (5, then 1) |
/// | Frequency finder | octaves | the least spacing between two options (3, 2, 2, then 1), and the slider level's window (1) |
#[must_use]
pub fn physical(game: Game) -> Option<(Axis, Vec<u32>)> {
    let levels = 1..=game.max_level();
    match game {
        Game::IntervalStacks => Some((
            Axis::Semitones,
            levels
                .map(|l| intervals::closest_semitones(l).map(|s| s * 1000))
                .collect::<Option<_>>()?,
        )),
        Game::NoteNaming => Some((
            Axis::Semitones,
            pitch::LEVELS
                .iter()
                .map(|l| u32::from(l.min_gap) * 1000)
                .collect(),
        )),
        Game::FrequencyFinder => Some((
            Axis::Octaves,
            levels
                .map(bands::resolution_millioctaves)
                .collect::<Option<_>>()?,
        )),
        Game::ChordQuality | Game::RhythmPattern | Game::Progressions | Game::TapBack => None,
    }
}

/// **The pairs of Review skills that are easily confused** (docs/ear.md, "The drill player": "each category is met
/// alone first, then confusable ones mix (m3/M3, …)"): two intervals of one number, a semitone apart, which differ
/// only in their quality: m2/M2, m3/M3, m6/M6 and m7/M7. Read from [`theory::INTERVALS`]: two neighbours of the table
/// whose short names share their number. The parameter pairs (attack/decay) are `enth-challenge`'s.
#[must_use]
pub fn confusable_skills() -> Vec<(String, String)> {
    theory::INTERVALS
        .windows(2)
        .filter(|w| {
            let number = |short: &'static str| short.get(1..);
            w[0].short.starts_with('m')
                && w[1].short.starts_with('M')
                && number(w[0].short) == number(w[1].short)
        })
        .map(|w| {
            (
                format!("ear.interval.{}", w[0].skill),
                format!("ear.interval.{}", w[1].skill),
            )
        })
        .collect()
}

/// The keys of `q`'s notes, in the order they start (ties by key).
fn keys_in_order(q: &Question) -> Vec<u8> {
    let mut notes: Vec<(u32, u8)> = q.notes.iter().map(|n| (n.start_ms, n.key)).collect();
    notes.sort_unstable();
    notes.into_iter().map(|(_, key)| key).collect()
}

/// `1 semitone`, `4 semitones`.
fn semitones(n: u32) -> String {
    if n == 1 {
        "1 semitone".to_owned()
    } else {
        format!("{n} semitones")
    }
}

/// **Words about the sound of `q`'s right answer** (the game is read off the options' kind), for the replay (docs/ear.md, "Workouts": feedback talks about the
/// sound, never the person). `None` for a tap answer and for a question the tables cannot describe.
///
/// | Game | The line |
/// | --- | --- |
/// | Interval stacks | `A major third: 4 semitones, C4 and E4 together` (or `C4 up to E4`, `E4 down to C4`) |
/// | Chord quality | `A minor chord: C3, D#3 and G3` |
/// | Note naming | `The note was F#4` |
/// | Frequency finder | `A band of the sound around 2 kHz (Q 8)`, `A 9 dB boost around 2 kHz (Q 1.4)`, `A 19 dB cut around 500 Hz (Q 1.4)` |
/// | Rhythm pattern | `Notes on steps 1, 4, 7 and 11 of 16` |
/// | Progressions | `I-V-vi-IV in G major` |
#[must_use]
pub fn about(q: &Question) -> Option<String> {
    let chosen = match &q.answer {
        Answer::Choice(i) => q.options.ids.get(usize::from(*i)).copied(),
        Answer::Value { value, .. } => Some(*value),
        Answer::Taps { .. } => return None,
    }?;
    let keys = keys_in_order(q);
    match q.options.kind {
        OptionKind::Interval => {
            let interval = theory::interval(u8::try_from(chosen).ok()?)?;
            let first = *keys.first()?;
            let name = theory::note_name;
            let melodic = q.notes.iter().any(|n| n.start_ms > 0);
            let how = match keys.get(1) {
                None => format!("two voices on {}", name(first)),
                Some(&second) if !melodic => {
                    format!("{} and {} together", name(first), name(second))
                }
                Some(&second) if second >= first => {
                    format!("{} up to {}", name(first), name(second))
                }
                Some(&second) => format!("{} down to {}", name(first), name(second)),
            };
            Some(format!(
                "{}: {}, {how}",
                with_article(interval.name),
                semitones(chosen)
            ))
        }
        OptionKind::Chord => {
            let chord = theory::chord(u8::try_from(chosen).ok()?)?;
            let names: Vec<String> = keys.iter().map(|k| theory::note_name(*k)).collect();
            Some(format!(
                "{} chord: {}",
                with_article(chord.name),
                list(&names)
            ))
        }
        OptionKind::PitchClass => Some(format!(
            "The note was {}",
            theory::note_name(*keys.first()?)
        )),
        OptionKind::Band => {
            let band = q.post?;
            let place = band_label(u32::from(band.freq_hz));
            let q10 = (u32::from(band.q_milli) + 50) / 100;
            let width = format!("Q {}.{}", q10 / 10, q10 % 10);
            let db = (u32::from(band.gain_cdb.unsigned_abs()) + 50) / 100;
            Some(match band.kind {
                EqKind::BandPass => format!("A band of the sound around {place} ({width})"),
                _ if band.gain_cdb < 0 => format!("A {db} dB cut around {place} ({width})"),
                _ => format!("A {db} dB boost around {place} ({width})"),
            })
        }
        OptionKind::Pattern => {
            let steps: Vec<String> = Pattern(u16::try_from(chosen).ok()?)
                .steps()
                .map(|s| (u32::from(s) + 1).to_string())
                .collect();
            Some(format!(
                "Notes on steps {} of {}",
                list(&steps),
                crate::rhythm::STEPS
            ))
        }
        OptionKind::Progression => {
            let p = theory::progression(u8::try_from(chosen).ok()?)?;
            // The first chord's root is in the bass (`voice_progression`): the tonic is that root less its offset.
            let bass = q
                .notes
                .iter()
                .filter(|n| n.start_ms == 0)
                .map(|n| n.key)
                .min()?;
            let tonic = (theory::pitch_class(bass) + 12 - p.chords.first()?.offset % 12) % 12;
            Some(format!(
                "{} in {} {}",
                p.name,
                theory::NAMES_SHARP[usize::from(tonic)],
                if p.minor { "minor" } else { "major" }
            ))
        }
        OptionKind::None => None,
    }
}

/// `a major third`, `an augmented chord`, with a capital.
fn with_article(name: &str) -> String {
    let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "An"
    } else {
        "A"
    };
    format!("{article} {name}")
}

/// `1`, `1 and 2`, `1, 2 and 3`.
fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ear::question;

    #[test]
    fn the_physical_axes_are_the_ladders_own_numbers() {
        let (axis, stacks) = physical(Game::IntervalStacks).unwrap();
        assert_eq!(axis, Axis::Semitones);
        assert_eq!(stacks.len(), usize::from(Game::IntervalStacks.max_level()));
        assert_eq!(&stacks[..4], [12_000, 5000, 2000, 1000]);
        for (level, milli) in stacks.iter().enumerate() {
            assert_eq!(
                Some(*milli),
                intervals::closest_semitones(level as u8 + 1).map(|s| s * 1000)
            );
        }
        let (axis, naming) = physical(Game::NoteNaming).unwrap();
        assert_eq!(axis, Axis::Semitones);
        assert_eq!(naming, [5000, 1000, 1000]);
        let (axis, finder) = physical(Game::FrequencyFinder).unwrap();
        assert_eq!(axis, Axis::Octaves);
        assert_eq!(finder.len(), usize::from(Game::FrequencyFinder.max_level()));
        assert_eq!(&finder[..4], [3000, 2000, 2000, 1000]);
        // Every axis has a value per level, and a harder level never asks a coarser difference.
        for game in Game::ALL {
            if let Some((_, values)) = physical(game) {
                assert_eq!(values.len(), usize::from(game.max_level()), "{game:?}");
                assert!(values.windows(2).all(|w| w[1] <= w[0]), "{game:?}");
                assert!(values.iter().all(|v| *v > 0), "{game:?}");
            }
        }
        for game in [
            Game::ChordQuality,
            Game::RhythmPattern,
            Game::Progressions,
            Game::TapBack,
        ] {
            assert_eq!(physical(game), None, "{game:?}");
        }
    }

    #[test]
    fn the_confusable_pairs_are_the_minor_and_major_of_one_number() {
        let pairs = confusable_skills();
        let want = [("m2", "M2"), ("m3", "M3"), ("m6", "M6"), ("m7", "M7")];
        assert_eq!(pairs.len(), want.len());
        for ((a, b), (x, y)) in pairs.iter().zip(want) {
            assert_eq!(a, &format!("ear.interval.{x}"));
            assert_eq!(b, &format!("ear.interval.{y}"));
        }
        // Each is a skill some Interval stacks question trains.
        let top = Game::IntervalStacks.max_level();
        let asked: std::collections::BTreeSet<String> = (0..400)
            .filter_map(|i| question(Game::IntervalStacks, top, 3, i).ok()?.skill())
            .collect();
        for (a, b) in &pairs {
            assert!(asked.contains(a) && asked.contains(b), "{a} {b}");
        }
    }

    /// Every choice and value question of every level has words, and they name the right answer's sound.
    #[test]
    fn every_listed_question_has_words_about_its_sound() {
        for game in Game::ALL {
            for level in 1..=game.max_level() {
                for item in 0..40 {
                    let q = question(game, level, 11, item).unwrap();
                    let words = about(&q);
                    if game == Game::TapBack {
                        assert_eq!(words, None);
                        continue;
                    }
                    let words =
                        words.unwrap_or_else(|| panic!("{game:?} level {level} item {item}"));
                    assert!(!words.is_empty() && !words.contains("  "), "{words:?}");
                    match game {
                        Game::IntervalStacks | Game::NoteNaming | Game::Progressions => {}
                        Game::FrequencyFinder => {
                            let hz = u32::from(q.post.unwrap().freq_hz);
                            assert!(words.contains(&band_label(hz)), "{words}");
                        }
                        Game::ChordQuality => {
                            assert!(words.contains(" chord: "), "{words}");
                        }
                        Game::RhythmPattern => assert!(words.ends_with("of 16"), "{words}"),
                        Game::TapBack => unreachable!(),
                    }
                    if let Some(label) = q.answer_label()
                        && game == Game::Progressions
                    {
                        assert!(words.starts_with(&label), "{words}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_words_are_these() {
        use crate::ear::{Options, note};
        let stack = |keys: &[u8], second_at: u32, size: u32| Question {
            timbre: 1,
            notes: keys
                .iter()
                .enumerate()
                .map(|(i, k)| note(*k, 100, if i == 0 { 0 } else { second_at }, 800))
                .collect(),
            length_ms: 3000,
            post: None,
            answer: Answer::Choice(0),
            options: Options {
                kind: OptionKind::Interval,
                ids: vec![size, 12],
            },
        };
        let say = |q: &Question| about(q).unwrap();
        assert_eq!(
            say(&stack(&[60, 64], 0, 4)),
            "A major third: 4 semitones, C4 and E4 together"
        );
        assert_eq!(
            say(&stack(&[60, 61], 800, 1)),
            "A minor second: 1 semitone, C4 up to C#4"
        );
        assert_eq!(
            say(&stack(&[64, 60], 800, 4)),
            "A major third: 4 semitones, E4 down to C4"
        );
        assert_eq!(
            say(&stack(&[60], 0, 0)),
            "A perfect unison: 0 semitones, two voices on C4"
        );
        let mut band = stack(&[36], 0, 0);
        band.options = Options {
            kind: OptionKind::Band,
            ids: vec![500, 2000],
        };
        band.answer = Answer::Choice(1);
        band.post = Some(crate::ear::EqBand {
            kind: EqKind::Peak,
            freq_hz: 2000,
            gain_cdb: -1900,
            q_milli: 1400,
        });
        assert_eq!(about(&band).unwrap(), "A 19 dB cut around 2 kHz (Q 1.4)");
        band.post = Some(crate::ear::EqBand {
            kind: EqKind::BandPass,
            freq_hz: 2000,
            gain_cdb: 0,
            q_milli: 8000,
        });
        assert_eq!(
            about(&band).unwrap(),
            "A band of the sound around 2 kHz (Q 8.0)"
        );
        // A question the tables cannot describe says nothing.
        band.options.ids = vec![99, 100];
        band.options.kind = OptionKind::Chord;
        assert_eq!(about(&band), None);
    }
}
