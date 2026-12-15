//! Lane DOG (2026-12-15): the round trip a musician's agent walks, run as a user runs it: the built `enth` binary, one
//! process per step, in the project's folder with relative paths, each step's arguments taken only from what the
//! earlier steps printed or wrote (docs/reaper-round-trip.md). REAPER's part is its own output: a song-like project
//! REAPER 7.82 saved (`tests/data/reaper-7.82-song.rpp`, the `song-roundtrip` scenario's: a bass with no items fed by a
//! MIDI send, two automated macros and effects after it; a `glottis` lead) and the export action's captures of both
//! instances over 1.5-6 s; its renders are a stand-in (the scenario has REAPER's own). Unix only: the stand-in is `sh`.
#![cfg(unix)]
#![allow(
    clippy::disallowed_methods,
    reason = "tests run the binary and read scratch files"
)]

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::Scratch;
use insta_cmd::get_cargo_bin;
use serde_json::{Value, json};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// One `enth` call in `dir`, as typed: its exit code and its JSON.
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

/// [`enth`] that must succeed.
fn ok(dir: &Path, args: &[&str]) -> Value {
    let (code, v) = enth(dir, args);
    assert_eq!(code, 0, "{args:?}: {v}");
    v
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("not a string: {v}"))
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// The instance `rpp list` gives for an FX GUID.
fn instance<'a>(list: &'a Value, guid: &str) -> &'a Value {
    list["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["fx_guid"] == guid)
        .unwrap_or_else(|| panic!("no instance {guid} in {list}"))
}

/// What the export action runs after a capture: `enth perf from-reaper` into the exchange folder, named by the GUID.
fn perf_from_reaper(dir: &Path, capture: &str) -> (Value, String) {
    let base = capture.trim_end_matches(".capture.json");
    let receipt = format!("{base}.receipt.json");
    ok(
        dir,
        &[
            "perf",
            "from-reaper",
            capture,
            "--out",
            &format!("{base}.perf.json"),
            "--receipt",
            &receipt,
        ],
    );
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join(&receipt)).unwrap()).unwrap();
    (v, receipt)
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the round trip in the order a user walks it"
)]
fn the_round_trip_runs_on_what_each_step_prints() {
    let sc = Scratch::new("round-trip");
    let song = PathBuf::from(sc.path("song"));
    std::fs::create_dir_all(song.join("enth-exchange")).unwrap();
    std::fs::copy(data("reaper-7.82-song.rpp"), song.join("song.rpp")).unwrap();
    let bass_capture = "enth-exchange/2c06ea1e-404b-c1d3-54a6-b8951eeee1ae.capture.json";
    let lead_capture = "enth-exchange/9b09be89-bd7d-8710-6e23-f7eca5cccbae.capture.json";
    std::fs::copy(
        data("reaper-7.82-song-bass.capture.json"),
        song.join(bass_capture),
    )
    .unwrap();
    std::fs::copy(
        data("reaper-7.82-song-lead.capture.json"),
        song.join(lead_capture),
    )
    .unwrap();

    // 1. The capture, as the action finishes it; the instance as the project lists it.
    let (receipt, receipt_file) = perf_from_reaper(&song, bass_capture);
    let perf_file = s(&receipt["out"]).to_owned();
    let guid = s(&receipt["instance"]["fx_guid"]).to_owned();
    let list = ok(&song, &["rpp", "list", "song.rpp"]);
    let bass = instance(&list, &guid);
    let fp = s(&bass["fingerprint"]).to_owned();
    assert_eq!(receipt["fingerprints"]["patch"], fp.as_str());
    assert_eq!(bass["host_driven"], json!(["macro1", "macro2"]));
    assert_eq!(f(&receipt["lead_in_s"]), 1.0);

    // 2. The patch with its fingerprint, the passage offline, two candidates.
    let ex = ok(
        &song,
        &[
            "rpp",
            "export",
            "song.rpp",
            "--fx",
            &guid,
            "--out",
            "bass.patch.json",
        ],
    );
    assert_eq!(ex["fingerprint"], fp.as_str());
    let r = ok(
        &song,
        &[
            "render",
            "bass.patch.json",
            "--perf",
            &perf_file,
            "--out",
            "passage.wav",
        ],
    );
    assert_eq!(f(&r["dur_s"]), f(&receipt["window"]["dur_s"]));
    ok(
        &song,
        &[
            "apply",
            "bass.patch.json",
            "--set",
            "filter1.drive=2dB",
            "--set",
            "master.level=-4dB",
            "--out",
            "edge.patch.json",
        ],
    );
    ok(
        &song,
        &[
            "apply",
            "bass.patch.json",
            "--set",
            "master.level=0dB",
            "--out",
            "loud.patch.json",
        ],
    );

    // 3. Heard in the song: the receipt gives the instance, the passage and the lead-in. The stand-in "renders" the
    // edge candidate over the performance, so the edge is what the song holds.
    ok(
        &song,
        &[
            "render",
            "edge.patch.json",
            "--perf",
            &perf_file,
            "--out",
            "song-mix.wav",
        ],
    );
    let wav = song.join("song-mix.wav");
    let stand_in = format!(
        r#"d=$(sed -n 's/^ *RENDER_FILE "\(.*\)"\r*$/\1/p' {{project}}) && cp '{}' "$d/render.wav""#,
        wav.display()
    );
    let au = ok(
        &song,
        &[
            "rpp",
            "audition",
            "song.rpp",
            "edge.patch.json",
            "loud.patch.json",
            "--labels",
            "edge,loud",
            "--sources",
            "mix",
            "--performance",
            &receipt_file,
            "--reaper-command",
            &stand_in,
            "--out",
            "clips",
        ],
    );
    assert_eq!(au["instance"]["fx_guid"], guid.as_str());
    assert_eq!(au["span"], receipt["span"]);
    assert_eq!(au["clips"].as_array().unwrap().len(), 3);
    // Where the performance's time 0 sits in every render, from two printed fields.
    let offset = f(&receipt["window"]["start_s"]) - f(&au["window"]["start_s"]);
    assert_eq!(offset, 0.0);
    assert!(
        au["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| s(n).contains("is 0 s into every render")),
        "{au}"
    );
    let target = s(&au["clips"][0]["render"]).to_owned();

    // 4. Judged and ranked against the song, over windows taken from the performance's notes.
    let perf: Value =
        serde_json::from_slice(&std::fs::read(song.join(&perf_file)).unwrap()).unwrap();
    let notes = perf["notes"].as_array().unwrap();
    let lead_in = f(&receipt["lead_in_s"]);
    let spec = json!({
        "schema": "enth.phrase-spec/1", "target": target, "target_offset_s": offset, "target_signal": "mix",
        "perf": perf_file, "reference": "bass.patch.json",
        "windows": [
            {"name": "held", "start_s": lead_in, "end_s": f(&notes[0]["off_s"])},
            {"name": "g2-a2", "start_s": f(&notes[1]["on_s"]), "end_s": f(&notes[2]["off_s"])},
            {"name": "low-end", "start_s": lead_in, "end_s": f(&perf["dur_s"]), "role": "protect",
             "focus": {"kind": "band", "band": [30, 120]}}
        ]
    });
    std::fs::write(song.join("phrase.json"), spec.to_string()).unwrap();
    let j = ok(
        &song,
        &[
            "phrase",
            "judge",
            "edge.patch.json",
            "--spec",
            "phrase.json",
        ],
    );
    assert_eq!(j["overall"]["verdict"], "ok", "{j}");
    assert!(f(&j["overall"]["score"]) < f(&j["reference_score"]["score"]));
    let rank = ok(
        &song,
        &[
            "phrase",
            "rank",
            "loud.patch.json",
            "edge.patch.json",
            "--spec",
            "phrase.json",
        ],
    );
    assert!(s(&rank["ranking"][0]["patch"]).ends_with("edge.patch.json"));
    assert_ne!(rank["ranking"][1]["overall"]["verdict"], "ok", "{rank}");

    // 5. Nothing changed: the clips stand.
    let c = ok(
        &song,
        &["rpp", "check", "clips", "--performance", &receipt_file],
    );
    assert_eq!(c["all_fresh"], true, "{c}");

    // 6. The musician's last change: one point of the Edge curve, 0.7 to 0.55 at 4 s, saved and captured again
    // (REAPER writes the point into the project and reads it back into the capture).
    let rpp = std::fs::read_to_string(song.join("song.rpp")).unwrap();
    assert_eq!(rpp.matches("PT 4 0.7 0\r\n").count(), 1);
    std::fs::write(
        song.join("song.rpp"),
        rpp.replace("PT 4 0.7 0\r\n", "PT 4 0.55 0\r\n"),
    )
    .unwrap();
    let mut cap: Value =
        serde_json::from_slice(&std::fs::read(song.join(bass_capture)).unwrap()).unwrap();
    let point = cap["envelopes"][0]["points"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|p| p["t"] == 4)
        .unwrap();
    point["v"] = json!(0.55);
    std::fs::write(song.join(bass_capture), cap.to_string()).unwrap();
    let (receipt2, _) = perf_from_reaper(&song, bass_capture);
    assert_eq!(receipt2["fingerprints"]["patch"], fp.as_str());
    assert_ne!(
        receipt2["fingerprints"]["perf"],
        receipt["fingerprints"]["perf"]
    );
    let list2 = ok(&song, &["rpp", "list", "song.rpp"]);
    assert_eq!(instance(&list2, &guid)["fingerprint"], fp.as_str());
    let c = ok(
        &song,
        &["rpp", "check", "clips", "--performance", &receipt_file],
    );
    assert_eq!(c["stale"], 3, "{c}");
    assert!(
        c["clips"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["why"] == json!(["performance_changed"]))
    );

    // 7. Kept: the edge to a copy, with the export's fingerprint; then the lead, the short way, on that copy.
    let ap = ok(
        &song,
        &[
            "rpp",
            "apply",
            "song.rpp",
            "edge.patch.json",
            "--fx",
            &guid,
            "--fingerprint",
            &fp,
        ],
    );
    assert_eq!(ap["verified"], true);
    let copy = s(&ap["out"]).to_owned();
    let (lreceipt, _) = perf_from_reaper(&song, lead_capture);
    let lguid = s(&lreceipt["instance"]["fx_guid"]).to_owned();
    let lex = ok(
        &song,
        &[
            "rpp",
            "export",
            &copy,
            "--fx",
            &lguid,
            "--out",
            "lead.patch.json",
        ],
    );
    assert_eq!(lex["fingerprint"], lreceipt["fingerprints"]["patch"]);
    ok(
        &song,
        &[
            "render",
            "lead.patch.json",
            "--perf",
            s(&lreceipt["out"]),
            "--out",
            "lead.wav",
        ],
    );
    ok(
        &song,
        &[
            "apply",
            "lead.patch.json",
            "--set",
            "glottis1.rd=0.6",
            "--out",
            "pressed.patch.json",
        ],
    );
    let lap = ok(
        &song,
        &[
            "rpp",
            "apply",
            &copy,
            "pressed.patch.json",
            "--fx",
            &lguid,
            "--fingerprint",
            s(&lex["fingerprint"]),
            "--out",
            "song.both.rpp",
        ],
    );
    let both = ok(&song, &["rpp", "list", "song.both.rpp"]);
    assert_eq!(instance(&both, &guid)["fingerprint"], ap["fingerprint"]);
    assert_eq!(instance(&both, &lguid)["fingerprint"], lap["fingerprint"]);
    // The musician's change and everything but the two states are as they were.
    let before = std::fs::read_to_string(song.join("song.rpp")).unwrap();
    let after = std::fs::read_to_string(song.join("song.both.rpp")).unwrap();
    assert!(after.contains("PT 4 0.55 0\r\n"));
    let (b, a): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
    let state = |l: &str| {
        let t = l.trim();
        !t.is_empty()
            && t.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))
    };
    let only = |x: &[&str], y: &[&str]| -> Vec<String> {
        let mut rest: Vec<&str> = y.to_vec();
        x.iter()
            .filter(|l| match rest.iter().position(|r| r == *l) {
                Some(i) => {
                    rest.swap_remove(i);
                    false
                }
                None => true,
            })
            .map(|l| (*l).to_owned())
            .collect()
    };
    let (gone, new) = (only(&b, &a), only(&a, &b));
    assert!(!gone.is_empty() && !new.is_empty());
    assert!(
        gone.iter().chain(&new).all(|l| state(l)),
        "lines besides the instances' state changed: {:?}",
        gone.iter()
            .chain(&new)
            .filter(|l| !state(l))
            .collect::<Vec<_>>()
    );
}
