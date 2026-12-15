//! The hidden `lag` modulator in the CLI (lane LAG, 2026-12-15; ADR-0010): not listed, but usable by its key and
//! address in every command (`params`, `apply` with `add`, `set` and `route`, `get`, `render`, `audition`). A macro
//! that jumps reaches an oscillator's level as a ramp through `lag1`, and as a jump without it; the same bits every
//! time. A global lag follows global sources only and may move an effect; a per-voice source into it is refused.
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

/// A held C3, macro 1 jumping from 0 to 1 at 0.2 s and back to 0 at 0.6 s.
const JUMP: &str = r#"{"schema": "enth.perf/1", "notes": [{"note": "C3", "on_s": 0, "off_s": 0.95}], "dur_s": 1.0,
  "controls": [{"control": "macro1", "time_s": 0.2, "value": 1}, {"control": "macro1", "time_s": 0.6, "value": 0}]}"#;

/// A sine whose level starts at 0, held at full sustain.
const SINE: &str = r#"[
    {"set": "osc1.wave", "to": "sine"},
    {"set": "osc1.level", "to": "0%"},
    {"set": "env1.attack", "to": "1ms"},
    {"set": "env1.sustain", "to": "100%"}
]"#;

/// The left channel of a rendered float WAV, 48 kHz.
fn left(path: &str) -> Vec<f64> {
    let mut r = hound::WavReader::open(path).unwrap();
    let channels = usize::from(r.spec().channels);
    assert_eq!(r.spec().sample_rate, 48_000);
    let all: Vec<f64> = r.samples::<f32>().map(|s| f64::from(s.unwrap())).collect();
    all.chunks(channels).map(|f| f[0]).collect()
}

/// The peak of `x` over 5 ms from `t` seconds.
fn peak_at(x: &[f64], t: f64) -> f64 {
    let a = (t * 48_000.0) as usize;
    x[a..a + 240].iter().fold(0.0f64, |m, v| m.max(v.abs()))
}

#[test]
fn the_hidden_lag_kind_works_by_key() {
    let params: ParamsOut = round_trip(&run(&["params", "lag"]));
    assert_eq!(params.kind, "lag");
    assert_eq!(params.section.as_deref(), Some("modulators"));
    let keys: Vec<&str> = params.params.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "input", "rise", "fall", "shape", "start", "polarity", "scope"
        ]
    );
    // The name an agent may ask for.
    let slew: ParamsOut = round_trip(&run(&["params", "slew"]));
    assert_eq!(slew.kind, "lag");

    let s = Scratch::new("lag_ops");
    let perf = s.write("jump.perf.json", JUMP);
    let direct = s.new_patch("init", "direct.patch.json");
    let o = run(&["apply", &direct, "--ops", SINE]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let lagged = s.path("lagged.patch.json");
    std::fs::copy(&direct, &lagged).unwrap();
    let o = run(&[
        "apply",
        &direct,
        "--ops",
        r#"[{"route": "macro1 -> osc1.level", "depth": "100%"}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&[
        "apply",
        &lagged,
        "--ops",
        r#"[
            {"add": "lag", "id": "lag1", "params": {"rise": "200ms"}},
            {"set": "lag1.fall", "to": "100ms"},
            {"route": "macro1 -> lag1.input", "depth": "100%"},
            {"route": "lag1 -> osc1.level", "depth": "100%"}
        ]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&[
        "get",
        &lagged,
        "lag1.input",
        "lag1.rise",
        "lag1.fall",
        "lag1.shape",
        "lag1.start",
        "lag1.polarity",
        "lag1.scope",
    ]));
    assert_eq!(text(&out, "lag1.rise"), "200ms");
    assert_eq!(text(&out, "lag1.fall"), "100ms");
    assert_eq!(text(&out, "lag1.shape"), "linear");
    assert_eq!(text(&out, "lag1.start"), "input");
    assert_eq!(text(&out, "lag1.polarity"), "unipolar");
    assert_eq!(text(&out, "lag1.scope"), "voice");

    let (d, l, again) = (s.path("d.wav"), s.path("l.wav"), s.path("again.wav"));
    for (p, w) in [(&direct, &d), (&lagged, &l), (&lagged, &again)] {
        let o = run(&["render", p, "--perf", &perf, "--out", w]);
        assert_eq!(o.code, 0, "{}", o.stdout);
    }
    assert_eq!(std::fs::read(&l).unwrap(), std::fs::read(&again).unwrap());
    let (d, l) = (left(&d), left(&l));
    // Before the jump both are silent; well after it both hold the same level.
    assert!(peak_at(&d, 0.1) < 1e-6 && peak_at(&l, 0.1) < 1e-6);
    let top = peak_at(&d, 0.5);
    assert!(top > 0.05, "{top}");
    assert!((peak_at(&l, 0.5) - top).abs() < 1e-3 * top);
    // 50 ms after the rise the direct route has arrived (its 10 ms macro smoothing aside); the lag is a quarter of
    // the way up a 200 ms ramp. Halfway it is half way.
    assert!(peak_at(&d, 0.25) > 0.99 * top);
    let quarter = peak_at(&l, 0.25) / top;
    assert!((0.2..0.32).contains(&quarter), "{quarter}");
    let half = peak_at(&l, 0.3) / top;
    assert!((0.45..0.57).contains(&half), "{half}");
    // The fall is 100 ms: 50 ms after the macro drops the lag is still half up; the direct route is down.
    assert!(peak_at(&d, 0.65) < 0.01 * top);
    let down = peak_at(&l, 0.65) / top;
    assert!((0.45..0.6).contains(&down), "{down}");
    assert!(peak_at(&l, 0.75) < 1e-6);

    let clips = s.path("clips");
    let o = run(&["audition", &lagged, "--perf", &perf, "--out", &clips]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let a: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(a.clips.len(), 1);
}

#[test]
fn a_global_lag_takes_global_sources_and_may_move_an_effect() {
    let s = Scratch::new("lag_global");
    let p = s.new_patch("init", "p.patch.json");
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[
            {"add": "lag", "id": "lag1", "params": {"scope": "global", "shape": "exponential", "polarity": "bipolar"}},
            {"route": "modwheel -> lag1.input", "depth": "100%"},
            {"add": "delay", "id": "delay1"},
            {"route": "lag1 -> delay1.mix", "depth": "30%"}
        ]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&["get", &p, "lag1.scope", "lag1.shape"]));
    assert_eq!(text(&out, "lag1.scope"), "global");
    assert_eq!(text(&out, "lag1.shape"), "exponential");
    let o = run(&[
        "render",
        &p,
        "--note",
        "C3",
        "--hold",
        "0.2",
        "--dur",
        "0.4",
        "--out",
        &s.path("g.wav"),
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    // A per-voice source never reaches a global lag.
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"route": "velocity -> lag1.input", "depth": "50%"}]"#,
    ]);
    assert_ne!(o.code, 0, "{}", o.stdout);
    assert!(o.stdout.contains("route_rate_mismatch"), "{}", o.stdout);
}
