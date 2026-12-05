//! `enth ear list|start|check` (lane SKE, F2e): each output is deserialized back into its published type (the typed
//! round trip), and the snapshots pin the two skeleton games' questions, which depend on the frozen generators and the
//! seed only. `list` is checked by its fields, not by a snapshot: the ladder lanes still add levels to the other games.
#![allow(clippy::disallowed_methods, reason = "tests read scratch files")]

mod common;

use common::{Scratch, record, round_trip, run};
use enth_challenge::Challenge;
use enth_challenge::ear::question;
use enth_challenge::ear::scorers::EarKey;
use enth_challenge::model::EarSpec;
use enth_cli::schema::{EarCheckOut, EarListOut, EarStartOut, ErrorOut};
use insta::assert_snapshot;

/// The keys of a set, straight from the generators (what `check` must agree with).
fn keys(game: u8, generator: u8, level: u8, seed: u64, count: u8) -> Vec<u8> {
    let spec = EarSpec {
        game,
        generator,
        level,
        seed,
        count,
    };
    let set = question::prepare(&Challenge::ear(spec).unwrap()).unwrap();
    set.questions()
        .iter()
        .map(|q| match &q.key {
            EarKey::Choice { index, .. } => *index,
            _ => panic!("a choice game"),
        })
        .collect()
}

#[test]
fn ear_list_names_the_games_and_which_it_plays() {
    let o = run(&["ear", "list"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: EarListOut = round_trip(&o);
    assert_eq!(out.schema, "enth.ear-list/1");
    let ids: Vec<u8> = out.games.iter().map(|g| g.id).collect();
    assert_eq!(ids, (1..=10).collect::<Vec<u8>>());
    let by = |key: &str| out.games.iter().find(|g| g.key == key).unwrap();
    assert_eq!(
        (by("spot").id, by("spot").title.as_str()),
        (1, "Spot the change")
    );
    assert_eq!(
        (by("interval").id, by("interval").title.as_str()),
        (5, "Interval stacks")
    );
    assert!(by("spot").playable && by("interval").playable && by("check").playable);
    assert!(by("spot").levels >= 7 && by("interval").levels >= 10);
    assert_eq!(
        (by("dial").playable, by("dial").answer.as_str()),
        (false, "patch")
    );
    assert_eq!(
        (by("tap").playable, by("tap").answer.as_str()),
        (false, "taps")
    );
    assert!(by("dial").note.is_some() && by("tap").note.is_some());
    // Lane EUF: Frequency finder plays, and says from which level it is answered on a slider.
    let band = by("band");
    assert!(band.playable && band.levels >= 11);
    assert!(band.note.as_deref().is_some_and(|n| n.contains("slider")));
}

#[test]
fn ear_start_asks_spot_the_change_without_its_keys() {
    let s = Scratch::new("ear_start_spot");
    let o = run(&[
        "ear", "start", "--game", "spot", "--level", "3", "--seed", "7", "--count", "4",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: EarStartOut = round_trip(&o);
    assert_eq!(out.schema, "enth.ear/1");
    assert_eq!(out.questions.len(), 4);
    for q in &out.questions {
        let labels: Vec<&str> = q.clips.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["A", "B"]);
        assert_eq!(q.options.len(), 4, "level 3 offers four knobs");
    }
    assert!(
        !o.stdout.contains("\"key\"") && !o.stdout.contains("skill"),
        "{}",
        o.stdout
    );
    s.settings()
        .bind(|| assert_snapshot!("ear_start_spot", record(&s, &o, false)));
}

#[test]
fn ear_start_writes_interval_stacks_clips_as_wavs() {
    let s = Scratch::new("ear_start_interval");
    let dir = s.path("clips");
    let o = run(&[
        "ear", "start", "--game", "interval", "--level", "4", "--seed", "7", "--count", "3",
        "--out", &dir, "--rate", "44100",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: EarStartOut = round_trip(&o);
    assert_eq!(out.sample_rate, Some(44_100));
    assert_eq!(out.questions.len(), 3);
    for (i, q) in out.questions.iter().enumerate() {
        assert_eq!(q.clips.len(), 1);
        let clip = &q.clips[0];
        assert_eq!(clip.label, "Play");
        let file = clip.file.as_ref().expect("a file");
        assert!(file.ends_with(&format!("q{:02}-play.wav", i + 1)), "{file}");
        let bytes = std::fs::read(file).unwrap();
        let seconds = clip.seconds.unwrap();
        assert!(seconds > 1.0 && seconds <= 10.0);
        // A stereo 32-bit float WAV of that length: 8 bytes a frame after the header.
        let frames = (seconds * 44_100.0).round() as usize;
        assert!(
            bytes.len() >= frames * 8 && bytes.len() < frames * 8 + 256,
            "{}",
            bytes.len()
        );
        assert_eq!(&bytes[..4], b"RIFF");
    }
    assert!(!o.stdout.contains("\"key\"") && !o.stdout.contains("skill"));
    s.settings()
        .bind(|| assert_snapshot!("ear_start_interval", record(&s, &o, false)));
    // The same set again writes the same bytes: clips are deterministic.
    let first = std::fs::read(out.questions[0].clips[0].file.as_ref().unwrap()).unwrap();
    let again = run(&[
        "ear", "start", "--game", "interval", "--level", "4", "--seed", "7", "--count", "3",
        "--out", &dir, "--rate", "44100",
    ]);
    assert_eq!(again.stdout, o.stdout);
    assert_eq!(
        std::fs::read(out.questions[0].clips[0].file.as_ref().unwrap()).unwrap(),
        first
    );
}

#[test]
fn ear_check_judges_with_the_generators_keys() {
    let s = Scratch::new("ear_check");
    for (game, id, generator, level) in [("spot", 1, 1, 5), ("interval", 5, 1, 9)] {
        let keys = keys(id, generator, level, 42, 6);
        let level = level.to_string();
        // Every key: all right, passed.
        let oracle: Vec<String> = keys.iter().map(u8::to_string).collect();
        let o = run(&[
            "ear",
            "check",
            "--game",
            game,
            "--level",
            &level,
            "--seed",
            "42",
            "--count",
            "6",
            "--answers",
            &oracle.join(","),
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let out: EarCheckOut = round_trip(&o);
        assert_eq!((out.right, out.percent, out.passed), (6, 100.0, true));
        assert_eq!(out.scorer, "ear/1");
        assert!(out.items.iter().all(|i| i.right && i.skill.is_some()));
        // One wrong, one left out: four of six, under the pass mark.
        let mut some = oracle.clone();
        some[1] = if keys[1] == 0 { "1" } else { "0" }.to_owned();
        "-".clone_into(&mut some[4]);
        let o = run(&[
            "ear",
            "check",
            "--game",
            game,
            "--level",
            &level,
            "--seed",
            "42",
            "--count",
            "6",
            "--answers",
            &some.join(","),
        ]);
        let out: EarCheckOut = round_trip(&o);
        assert_eq!((out.right, out.passed), (4, false));
        assert!(!out.items[1].right && out.items[1].answer.is_some());
        assert!(!out.items[4].right && out.items[4].answer.is_none());
        assert_eq!(out.items[1].key.index, keys[1]);
        s.settings()
            .bind(|| assert_snapshot!(format!("ear_check_{game}"), record(&s, &o, false)));
    }
}

#[test]
fn a_set_is_also_named_by_its_code() {
    let start = run(&[
        "ear", "start", "--game", "interval", "--level", "2", "--seed", "99", "--count", "5",
    ]);
    let out: EarStartOut = round_trip(&start);
    let code = out.code.expect("a 40-bit seed has a code");
    assert!(code.starts_with('F'));
    let by_code = run(&["ear", "start", "--code", &code]);
    assert_eq!(by_code.stdout, start.stdout);
    let flags = run(&[
        "ear",
        "check",
        "--game",
        "interval",
        "--level",
        "2",
        "--seed",
        "99",
        "--count",
        "5",
        "--answers",
        "0,0,0,0,0",
    ]);
    let coded = run(&["ear", "check", "--code", &code, "--answers", "0,0,0,0,0"]);
    assert_eq!(coded.code, 0, "{}", coded.stdout);
    assert_eq!(coded.stdout, flags.stdout);
    // A seed above 40 bits has no code, and still plays.
    let big = run(&[
        "ear",
        "start",
        "--game",
        "spot",
        "--seed",
        "1099511627776",
        "--count",
        "1",
    ]);
    let out: EarStartOut = round_trip(&big);
    assert_eq!(out.code, None);
}

#[test]
fn ear_errors_have_codes_and_hints() {
    let s = Scratch::new("ear_errors");
    let cases: Vec<(&str, Vec<&str>, i32, &str)> = vec![
        (
            "err_ear_unknown_game",
            vec!["ear", "start", "--game", "whistle"],
            2,
            "unknown_game",
        ),
        (
            "err_ear_dial",
            vec!["ear", "start", "--game", "dial"],
            3,
            "not_playable_here",
        ),
        (
            "err_ear_tap",
            vec!["ear", "check", "--game", "tap", "--answers", "0"],
            3,
            "not_playable_here",
        ),
        (
            "err_ear_slider",
            vec!["ear", "start", "--game", "band", "--level", "11"],
            3,
            "not_playable_here",
        ),
        (
            "err_ear_level",
            vec!["ear", "start", "--game", "spot", "--level", "15"],
            3,
            "code_too_new",
        ),
        (
            "err_ear_count",
            vec!["ear", "start", "--game", "interval", "--count", "0"],
            3,
            "bad_field",
        ),
        (
            "err_ear_answers_count",
            vec![
                "ear",
                "check",
                "--game",
                "spot",
                "--count",
                "3",
                "--answers",
                "0,1",
            ],
            2,
            "bad_answers",
        ),
        (
            "err_ear_answers_option",
            vec![
                "ear",
                "check",
                "--game",
                "spot",
                "--count",
                "2",
                "--answers",
                "0,9",
            ],
            2,
            "bad_answers",
        ),
        (
            "err_ear_code",
            vec!["ear", "start", "--code", "F320-810C-0000-000W-20G"],
            3,
            "bad_check",
        ),
    ];
    for (name, args, exit, error) in cases {
        let o = run(&args);
        let e: ErrorOut = round_trip(&o);
        assert_eq!(
            (o.code, e.error.as_str()),
            (exit, error),
            "{name}: {}",
            o.stdout
        );
        assert_ne!(e.hint, "", "{name}");
        s.settings()
            .bind(|| assert_snapshot!(name, record(&s, &o, false)));
    }
}

#[test]
fn ear_is_listed_in_help_and_its_schemas_in_enth_schema() {
    let help = run(&["--help"]).stdout;
    assert!(help.contains("  ear "), "{help}");
    for name in ["ear-list", "ear", "ear-check"] {
        let o = run(&["schema", name]);
        assert_eq!(o.code, 0, "{name}: {}", o.stdout);
        assert!(o.stdout.contains(&format!("enth.{name}/1")), "{}", o.stdout);
    }
}
