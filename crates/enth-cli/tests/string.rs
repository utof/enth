//! The hidden `string` voice effect in the CLI (lane STR, 2026-12-15): not listed, but usable by its key and address in
//! every command (`params`, `apply` with `add`, `set` and `route`, `get`, `render`, `audition`).
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, round_trip, round_trip_keeping, run};
use enth_cli::schema::{AUDITION_EXACT, AuditionOut, GetOut, ParamsOut, Reading};

fn text(out: &GetOut, key: &str) -> String {
    match out.values.get(key) {
        Some(Reading::Text(t)) => t.clone(),
        Some(other) => format!("{other:?}"),
        None => panic!("{key} missing"),
    }
}

#[test]
fn the_hidden_string_kind_works_by_key() {
    let params: ParamsOut = round_trip(&run(&["params", "string"]));
    assert_eq!(params.kind, "string");
    assert_eq!(params.section.as_deref(), Some("voice_fx"));
    assert_eq!(params.params.len(), 10);
    let s = Scratch::new("string_ops");
    let p = s.new_patch("init", "pluck.patch.json");
    let ops = r#"[
        {"set": "osc1.level", "to": "0%"},
        {"add": "noise", "id": "noise1"},
        {"add": "string", "id": "string1", "params": {"strike": "4ms", "decay": "2.5s", "position": "13%"}},
        {"set": "string1.stiffness", "to": "40%"},
        {"set": "string1.excite", "to": "6kHz"},
        {"add": "lfo", "id": "lfo1"}, {"route": "lfo1 -> string1.semi", "depth": "1%"}
    ]"#;
    let o = run(&["apply", &p, "--ops", ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&[
        "get",
        &p,
        "string1.strike",
        "string1.decay",
        "string1.position",
        "string1.stiffness",
        "string1.excite",
        "string1.gain",
    ]));
    assert_eq!(text(&out, "string1.strike"), "4ms");
    assert_eq!(text(&out, "string1.decay"), "2.5s");
    assert_eq!(text(&out, "string1.position"), "13%");
    assert_eq!(text(&out, "string1.stiffness"), "40%");
    assert_eq!(text(&out, "string1.excite"), "6kHz");
    assert_eq!(text(&out, "string1.gain"), "-10dB");
    let o = run(&["apply", &p, "--set", "string1.damping=60%"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&["get", &p, "string1.damping"]));
    assert_eq!(text(&out, "string1.damping"), "60%");
    // Renders and auditions by key.
    let wav = s.path("pluck.wav");
    let o = run(&[
        "render", &p, "--note", "A2", "--hold", "1", "--dur", "1.5", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert!(std::fs::metadata(&wav).expect("a WAV").len() > 100_000);
    let clips = s.path("clips");
    let o = run(&[
        "audition", &p, "--note", "E3", "--hold", "1s", "--dur", "1.5s", "--out", &clips,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let a: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(a.clips.len(), 1);
    // A near miss of the hidden key suggests nothing of it.
    let unknown = run(&["params", "strng"]);
    assert_ne!(unknown.code, 0);
    assert!(!unknown.stdout.contains("\"string\""), "{}", unknown.stdout);
}
