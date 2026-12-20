//! `enth ear list|start|check` (lane SKE, F2e): each output is deserialized back into its published type (the typed
//! round trip), and the snapshots pin the two skeleton games' questions, which depend on the frozen generators and the
//! seed only. `list` is checked by its fields, not by a snapshot: the ladder lanes still add levels to the other games.
//! Lane EV4's tests follow: `--first`, label answers, `find`, `drill`, and the command's help lines.
#![allow(clippy::disallowed_methods, reason = "tests read scratch files")]

mod common;

use common::{Scratch, record, round_trip, run};
use enth_challenge::Challenge;
use enth_challenge::ear::question;
use enth_challenge::ear::scorers::EarKey;
use enth_challenge::model::EarSpec;
use enth_cli::schema::{EarCheckOut, EarDrillOut, EarFindOut, EarListOut, EarStartOut, ErrorOut};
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

// ---------------------------------------------------------------------------------------------------------------
// Lane EV4: `--first`, label answers, `find`, `drill`, the help
// ---------------------------------------------------------------------------------------------------------------

/// A set's flags, as arguments.
fn set_args<'a>(
    sub: &'a str,
    game: &'a str,
    level: &'a str,
    seed: &'a str,
    count: &'a str,
) -> Vec<&'a str> {
    vec![
        "ear", sub, "--game", game, "--level", level, "--seed", seed, "--count", count,
    ]
}

#[test]
fn answers_are_indices_or_labels_and_may_start_with_a_dash() {
    let s = Scratch::new("ear_labels");
    let start = run(&set_args("start", "spot", "3", "7", "4"));
    let set: EarStartOut = round_trip(&start);
    // The last option of every question, once by index and once by its label in another case.
    let last: Vec<usize> = set.questions.iter().map(|q| q.options.len() - 1).collect();
    let by_index: Vec<String> = last.iter().map(usize::to_string).collect();
    let by_label: Vec<String> = set
        .questions
        .iter()
        .zip(&last)
        .map(|(q, i)| q.options[*i].to_ascii_uppercase())
        .collect();
    let mut a = set_args("check", "spot", "3", "7", "4");
    let joined = by_index.join(",");
    a.extend(["--answers", &joined]);
    let indexed = run(&a);
    assert_eq!(indexed.code, 0, "{}", indexed.stdout);
    let mut a = set_args("check", "spot", "3", "7", "4");
    let joined = format!(" {}", by_label.join(" , "));
    a.extend(["--answers", &joined]);
    let labelled = run(&a);
    assert_eq!(labelled.stdout, indexed.stdout);
    // Mixed, and a first answer of `-` (an argument that starts with a dash).
    let mut a = set_args("check", "spot", "3", "7", "4");
    let joined = format!("-,{},-,{}", by_label[1], by_index[3]);
    a.extend(["--answers", &joined]);
    let mixed = run(&a);
    assert_eq!(mixed.code, 0, "{}", mixed.stdout);
    let out: EarCheckOut = round_trip(&mixed);
    let full: EarCheckOut = round_trip(&indexed);
    assert!(out.items[0].answer.is_none() && out.items[2].answer.is_none());
    assert_eq!(out.items[1].answer, full.items[1].answer);
    assert_eq!(out.items[3].answer, full.items[3].answer);
    s.settings()
        .bind(|| assert_snapshot!("ear_check_labels", record(&s, &mixed, false)));
    // Ear check's options are labelled 1 to 3: a number is an index, so `1` is the second clip.
    let o = run(&[
        "ear",
        "check",
        "--game",
        "check",
        "--count",
        "1",
        "--answers",
        "1",
    ]);
    let out: EarCheckOut = round_trip(&o);
    let answer = out.items[0].answer.as_ref().unwrap();
    assert_eq!((answer.index, answer.label.as_str()), (1, "2"));
}

#[test]
fn find_gives_a_bursts_first_item_and_first_plays_from_it() {
    let s = Scratch::new("ear_burst");
    // The skills of a long set, from `check`: the burst on the fourth item's skill starts at or before item 3.
    let mut a = set_args("check", "band", "2", "7", "12");
    a.extend(["--answers", "-,-,-,-,-,-,-,-,-,-,-,-"]);
    let whole: EarCheckOut = round_trip(&run(&a));
    let skill = whole.items[3].skill.clone().expect("a skill");
    let want = whole
        .items
        .iter()
        .position(|i| i.skill.as_deref() == Some(&skill))
        .unwrap();
    let o = run(&[
        "ear", "find", "--game", "band", "--level", "2", "--seed", "7", "--skill", &skill,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let found: EarFindOut = round_trip(&o);
    assert_eq!(found.schema, "enth.ear-find/1");
    assert_eq!(
        (found.first as usize, found.from, found.spec.count),
        (want, 0, 5)
    );
    s.settings()
        .bind(|| assert_snapshot!("ear_find", record(&s, &o, false)));
    // From the item after it, the next one.
    let from = (want + 1).to_string();
    let o = run(&[
        "ear", "find", "--game", "band", "--level", "2", "--seed", "7", "--skill", &skill,
        "--from", &from,
    ]);
    let next: EarFindOut = round_trip(&o);
    assert!(next.first as usize > want);
    // `--first` plays the set from that item: the same questions as the long set's, renumbered from 0.
    let first = found.first.to_string();
    let mut a = set_args("start", "band", "2", "7", "5");
    a.extend(["--first", &first]);
    let o = run(&a);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let burst: EarStartOut = round_trip(&o);
    assert_eq!(burst.first, found.first);
    let long: EarStartOut = round_trip(&run(&set_args("start", "band", "2", "7", "12")));
    assert_eq!(long.first, 0);
    for (k, q) in burst.questions.iter().enumerate() {
        assert_eq!(usize::from(q.item), k);
        assert_eq!(q.options, long.questions[want + k].options);
    }
    assert!(!o.stdout.contains("\"key\"") && !o.stdout.contains("skill"));
    s.settings()
        .bind(|| assert_snapshot!("ear_start_first", record(&s, &o, false)));
    let mut a = set_args("check", "band", "2", "7", "5");
    a.extend(["--first", &first, "--answers", "0,0,0,0,0"]);
    let o = run(&a);
    let judged: EarCheckOut = round_trip(&o);
    assert_eq!(judged.first, found.first);
    assert_eq!(judged.items[0].skill.as_deref(), Some(skill.as_str()));
    for (k, item) in judged.items.iter().enumerate() {
        assert_eq!(item.key, whole.items[want + k].key);
    }
    s.settings()
        .bind(|| assert_snapshot!("ear_check_first", record(&s, &o, false)));
    // A set from item 0 prints no `first`: what it printed before the flag existed.
    assert!(
        !run(&set_args("start", "band", "2", "7", "5"))
            .stdout
            .contains("\"first\"")
    );
}

/// Play a drill with `answer(question number, key index, options)` and return its last output.
fn play_drill(
    game: &str,
    seed: &str,
    items: u8,
    answer: impl FnMut(usize, u8, usize) -> String,
) -> (EarDrillOut, enth_cli::Output) {
    play_drill_from(game, seed, items, "1", answer)
}

/// [`play_drill`] from `--start-level start`.
fn play_drill_from(
    game: &str,
    seed: &str,
    items: u8,
    start: &str,
    mut answer: impl FnMut(usize, u8, usize) -> String,
) -> (EarDrillOut, enth_cli::Output) {
    let n = items.to_string();
    let base = [
        "ear",
        "drill",
        "--game",
        game,
        "--seed",
        seed,
        "--items",
        &n,
        "--start-level",
        start,
    ];
    let mut given: Vec<String> = Vec::new();
    loop {
        // The open question's key: answer it with `-` and read what the drill says the key was.
        let mut probe = given.clone();
        probe.push("-".to_owned());
        let joined = probe.join(",");
        let mut a = base.to_vec();
        a.extend(["--answers", &joined]);
        let o = run(&a);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let out: EarDrillOut = round_trip(&o);
        let k = given.len();
        let key = out.answered[k].key.index;
        // How many options the question had, from the call that asked it.
        let joined = given.join(",");
        let mut a = base.to_vec();
        if !given.is_empty() {
            a.extend(["--answers", &joined]);
        }
        let asked: EarDrillOut = round_trip(&run(&a));
        let q = asked.question.expect("an open question");
        assert_eq!((q.item as usize, q.level), (k, out.answered[k].level));
        given.push(answer(k, key, q.options.len()));
        if given.len() == usize::from(items) {
            let joined = given.join(",");
            let mut a = base.to_vec();
            a.extend(["--answers", &joined]);
            let o = run(&a);
            assert_eq!(o.code, 0, "{}", o.stdout);
            return (round_trip(&o), o);
        }
    }
}

#[test]
fn a_drill_is_a_staircase_over_its_answer_log() {
    let s = Scratch::new("ear_drill");
    // No answers: the first question at the start level, no key, no skill.
    let o = run(&[
        "ear", "drill", "--game", "spot", "--seed", "5", "--items", "9",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let open: EarDrillOut = round_trip(&o);
    assert_eq!(open.schema, "enth.ear-drill/1");
    assert_eq!((open.done, open.level, open.answered.len()), (false, 1, 0));
    assert!(open.question.is_some() && open.summary.is_none());
    assert!(!o.stdout.contains("\"key\"") && !o.stdout.contains("skill"));
    s.settings()
        .bind(|| assert_snapshot!("ear_drill_open", record(&s, &o, false)));
    // Every answer right: 3-down/1-up climbs one level every three answers.
    let (ideal, o) = play_drill("spot", "5", 9, |_, key, _| key.to_string());
    assert!(ideal.done && ideal.question.is_none());
    assert_eq!((ideal.right, ideal.level), (9, 4));
    let levels: Vec<u8> = ideal.answered.iter().map(|a| a.level).collect();
    assert_eq!(levels, [1, 1, 1, 2, 2, 2, 3, 3, 3]);
    let sum = ideal.summary.as_ref().unwrap();
    assert_eq!((sum.end_level, sum.peak_level, sum.percent), (4, 4, 100));
    s.settings()
        .bind(|| assert_snapshot!("ear_drill_done", record(&s, &o, false)));
    // Every answer wrong (the option after the key): the drill stays at level 1.
    let (floor, _) = play_drill("spot", "5", 6, |_, key, n| {
        ((usize::from(key) + 1) % n).to_string()
    });
    assert_eq!((floor.right, floor.level), (0, 1));
    assert!(floor.answered.iter().all(|a| a.level == 1 && !a.right));
    // Right, right, wrong, then right: a wrong answer at level 1 stays, and the run starts again.
    let (mixed, _) = play_drill("interval", "3", 6, |k, key, n| {
        if k == 2 {
            ((usize::from(key) + 1) % n).to_string()
        } else {
            key.to_string()
        }
    });
    assert_eq!(mixed.right, 5);
    assert_eq!(
        mixed.answered.iter().map(|a| a.level).collect::<Vec<_>>(),
        [1, 1, 1, 1, 1, 1]
    );
    assert_eq!(mixed.level, 2);
    // With --out the open question's clips are WAVs; a finished drill writes none.
    let dir = s.path("clips");
    let o = run(&[
        "ear", "drill", "--game", "spot", "--seed", "5", "--items", "9", "--out", &dir,
    ]);
    let out: EarDrillOut = round_trip(&o);
    let clips = out.question.unwrap().clips;
    assert_eq!(clips.len(), 2);
    for (clip, name) in clips.iter().zip(["d01-a.wav", "d01-b.wav"]) {
        let file = clip.file.as_ref().unwrap();
        assert!(file.ends_with(name), "{file}");
        assert_eq!(&std::fs::read(file).unwrap()[..4], b"RIFF");
    }
    assert_eq!(out.sample_rate, Some(48_000));
}

/// Lane EAR (EV4 meeting lane EUF): a drill is the plugin's drill. Ear check climbs the rungs of its cutoff staircase
/// (a set of Ear check has one level, so before, its drill could not climb), and Frequency finder's drill stops at
/// level 10: its level 11 is answered on a slider, which has no option to name here.
#[test]
fn a_drill_climbs_the_plugins_levels_and_never_reaches_a_slider() {
    let (check, _) = play_drill("check", "5", 9, |_, key, _| key.to_string());
    assert_eq!(check.levels, 8);
    let levels: Vec<u8> = check.answered.iter().map(|a| a.level).collect();
    assert_eq!(levels, [1, 1, 1, 2, 2, 2, 3, 3, 3]);
    assert_eq!((check.right, check.level), (9, 4));
    // One skill, the staircase's control, so the drill's threshold is a size on one control.
    let skills: std::collections::BTreeSet<_> =
        check.answered.iter().map(|a| a.skill.clone()).collect();
    assert_eq!(skills.len(), 1, "{skills:?}");
    assert!(skills.iter().all(Option::is_some));
    // Frequency finder: ten levels to drill; at the top, three right answers keep it there.
    let (band, _) = play_drill_from("band", "2", 4, "10", |_, key, _| key.to_string());
    assert_eq!(band.levels, 10);
    assert!(band.answered.iter().all(|a| a.level == 10 && a.right));
    assert_eq!(band.level, 10);
    let o = run(&["ear", "drill", "--game", "band", "--start-level", "11"]);
    let e: ErrorOut = round_trip(&o);
    assert_eq!((o.code, e.error.as_str()), (2, "bad_drill"), "{}", o.stdout);
    assert!(e.hint.contains("1 to 10"), "{}", e.hint);
}

#[test]
fn ear_find_and_drill_errors_have_codes_and_hints() {
    let s = Scratch::new("ear_errors_ev4");
    let cases: Vec<(&str, Vec<&str>, i32, &str)> = vec![
        (
            "err_ear_find_skill",
            vec!["ear", "find", "--game", "spot", "--skill", "ear.band.4k"],
            3,
            "no_such_item",
        ),
        (
            "err_ear_find_dial",
            vec!["ear", "find", "--game", "dial", "--skill", "svf.cutoff"],
            3,
            "not_playable_here",
        ),
        (
            "err_ear_first",
            vec![
                "ear", "start", "--game", "spot", "--count", "5", "--first", "254",
            ],
            3,
            "bad_answer",
        ),
        (
            "err_ear_drill_start",
            vec!["ear", "drill", "--game", "spot", "--start-level", "40"],
            2,
            "bad_drill",
        ),
        (
            "err_ear_drill_answers",
            vec![
                "ear",
                "drill",
                "--game",
                "spot",
                "--items",
                "2",
                "--answers",
                "0,0,0",
            ],
            2,
            "bad_answers",
        ),
        (
            "err_ear_drill_label",
            vec!["ear", "drill", "--game", "spot", "--answers", "Whistle"],
            2,
            "bad_answers",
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

/// The lines of `enth --help` for `ear` and `duel`, and `enth ear --help`'s subcommands (lane EV4D's finding 4: the
/// top-level `duel` line names all four of its subcommands).
#[test]
fn the_help_names_every_ear_and_duel_subcommand() {
    let top = run(&["--help"]).stdout;
    let lines: Vec<&str> = top
        .lines()
        .filter(|l| l.starts_with("  ear ") || l.starts_with("  duel "))
        .collect();
    assert_eq!(lines.len(), 2, "{top}");
    for sub in ["`list`", "`start`", "`check`", "`find`", "`drill`"] {
        assert!(lines[0].contains(sub), "{sub}: {}", lines[0]);
    }
    for sub in ["`start`", "`result`", "`verify`", "`open`"] {
        assert!(lines[1].contains(sub), "{sub}: {}", lines[1]);
    }
    assert_snapshot!("help_ear_and_duel", lines.join("\n"));
    let help = run(&["ear", "--help"]).stdout;
    let subs: Vec<&str> = help
        .lines()
        .skip_while(|l| !l.starts_with("Commands:"))
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .filter(|l| !l.trim_start().starts_with("help "))
        .collect();
    assert_snapshot!("help_ear", subs.join("\n"));
}

/// Every subcommand and flag is in its `--help` and on `enth guide --topic ear`, which the main page names (what the
/// agent ear track's `needs` are checked against).
#[test]
fn every_ear_subcommand_and_flag_is_in_help_and_the_guide() {
    // The main page's topic list ends with `ear` (after `listen`, which main added on 2026-12-14): the same check the
    // agent ear track's dry run makes.
    assert!(run(&["guide"]).stdout.contains(", ear`"));
    let page = common::json(&run(&["guide", "--topic", "ear"]))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    let help = run(&["ear", "--help"]).stdout;
    for (sub, flags) in [
        ("list", vec![]),
        (
            "start",
            vec![
                "--game", "--level", "--seed", "--count", "--code", "--first", "--out", "--rate",
            ],
        ),
        (
            "check",
            vec![
                "--game",
                "--level",
                "--seed",
                "--count",
                "--code",
                "--first",
                "--answers",
            ],
        ),
        (
            "find",
            vec![
                "--game", "--level", "--seed", "--skill", "--from", "--count",
            ],
        ),
        (
            "drill",
            vec![
                "--game",
                "--seed",
                "--items",
                "--start-level",
                "--answers",
                "--out",
                "--rate",
            ],
        ),
    ] {
        assert!(help.contains(&format!("  {sub} ")), "{sub}: {help}");
        assert!(page.contains(&format!("enth ear {sub}")), "{sub}");
        let sub_help = run(&["ear", sub, "--help"]).stdout;
        for flag in flags {
            assert!(sub_help.contains(flag), "{sub} {flag}: {sub_help}");
            assert!(page.contains(flag), "the guide lacks {sub} {flag}");
        }
    }
    for name in ["ear-find", "ear-drill"] {
        let o = run(&["schema", name]);
        assert_eq!(o.code, 0, "{name}: {}", o.stdout);
        assert!(o.stdout.contains(&format!("enth.{name}/1")), "{}", o.stdout);
    }
}
