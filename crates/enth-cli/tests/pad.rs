//! The hidden `pad` kind in the CLI (lane PAD, 2026-12-15): not listed, but usable by its key and address in every
//! command: `apply` (`add`, `set`, `route`), `get`, `render`, `audition` (with `--side`) and `explain`; its profiles
//! set and read back as `spectrum`'s lists (`pad1.a`, `pad1.b`), and filled from a sound by
//! `enth spectrum FILE@START --into pad1.a`.
#![allow(clippy::disallowed_methods, reason = "tests read the files they write")]

mod common;

use common::{Scratch, json, round_trip, round_trip_keeping, run};
use enth_cli::schema::{AUDITION_EXACT, AuditionOut, ExplainOut, GetOut, Reading, RenderOut};

const CHOIR_A: &str = "0 -6 0 off -12";
const CHOIR_B: &str = "0 -6 off 0 -12";

/// `init` with its saw replaced by a pad holding the choir case, its morph on an MSEG ramp.
fn choir(s: &Scratch) -> String {
    let p = s.new_patch("init", "choir.patch.json");
    let ops = format!(
        r#"[
        {{"remove": "osc1"}},
        {{"add": "pad", "id": "pad1", "params": {{"width": "30ct", "spread": "80%"}}}},
        {{"set": "pad1.a", "to": "{CHOIR_A}"}},
        {{"set": "pad1.b", "to": [0, -6, "off", 0, -12]}},
        {{"add": "mseg", "id": "mseg1", "params": {{"mode": "one_shot", "sync": false, "length": "2000ms", "points": 2, "time1": 0, "level1": 0, "time2": 100, "level2": 100}}}},
        {{"route": "mseg1 -> pad1.morph", "depth": "100%"}}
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
fn a_profile_is_set_and_read_back_as_one_list() {
    let s = Scratch::new("pad_lists");
    let p = choir(&s);
    let out: GetOut = round_trip(&run(&[
        "get",
        &p,
        "pad1.a",
        "pad1.b",
        "pad1.b4",
        "pad1.width",
        "pad1.spread",
    ]));
    assert_eq!(text(&out, "pad1.a"), CHOIR_A);
    assert_eq!(text(&out, "pad1.b"), CHOIR_B);
    assert_eq!(text(&out, "pad1.b4"), "0dB");
    assert_eq!(text(&out, "pad1.width"), "+30ct");
    assert_eq!(text(&out, "pad1.spread"), "80%");
    let o = run(&[
        "apply",
        &p,
        "--set",
        "pad1.a=0 -3 -6.5,pad1.width_scale=0.5,pad1.seed=7",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&["get", &p, "pad1.a", "pad1.width_scale"]));
    assert_eq!(text(&out, "pad1.a"), "0 -3 -6.5");
    assert_eq!(text(&out, "pad1.width_scale"), "0.5");
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"set": "pad1.b", "to": "0 -6 loud"}]"#,
    ]);
    assert_eq!(json(&o)["error"], "bad_value");
}

#[test]
fn the_hidden_kind_renders_auditions_with_its_side_and_explains() {
    let s = Scratch::new("pad_render");
    let p = choir(&s);
    let wav = s.path("choir.wav");
    let o = run(&[
        "render", &p, "--note", "A3", "--hold", "2s", "--dur", "2.5s", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    // Not silence: the pad is the only source (osc 1 is removed), so a render that
    // left it out would read -150 dBFS.
    let r: RenderOut = round_trip(&o);
    assert!(r.peak_dbfs > -60.0, "silent: {} dBFS", r.peak_dbfs);
    let dir = s.path("clips");
    let o = run(&[
        "audition", &p, "--note", "A3", "--hold", "2s", "--dur", "2.5s", "--side", "--out", &dir,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(out.clips.len(), 1, "one source, one clip");
    let o = run(&[
        "explain", "pad1", "--patch", &p, "--note", "A3", "--hold", "0.5s", "--dur", "0.8s",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: ExplainOut = round_trip(&o);
    assert_eq!(out.kind, "pad");
    for want in [
        "Its two profiles",
        &format!("A: {CHOIR_A}"),
        &format!("B: {CHOIR_B}"),
        "4 of 24 harmonics on",
        "a band +30ct wide",
        "spread 80%",
    ] {
        assert!(out.text.contains(want), "{want:?} in {}", out.text);
    }
}

/// A sound's harmonics go straight into a pad: `enth spectrum FILE@START --into pad1.a`, then the op it prints.
#[test]
fn a_snapshot_goes_into_a_pad_profile() {
    let s = Scratch::new("pad_snapshot");
    // The source: a plain `spectrum` holding three harmonics, rendered.
    let src = s.new_patch("init", "src.patch.json");
    let o = run(&[
        "apply",
        &src,
        "--ops",
        r#"[{"remove": "osc1"}, {"add": "spectrum", "id": "spectrum1"}, {"set": "spectrum1.a", "to": "0 -6 0"}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let wav = s.path("src.wav");
    let o = run(&[
        "render", &src, "--note", "A3", "--hold", "1", "--dur", "1.2", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&["spectrum", &format!("{wav}@0.4"), "--into", "pad1.a"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    assert_eq!(v["list"], "0 -6 0");
    assert_eq!(v["op"]["set"], "pad1.a");
    let hint = v["hint"].as_str().unwrap();
    assert!(hint.contains(r#"{"add": "pad", "id": "pad1"}"#), "{hint}");
    // The op it prints applies to a patch with a pad.
    let p = s.new_patch("init", "pad.patch.json");
    let op = serde_json::json!([{"add": "pad", "id": "pad1"}, v["op"].clone()]).to_string();
    let o = run(&["apply", &p, "--ops", &op]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&["get", &p, "pad1.a"]));
    assert_eq!(text(&out, "pad1.a"), "0 -6 0");
}
