//! The hidden `harmonics` module from the CLI (lane MRF, 2026-12-20; written, NOT RUN in the lane: its VERIFY.md
//! lists it): not listed, but usable by its key and address: its four lists (`harmonics1.a`, `.b`, `.detunes`,
//! `.decays`; `enth_patch::harmonic_lists`) through `apply`, `--set` and `get`, a harmonic by its own address, and a
//! render read back with `enth spectrum` at morph 0 % (spectrum A) and 100 % (spectrum B).
#![allow(clippy::disallowed_methods, reason = "tests read the files they write")]

mod common;

use common::{Scratch, json, round_trip, run};
use enth_cli::schema::{GetOut, Reading, SpectrumSnapshotOut};

const CHOIR_A: &str = "0 -6 0";
const CHOIR_B: &str = "0 -6 off 0";

/// `init` with its saw replaced by a `harmonics` module holding the choir case (harmonic 3 in A, harmonic 4 in B),
/// the amplitude envelope flat (attack 0, sustain 100 %), phases reset.
fn choir(s: &Scratch, name: &str) -> String {
    let p = s.new_patch("init", name);
    let ops = format!(
        r#"[
        {{"remove": "osc1"}},
        {{"add": "harmonics", "id": "harmonics1", "params": {{"phase_mode": "reset"}}}},
        {{"set": "env1.attack", "to": 0}}, {{"set": "env1.sustain", "to": 100}},
        {{"set": "harmonics1.a", "to": "{CHOIR_A}"}},
        {{"set": "harmonics1.b", "to": [0, -6, "off", 0]}}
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

fn get(p: &str, keys: &[&str]) -> GetOut {
    let mut args = vec!["get", p];
    args.extend_from_slice(keys);
    round_trip(&run(&args))
}

#[test]
fn the_lists_set_get_and_edit() {
    let s = Scratch::new("harmonics_lists");
    let p = choir(&s, "choir.patch.json");
    let out = get(
        &p,
        &[
            "harmonics1.a",
            "harmonics1.b",
            "harmonics1.detunes",
            "harmonics1.decays",
            "harmonics1.b4",
        ],
    );
    assert_eq!(text(&out, "harmonics1.a"), CHOIR_A);
    assert_eq!(text(&out, "harmonics1.b"), CHOIR_B);
    assert_eq!(text(&out, "harmonics1.detunes"), "0");
    assert_eq!(text(&out, "harmonics1.decays"), "hold");
    assert_eq!(text(&out, "harmonics1.b4"), "0dB");
    // The --set sugar takes a list with spaces (commas split the pairs there); a list says all 12 harmonics.
    let o = run(&[
        "apply",
        &p,
        "--set",
        "harmonics1.detunes=0 3 -4,harmonics1.morph=25%",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(
        json(&o)["applied"].as_array().unwrap().len(),
        13,
        "12 detunes and the morph"
    );
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"set": "harmonics1.decays", "to": ["hold", "2s", 800]}, {"set": "harmonics1.t5", "to": "+5ct"}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out = get(
        &p,
        &[
            "harmonics1.detunes",
            "harmonics1.decays",
            "harmonics1.morph",
        ],
    );
    assert_eq!(text(&out, "harmonics1.detunes"), "0 3 -4 0 5");
    assert_eq!(text(&out, "harmonics1.decays"), "hold 2s 800ms");
    assert_eq!(text(&out, "harmonics1.morph"), "25%");
    // A bad entry names itself, and nothing is written.
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"set": "harmonics1.b", "to": "0 -6 loud"}]"#,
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
            r#"[{{"set": "harmonics1.a", "to": "{}"}}]"#,
            vec!["0"; 13].join(" ")
        ),
    ]);
    assert_eq!(json(&o)["error"], "bad_op");
    let o = run(&["apply", &p, "--set", "harmonics1.detunes=0 60"]);
    assert_ne!(o.code, 0);
    assert!(o.stdout.contains("out_of_range"), "{}", o.stdout);
    let out = get(&p, &["harmonics1.a", "harmonics1.b"]);
    assert_eq!(text(&out, "harmonics1.a"), CHOIR_A);
    assert_eq!(text(&out, "harmonics1.b"), CHOIR_B);
}

#[test]
fn a_render_reads_back_as_spectrum_a_and_then_b() {
    // At morph 0 % the render's harmonics are A's (harmonic 4 off), at 100 % B's (harmonic 3 off), within 0.3 dB.
    let s = Scratch::new("harmonics_render");
    let p = choir(&s, "choir.patch.json");
    for (morph, want) in [
        ("0%", [0.0, -6.0, 0.0, f64::NAN]),
        ("100%", [0.0, -6.0, f64::NAN, 0.0]),
    ] {
        let o = run(&["apply", &p, "--set", &format!("harmonics1.morph={morph}")]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let wav = s.path(&format!("choir-{morph}.wav").replace('%', ""));
        let o = run(&[
            "render", &p, "--note", "A3", "--hold", "1s", "--dur", "1s", "--out", &wav,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let out: SpectrumSnapshotOut =
            round_trip(&run(&["spectrum", &format!("{wav}@0.4"), "--note", "A3"]));
        for (k, &level) in want.iter().enumerate() {
            let h = &out.harmonics[k];
            if level.is_nan() {
                assert_eq!(h.listed, "off", "morph {morph}, harmonic {}: {h:?}", k + 1);
            } else {
                let got = h.level_db.expect("a level");
                assert!(
                    (got - level).abs() < 0.3,
                    "morph {morph}, harmonic {}: {got} against {level}",
                    k + 1
                );
            }
        }
    }
}
