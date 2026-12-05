//! Ear generator v1's properties (lane MUS; docs/phase-4.md, Acceptance): every generated question is valid (C1 to C7,
//! at most 8 notes at once, at most 10 s, integers only), every answer key is one of its options, a spec reproduces
//! itself, and the JSON forms are fixed. The golden is `ear_golden.rs`.

use enth_music::ear::{
    self, Answer, AnswerKind, EarError, EarSpec, Game, MAX_COUNT, MAX_LENGTH_MS, MAX_NOTES_AT_ONCE,
    MAX_SEED, OptionKind, Question,
};
use enth_music::ladder;
use enth_music::rhythm::Pattern;
use enth_music::theory::{KEY_MAX, KEY_MIN};
use proptest::prelude::*;

fn game_level(g: usize, l: u8) -> (Game, u8) {
    let game = Game::ALL[g % Game::ALL.len()];
    (game, 1 + l % game.max_level())
}

proptest! {
    /// Every question of every game and level is valid, and a choice answer is one of its options.
    #[test]
    fn every_question_is_valid(g in 0usize..7, l in 0u8..16, seed in 0u64..=MAX_SEED, item in 0u32..100_000) {
        let (game, level) = game_level(g, l);
        let q = ear::question(game, level, seed, item).unwrap();
        prop_assert_eq!(q.validate(), Ok(()));
        prop_assert!(q.notes.iter().all(|n| (KEY_MIN..=KEY_MAX).contains(&n.key)));
        prop_assert!(q.max_simultaneous() <= MAX_NOTES_AT_ONCE);
        prop_assert!(q.length_ms <= MAX_LENGTH_MS);
        match &q.answer {
            Answer::Choice(i) => {
                prop_assert_eq!(game.answer_kind(level), AnswerKind::Choice);
                prop_assert!(usize::from(*i) < q.options.ids.len());
                prop_assert!(q.answer_label().is_some());
            }
            Answer::Taps { onsets_ms, window_ms } => {
                prop_assert_eq!(game.answer_kind(level), AnswerKind::Taps);
                prop_assert_eq!(q.options.kind, OptionKind::None);
                prop_assert!(onsets_ms.iter().all(|t| *t < u32::from(*window_ms)));
            }
            Answer::Value { value, tolerance_milli, min, max } => {
                prop_assert_eq!(game.answer_kind(level), AnswerKind::Value);
                prop_assert!(q.options.ids.is_empty());
                prop_assert!(min < value && value < max && *tolerance_milli > 0);
                prop_assert!(q.answer_label().is_some());
            }
        }
        prop_assert!(q.skill().is_some());
    }

    /// A spec reproduces itself, item by item and as a set, and its JSON form round trips.
    #[test]
    fn a_spec_is_deterministic(g in 0usize..7, l in 0u8..16, seed in 0u64..=MAX_SEED, count in 1u8..=MAX_COUNT) {
        let (game, level) = game_level(g, l);
        let spec = EarSpec::new(game, level, seed, count);
        let all = spec.questions().unwrap();
        prop_assert_eq!(all.len(), usize::from(count));
        prop_assert_eq!(&all, &spec.questions().unwrap());
        for (i, q) in all.iter().enumerate() {
            prop_assert_eq!(q, &spec.question(i as u32).unwrap());
        }
        let json = serde_json::to_string(&spec).unwrap();
        prop_assert_eq!(serde_json::from_str::<EarSpec>(&json).unwrap(), spec);
        let q = &all[0];
        let json = serde_json::to_string(q).unwrap();
        prop_assert_eq!(&serde_json::from_str::<Question>(&json).unwrap(), q);
    }

    /// `validate` accepts exactly the specs that generate.
    #[test]
    fn validate_agrees_with_generation(game in 0u8..=12, generator in 0u8..=3, level in 0u8..=17, seed in prop_oneof![0u64..1000, (MAX_SEED - 2)..=(MAX_SEED + 2)], count in 0u8..=66) {
        let spec = EarSpec { game, generator, level, seed, count };
        let valid = spec.validate_music().is_ok();
        prop_assert_eq!(valid, spec.questions().is_ok());
        if valid {
            prop_assert!((4..=10).contains(&game) && generator == 1 && level >= 1 && seed <= MAX_SEED);
        }
    }

    /// Canonical bytes are injective on what differs: two different questions never share bytes.
    #[test]
    fn canonical_bytes_tell_questions_apart(g in 0usize..7, seed in 0u64..=MAX_SEED, a in 0u32..50, b in 0u32..50) {
        let (game, level) = game_level(g, 0);
        let qa = ear::question(game, level, seed, a).unwrap();
        let qb = ear::question(game, level, seed, b).unwrap();
        let (mut ba, mut bb) = (Vec::new(), Vec::new());
        qa.write_canonical(&mut ba);
        qb.write_canonical(&mut bb);
        prop_assert_eq!(qa == qb, ba == bb);
    }
}

#[test]
fn a_spec_has_a_fixed_json_form() {
    let spec = EarSpec::new(Game::IntervalStacks, 1, 42, 20);
    let json = r#"{"game":5,"generator":1,"level":1,"seed":42,"count":20}"#;
    assert_eq!(serde_json::to_string(&spec).unwrap(), json);
    assert_eq!(serde_json::from_str::<EarSpec>(json).unwrap(), spec);
    // Strict like RandomSpec: unknown fields, floats and missing fields are refused.
    for bad in [
        r#"{"game":5,"generator":1,"level":1,"seed":42,"count":20,"x":1}"#,
        r#"{"game":5,"generator":1,"level":1,"seed":42.0,"count":20}"#,
        r#"{"game":5,"generator":1,"level":1,"seed":42}"#,
        r#"{"game":5,"generator":1,"level":1,"seed":-1,"count":20}"#,
        r#"{"game":256,"generator":1,"level":1,"seed":42,"count":20}"#,
    ] {
        assert!(serde_json::from_str::<EarSpec>(bad).is_err(), "{bad}");
    }
}

#[test]
fn refused_specs_say_why() {
    let ok = EarSpec::new(Game::TapBack, 1, 1, 1);
    assert!(ok.validate_music().is_ok());
    let level_past_the_ladder = EarSpec {
        level: Game::TapBack.max_level() + 1,
        ..ok
    };
    assert_eq!(
        level_past_the_ladder.validate_music(),
        Err(EarError::LevelUnavailable {
            game: 10,
            level: Game::TapBack.max_level() + 1,
            max: Game::TapBack.max_level()
        })
    );
    // The parameter games are generated in enth-challenge, not here.
    for id in [ear::SPOT_THE_CHANGE, ear::DIAL_IT_IN, ear::EAR_CHECK] {
        assert_eq!(
            EarSpec { game: id, ..ok }.validate_music(),
            Err(EarError::UnknownGame(id))
        );
    }
    assert!(EarError::BadCount(0).to_string().contains("1 to 64"));
}

/// Level 1 of each ladder file: what the module docs promise.
#[test]
fn level_one_of_each_game_is_what_its_ladder_says() {
    for item in 0..400 {
        // Intervals: P1 or P8, listed P1 then P8; a unison is one note, an octave two.
        let q = ear::question(Game::IntervalStacks, 1, 5, item).unwrap();
        assert_eq!(q.options.ids, [0, 12]);
        let Answer::Choice(i) = q.answer else {
            panic!()
        };
        let size = q.options.ids[usize::from(i)];
        assert_eq!(q.notes.len(), if size == 0 { 1 } else { 2 });
        assert!(q.notes.iter().all(|n| n.start_ms == 0 && n.hold_ms == 2000));
        if size == 12 {
            assert_eq!(q.notes[1].key, q.notes[0].key + 12);
        }
        assert!((48..=72).contains(&q.notes[0].key));

        // Chords: major or minor in root position.
        let q = ear::question(Game::ChordQuality, 1, 5, item).unwrap();
        assert_eq!(q.options.ids, [0, 1]);
        let Answer::Choice(i) = q.answer else {
            panic!()
        };
        let third = q.notes[1].key - q.notes[0].key;
        assert_eq!(third, if i == 0 { 4 } else { 3 });
        assert_eq!(q.notes[2].key - q.notes[0].key, 7);

        // Pitch: two pitch classes a fourth or more apart, the note is the answer.
        let q = ear::question(Game::NoteNaming, 1, 5, item).unwrap();
        let (a, b) = (q.options.ids[0], q.options.ids[1]);
        assert!(a < b && (b - a).min(12 - (b - a)) >= 5);
        let Answer::Choice(i) = q.answer else {
            panic!()
        };
        assert_eq!(
            u32::from(q.notes[0].key) % 12,
            q.options.ids[usize::from(i)]
        );
        assert_eq!(q.notes.len(), 1);

        // Bands: two centres at least three octaves apart, the post band is the answer, in the svf form.
        let q = ear::question(Game::FrequencyFinder, 1, 5, item).unwrap();
        let (lo, hi) = (q.options.ids[0], q.options.ids[1]);
        assert!(hi >= 8 * lo);
        let Answer::Choice(i) = q.answer else {
            panic!()
        };
        let band = q.post.unwrap();
        assert_eq!(u32::from(band.freq_hz), q.options.ids[usize::from(i)]);
        assert_eq!(band.kind, ear::EqKind::BandPass);
        assert_eq!(q.timbre, ear::timbre::NOISE);

        // Progressions: the notes are the answer's voicing; four chords of 1.2 s.
        let q = ear::question(Game::Progressions, 1, 5, item).unwrap();
        assert_eq!(q.options.ids, [0, 1]);
        assert_eq!(q.length_ms, 4 * 1200 + ear::TAIL_MS);
        assert!(
            q.notes
                .iter()
                .all(|n| n.hold_ms == 1200 && n.start_ms % 1200 == 0)
        );
    }
}

/// The rhythm and tap ladders' rules hold for every draw (no draw fell back to an unchecked pattern), and the tap
/// answer is the pattern's own onsets.
#[test]
fn rhythm_draws_meet_their_rules() {
    let l = &ladder::rhythm::LEVELS[0];
    let t = &ladder::taps::LEVELS[0];
    for item in 0..3000 {
        let q = ear::question(Game::RhythmPattern, 1, 11, item).unwrap();
        assert_eq!(q.options.ids.len(), 4);
        let patterns: Vec<Pattern> = q.options.ids.iter().map(|m| Pattern(*m as u16)).collect();
        for (i, p) in patterns.iter().enumerate() {
            assert!(l.rule.accepts(*p, &patterns[..i]), "item {item}: {p}");
            assert!(p.syncopation() <= 1, "low syncopation");
            assert_eq!(p.0 & !0x5555, 0, "even steps only");
        }
        assert!(q.length_ms <= 8300, "{}", q.length_ms);

        let q = ear::question(Game::TapBack, 1, 11, item).unwrap();
        let Answer::Taps {
            onsets_ms,
            window_ms,
        } = &q.answer
        else {
            panic!()
        };
        assert_eq!(*window_ms, 2400);
        assert_eq!(onsets_ms[0], 0, "the downbeat is anchored");
        assert!((3..=5).contains(&onsets_ms.len()));
        let step = 150;
        let pattern = Pattern::from_steps(
            &onsets_ms
                .iter()
                .map(|t| (t / step) as u8)
                .collect::<Vec<_>>(),
        );
        assert!(t.rule.accepts(pattern, &[]), "item {item}");
        // The pattern notes in the clip are the onsets one bar after the count-in.
        let heard: Vec<u32> = q
            .notes
            .iter()
            .filter(|n| n.key == t.pattern_key)
            .map(|n| n.start_ms - 2400)
            .collect();
        assert_eq!(&heard, onsets_ms);
    }
}

/// No game leaks its answer through its position or its timbre: over many items the answer's index is spread evenly
/// and every timbre of the level shows up with every answer (docs/ear.md, "GR4": bias bots stay at chance).
#[test]
fn answers_are_spread_over_positions_and_timbres() {
    for game in Game::ALL {
        if game == Game::TapBack {
            continue;
        }
        let n = 4000u32;
        let mut by_index = [0u32; 12];
        let mut by_timbre_and_index = std::collections::BTreeMap::<(u8, u8), u32>::new();
        let mut options = 0;
        for item in 0..n {
            let q = ear::question(game, 1, 2024, item).unwrap();
            options = q.options.ids.len();
            let Answer::Choice(i) = q.answer else {
                panic!()
            };
            by_index[usize::from(i)] += 1;
            *by_timbre_and_index.entry((q.timbre, i)).or_default() += 1;
        }
        let expect = n / options as u32;
        for (i, c) in by_index.iter().take(options).enumerate() {
            assert!(
                c.abs_diff(expect) * 100 <= expect * 8,
                "{game:?}: answer index {i} came {c} times of {n} (about {expect} expected)"
            );
        }
        // Every timbre appears with every answer index, so the timbre says nothing about the answer.
        let timbres: std::collections::BTreeSet<u8> =
            by_timbre_and_index.keys().map(|(t, _)| *t).collect();
        for t in &timbres {
            for i in 0..options as u8 {
                assert!(
                    by_timbre_and_index.get(&(*t, i)).copied().unwrap_or(0) > 0,
                    "{game:?}: timbre {t} never goes with answer {i}"
                );
            }
        }
    }
}

/// Each level-1 game draws a spread of content, so a session is not one question over and over.
#[test]
fn level_one_has_variety() {
    for game in Game::ALL {
        let distinct: std::collections::BTreeSet<Vec<u8>> = (0..300)
            .map(|item| {
                let mut b = Vec::new();
                ear::question(game, 1, 77, item)
                    .unwrap()
                    .write_canonical(&mut b);
                b
            })
            .collect();
        assert!(
            distinct.len() >= 12,
            "{game:?} drew only {} distinct questions in 300",
            distinct.len()
        );
    }
}

/// A burst on one skill: the same seed gives the same items, each of them exercising the skill.
#[test]
fn a_burst_on_a_skill_scans_the_keyed_items() {
    let mut from = 0;
    let mut items = Vec::new();
    for _ in 0..5 {
        let (item, q) =
            ear::find_skill_item(Game::IntervalStacks, 1, 99, "ear.interval.p8", from).unwrap();
        assert!(item >= from);
        assert_eq!(q.skill().as_deref(), Some("ear.interval.p8"));
        assert_eq!(q, ear::question(Game::IntervalStacks, 1, 99, item).unwrap());
        items.push(item);
        from = item + 1;
    }
    assert!(items.windows(2).all(|w| w[0] < w[1]));
    // Every skill a level can ask is found.
    for game in Game::ALL {
        let q = ear::question(game, 1, 5, 0).unwrap();
        let skill = q.skill().unwrap();
        assert_eq!(
            ear::find_skill_item(game, 1, 5, &skill, 0).map(|(i, _)| i),
            Some(0),
            "{game:?}"
        );
    }
    // A skill the level never asks, and a level the build lacks.
    assert_eq!(
        ear::find_skill_item(Game::IntervalStacks, 1, 99, "ear.interval.m3", 0),
        None
    );
    assert_eq!(
        ear::find_skill_item(
            Game::IntervalStacks,
            Game::IntervalStacks.max_level() + 1,
            99,
            "ear.interval.p8",
            0
        ),
        None
    );
}

/// Lane G1's interval ladder: what the module docs' table says, row by row.
#[test]
fn the_interval_ladder_is_what_its_table_says() {
    use ladder::intervals::{Direction, Form, LEVELS, closest_semitones};
    let closest = [12, 5, 2, 1, 1, 1, 1, 1, 1, 1];
    let options = [2, 3, 4, 5, 6, 6, 8, 10, 12, 12];
    assert_eq!(LEVELS.len(), closest.len());
    for (i, l) in LEVELS.iter().enumerate() {
        let level = i as u8 + 1;
        assert_eq!(closest_semitones(level), Some(closest[i]), "level {level}");
        // The whole pool is listed, in ascending order, so the closest pair is every item's.
        assert_eq!(l.options, l.pool.len());
        assert_eq!(l.options, options[i]);
        assert!(l.pool.windows(2).all(|w| w[0] < w[1]));
        assert!(l.pool.iter().all(|s| *s <= 12));
        // A level never gets easier: the closest pair never widens and the options never shrink.
        if i > 0 {
            assert!(closest[i] <= closest[i - 1] && options[i] >= options[i - 1]);
        }
        // A repeated note has no direction, so a level that roves the direction has no unison.
        if l.direction == Direction::Either {
            assert!(!l.pool.contains(&0), "level {level}");
        }
        assert_eq!(l.form == Form::Stack, level <= 5);
    }
    assert_eq!(closest_semitones(0), None);
    assert_eq!(closest_semitones(LEVELS.len() as u8 + 1), None);
}

/// The forms: a stack strikes its notes together (a unison is one note); a phrase plays the root, then the second
/// note as the first ends, above the root or (only at a level that roves the direction) below it. A roving level
/// draws both forms, and the top level both directions, with every answer.
#[test]
fn interval_questions_take_the_forms_their_level_names() {
    use ladder::intervals::{Direction, Form, LEVELS};
    for (i, l) in LEVELS.iter().enumerate() {
        let level = i as u8 + 1;
        let (mut stacks, mut rising, mut falling) = (0, 0, 0);
        let mut seen = std::collections::BTreeSet::new();
        for item in 0..1200 {
            let q = ear::question(Game::IntervalStacks, level, 31, item).unwrap();
            assert_eq!(q.options.ids, l.pool);
            let Answer::Choice(a) = q.answer else {
                panic!()
            };
            let size = q.options.ids[usize::from(a)] as u8;
            let root = q.notes[0];
            assert!((l.root.0..=l.root.1).contains(&root.key));
            assert!(l.timbres.contains(&q.timbre));
            let phrase = q.notes.len() == 2 && q.notes[1].start_ms > 0;
            if phrase {
                let second = q.notes[1];
                assert_eq!((root.start_ms, root.hold_ms), (0, l.step_ms));
                assert_eq!((second.start_ms, second.hold_ms), (l.step_ms, l.step_ms));
                assert_eq!(second.key.abs_diff(root.key), size);
                if second.key < root.key {
                    falling += 1;
                } else {
                    rising += 1;
                }
            } else {
                stacks += 1;
                assert_eq!(q.notes.len(), if size == 0 { 1 } else { 2 });
                assert!(
                    q.notes
                        .iter()
                        .all(|n| n.start_ms == 0 && n.hold_ms == l.hold_ms)
                );
                if size > 0 {
                    assert_eq!(q.notes[1].key, root.key + size);
                }
            }
            seen.insert((phrase, size));
        }
        match l.form {
            Form::Stack => assert_eq!((rising, falling), (0, 0), "level {level}"),
            Form::Phrase => assert_eq!(stacks, 0, "level {level}"),
            Form::Either => {
                assert!(stacks > 400 && rising + falling > 400, "level {level}");
                // Every size comes in both forms, so the form says nothing about the answer.
                assert_eq!(seen.len(), 2 * l.pool.len(), "level {level}");
            }
        }
        match l.direction {
            Direction::Either => assert!(rising > 150 && falling > 150, "level {level}"),
            Direction::Up => assert_eq!(falling, 0, "level {level}"),
            Direction::Down => assert_eq!(rising, 0, "level {level}"),
        }
    }
}

/// Lane G1's note-naming ladder: level 1 is lane MUS's; from level 2 the set is the first `n` of Wong 2025's order,
/// all of it listed, and the note is the answer in one of three octaves.
#[test]
fn the_note_naming_ladder_grows_in_wongs_order() {
    use ladder::pitch::{LEVELS, WONG_ORDER};
    let mut sorted = WONG_ORDER;
    sorted.sort_unstable();
    assert_eq!(sorted, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    // Each new class is next to the set: the set is always a run of semitones.
    for n in 2..=12 {
        let mut set = WONG_ORDER[..n].to_vec();
        set.sort_unstable();
        assert!(set.windows(2).all(|w| w[1] == w[0] + 1), "{set:?}");
    }
    for (i, l) in LEVELS.iter().enumerate().skip(1) {
        let level = i as u8 + 1;
        let mut want: Vec<u32> = WONG_ORDER[..=i].iter().map(|pc| u32::from(*pc)).collect();
        want.sort_unstable();
        assert_eq!(l.options, l.pool.len());
        assert_eq!(l.min_gap, 1);
        let mut octaves = std::collections::BTreeSet::new();
        let mut answers = std::collections::BTreeSet::new();
        for item in 0..400 {
            let q = ear::question(Game::NoteNaming, level, 31, item).unwrap();
            assert_eq!(q.options.ids, want, "level {level}");
            let Answer::Choice(a) = q.answer else {
                panic!()
            };
            assert_eq!(q.notes.len(), 1);
            assert_eq!(u32::from(q.notes[0].key % 12), want[usize::from(a)]);
            octaves.insert(q.notes[0].key / 12);
            answers.insert(a);
        }
        assert_eq!(octaves.len(), 3);
        assert_eq!(answers.len(), want.len());
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Frequency finder's ladder (lane G3)

/// Every level of Frequency finder holds its row: the form of its block, the pool, the number of options, the spacing,
/// the source and its key; the band played is the answer's.
#[test]
fn the_bands_ladder_holds_its_rows() {
    use ear::{EqKind, timbre};
    use ladder::bands::{EQ_LEVELS, LEVELS, MAX_LEVEL, SAW_KEY, SLIDER_LEVELS, SVF_LEVELS};
    assert_eq!(usize::from(MAX_LEVEL), LEVELS.len());
    assert_eq!(*SVF_LEVELS.start(), 1);
    assert_eq!(*SVF_LEVELS.end() + 1, *EQ_LEVELS.start());
    // The slider levels (lane EUF) follow the EQ form and end the ladder; their own test is in `ladder/bands.rs`.
    assert_eq!(*EQ_LEVELS.end() + 1, *SLIDER_LEVELS.start());
    assert_eq!(*SLIDER_LEVELS.end(), MAX_LEVEL);
    assert!(SVF_LEVELS.count() >= 4 && EQ_LEVELS.count() >= 4);
    for level in 1..=*EQ_LEVELS.end() {
        let l = &LEVELS[usize::from(level) - 1];
        // The form: the synth's band-pass with no gain, or a peak that boosts or cuts.
        if SVF_LEVELS.contains(&level) {
            assert_eq!((l.kind, l.gain_cdb), (EqKind::BandPass, 0), "level {level}");
            assert!((500..=25_000).contains(&l.q_milli), "level {level}");
        } else {
            assert_eq!(l.kind, EqKind::Peak, "level {level}");
            assert!(l.gain_cdb != 0 && l.gain_cdb.abs() <= 2400, "level {level}");
        }
        // Nothing under 80 Hz, for small monitors; the pool can fill the options at the level's spacing.
        assert!(
            l.pool.iter().all(|f| (80..=20_000).contains(f)),
            "level {level}"
        );
        assert!(l.pool.windows(2).all(|w| w[0] < w[1]), "level {level}");
        assert!((2..=l.pool.len()).contains(&l.options), "level {level}");
        // A sustained source: noise, or the saw on a key under the lowest band.
        assert!(
            l.timbre == timbre::NOISE || (l.timbre == timbre::SAW_LOW_PASS && l.key == SAW_KEY),
            "level {level}"
        );
        let mut answers = std::collections::BTreeSet::new();
        for item in 0..300 {
            let q = ear::question(Game::FrequencyFinder, level, 11, item).unwrap();
            assert_eq!(q.validate(), Ok(()));
            assert_eq!(q.options.kind, OptionKind::Band);
            assert_eq!(q.options.ids.len(), l.options, "level {level} item {item}");
            assert!(q.options.ids.iter().all(|f| l.pool.contains(f)));
            assert!(
                q.options.ids.windows(2).all(|w| w[1] >= l.min_ratio * w[0]),
                "level {level} item {item}: {:?}",
                q.options.ids
            );
            let Answer::Choice(i) = q.answer else {
                panic!()
            };
            let band = q.post.unwrap();
            assert_eq!(u32::from(band.freq_hz), q.options.ids[usize::from(i)]);
            assert_eq!(
                (band.kind, band.q_milli, band.gain_cdb),
                (l.kind, l.q_milli, l.gain_cdb)
            );
            assert_eq!(
                (q.timbre, q.notes.len(), q.notes[0].key),
                (l.timbre, 1, l.key)
            );
            answers.insert(band.freq_hz);
        }
        // Every band of the pool is asked.
        assert_eq!(answers.len(), l.pool.len(), "level {level}");
    }
}

/// The ladder goes the way docs/ear.md says: options never fall from one level to the next, the svf's Q never rises,
/// a boost comes before the first cut, and the EQ form begins in noise.
#[test]
fn the_bands_ladder_goes_one_way() {
    use ladder::bands::{EQ_LEVELS, LEVELS, SVF_LEVELS};
    assert!(LEVELS.windows(2).all(|w| w[0].options <= w[1].options));
    let svf = &LEVELS[..usize::from(*SVF_LEVELS.end())];
    assert!(svf.windows(2).all(|w| w[0].q_milli >= w[1].q_milli));
    let eq = &LEVELS[usize::from(*EQ_LEVELS.start()) - 1..];
    assert!(eq[0].gain_cdb > 0 && eq[0].timbre == ear::timbre::NOISE);
    assert!(eq.iter().any(|l| l.gain_cdb < 0));
    // In each source the first cut is at least as deep as the boost before it (boosts are the easier to hear).
    for (i, l) in eq.iter().enumerate().filter(|(_, l)| l.gain_cdb < 0) {
        let boost = eq[..i]
            .iter()
            .rev()
            .find(|b| b.gain_cdb > 0 && b.timbre == l.timbre && b.q_milli == l.q_milli)
            .unwrap();
        assert!(l.gain_cdb.abs() >= boost.gain_cdb, "{l:?}");
    }
}

/// Lane G2's chord ladder: what the module docs' table says, row by row.
#[test]
fn the_chord_ladder_is_what_its_table_says() {
    use enth_music::theory::{SUS2, SUS4};
    use ladder::chords::{LEVELS, closest_tones, unshared_tones};
    let closest = [2, 2, 2, 2, 1, 1, 1];
    let options = [2, 4, 6, 6, 9, 11, 9];
    assert_eq!(LEVELS.len(), closest.len());
    for (i, l) in LEVELS.iter().enumerate() {
        let level = i as u8 + 1;
        assert_eq!(closest_tones(level), Some(closest[i]), "level {level}");
        // The whole pool is listed, in ascending order, so the closest pair is every item's.
        assert_eq!(l.options, l.pool.len());
        assert_eq!(l.options, options[i]);
        assert!(l.pool.windows(2).all(|w| w[0] < w[1]));
        if i > 0 {
            assert!(
                closest[i] <= closest[i - 1],
                "the closest pair never widens"
            );
        }
        // With inversions a sus4 chord is the sus2 chord a fourth above: such a level asks neither.
        assert_eq!(l.inversions, level == 7);
        if l.inversions {
            assert!(!l.pool.contains(&u32::from(SUS2)) && !l.pool.contains(&u32::from(SUS4)));
        }
    }
    // One tone moved is two unshared tones, one tone added is one.
    assert_eq!(unshared_tones(0, 1), Some(2));
    assert_eq!(unshared_tones(0, 6), Some(1));
    assert_eq!(unshared_tones(0, 0), Some(0));
    assert_eq!(unshared_tones(0, 99), None);
    assert_eq!(closest_tones(0), None);
    assert_eq!(closest_tones(LEVELS.len() as u8 + 1), None);
    // The ambiguity the top level avoids: G sus4 in first inversion is C sus2 in root position.
    assert_eq!(
        enth_music::theory::chord_keys(55, SUS4, 1),
        enth_music::theory::chord_keys(60, SUS2, 0)
    );
}

/// A chord question is its answer's quality on a root in the level's range: in root position below level 7, in any
/// inversion (each drawn, for triads and sevenths) at level 7; every quality of the pool is asked.
#[test]
fn chord_questions_take_the_voicings_their_level_names() {
    use enth_music::theory::{chord, chord_keys};
    for (i, l) in ladder::chords::LEVELS.iter().enumerate() {
        let level = i as u8 + 1;
        let mut asked = std::collections::BTreeSet::new();
        let mut inversions = std::collections::BTreeSet::new();
        for item in 0..1500 {
            let q = ear::question(Game::ChordQuality, level, 21, item).unwrap();
            let Answer::Choice(a) = q.answer else {
                panic!()
            };
            assert_eq!(q.options.ids, l.pool);
            let quality = q.options.ids[usize::from(a)] as u8;
            asked.insert(quality);
            let keys: Vec<u8> = q.notes.iter().map(|n| n.key).collect();
            let size = chord(quality).unwrap().steps.len() as u8;
            let found = (0..size).find_map(|inv| {
                (l.root.0..=l.root.1)
                    .find(|r| chord_keys(*r, quality, inv).as_deref() == Some(&keys[..]))
                    .map(|_| inv)
            });
            let inv = found.unwrap_or_else(|| panic!("level {level} item {item}: {keys:?}"));
            if !l.inversions {
                assert_eq!(inv, 0, "level {level} item {item}");
            }
            inversions.insert((size, inv));
            assert!(l.timbres.contains(&q.timbre));
            assert!(
                q.notes
                    .iter()
                    .all(|n| n.start_ms == 0 && n.hold_ms == l.hold_ms)
            );
        }
        assert_eq!(asked.len(), l.pool.len(), "level {level}");
        if l.inversions {
            // An augmented triad and a diminished seventh read as root position on another root; the other
            // triads show 3 inversions and the other sevenths 4.
            for want in [(3, 0), (3, 1), (3, 2), (4, 0), (4, 1), (4, 2), (4, 3)] {
                assert!(inversions.contains(&want), "level {level}: {want:?}");
            }
        }
    }
}

/// Lane G2's progression ladder: what the module docs' table says, row by row.
#[test]
fn the_progression_ladder_is_what_its_table_says() {
    use ladder::progressions::{LEVELS, closest_chords, differing_chords};
    let closest = [3, 2, 2, 1, 1, 1, 1];
    let options = [2, 3, 4, 6, 7, 11, 12];
    assert_eq!(LEVELS.len(), closest.len());
    for (i, l) in LEVELS.iter().enumerate() {
        let level = i as u8 + 1;
        assert_eq!(closest_chords(level), Some(closest[i]), "level {level}");
        assert_eq!(l.options, l.pool.len());
        assert_eq!(l.options, options[i]);
        assert!(l.pool.windows(2).all(|w| w[0] < w[1]));
        if i > 0 {
            // A level never gets easier: it keeps every progression of the level before and adds some.
            let before = ladder::progressions::LEVELS[i - 1].pool;
            assert!(before.iter().all(|p| l.pool.contains(p)));
            assert!(closest[i] <= closest[i - 1] && options[i] > options[i - 1]);
        }
        for item in 0..300 {
            let q = ear::question(Game::Progressions, level, 23, item).unwrap();
            assert_eq!(q.options.ids, l.pool);
        }
    }
    // I-IV-V-I against I-ii-V-I: one chord. The three-chord cadence against a four-chord loop: every place.
    assert_eq!(differing_chords(0, 5), Some(1));
    assert_eq!(differing_chords(0, 11), Some(4));
    assert_eq!(differing_chords(3, 3), Some(0));
    assert_eq!(differing_chords(0, 99), None);
    assert_eq!(closest_chords(0), None);
    assert_eq!(closest_chords(LEVELS.len() as u8 + 1), None);
}

/// Lane G2's rhythm ladder: every option of every level meets its row (the grid, the downbeat, the onset count),
/// options drawn apart meet the rule one after another, near options are the first with one onset moved (so no
/// draw fell back), no two options are closer than the level says, and the answer is any of the four.
#[test]
fn the_rhythm_ladder_is_what_its_table_says() {
    use ladder::rhythm::{LEVELS, SWING, variants};
    let apart = [3, 2, 2, 3, 3, 2, 2, 2];
    assert_eq!(LEVELS.len(), apart.len());
    for (i, l) in LEVELS.iter().enumerate() {
        let level = i as u8 + 1;
        assert_eq!(l.closest_steps(), apart[i], "level {level}");
        assert_eq!(l.near, level >= 7);
        assert_eq!(l.swing_pct, if level == 8 { SWING } else { 50 });
        let mut positions = [0u32; 4];
        let mut closest = Vec::new();
        for item in 0..2000 {
            let q = ear::question(Game::RhythmPattern, level, 29, item).unwrap();
            assert_eq!(q.options.ids.len(), 4);
            let p: Vec<Pattern> = q.options.ids.iter().map(|m| Pattern(*m as u16)).collect();
            for (j, x) in p.iter().enumerate() {
                assert_eq!(x.0 & !l.rule.allowed, 0, "level {level} item {item}");
                assert_eq!(x.0 & l.rule.anchor, l.rule.anchor);
                assert!(
                    (u32::from(l.rule.density.0)..=u32::from(l.rule.density.1))
                        .contains(&x.density())
                );
                if l.near {
                    if j == 0 {
                        assert!(l.rule.accepts(*x, &[]));
                    } else {
                        assert!(variants(p[0], &l.rule).contains(x));
                        assert_eq!(x.distance(p[0]), 2);
                    }
                } else {
                    assert!(
                        l.rule.accepts(*x, &p[..j]),
                        "level {level} item {item}: {x}"
                    );
                }
            }
            let mut least = u32::MAX;
            for (j, x) in p.iter().enumerate() {
                for y in &p[j + 1..] {
                    least = least.min(x.distance(*y));
                }
            }
            assert!(least >= apart[i], "level {level} item {item}");
            closest.push(least);
            let Answer::Choice(a) = q.answer else {
                panic!()
            };
            positions[usize::from(a)] += 1;
            assert!(q.length_ms <= 8300, "{}", q.length_ms);
        }
        closest.sort_unstable();
        println!(
            "rhythm level {level}: closest pair of an item, in steps: least {} median {} most {}",
            closest[0],
            closest[closest.len() / 2],
            closest[closest.len() - 1]
        );
        assert!(
            positions.iter().all(|n| (400..=600).contains(n)),
            "level {level}: {positions:?}"
        );
    }
    // Level 8's swing: an off sixteenth sits 180 ms into its pair, an even step where it was.
    assert_eq!(enth_music::rhythm::onset_ms(1, 150, SWING), 180);
    assert_eq!(enth_music::rhythm::onset_ms(2, 150, SWING), 300);
}
