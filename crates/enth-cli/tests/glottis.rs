//! The hidden `glottis` kind in the CLI (lane GLO, 2026-12-15): not listed, but usable by its key and address in every
//! command: `params`, `apply` (`add`, `set`, `route`), `get`, `render` and `audition`, played into a `vocal` as the
//! comparison kit in `content/glo/` does.
#![allow(clippy::disallowed_methods, reason = "tests read the files they write")]

mod common;

use common::{Scratch, round_trip, round_trip_keeping, run};
use enth_cli::schema::{AUDITION_EXACT, AuditionOut, GetOut, ParamsOut, Reading, RenderOut};

/// `init` with its saw silenced, a breathy-modal `glottis` into a `vocal` [a], `rd` on an MSEG.
fn voice(s: &Scratch) -> String {
    let p = s.new_patch("init", "voice.patch.json");
    let ops = r#"[
        {"set": "osc1.level", "to": "0%"},
        {"add": "glottis", "params": {"rd": 1.3, "tilt": "6dB", "breath": "4%", "flutter": "25%",
                                      "jitter": "0.5%", "shimmer": "0.3dB", "phase_mode": "reset"}},
        {"add": "vocal", "params": {"f1": "700Hz", "f2": "1.22kHz", "f3": "2.6kHz"}},
        {"add": "mseg", "id": "mseg1"},
        {"route": "mseg1 -> glottis1.rd", "depth": "-30%"},
        {"set": "glottis1.breath_pulse", "to": "80%"}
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

#[test]
fn the_hidden_glottis_kind_works_by_key() {
    let params: ParamsOut = round_trip(&run(&["params", "glottis"]));
    assert_eq!(params.kind, "glottis");
    assert_eq!(params.section.as_deref(), Some("generators"));
    let s = Scratch::new("glottis_ops");
    let p = voice(&s);
    let out: GetOut = round_trip(&run(&[
        "get",
        &p,
        "glottis1.rd",
        "glottis1.tilt",
        "glottis1.jitter",
        "glottis1.breath_pulse",
    ]));
    assert!(text(&out, "glottis1.rd").contains("1.3"), "{out:?}");
    assert_eq!(text(&out, "glottis1.tilt"), "6dB");
    assert_eq!(text(&out, "glottis1.jitter"), "0.5%");
    assert_eq!(text(&out, "glottis1.breath_pulse"), "80%");
    // A near miss of the hidden key suggests nothing of it.
    let unknown = run(&["params", "glotis"]);
    assert_ne!(unknown.code, 0);
    assert!(
        !unknown.stdout.contains("\"glottis\""),
        "{}",
        unknown.stdout
    );
}

#[test]
fn the_hidden_kind_renders_and_auditions() {
    let s = Scratch::new("glottis_render");
    let p = voice(&s);
    let wav = s.path("voice.wav");
    let o = run(&[
        "render", &p, "--note", "G4", "--hold", "1s", "--dur", "1.3s", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    // Not silence: the glottis is the only source (osc 1 is at 0 %), so a render that
    // left it out would read -150 dBFS.
    let r: RenderOut = round_trip(&o);
    assert!(r.peak_dbfs > -60.0, "silent: {} dBFS", r.peak_dbfs);
    let dir = s.path("clips");
    let o = run(&[
        "audition", &p, "--note", "C3", "--hold", "1s", "--dur", "1.3s", "--out", &dir,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(out.clips.len(), 1);
}
