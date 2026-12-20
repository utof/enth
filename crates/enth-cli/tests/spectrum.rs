//! The hidden `spectrum` kind in the CLI (lane SPC, 2026-12-14): not listed, but usable by its key and address in
//! every command: `apply` (`add`, `set`, `route`), `get`, `render`, `audition` and `explain`, with a spectrum set and
//! read back as one list of levels (`spectrum1.a`, `spectrum1.b`; `enth_patch::spectra`).
#![allow(clippy::disallowed_methods, reason = "tests read the files they write")]

mod common;

use common::{Scratch, json, round_trip, round_trip_keeping, run};
use enth_cli::schema::{AUDITION_EXACT, AuditionOut, ExplainOut, GetOut, Reading, RenderOut};

const CHOIR_A: &str = "0 -6 0 off -12";
const CHOIR_B: &str = "0 -6 off 0 -12";

/// `init` with its saw silenced and a spectrum oscillator holding the choir case, its morph on an MSEG ramp.
fn choir(s: &Scratch) -> String {
    let p = s.new_patch("init", "choir.patch.json");
    let ops = format!(
        r#"[
        {{"set": "osc1.level", "to": "0%"}},
        {{"add": "spectrum", "id": "spectrum1"}},
        {{"set": "spectrum1.a", "to": "{CHOIR_A}"}},
        {{"set": "spectrum1.b", "to": [0, -6, "off", 0, -12]}},
        {{"add": "mseg", "id": "mseg1", "params": {{"mode": "one_shot", "sync": false, "length": "2000ms", "points": 2, "time1": 0, "level1": 0, "time2": 100, "level2": 100}}}},
        {{"route": "mseg1 -> spectrum1.morph", "depth": "100%"}}
    ]"#
    );
    let o = run(&["apply", &p, "--ops", &ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    p
}

fn text(out: &GetOut, key: &str) -> String {
    match out.values.get(key) {
        Some(Reading::Text(t)) => t.clone(),
        other => panic!("{key}: {other:?}"),
    }
}

#[test]
fn a_spectrum_is_set_and_read_back_as_one_list() {
    let s = Scratch::new("spectrum_lists");
    let p = choir(&s);
    let out: GetOut = round_trip(&run(&[
        "get",
        &p,
        "spectrum1.a",
        "spectrum1.b",
        "spectrum1.b4",
    ]));
    assert_eq!(text(&out, "spectrum1.a"), CHOIR_A);
    assert_eq!(text(&out, "spectrum1.b"), CHOIR_B);
    assert_eq!(text(&out, "spectrum1.b4"), "0dB");
    // The --set sugar takes a list with spaces (commas split the pairs there); a list says the whole spectrum.
    let o = run(&[
        "apply",
        &p,
        "--set",
        "spectrum1.a=0 -3 -6.5,spectrum1.morph=25%",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(
        json(&o)["applied"].as_array().unwrap().len(),
        25,
        "24 levels and the morph"
    );
    let out: GetOut = round_trip(&run(&["get", &p, "spectrum1.a", "spectrum1.morph"]));
    assert_eq!(text(&out, "spectrum1.a"), "0 -3 -6.5");
    assert_eq!(text(&out, "spectrum1.morph"), "25%");
    // A bad entry names itself, and nothing is written.
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"set": "spectrum1.b", "to": "0 -6 loud"}]"#,
    ]);
    assert_ne!(o.code, 0);
    let e = json(&o);
    assert_eq!(e["error"], "bad_value", "{e}");
    assert!(e["path"].as_str().unwrap().contains("to[2]"), "{e}");
    let o = run(&[
        "apply",
        &p,
        "--ops",
        &format!(
            r#"[{{"set": "spectrum1.b", "to": "{}"}}]"#,
            vec!["0"; 25].join(" ")
        ),
    ]);
    assert_eq!(json(&o)["error"], "bad_op");
    let out: GetOut = round_trip(&run(&["get", &p, "spectrum1.b"]));
    assert_eq!(text(&out, "spectrum1.b"), CHOIR_B);
}

#[test]
fn the_hidden_kind_renders_auditions_and_explains() {
    let s = Scratch::new("spectrum_render");
    let p = choir(&s);
    let wav = s.path("choir.wav");
    let o = run(&[
        "render", &p, "--note", "A3", "--hold", "2s", "--dur", "2.5s", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    // Not silence: the spectrum oscillator is the only source (osc 1 is at 0 %), so a render that
    // left it out would read -150 dBFS.
    let r: RenderOut = round_trip(&o);
    assert!(r.peak_dbfs > -60.0, "silent: {} dBFS", r.peak_dbfs);
    let dir = s.path("clips");
    let o = run(&[
        "audition", &p, "--note", "A3", "--hold", "2s", "--dur", "2.5s", "--out", &dir,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(out.clips.len(), 1);
    let o = run(&[
        "explain",
        "spectrum1",
        "--patch",
        &p,
        "--note",
        "A3",
        "--hold",
        "0.5s",
        "--dur",
        "0.8s",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: ExplainOut = round_trip(&o);
    assert_eq!(out.kind, "spectrum");
    for want in [
        "Its two spectra",
        &format!("A: {CHOIR_A}"),
        &format!("B: {CHOIR_B}"),
        "4 of 24 harmonics on",
        "morph is 0%",
    ] {
        assert!(out.text.contains(want), "{want:?} in {}", out.text);
    }
}
