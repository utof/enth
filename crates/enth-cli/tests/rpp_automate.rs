//! Lane ENV (2026-12-15): `enth rpp automate` on the project REAPER 7.82 saved for the `song-roundtrip` scenario
//! (`tests/data/reaper-7.82-song.rpp`: a bass whose macros 1 and 2 have envelopes, a lead whose macro 1 has one) and
//! the receipt of the bass's capture over 1.5-6 s (window 0.5-6 s, a 1 s lead-in). A gesture-like curve on macro 1 is
//! written over the window in a copy: the envelope's points outside it stay byte for byte, the edges join its old
//! curve, every other line is the project's, and the points read back as the capture reads them give the same moves.
//! A macro with no envelope gets one; `--live` writes the plan the REAPER action reads; the guards refuse first.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "tests run the binary and read scratch files"
)]

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::Scratch;
use enth_cli::phrase::{self, Point, Shape};
use enth_cli::rpp;
use enth_cli::rpp_env;
use enth_patch::MacroIndex;
use enth_render::Controller;
use insta_cmd::get_cargo_bin;
use serde_json::{Value, json};

const BASS: &str = "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}";
const LEAD: &str = "{9B09BE89-BD7D-8710-6E23-F7ECA5CCCBAE}";
const RECEIPT: &str = "enth-exchange/2c06ea1e-404b-c1d3-54a6-b8951eeee1ae.receipt.json";

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// One `enth` call in `dir`: its exit code and its JSON.
fn enth(dir: &Path, args: &[&str]) -> (i32, Value) {
    let o = Command::new(get_cargo_bin("enth"))
        .current_dir(dir)
        .args(args)
        .env_remove("NO_COLOR")
        .output()
        .unwrap();
    let v = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| {
        panic!(
            "{args:?}: not JSON ({e}): {}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        )
    });
    (o.status.code().unwrap_or(-1), v)
}

fn ok(dir: &Path, args: &[&str]) -> Value {
    let (code, v) = enth(dir, args);
    assert_eq!(code, 0, "{args:?}: {v}");
    v
}

fn fails(dir: &Path, args: &[&str], exit: i32, code: &str) -> Value {
    let (got, v) = enth(dir, args);
    assert_eq!(
        (got, v["error"].as_str()),
        (exit, Some(code)),
        "{args:?}: {v}"
    );
    assert_ne!(v["hint"].as_str().unwrap_or(""), "", "{v}");
    v
}

/// The song folder with the bass's capture finished as the export action finishes it: the receipt and the
/// performance (`….perf.json`) in `enth-exchange/`.
fn song(name: &str) -> (Scratch, PathBuf, Value) {
    let sc = Scratch::new(name);
    let song = PathBuf::from(sc.path("song"));
    std::fs::create_dir_all(song.join("enth-exchange")).unwrap();
    std::fs::copy(data("reaper-7.82-song.rpp"), song.join("song.rpp")).unwrap();
    let capture = "enth-exchange/2c06ea1e-404b-c1d3-54a6-b8951eeee1ae.capture.json";
    std::fs::copy(
        data("reaper-7.82-song-bass.capture.json"),
        song.join(capture),
    )
    .unwrap();
    ok(
        &song,
        &[
            "perf",
            "from-reaper",
            capture,
            "--out",
            "enth-exchange/2c06ea1e-404b-c1d3-54a6-b8951eeee1ae.perf.json",
            "--receipt",
            RECEIPT,
        ],
    );
    let perf: Value = serde_json::from_slice(
        &std::fs::read(song.join("enth-exchange/2c06ea1e-404b-c1d3-54a6-b8951eeee1ae.perf.json"))
            .unwrap(),
    )
    .unwrap();
    (sc, song, perf)
}

/// The captured performance with `control`'s moves replaced: what `enth gesture` writes (its curve as a jump to its
/// start, then glides).
fn with_moves(perf: &Value, control: &str, moves: &[(f64, f64, bool)]) -> Value {
    let mut p = perf.clone();
    let controls = p["controls"].as_array_mut().unwrap();
    controls.retain(|m| m["control"] != control);
    for &(t, v, ramp) in moves {
        controls.push(json!({"control": control, "time_s": t, "value": v, "ramp": ramp}));
    }
    p
}

fn write_json(dir: &Path, name: &str, v: &Value) {
    std::fs::write(dir.join(name), serde_json::to_string_pretty(v).unwrap()).unwrap();
}

/// The `PT` lines of the envelope on `param` of the instance with `guid` in `text`, trimmed.
fn pt_lines(text: &str, guid: &str, param: usize) -> Vec<String> {
    let insts = rpp::instances(text).unwrap();
    let inst = insts
        .iter()
        .find(|i| i.fx_guid.as_deref() == Some(guid))
        .unwrap();
    let ls: Vec<&str> = text.split_inclusive('\n').collect();
    let envs = rpp_env::envelopes(text, inst);
    let e = envs.iter().find(|e| e.param == Some(param)).unwrap();
    e.points
        .iter()
        .map(|(n, _)| ls[*n].trim().to_owned())
        .collect()
}

/// The moves a capture of `[start, end)` reads from the envelope on macro `param` (as `enth perf from-reaper` does:
/// straight and square points exactly).
fn recaptured(text: &str, guid: &str, param: usize, start: f64, end: f64) -> Vec<(f64, f64, bool)> {
    let insts = rpp::instances(text).unwrap();
    let inst = insts
        .iter()
        .find(|i| i.fx_guid.as_deref() == Some(guid))
        .unwrap();
    let envs = rpp_env::envelopes(text, inst);
    let e = envs.iter().find(|e| e.param == Some(param)).unwrap();
    let pts: Vec<Point> = e
        .unit_pts()
        .iter()
        .map(|p| Point {
            t: p.t,
            v: p.v,
            shape: if p.shape == 1 {
                Shape::Step
            } else {
                Shape::Linear
            },
        })
        .collect();
    let control = Controller::Macro(MacroIndex::new(param).unwrap());
    phrase::moves(&pts, control, start, end, None, None)
        .0
        .iter()
        .map(|m| ((m.time_s * 1e9).round() / 1e9, m.value, m.ramp))
        .collect()
}

/// `a` and `b` line by line, with the lines only in one of them.
fn diff(a: &str, b: &str) -> (Vec<String>, Vec<String>) {
    let la: Vec<&str> = a.split_inclusive('\n').collect();
    let lb: Vec<&str> = b.split_inclusive('\n').collect();
    let mut i = 0;
    while i < la.len() && i < lb.len() && la[i] == lb[i] {
        i += 1;
    }
    let mut j = 0;
    while j < la.len() - i && j < lb.len() - i && la[la.len() - 1 - j] == lb[lb.len() - 1 - j] {
        j += 1;
    }
    (
        la[i..la.len() - j]
            .iter()
            .map(|l| l.trim().to_owned())
            .collect(),
        lb[i..lb.len() - j]
            .iter()
            .map(|l| l.trim().to_owned())
            .collect(),
    )
}

const GESTURE: [(f64, f64, bool); 4] = [
    (0.0, 0.3, false),
    (1.0, 0.9, true),
    (2.5, 0.1, true),
    (4.0, 0.6, true),
];

#[test]
fn a_gesture_is_written_over_the_window_and_reads_back_as_its_moves() {
    let (_sc, song, perf) = song("rpp-automate-gesture");
    write_json(
        &song,
        "gesture.perf.json",
        &with_moves(&perf, "macro1", &GESTURE),
    );
    let original = std::fs::read_to_string(song.join("song.rpp")).unwrap();
    let list = ok(&song, &["rpp", "list", "song.rpp"]);
    let bass_fp = list["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["fx_guid"] == BASS)
        .unwrap()["fingerprint"]
        .clone();

    // Both macros move and both have envelopes: refused without --replace, nothing written.
    let v = fails(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "gesture.perf.json",
            "--performance",
            RECEIPT,
        ],
        2,
        "envelope_exists",
    );
    assert!(v["message"].as_str().unwrap().contains("macro1"), "{v}");
    fails(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "gesture.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "Edge",
        ],
        2,
        "envelope_exists",
    );
    assert!(!song.join("song.enth.rpp").exists());

    // Edge (macro 1) over the window, Tide (macro 2) as the project has it.
    let out = ok(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "gesture.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "Edge",
            "--replace",
        ],
    );
    assert_eq!(out["schema"], "enth.rpp-automate/1");
    assert_eq!(out["out"], "song.enth.rpp");
    assert_eq!(out["time0_s"], 0.5);
    assert_eq!(
        out["range"],
        json!({"from_s": 0.5, "to_s": 6.0, "lead_in": true})
    );
    assert_eq!(out["verified"], true);
    assert_eq!(
        out["fingerprint"], bass_fp,
        "an envelope that was there already: the same fingerprint"
    );
    assert_eq!(out["fingerprint_before"], bass_fp);
    let e = &out["envelopes"][0];
    assert_eq!(out["envelopes"].as_array().unwrap().len(), 1);
    assert_eq!(
        (
            &e["control"],
            &e["name"],
            &e["ident"],
            &e["created"],
            &e["shapes"]
        ),
        (
            &json!("macro1"),
            &json!("Edge"),
            &json!("0:825615486"),
            &json!(false),
            &json!("exact")
        )
    );
    assert_eq!(
        (e["moves"].as_u64(), e["points"].as_u64()),
        (Some(4), Some(6))
    );
    assert_eq!(
        (
            e["replaced"].as_u64(),
            e["kept_before"].as_u64(),
            e["kept_after"].as_u64()
        ),
        (Some(2), Some(1), Some(1))
    );
    assert!(
        out["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("macro2"))
    );

    // The project is untouched; the copy differs from it only in Edge's points inside the window.
    assert_eq!(
        std::fs::read_to_string(song.join("song.rpp")).unwrap(),
        original
    );
    let copy = std::fs::read_to_string(song.join("song.enth.rpp")).unwrap();
    let (gone, new) = diff(&original, &copy);
    assert_eq!(gone, vec!["PT 2 0.2 0", "PT 4 0.7 0"]);
    assert_eq!(new.len(), 6, "{new:?}");
    let pts = pt_lines(&copy, BASS, 0);
    assert_eq!(pts[0], "PT 0 0.2 0", "kept before the window");
    assert_eq!(
        &pts[1..6],
        [
            "PT 0.5 0.2 1",
            "PT 0.5 0.3 0",
            "PT 1.5 0.9 0",
            "PT 3 0.1 0",
            "PT 4.5 0.6 1"
        ]
    );
    let end: Vec<&str> = pts[6].split(' ').collect();
    assert_eq!(
        (end[0], end[1], end[3]),
        ("PT", "6", "0"),
        "the old line carries on from the window's end"
    );
    assert!((end[2].parse::<f64>().unwrap() - 0.38).abs() < 1e-12);
    assert_eq!(pts[7], "PT 6.5 0.3 0", "kept after the window");
    assert!(
        copy.contains("\r\n") && !copy.replace("\r\n", "").contains('\n'),
        "CRLF kept"
    );
    assert_eq!(
        pt_lines(&copy, BASS, 1),
        pt_lines(&original, BASS, 1),
        "Tide untouched"
    );
    assert_eq!(
        pt_lines(&copy, LEAD, 0),
        pt_lines(&original, LEAD, 0),
        "the lead untouched"
    );

    // A capture of the window reads the gesture's moves back; Tide's as before.
    assert_eq!(recaptured(&copy, BASS, 0, 0.5, 6.0), GESTURE.to_vec());
    assert_eq!(
        recaptured(&copy, BASS, 1, 0.5, 6.0),
        recaptured(&original, BASS, 1, 0.5, 6.0)
    );

    // Without the receipt, --at and --fx place it the same.
    ok(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "gesture.perf.json",
            "--at",
            "0.5",
            "--fx",
            BASS,
            "--controls",
            "macro1",
            "--replace",
            "--out",
            "at.rpp",
        ],
    );
    assert_eq!(std::fs::read_to_string(song.join("at.rpp")).unwrap(), copy);

    // A narrower range keeps more: from 2 s, the old line runs to 2 s and the gesture takes over there.
    let narrow = ok(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "gesture.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "1",
            "--replace",
            "--from",
            "2",
            "--to",
            "5",
            "--out",
            "narrow.rpp",
        ],
    );
    assert_eq!(
        narrow["range"],
        json!({"from_s": 2.0, "to_s": 5.0, "lead_in": false})
    );
    let n = std::fs::read_to_string(song.join("narrow.rpp")).unwrap();
    let got = recaptured(&n, BASS, 0, 2.0, 5.0);
    let along = 0.9 + (0.1 - 0.9) * (0.5 / 1.5);
    assert_eq!(got.len(), 3, "{got:?}");
    assert!((got[0].1 - along).abs() < 1e-12 && !got[0].2, "{got:?}");
    assert_eq!(&got[1..], [(1.0, 0.1, true), (2.5, 0.6, true)]);
    assert_eq!(pt_lines(&n, BASS, 0)[..2], ["PT 0 0.2 0", "PT 2 0.2 1"]);
}

#[test]
fn a_macro_without_an_envelope_gets_one_and_the_guards_refuse_first() {
    let (_sc, song, perf) = song("rpp-automate-new");
    let original = std::fs::read_to_string(song.join("song.rpp")).unwrap();
    write_json(
        &song,
        "m3.perf.json",
        &with_moves(
            &perf,
            "macro3",
            &[(1.0, 0.8, false), (2.0, 0.6, true), (3.0, 0.4, false)],
        ),
    );

    // Macro 3 has no envelope: one is made after Tide's, with the patch's value (0) outside the window.
    let out = ok(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m3.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "macro3",
        ],
    );
    let e = &out["envelopes"][0];
    assert_eq!(
        (&e["ident"], &e["created"]),
        (&json!("2:825615488"), &json!(true))
    );
    assert_ne!(
        out["fingerprint"], out["fingerprint_before"],
        "macro 3 is REAPER's to set now"
    );
    let notes = out["notes"].to_string();
    assert!(notes.contains("drives nothing"), "{notes}");
    let copy = std::fs::read_to_string(song.join("song.enth.rpp")).unwrap();
    let (gone, new) = diff(&original, &copy);
    assert!(gone.is_empty(), "{gone:?}");
    assert_eq!(new[0], "<PARMENV 2:825615488 0 1 0.5");
    assert_eq!(new.last().unwrap(), ">");
    assert_eq!(
        pt_lines(&copy, BASS, 2),
        [
            "PT 0.5 0 1",
            "PT 1.5 0.8 0",
            "PT 2.5 0.6 1",
            "PT 3.5 0.4 1",
            "PT 6 0 1"
        ]
    );
    let after_tide = copy.find("<PARMENV 2:825615488").unwrap();
    assert!(after_tide > copy.find("<PARMENV 1:825615487").unwrap());
    let list = ok(&song, &["rpp", "list", "song.enth.rpp"]);
    let bass = list["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["fx_guid"] == BASS)
        .unwrap()
        .clone();
    let driven = bass["host_driven"].as_array().unwrap();
    assert_eq!(driven.len(), 3, "{driven:?}");
    assert!(
        driven[2].as_str().unwrap().starts_with("macro3"),
        "{driven:?}"
    );
    assert_eq!(bass["fingerprint"], out["fingerprint"]);
    assert_eq!(
        recaptured(&copy, BASS, 2, 0.5, 6.0),
        [
            (0.0, 0.0, false),
            (1.0, 0.8, false),
            (2.0, 0.6, true),
            (3.0, 0.4, false)
        ]
    );

    // The guards, before anything is written.
    fails(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m3.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "macro3",
        ],
        2,
        "out_exists",
    );
    fails(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m3.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "macro3",
            "--out",
            "song.rpp",
        ],
        2,
        "same_file",
    );
    fails(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m3.perf.json",
            "--performance",
            RECEIPT,
            "--fx",
            LEAD,
        ],
        2,
        "other_instance",
    );
    fails(
        &song,
        &["rpp", "automate", "song.rpp", "m3.perf.json", "--fx", BASS],
        2,
        "bad_at",
    );
    fails(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m3.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "macro4",
        ],
        2,
        "no_moves",
    );
    fails(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m3.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "Sparkle",
        ],
        2,
        "not_a_macro",
    );
    fails(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m3.perf.json",
            "--performance",
            RECEIPT,
            "--from",
            "0.2",
            "--overwrite",
        ],
        2,
        "bad_range",
    );
    // Tide's curve runs 3.2-5.5 s: a range starting at 4 s would cut it.
    write_json(
        &song,
        "m2.perf.json",
        &with_moves(&perf, "macro2", &[(0.0, 0.1, false)]),
    );
    fails(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m2.perf.json",
            "--performance",
            RECEIPT,
            "--replace",
            "--from",
            "4",
            "--overwrite",
        ],
        3,
        "curved_join",
    );
    fails(
        &song,
        &[
            "rpp", "automate", "song.rpp", RECEIPT, "--at", "0", "--fx", BASS,
        ],
        3,
        "bad_performance",
    );
    assert_eq!(
        std::fs::read_to_string(song.join("song.rpp")).unwrap(),
        original
    );

    // --live: the plan for the action, no project written.
    std::fs::remove_file(song.join("song.enth.rpp")).unwrap();
    let live = ok(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m3.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "macro3",
            "--live",
        ],
    );
    assert_eq!(live["out"], Value::Null);
    assert_eq!(
        live["plan"],
        "enth-exchange/2c06ea1e-404b-c1d3-54a6-b8951eeee1ae.automation.json"
    );
    assert!(!song.join("song.enth.rpp").exists());
    let plan: Value =
        serde_json::from_slice(&std::fs::read(song.join(live["plan"].as_str().unwrap())).unwrap())
            .unwrap();
    assert_eq!(plan["schema"], "enth.rpp-automation/2");
    assert_eq!(plan["fx_guid"], BASS);
    // Lane FXA (review F6): the patch the plan was made for and when, for the action's checks and its report.
    assert_eq!(plan["base"], live["fingerprint_before"]);
    assert!(
        plan["written_at"]
            .as_str()
            .is_some_and(|t| t.len() == 20 && t.ends_with('Z')),
        "{plan}"
    );
    // The output says which folder the plan is in and how the action looks for it.
    let notes = live["notes"].to_string();
    assert!(
        notes.contains("the plan is in enth-exchange")
            && notes.contains("exchange_dir")
            && notes.contains("beside the open project"),
        "{notes}"
    );
    assert_eq!(
        (plan["from_s"].as_f64(), plan["to_s"].as_f64()),
        (Some(0.5), Some(6.0))
    );
    assert_eq!(
        plan["envelopes"],
        json!([{"param_index": 2, "control": "macro3", "points": [[0.5, 0.0, 1.0], [1.5, 0.8, 0.0], [2.5, 0.6, 1.0], [3.5, 0.4, 1.0]]}])
    );

    // --in-place: the project's old bytes in the backup.
    let inplace = ok(
        &song,
        &[
            "rpp",
            "automate",
            "song.rpp",
            "m3.perf.json",
            "--performance",
            RECEIPT,
            "--controls",
            "macro3",
            "--in-place",
        ],
    );
    assert_eq!(inplace["out"], "song.rpp");
    assert_eq!(inplace["backup"], "song.rpp.enth-backup");
    assert_eq!(
        std::fs::read_to_string(song.join("song.rpp.enth-backup")).unwrap(),
        original
    );
    assert_eq!(
        std::fs::read_to_string(song.join("song.rpp")).unwrap(),
        copy
    );
}

/// F7 (review 2, 2026-12-15): `rpp automate` accepted an instance in a take's FX chain and wrote project-time points
/// into its envelope, whose times REAPER counts from the item's start (so the curve landed offset by the item's
/// position). Only a track's or the master's chain plays envelopes in project time: any other chain is refused with
/// the code `rpp audition` uses for it (`not_on_a_track`), before anything is written.
#[test]
fn an_instance_outside_a_track_or_master_chain_is_refused() {
    let sc = Scratch::new("automate_take_fx");
    let dir = PathBuf::from(sc.path("song"));
    std::fs::create_dir_all(&dir).unwrap();
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../xtask/src/preset/roundtrip-clap.rpp"),
    )
    .unwrap();
    // The track's chain moved into a MIDI item at 2 s as its take's FX.
    let open = text.find("    <FXCHAIN\r\n").unwrap();
    let close = "      WAK 0 0\r\n    >\r\n";
    let end = open + text[open..].find(close).unwrap() + close.len();
    let item = "    <ITEM\r\n      POSITION 2\r\n      LENGTH 4\r\n      <SOURCE MIDI\r\n        HASDATA 1 960 QN\r\n        E 0 90 3c 64\r\n        E 960 80 3c 00\r\n      >\r\n      <TAKEFX\r\n";
    let take = format!(
        "{}{item}{}    >\r\n{}",
        &text[..open],
        &text[open + "    <FXCHAIN\r\n".len()..end],
        &text[end..]
    );
    // The same chain as the track's record-input FX.
    let input = text.replacen("    <FXCHAIN\r\n", "    <FXCHAIN_REC\r\n", 1);
    write_json(
        &dir,
        "m1.perf.json",
        &json!({"schema": "enth.perf/1", "notes": [{"note": "A3", "on_s": 0, "off_s": 1}], "dur_s": 2,
            "controls": [{"control": "macro1", "time_s": 0.5, "value": 0.9}]}),
    );
    for (name, doc, chain) in [("take.rpp", &take, "take"), ("input.rpp", &input, "input")] {
        std::fs::write(dir.join(name), doc).unwrap();
        let insts = rpp::instances(doc).unwrap();
        assert_eq!((insts.len(), insts[0].chain), (1, chain));
        let v = fails(
            &dir,
            &["rpp", "automate", name, "m1.perf.json", "--at", "0"],
            2,
            "not_on_a_track",
        );
        assert!(v["message"].as_str().unwrap().contains(chain), "{v}");
        fails(
            &dir,
            &[
                "rpp",
                "automate",
                name,
                "m1.perf.json",
                "--at",
                "0",
                "--live",
            ],
            2,
            "not_on_a_track",
        );
        assert_eq!(&std::fs::read_to_string(dir.join(name)).unwrap(), doc);
    }
    let mut left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        ["input.rpp", "m1.perf.json", "take.rpp"],
        "nothing written"
    );
}
