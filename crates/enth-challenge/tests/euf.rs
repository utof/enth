//! Lane EUF (the Ear view's open items, R4): what `enth-challenge` adds for them. docs/ear.md, "The Ear view's open
//! items, as built".
//!
//! - a generator asks a **value question** (Frequency finder's slider level), judged by `ear-value/1`;
//! - an **Ear check drill is a staircase** on the cutoff's measured ladder, so its threshold is in semitones;
//! - every question carries **words about its sound**;
//! - the **confusable parameter pairs**.

use enth_challenge::ear::question::{drill_questions_at, questions_at};
use enth_challenge::ear::scorers::{EarAnswer, EarKey, ValueScale, judge};
use enth_challenge::ear::{self, EarSpec, ladder, params};
use enth_challenge::model::AnswerKind;
use enth_challenge::score::ScorerId;

fn spec(game: u8, level: u8, seed: u64, count: u8) -> EarSpec {
    EarSpec {
        game,
        generator: 1,
        level,
        seed,
        count,
    }
}

#[test]
fn frequency_finders_slider_level_asks_a_value_judged_in_octaves() {
    let finder = enth_music::ear::Game::FrequencyFinder;
    let level = *enth_music::ladder::bands::SLIDER_LEVELS.start();
    let s = spec(finder.id(), level, 42, 16);
    assert_eq!(ear::validate(&s), Ok(AnswerKind::Value));
    assert_eq!(
        ear::validate(&spec(finder.id(), level - 1, 42, 16)),
        Ok(AnswerKind::Choice)
    );
    for q in questions_at(&s, 0).unwrap() {
        let EarKey::Value(key) = &q.key else {
            panic!("level {level} asks a value: {:?}", q.key)
        };
        assert_eq!(key.scale, ValueScale::Octaves);
        assert!((key.tolerance() - 0.5).abs() < 1e-9);
        assert!(q.options.is_empty(), "a value question lists no options");
        let slider = q.slider.as_ref().expect("a value question has a slider");
        assert!(slider.log && slider.unit == "Hz");
        assert!(slider.min < key.target() && key.target() < slider.max);
        assert_eq!((slider.min, slider.max), (88.0, 11_314.0));
        assert!(
            q.skill.as_deref().unwrap().starts_with("ear.band."),
            "{:?}",
            q.skill
        );
        assert!(q.about.contains("dB cut around"), "{}", q.about);
        // `ear-value/1`: the place itself and a third of an octave off are right, an octave off is not.
        let right = |hz: f32| {
            judge(&ScorerId::EAR_VALUE_V1, &q.key, &EarAnswer::Value(hz))
                .unwrap()
                .right
        };
        assert!(right(key.target()));
        assert!(right(key.target() * 1.26));
        assert!(right(key.target() / 1.4));
        assert!(!right(key.target() * 2.0));
        assert!(!right(key.target() / 1.5));
    }
    // A choice level has no slider.
    for q in questions_at(&spec(finder.id(), 1, 42, 4), 0).unwrap() {
        assert!(q.slider.is_none() && matches!(q.key, EarKey::Choice { .. }));
    }
}

#[test]
fn an_ear_check_drill_is_the_cutoffs_measured_staircase() {
    let stair = ladder::check_staircase();
    assert_eq!((stair.control, stair.unit), ("filter1.cutoff", "st"));
    assert_eq!(ear::drill_levels(params::EAR_CHECK), stair.rungs());
    assert_eq!(stair.rungs(), 8);
    // The sizes are what a threshold means: they fall, two semitones a step of the cutoff (a tenth of a step is 0.2).
    assert!(stair.sizes.windows(2).all(|w| w[1] < w[0]));
    for (tenths, size) in stair.tenths.iter().zip(stair.sizes) {
        assert!((f32::from(*tenths) * 0.2 - size).abs() < 1e-4);
    }
    // Rung 1 is the set's own level, question for question.
    let set = spec(params::EAR_CHECK, 1, 99, 6);
    assert_eq!(
        drill_questions_at(&set, 3).unwrap(),
        questions_at(&set, 3).unwrap()
    );
    for rung in 1..=stair.rungs() {
        let qs = drill_questions_at(&spec(params::EAR_CHECK, rung, 7, 4), 0).unwrap();
        for q in &qs {
            assert_eq!(q.skill.as_deref(), Some("svf.cutoff"));
            assert_eq!(q.clips.len(), 3);
            let want = f64::from(stair.tenths[usize::from(rung) - 1]) / 10.0;
            assert!(
                (q.steps.unwrap() - want).abs() <= 0.1,
                "rung {rung}: {:?} steps, {want} wanted",
                q.steps
            );
            assert!(
                q.about.contains("had Cutoff lower by") && q.about.contains("semitone"),
                "{}",
                q.about
            );
        }
    }
    // The words say the size in semitones: rung 1 is 16 of them, from 2 kHz.
    let first = &drill_questions_at(&spec(params::EAR_CHECK, 1, 7, 1), 0).unwrap()[0];
    assert!(
        first.about.contains("lower by 16 semitones") && first.about.ends_with("against 2kHz"),
        "{}",
        first.about
    );
    // A rung past the ladder is a newer build's, as a level past a game's top is; the other games are untouched.
    let past =
        drill_questions_at(&spec(params::EAR_CHECK, stair.rungs() + 1, 7, 1), 0).unwrap_err();
    assert_eq!(past.code(), "code_too_new");
    let spot = spec(params::SPOT_THE_CHANGE, 2, 5, 3);
    assert_eq!(
        drill_questions_at(&spot, 0).unwrap(),
        questions_at(&spot, 0).unwrap()
    );
    assert_eq!(
        ear::drill_levels(params::SPOT_THE_CHANGE),
        params::top_level(params::SPOT_THE_CHANGE)
    );
    assert_eq!(
        ear::drill_levels(5),
        enth_music::ear::Game::IntervalStacks.max_level()
    );
    assert_eq!(ear::drill_levels(200), 0);
}

#[test]
fn every_question_says_something_about_its_sound() {
    // Spot the change: the moved control, the way it went and how far, in the editor's own values.
    for level in 1..=params::top_level(params::SPOT_THE_CHANGE) {
        for q in questions_at(&spec(params::SPOT_THE_CHANGE, level, 31, 24), 0).unwrap() {
            let EarKey::Choice { index, .. } = q.key else {
                panic!()
            };
            let moved = &q.options[usize::from(index)];
            let name = moved.label.rsplit(' ').next().unwrap();
            assert!(
                q.about.contains(name) && q.about.contains(" from ") && q.about.contains(" to "),
                "level {level}: {:?} for {:?}",
                q.about,
                moved.label
            );
            assert!(
                q.about.contains(" went up")
                    || q.about.contains(" went down")
                    || q.about.contains(" changed from "),
                "{}",
                q.about
            );
            assert!(
                !q.about.contains("steps"),
                "no parameter steps in the words: {}",
                q.about
            );
        }
    }
    // The music games: the tables' words (their own test is `enth_music::ladder::facts`).
    for game in enth_music::ear::Game::ALL {
        if game == enth_music::ear::Game::TapBack {
            continue;
        }
        for level in 1..=game.max_level() {
            for q in questions_at(&spec(game.id(), level, 31, 6), 0).unwrap() {
                assert!(!q.about.is_empty(), "{game:?} level {level}");
            }
        }
    }
}

#[test]
fn a_cutoff_move_is_said_in_semitones() {
    // Level 1 moves the cutoff 24 semitones up or 16 down from 2 kHz.
    let s = spec(params::SPOT_THE_CHANGE, 1, 1, 1);
    let mut seen = std::collections::BTreeSet::new();
    for item in 0..200 {
        let q = &questions_at(&s, item).unwrap()[0];
        if q.skill.as_deref() == Some("svf.cutoff") {
            seen.insert(q.about.clone());
        }
    }
    assert!(
        seen.contains("Cutoff went up 24 semitones, from 2kHz to 8kHz"),
        "{seen:?}"
    );
    assert!(
        seen.iter()
            .any(|s| s.starts_with("Cutoff went down 16 semitones, from 2kHz to ")),
        "{seen:?}"
    );
}

#[test]
fn the_confusable_parameter_pairs_are_skills_of_the_base() {
    assert_eq!(
        ladder::confusable_skills(),
        [
            ("adsr.attack".to_owned(), "adsr.decay".to_owned()),
            ("reverb.room".to_owned(), "reverb.decay".to_owned()),
        ]
    );
    assert_eq!(ladder::confusable_skills().len(), ladder::CONFUSABLE.len());
}
