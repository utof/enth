//! The hidden `tract` voice effect in the CLI (lane V3F, 2026-12-20; docs/dsp/tract.md): not listed, but usable by its
//! key and address in every command (`params`, `apply` with `add`, `set` and `route`, `get`, `render`, `audition`), so
//! a listener can try it. A render is reproducible, and the consonant and the breath change it.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, round_trip, round_trip_keeping, run};
use enth_cli::schema::{AUDITION_EXACT, AuditionOut, GetOut, ParamsOut, Reading};
use enth_patch::ModuleKind;

fn text(out: &GetOut, key: &str) -> String {
    match out.values.get(key) {
        Some(Reading::Text(t)) => t.clone(),
        Some(other) => format!("{other:?}"),
        None => panic!("{key} missing"),
    }
}

/// The catalogue's text for `key` at `value`, as `get` prints it.
fn shown(key: &str, value: f32) -> String {
    ModuleKind::Tract
        .param(key)
        .unwrap_or_else(|| panic!("tract has no {key}"))
        .display(value)
        .to_string()
}

#[test]
fn the_hidden_tract_kind_works_by_key() {
    let params: ParamsOut = round_trip(&run(&["params", "tract"]));
    assert_eq!(params.kind, "tract");
    assert_eq!(params.section.as_deref(), Some("voice_fx"));
    let keys: Vec<&str> = params.params.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "f1",
            "f2",
            "f3",
            "f4",
            "bw1",
            "bw2",
            "bw3",
            "bw4",
            "shift",
            "voice",
            "breath",
            "breath_width",
            "breath_level1",
            "breath_level2",
            "breath_level3",
            "breath_level4",
            "consonant",
            "cons1_freq",
            "cons1_width",
            "cons1_level",
            "cons2_freq",
            "cons2_width",
            "cons2_level",
            "mix"
        ]
    );
    // The name an agent may ask for.
    let named: ParamsOut = round_trip(&run(&["params", "vocal_tract"]));
    assert_eq!(named.kind, "tract");
    // A near miss of a hidden key suggests nothing of it.
    let unknown = run(&["params", "trakt"]);
    assert_ne!(unknown.code, 0);
    assert!(!unknown.stdout.contains("\"tract\""), "{}", unknown.stdout);

    let s = Scratch::new("tract_ops");
    let plain = s.new_patch("init", "plain.patch.json");
    let o = run(&[
        "apply",
        &plain,
        "--ops",
        r#"[
            {"add": "tract", "params": {"f1": "260Hz", "f2": "2.07kHz", "f3": "3.02kHz", "bw1": "60Hz"}},
            {"set": "tract1.f4", "to": "3.5kHz"},
            {"set": "tract1.breath_width", "to": "3"},
            {"set": "tract1.breath_level1", "to": "-12dB"},
            {"set": "tract1.cons2_level", "to": "-6dB"}
        ]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&[
        "get",
        &plain,
        "tract1.f1",
        "tract1.f4",
        "tract1.bw1",
        "tract1.breath_width",
        "tract1.breath_level1",
        "tract1.cons2_level",
        "tract1.mix",
    ]));
    assert_eq!(text(&out, "tract1.f1"), shown("f1", 260.0));
    assert_eq!(text(&out, "tract1.f4"), shown("f4", 3_500.0));
    assert_eq!(text(&out, "tract1.bw1"), shown("bw1", 60.0));
    assert_eq!(
        text(&out, "tract1.breath_width"),
        shown("breath_width", 3.0)
    );
    assert_eq!(
        text(&out, "tract1.breath_level1"),
        shown("breath_level1", -12.0)
    );
    assert_eq!(text(&out, "tract1.cons2_level"), shown("cons2_level", -6.0));
    assert_eq!(text(&out, "tract1.mix"), shown("mix", 100.0));

    // The same patch with a breath and a consonant from an MSEG, as the comparison kit drives them.
    let noisy = s.path("noisy.patch.json");
    std::fs::copy(&plain, &noisy).unwrap();
    let o = run(&[
        "apply",
        &noisy,
        "--ops",
        r#"[
            {"add": "mseg", "id": "mseg1"},
            {"route": "mseg1 -> tract1.breath", "depth": "60%"},
            {"route": "mseg1 -> tract1.consonant", "depth": "20%"}
        ]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);

    let (a, b, again) = (s.path("a.wav"), s.path("b.wav"), s.path("again.wav"));
    for (p, w) in [(&plain, &a), (&noisy, &b), (&noisy, &again)] {
        let o = run(&[
            "render", p, "--note", "C3", "--hold", "0.6", "--dur", "0.8", "--out", w,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
    }
    assert_eq!(std::fs::read(&b).unwrap(), std::fs::read(&again).unwrap());
    assert_ne!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());

    let clips = s.path("clips");
    let o = run(&[
        "audition", &plain, &noisy, "--note", "C3", "--hold", "0.6s", "--dur", "0.8s", "--out",
        &clips,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let au: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(au.clips.len(), 2);
}
