//! S2a's kinds (lane S0d, freeze F0m) in the CLI. They were reserved and hidden until lane INT-S2a listed them
//! (2026-11-29, engine 0.4.0): `enth modules` now lists all eighteen kinds, a near miss suggests an S2a kind, and a
//! kind that is hidden (lane VOX's `vocal`, lane WID's `width`, `reverb_send` and `delay_send`, lane SPC's
//! `spectrum` and lane SAF's `safety`, since 2026-12-14; lane GLO's `glottis`, lane SNP's `partials` and lane PAD's
//! `pad`, since 2026-12-15; lane LAG's `lag`, the same day; lane V3F's `tract` and lane MRF's `harmonics`, since
//! 2026-12-20) is left out of both (docs/phase-s2.md, rule 6) while every op still takes it by key
//! (`tests/spectrum.rs` for `spectrum`, `tests/glottis.rs` for `glottis`, `tests/partials.rs` for `partials`,
//! `tests/pad.rs` for `pad`, `tests/lag.rs` for `lag`, `tests/tract.rs` for `tract`, `tests/harmonics.rs` for
//! `harmonics`).

mod common;

use common::{round_trip, run};
use enth_cli::schema::{ModulesOut, ParamsOut};
use enth_patch::ModuleKind;

fn hidden_keys() -> Vec<&'static str> {
    ModuleKind::ALL
        .iter()
        .filter(|k| k.is_hidden())
        .map(|k| k.key())
        .collect()
}

#[test]
fn modules_lists_every_kind_and_no_hidden_one() {
    let hidden = hidden_keys();
    assert_eq!(
        hidden,
        [
            "vocal",
            "width",
            "reverb_send",
            "delay_send",
            "spectrum",
            "safety",
            "glottis",
            "partials",
            "modal",
            "pad",
            "string",
            "attack",
            "grain",
            "lag",
            "tract",
            "harmonics"
        ],
        "S2a's kinds are listed since INT-S2a; lanes VOX's, WID's, SPC's, SAF's, GLO's, SNP's, RES's, PAD's, STR's, TEX's, LAG's, V3F's and MRF's are hidden"
    );
    let out: ModulesOut = round_trip(&run(&["modules"]));
    let listed: Vec<&str> = out.modules.iter().map(|m| m.kind.as_str()).collect();
    assert_eq!(
        listed,
        [
            "osc", "noise", "svf", "adsr", "lfo", "reverb", "comp", "dist", "wt", "ott", "comb",
            "formant", "mseg", "chorus", "phaser", "eq", "delay", "ladder"
        ]
    );
    for kind in ModuleKind::S2A {
        assert!(listed.contains(&kind.key()), "{kind} is not listed");
    }
    for key in hidden {
        assert!(!listed.contains(&key), "{key} is listed");
    }
}

#[test]
fn an_s2a_kind_resolves_by_key_and_is_suggested() {
    let wt: ParamsOut = round_trip(&run(&["params", "wt"]));
    assert_eq!(wt.kind, "wt");
    assert_eq!(wt.section.as_deref(), Some("generators"));
    let unknown = run(&["params", "laddr"]);
    assert_ne!(unknown.code, 0);
    assert!(
        unknown.stdout.contains("\"ladder\""),
        "ladder is suggested and listed: {}",
        unknown.stdout
    );
    for kind in ModuleKind::S2A {
        assert!(
            unknown.stdout.contains(&format!("\"{}\"", kind.key())),
            "{kind} is in the known list: {}",
            unknown.stdout
        );
    }
    for key in hidden_keys() {
        assert!(
            !unknown.stdout.contains(&format!("\"{key}\"")),
            "{key} is suggested or listed: {}",
            unknown.stdout
        );
    }
}

/// Lane VOX's hidden `vocal` is a kind like any other once named: `params` describes it, ops add, set and route it,
/// `get` reads it back, and a near miss of its key suggests nothing of it.
#[test]
fn the_hidden_vocal_kind_works_by_key() {
    let params: ParamsOut = round_trip(&run(&["params", "vocal"]));
    assert_eq!(params.kind, "vocal");
    assert_eq!(params.section.as_deref(), Some("voice_fx"));
    let s = common::Scratch::new("vox_ops");
    let p = s.new_patch("init", "p.patch.json");
    let ops = r#"[
        {"add": "vocal", "params": {"f1": "260Hz", "f2": "2.07kHz", "f3": "3.02kHz", "bandwidth": "speech",
                                    "level3": "-4dB", "consonant_width": "1oct"}},
        {"add": "mseg", "id": "mseg1"},
        {"route": "mseg1 -> vocal1.breath", "depth": "60%"},
        {"set": "vocal1.consonant_freq", "to": "7kHz"}
    ]"#;
    let o = run(&["apply", &p, "--ops", ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let got = run(&["get", &p, "vocal1.f3"]);
    assert_eq!(got.code, 0, "{}", got.stdout);
    assert!(
        got.stdout.contains("3020") || got.stdout.contains("3.02"),
        "{}",
        got.stdout
    );
    let unknown = run(&["params", "vocl"]);
    assert_ne!(unknown.code, 0);
    assert!(!unknown.stdout.contains("\"vocal\""), "{}", unknown.stdout);
}

/// The ops guide's S2a examples are real ops: they apply to a new patch in one call.
#[test]
fn the_ops_guides_s2a_examples_apply() {
    let s = common::Scratch::new("guide_s2a_ops");
    let p = s.new_patch("init", "p.patch.json");
    let ops = r#"[
        {"add": "wt", "id": "wt1"},
        {"add": "wt", "id": "wt2", "params": {"level": "0%"}},
        {"route": "wt2 -> wt1.pm", "depth": "100%"},
        {"add": "lfo", "id": "lfo1", "params": {"rate": "0.2Hz"}},
        {"set": "lfo1.sync", "to": true},
        {"set": "lfo1.beats", "to": "eighth_dotted"},
        {"add": "svf", "params": {"mode": "lp", "cutoff": "400Hz"}},
        {"route": "lfo1 -> filter1.cutoff", "depth": "+2oct"},
        {"add": "mseg"}, {"add": "formant"}, {"add": "dist"}, {"add": "ott"}
    ]"#;
    let o = run(&["apply", &p, "--ops", ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    // A generator drives only an audio input, and a control source never drives one.
    for bad in [
        r#"[{"route": "wt2 -> filter1.cutoff", "depth": "10%"}]"#,
        r#"[{"route": "lfo1 -> wt1.pm", "depth": "10%"}]"#,
        r#"[{"route": "wt1 -> wt1.pm", "depth": "10%"}]"#,
    ] {
        let o = run(&["apply", &p, "--dry-run", "--ops", bad]);
        assert_eq!(o.code, 3, "{bad}: {}", o.stdout);
    }
}

/// Lane SAF's hidden `safety` stage by key and by address: `apply` adds it and sets its parameters, `get` reads
/// them, and `render` reports what it did (`enth.render/1`'s `safety` object, left out when a patch has none).
#[test]
fn the_hidden_safety_stage_works_by_key_and_address() {
    use enth_cli::schema::RenderOut;
    let s = common::Scratch::new("hidden_safety");
    let p = s.new_patch("init", "p.patch.json");
    let plain: RenderOut = round_trip(&run(&["render", &p]));
    assert_eq!(plain.safety, None, "no stage, no reading");
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"set": "master.level", "to": "+12dB"}, {"add": "safety"}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&["apply", &p, "--set", "safety1.ceiling=-3dB"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&["get", &p, "safety1.ceiling"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert!(o.stdout.contains("-3"), "{}", o.stdout);
    let hot: RenderOut = round_trip(&run(&[
        "render",
        &p,
        "--perf",
        "note=C2,vel=127,hold=1s,dur=2s",
    ]));
    let safety = hot.safety.expect("the stage reports");
    assert_eq!(safety.ceiling_db, -3.0);
    assert!(hot.peak_dbfs <= -3.0 + 1e-6, "{}", hot.peak_dbfs);
    assert!(
        safety.max_reduction_db > 0.0 && safety.reduced_s > 0.0,
        "{safety:?}"
    );
    assert_eq!(safety.non_finite, 0);
}

/// Lane WID's hidden kinds are accepted by key: `enth params` describes them and `apply` adds them.
#[test]
fn the_hidden_wid_kinds_resolve_by_key_and_apply() {
    for key in ["width", "reverb_send", "delay_send"] {
        let out: ParamsOut = round_trip(&run(&["params", key]));
        assert_eq!(out.kind, key);
        assert_eq!(out.section.as_deref(), Some("fx"));
    }
    let s = common::Scratch::new("wid_hidden_ops");
    let p = s.new_patch("init", "p.patch.json");
    let ops = r#"[
        {"add": "width", "params": {"crossover": "150Hz", "low_width": "0%", "high_width": "140%"}},
        {"add": "reverb_send", "params": {"pre_delay": "40ms", "duck": "12dB"}},
        {"add": "delay_send", "params": {"pre_sync": true, "pre_beats": "sixteenth", "duck_feedback": true}}
    ]"#;
    let o = run(&["apply", &p, "--ops", ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert!(
        o.stdout.contains("width1")
            && o.stdout.contains("reverb_send1")
            && o.stdout.contains("delay_send1"),
        "{}",
        o.stdout
    );
}
