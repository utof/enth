//! The hidden `modal` voice effect in the CLI (lane RES, 2026-12-15): not listed, but usable by its key and address in
//! every command (`params`, `apply` with `add`, `set` and `route`, `get`, `render`, `audition`), and filled from a
//! sound by `enth spectrum --partials modal1`: a measured bank's lists set the resonator's modes, and the struck
//! resonator reads back as the same ratios and decays.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, round_trip, round_trip_keeping, run};
use enth_cli::schema::{
    AUDITION_EXACT, AuditionOut, GetOut, ParamsOut, Reading, SpectrumSnapshotOut,
};

/// A wine glass (the Csound manual's modal ratios), with levels and decays chosen here (lane SNP's test bank).
const RATIOS: &str = "1 2.32 4.25 6.63 9.38";
const LEVELS: &str = "0 -4 -9 -14 -20";
const DECAYS: &str = "6s 3.5s 2s 1.2s 800ms";

/// `init` with its saw silenced, white noise struck into `modal1` for 2 ms, the amplitude envelope flat (attack 0,
/// sustain 100 %) so the modes' own decays are all there is.
fn struck(s: &Scratch, name: &str) -> String {
    let p = s.new_patch("init", name);
    let ops = r#"[
        {"set": "osc1.level", "to": "0%"},
        {"add": "noise", "id": "noise1"},
        {"add": "modal", "id": "modal1", "params": {"strike": "2ms", "gain": "-24dB"}},
        {"set": "env1.attack", "to": 0}, {"set": "env1.sustain", "to": 100}
    ]"#;
    let o = run(&["apply", &p, "--ops", ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    p
}

fn text(out: &GetOut, key: &str) -> String {
    match out.values.get(key) {
        Some(Reading::Text(t)) => t.clone(),
        Some(other) => format!("{other:?}"),
        None => panic!("{key} missing"),
    }
}

fn get_text(p: &str, addr: &str) -> String {
    text(&round_trip(&run(&["get", p, addr])), addr)
}

fn numbers(list: &str) -> Vec<f64> {
    list.split_whitespace()
        .map(|e| match e.strip_suffix("ms") {
            Some(ms) => ms.parse::<f64>().unwrap() / 1000.0,
            None => match e.strip_suffix('s') {
                Some(s) => s.parse().unwrap(),
                None => e.parse().unwrap(),
            },
        })
        .collect()
}

#[test]
fn the_hidden_modal_kind_works_by_key() {
    let params: ParamsOut = round_trip(&run(&["params", "modal"]));
    assert_eq!(params.kind, "modal");
    assert_eq!(params.section.as_deref(), Some("voice_fx"));
    assert_eq!(params.params.len(), 57);
    let s = Scratch::new("modal_ops");
    let p = struck(&s, "bell.patch.json");
    let ops = format!(
        r#"[{{"set": "modal1.ratios", "to": "{RATIOS}"}}, {{"set": "modal1.levels", "to": "{LEVELS}"}},
            {{"set": "modal1.decays", "to": "{DECAYS}"}}, {{"set": "modal1.structure", "to": "20%"}},
            {{"add": "lfo", "id": "lfo1"}}, {{"route": "lfo1 -> modal1.damping", "depth": "10%"}}]"#
    );
    let o = run(&["apply", &p, "--ops", &ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&[
        "get",
        &p,
        "modal1.ratios",
        "modal1.levels",
        "modal1.decays",
        "modal1.structure",
        "modal1.strike",
        "modal1.r3",
    ]));
    assert_eq!(text(&out, "modal1.ratios"), RATIOS);
    assert_eq!(text(&out, "modal1.levels"), LEVELS);
    assert_eq!(text(&out, "modal1.decays"), DECAYS);
    assert_eq!(text(&out, "modal1.structure"), "20%");
    assert_eq!(text(&out, "modal1.strike"), "2ms");
    assert_eq!(text(&out, "modal1.r3"), "4.25");
    // A mode by its own address; the --set sugar for a list.
    let o = run(&[
        "apply",
        &p,
        "--set",
        "modal1.r3=4.3",
        "--set",
        "modal1.levels=0 -3",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(get_text(&p, "modal1.ratios"), "1 2.32 4.3 6.63 9.38");
    assert_eq!(get_text(&p, "modal1.levels"), "0 -3");
    // A near miss of the hidden key suggests nothing of it.
    let unknown = run(&["params", "modl"]);
    assert_ne!(unknown.code, 0);
    assert!(!unknown.stdout.contains("\"modal\""), "{}", unknown.stdout);
}

#[test]
fn spectrum_partials_fills_a_modal_bank_that_rings_back_the_same() {
    // A sound with known modes: lane SNP's glass, played by a `partials` bank.
    let s = Scratch::new("modal_round_trip");
    let glass = s.new_patch("init", "glass.patch.json");
    let ops = format!(
        r#"[{{"remove": "osc1"}}, {{"add": "partials", "id": "partials1", "params": {{"phase_mode": "reset"}}}},
            {{"set": "env1.attack", "to": 0}}, {{"set": "env1.sustain", "to": 100}},
            {{"set": "partials1.ratios", "to": "{RATIOS}"}}, {{"set": "partials1.levels", "to": "{LEVELS}"}},
            {{"set": "partials1.decays", "to": "{DECAYS}"}}]"#
    );
    let o = run(&["apply", &glass, "--ops", &ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let wav = s.path("glass.wav");
    let o = run(&[
        "render", &glass, "--note", "C4", "--hold", "2", "--dur", "2", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    // Read into `modal1`: the ops and the hint name it, and the hint adds a `modal`.
    let out: SpectrumSnapshotOut = round_trip(&run(&[
        "spectrum",
        &format!("{wav}@0"),
        "--partials",
        "modal1",
        "--decay-at",
        "0.5",
    ]));
    let b = out.partials.expect("a bank");
    assert_eq!(b.into, "modal1");
    assert_eq!(b.set[0], format!("modal1.ratios={RATIOS}"));
    assert!(
        out.hint.contains(r#"{"add": "modal", "id": "modal1"}"#),
        "{}",
        out.hint
    );
    // The --set strings fill a struck resonator as they read.
    let bell = struck(&s, "bell.patch.json");
    let mut args = vec!["apply".to_owned(), bell.clone()];
    for set in &b.set {
        args.push("--set".to_owned());
        args.push(set.clone());
    }
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let o = run(&a);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(get_text(&bell, "modal1.ratios"), RATIOS);
    assert_eq!(get_text(&bell, "modal1.levels"), LEVELS);
    // Struck, the resonator reads back as the glass: the same ratios and decays. Its levels are the glass's coloured
    // by the strike's spectrum (2 ms of noise), so they are printed, not compared.
    for note in ["C4", "G5"] {
        let wav = s.path(&format!("bell-{note}.wav"));
        let o = run(&[
            "render", &bell, "--note", note, "--hold", "2", "--dur", "2", "--out", &wav,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let out: SpectrumSnapshotOut = round_trip(&run(&[
            "spectrum",
            &format!("{wav}@0.01"),
            "--partials",
            "modal1",
            "--decay-at",
            "0.51",
        ]));
        let back = out.partials.expect("a bank");
        println!(
            "{note}: ratios {}, levels {} (set {LEVELS}), decays {}",
            back.ratios,
            back.levels,
            back.decays.as_deref().unwrap_or("-")
        );
        assert_eq!(back.ratios, RATIOS, "{note}");
        let d = numbers(back.decays.as_deref().expect("decays"));
        assert_eq!(d.len(), numbers(DECAYS).len(), "{note}: a decay per mode");
        for (got, want) in d.iter().zip(&numbers(DECAYS)) {
            assert!((got / want - 1.0).abs() < 0.01, "{note}: {got} vs {want}");
        }
    }
}

#[test]
fn the_hidden_kind_renders_and_auditions() {
    let s = Scratch::new("modal_render");
    let p = struck(&s, "bell.patch.json");
    let wav = s.path("bell.wav");
    let o = run(&[
        "render", &p, "--note", "G4", "--hold", "1s", "--dur", "1.3s", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let dir = s.path("clips");
    let o = run(&[
        "audition", &p, "--note", "C3", "--hold", "1s", "--dur", "1.3s", "--out", &dir,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(out.clips.len(), 1);
}
