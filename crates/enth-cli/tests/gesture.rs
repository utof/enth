//! `enth gesture` (lane MOM, 2026-12-15): a target made by moving two macros along hand-drawn curves (a `spectrum`
//! oscillator's morph, a noise breath) under a performance that also moves the mod wheel; the command fits the macros
//! at marked moments and along a grid, simplifies the curves and merges them into the performance. Checked: the
//! curves come back near the drawn ones, the mod wheel's move is still there unchanged, the merged performance renders,
//! the output is the same for any `--workers`, existing moves of a fitted macro need `--replace`, a parameter gets a
//! carrier macro, and the errors. The JSON snapshot is masked (the fitted numbers are the DSP's).
//!
//! The pass test of the brief (`pass_test_*`, ignored: about 4 s each at C3 and G4, and the interaction case) prints
//! its numbers: `cargo test -p enth-cli --test gesture -- --ignored --nocapture`.
#![allow(
    clippy::disallowed_methods,
    clippy::print_stdout,
    reason = "tests read the files the command writes; the pass test prints its numbers"
)]

mod common;

use common::{Scratch, json, mask, pretty, round_trip_keeping, run};
use enth_cli::Output;
use enth_cli::schema::{ErrorOut, GestureOut};
use insta::assert_snapshot;
use serde_json::Value;

/// A `spectrum` oscillator whose harmonic 3 hands over to harmonic 4 as macro 1 (`Vowel`) turns, a noise whose level
/// macro 2 (`Breath`) turns, a low-pass the mod wheel closes a little.
fn patch(s: &Scratch) -> String {
    let p = s.new_patch("init", "voice.patch.json");
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"remove": "osc1"},
            {"add": "spectrum", "id": "spectrum1"},
            {"set": "spectrum1.a", "to": "0 -6 0 off -12 -14"},
            {"set": "spectrum1.b", "to": "0 -6 off 0 -12 -14"},
            {"add": "noise", "id": "noise1", "params": {"level": 0}},
            {"add": "svf", "id": "filter1", "params": {"cutoff": 6000}},
            {"set": "env1.sustain", "to": 100},
            {"route": "macro1 -> spectrum1.morph", "depth": "100%"},
            {"route": "macro2 -> noise1.level", "depth": "30%"},
            {"route": "modwheel -> filter1.cutoff", "depth": "-15%"}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    v["macros"][0]["name"] = Value::from("Vowel");
    v["macros"][1]["name"] = Value::from("Breath");
    std::fs::write(&p, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    p
}

type Curve = &'static [(f64, f64)];

/// The short phrase's drawn curves (1.4 s, the note held 1.2 s).
const MORPH: Curve = &[(0.0, 0.1), (0.3, 0.15), (0.7, 0.6), (1.0, 0.7), (1.2, 0.5)];
const BREATH: Curve = &[(0.0, 0.0), (0.2, 0.5), (0.5, 0.1), (0.9, 0.15), (1.2, 0.4)];

/// The pass test's curves (3 s, the note held 2.6 s): a vowel drawn with ten points, a breath with eight, timed
/// differently.
const PASS_MORPH: Curve = &[
    (0.0, 0.05),
    (0.3, 0.08),
    (0.6, 0.3),
    (0.8, 0.35),
    (1.1, 0.6),
    (1.3, 0.62),
    (1.6, 0.85),
    (1.9, 0.9),
    (2.2, 0.7),
    (2.5, 0.75),
];
const PASS_BREATH: Curve = &[
    (0.0, 0.0),
    (0.25, 0.6),
    (0.5, 0.2),
    (0.9, 0.1),
    (1.4, 0.15),
    (1.8, 0.8),
    (2.1, 0.3),
    (2.5, 0.0),
];

/// The interaction case's curves: the morph and the cutoff's macro, timed differently.
const MORPH_I: Curve = &[(0.0, 0.2), (0.8, 0.2), (1.6, 0.8), (2.5, 0.8)];
const CUT_I: Curve = &[(0.0, 0.8), (0.5, 0.8), (1.2, 0.2), (2.0, 0.2), (2.5, 0.6)];

fn at(curve: &[(f64, f64)], t: f64) -> f64 {
    if t <= curve[0].0 {
        return curve[0].1;
    }
    for w in curve.windows(2) {
        let ((a, va), (b, vb)) = (w[0], w[1]);
        if t <= b {
            return va + (vb - va) * (t - a) / (b - a);
        }
    }
    curve[curve.len() - 1].1
}

/// The performance (`main`, the notes and a mod-wheel move) and the target's (the same with the drawn curves).
fn perfs(
    s: &Scratch,
    key: u8,
    hold: f64,
    dur: f64,
    morph: &[(f64, f64)],
    breath: &[(f64, f64)],
) -> (String, String) {
    let notes = serde_json::json!([{"note": key, "vel": 100, "on_s": 0.0, "off_s": hold}]);
    let wheel = serde_json::json!({"control": "modwheel", "time_s": 0.2, "value": 0.5});
    let main = serde_json::json!({"schema": "enth.perf/1", "notes": notes, "dur_s": dur, "controls": [wheel]});
    let mut controls = vec![wheel];
    for (name, curve) in [("macro1", morph), ("macro2", breath)] {
        for (i, (t, v)) in curve.iter().enumerate() {
            controls
                .push(serde_json::json!({"control": name, "time_s": t, "value": v, "ramp": i > 0}));
        }
    }
    let target = serde_json::json!({"schema": "enth.perf/1", "notes": notes, "dur_s": dur, "controls": controls});
    (
        s.write(&format!("main-{key}.perf.json"), &main.to_string()),
        s.write(&format!("target-{key}.perf.json"), &target.to_string()),
    )
}

/// The target WAV: the patch played with the target's performance by `enth render`.
fn target(s: &Scratch, patch: &str, perf: &str, name: &str) -> String {
    let wav = s.path(name);
    let o = run(&["render", patch, "--perf", perf, "--out", &wav]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    wav
}

/// The fast settings of the small tests.
const FAST: &[&str] = &["--hop", "100", "--budget", "24", "--frame-budget", "8"];

fn gesture(args: &[&str]) -> Output {
    let mut all = vec!["gesture"];
    all.extend_from_slice(args);
    run(&all)
}

/// The masked snapshot: numbers, and the texts that carry fitted numbers.
fn masked(s: &Scratch, o: &Output) -> String {
    fn go(key: &str, v: &Value) -> Value {
        match v {
            Value::String(_)
                if [
                    "real",
                    "dense",
                    "simplified",
                    "grew",
                    "why",
                    "text",
                    "rerun",
                    "id",
                ]
                .contains(&key) =>
            {
                Value::from("<text>")
            }
            Value::Array(a) if key == "ops" => Value::from(format!("<{} ops>", a.len())),
            // How many points, deviations, windows and moves there are is the fit's: the first one shows the shape.
            Value::Array(a)
                if [
                    "points",
                    "deviations",
                    "windows",
                    "descriptors",
                    "grew",
                    "moves",
                ]
                .contains(&key)
                    && a.len() > 1 =>
            {
                vec![go(key, &a[0]), Value::from("...")].into()
            }
            Value::Array(a) => Value::Array(a.iter().map(|x| go(key, x)).collect()),
            Value::Object(m) => {
                Value::Object(m.iter().map(|(k, x)| (k.clone(), go(k, x))).collect())
            }
            other => other.clone(),
        }
    }
    let mut raw = json(o);
    // The merged performance's moves under a key of their own, so they shorten like the points.
    let moves = raw["forms"]["perf"]["perf_json"]["controls"].take();
    raw["forms"]["perf"]["perf_json"]["moves"] = moves;
    let v = mask(&go("", &raw));
    s.clean(&format!(
        "exit: {}\n--- stdout\n{}\n--- stderr\n{}",
        o.code,
        pretty(&v),
        o.stderr
    ))
}

#[test]
fn a_gesture_is_fitted_simplified_and_merged() {
    let s = Scratch::new("gesture_fit");
    let p = patch(&s);
    let (main, tperf) = perfs(&s, 48, 1.2, 1.4, MORPH, BREATH);
    let wav = target(&s, &p, &tperf, "target.wav");
    let dir = s.path("out");
    let mut args = vec![
        p.as_str(),
        "--target",
        &wav,
        "--perf",
        &main,
        "--controls",
        "Vowel,macro2",
        "--at",
        "0.35=open,0.85=closing",
        "--out",
        &dir,
        "--workers",
        "2",
    ];
    args.extend_from_slice(FAST);
    let o = gesture(&args);
    assert_eq!(o.code, 0, "{}\n{}", o.stdout, o.stderr);
    let out: GestureOut = round_trip_keeping(&o, &["perf_json"]);
    assert_eq!(out.schema, "enth.gesture/2");
    assert_eq!(out.controls.len(), 2);
    assert_eq!(out.controls[0].name.as_deref(), Some("Vowel"));
    assert_eq!(out.controls[0].drives, vec!["spectrum1.morph"]);
    assert_eq!(
        out.moments
            .iter()
            .map(|m| m.label.clone())
            .collect::<Vec<_>>(),
        vec![Some("open".to_owned()), Some("closing".to_owned())]
    );
    // The moments' fits are near the drawn curves.
    for m in &out.moments {
        let (vm, vb) = (m.values[0], m.values[1]);
        assert!((vm - at(MORPH, m.time_s)).abs() < 0.08, "{m:?}");
        assert!((vb - at(BREATH, m.time_s)).abs() < 0.08, "{m:?}");
    }
    for c in &out.controls {
        assert!(
            c.points.len() >= 2 && c.points.len() <= c.dense_points,
            "{c:?}"
        );
        assert_eq!(c.points[0].shape, "hold");
        assert!(c.points[1..].iter().all(|p| p.shape == "linear"));
        assert!(!c.replaced);
    }
    assert!(out.distances.simplified < out.distances.unmoved);
    assert!(out.distances.dense < out.distances.unmoved);
    assert_eq!(
        out.lanes.points,
        out.controls.iter().map(|c| c.points.len()).sum::<usize>()
    );
    // The mod wheel's move is in the merged performance, unchanged, and the notes are the same.
    let wheel: Vec<_> = out
        .forms
        .perf
        .perf_json
        .controls
        .iter()
        .filter(|m| m.control == "modwheel")
        .collect();
    assert_eq!(wheel.len(), 1);
    assert_eq!(
        (wheel[0].time_s, wheel[0].value, wheel[0].ramp),
        (0.2, 0.5, false)
    );
    assert_eq!(out.kept.len(), 1);
    assert_eq!(
        (out.kept[0].control.as_str(), out.kept[0].moves),
        ("modwheel", 1)
    );
    let main_file: Value = serde_json::from_str(&std::fs::read_to_string(&main).unwrap()).unwrap();
    let merged = serde_json::to_value(&out.forms.perf.perf_json).unwrap();
    assert_eq!(merged["notes"][0]["on_s"], main_file["notes"][0]["on_s"]);
    assert_eq!(merged["notes"][0]["off_s"], main_file["notes"][0]["off_s"]);
    assert_eq!(merged["dur_s"], main_file["dur_s"]);
    assert!(out.forms.perf.ops.is_empty(), "macros need no carrier");
    assert_eq!(out.forms.mseg.fits, "unknown");
    // The files, and the merged performance renders.
    for f in [
        "gesture.perf.json",
        "dense.perf.json",
        "dense.wav",
        "simplified.wav",
        "mseg.ops.json",
    ] {
        assert!(
            out.wrote.iter().any(|w| w.ends_with(f)),
            "{f}: {:?}",
            out.wrote
        );
    }
    let audition = out.audition.clone().unwrap();
    assert!(audition.starts_with("enth audition "), "{audition}");
    assert!(audition.contains("--labels target,dense,simplified"));
    let r = run(&[
        "render",
        &p,
        "--perf",
        &format!("{dir}/gesture.perf.json"),
        "--out",
        &s.path("again.wav"),
    ]);
    assert_eq!(r.code, 0, "{}", r.stdout);
    s.settings()
        .bind(|| assert_snapshot!("gesture_json", masked(&s, &o)));
}

#[test]
fn the_fit_is_the_same_for_any_worker_count() {
    let s = Scratch::new("gesture_workers");
    let p = patch(&s);
    let (main, tperf) = perfs(&s, 48, 1.2, 1.4, MORPH, BREATH);
    let wav = target(&s, &p, &tperf, "target.wav");
    let run_with = |workers: &str, fit: Option<&str>| {
        let mut args = vec![
            p.as_str(),
            "--target",
            &wav,
            "--perf",
            &main,
            "--workers",
            workers,
            "--full",
        ];
        if let Some(fit) = fit {
            args.extend_from_slice(&["--fit", fit]);
        }
        args.extend_from_slice(FAST);
        let o = gesture(&args);
        assert_eq!(o.code, 0, "{}", o.stdout);
        o.stdout
    };
    // The default is the causal fit (lane GFD): its candidates continue one paused render on many threads.
    let c1 = run_with("1", None);
    assert_eq!(c1, run_with("3", None));
    assert_eq!(c1, run_with("1", Some("causal")));
    let c: Value = serde_json::from_str(&c1).unwrap();
    assert_eq!(c["settings"]["fit"], "causal");
    assert_eq!(c["settings"]["sweeps"], 3);
    // The held fit (`--fit held`), the default before lane GFD: the same for any worker count, and the same bytes
    // as before the default changed. The digest is FNV-1a 64 of the whole output with the scratch folder as
    // `[TMP]`, taken on main 09fe2316 (where held was the default) with `--fit held`. Lane FIX (2026-12-15) added the
    // settings that differ from their defaults to `rerun` (they were missing, so a held fit's rerun ran the causal
    // fit): the output is pinned again, and with `rerun` as it was printed before, it is still the old digest, so that
    // one line is all that moved.
    let one = run_with("1", Some("held"));
    assert_eq!(one, run_with("3", Some("held")));
    let dir = s.dir.to_string_lossy().replace('\\', "/");
    let digest = |text: &str| enth_cli::rpp::fnv1a64(&s.clean(text).replace(&dir, "[TMP]"));
    assert_eq!(digest(&one), "fnv1a64:7a30b984e1180283");
    let h: Value = serde_json::from_str(&one).unwrap();
    let rerun = h["rerun"].as_str().unwrap();
    let settings = " --hop 100 --budget 24 --frame-budget 8 --fit held";
    assert!(
        rerun.starts_with("--at ") && rerun.ends_with(settings),
        "{rerun}"
    );
    let before = one.replacen(
        &format!("\"rerun\":\"{rerun}\""),
        &format!("\"rerun\":\"{}\"", rerun.strip_suffix(settings).unwrap()),
        1,
    );
    assert_ne!(before, one);
    assert_eq!(digest(&before), "fnv1a64:7c66b2abf9d6b01b");
    assert_eq!(h["settings"]["fit"], "held");
    assert!(h["settings"]["sweeps"].is_null());
    assert_ne!(c["frames"], h["frames"]);
    // Without --at the moments are picked, with the reason.
    let v: Value = serde_json::from_str(&one).unwrap();
    let moments = v["moments"].as_array().unwrap();
    assert!(!moments.is_empty() && moments.len() <= 4);
    assert!(
        moments
            .iter()
            .all(|m| m["picked"] == "auto" && m["why"].is_string())
    );
}

/// The words of a printed command line, as `sh` splits them (single quotes, a backslash outside them).
fn sh_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut escaped, mut any) = (false, false, false);
    for c in line.chars() {
        if escaped {
            word.push(c);
            escaped = false;
            continue;
        }
        match c {
            '\'' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if !quoted => escaped = true,
            ' ' if !quoted => {
                if any || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        words.push(word);
    }
    words
}

/// Lane FIX (2026-12-15, lane GFD's decision 1): `rerun` repeats the run it came from. Run with settings other than
/// the defaults (the held fit among them), then run again with the same inputs and only the `rerun` flags: the same
/// output byte for byte, `rerun` included. Picked moments (`--auto`) come back as `--at` with the same fit.
#[test]
fn rerun_repeats_the_run_it_came_from() {
    let s = Scratch::new("gesture_rerun");
    let p = patch(&s);
    let (main, tperf) = perfs(&s, 48, 1.2, 1.4, MORPH, BREATH);
    let wav = target(&s, &p, &tperf, "target.wav");
    let inputs = [p.as_str(), "--target", &wav, "--perf", &main];
    let again = |o: &Output| -> Output {
        let v = json(o);
        let rerun = v["rerun"].as_str().unwrap().to_owned();
        let mut args: Vec<String> = inputs.iter().map(|x| (*x).to_owned()).collect();
        args.extend(sh_words(&rerun));
        let a: Vec<&str> = args.iter().map(String::as_str).collect();
        let r = gesture(&a);
        assert_eq!(r.code, 0, "{rerun}: {}", r.stdout);
        r
    };
    for settings in [
        &[
            "--fit",
            "held",
            "--max-points",
            "4",
            "--seed",
            "7",
            "--tolerance",
            "2.5",
        ][..],
        &[
            "--sweeps",
            "2",
            "--window",
            "100",
            "--max-loss",
            "0.5",
            "--controls",
            "Vowel,macro2",
        ][..],
    ] {
        let mut args = inputs.to_vec();
        args.extend_from_slice(&[
            "--at",
            "0.35=open vowel,0.85=it's closing",
            "--pin",
            "macro2@0.6=0.4",
        ]);
        args.extend_from_slice(FAST);
        args.extend_from_slice(settings);
        let o = gesture(&args);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let r = again(&o);
        assert_eq!(r.stdout, o.stdout, "{settings:?}: {}", json(&o)["rerun"]);
    }
    // Picked moments: the rerun gives them as --at; the fit is the same.
    let mut args = inputs.to_vec();
    args.extend_from_slice(&["--auto", "2", "--fit", "held"]);
    args.extend_from_slice(FAST);
    let o = gesture(&args);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let r = again(&o);
    let (a, b) = (json(&o), json(&r));
    for key in [
        "settings",
        "controls",
        "distances",
        "lanes",
        "forms",
        "rerun",
    ] {
        assert_eq!(a[key], b[key], "{key}");
    }
    let times = |v: &Value| -> Vec<Value> {
        v["moments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["time_s"].clone())
            .collect()
    };
    assert_eq!(times(&a), times(&b));
}

#[test]
fn moves_of_a_fitted_macro_need_replace_and_a_parameter_gets_a_carrier() {
    let s = Scratch::new("gesture_replace");
    let p = patch(&s);
    let (_, tperf) = perfs(&s, 48, 1.2, 1.4, MORPH, BREATH);
    // The target's own performance as --perf: it moves macro 1 and 2 already.
    let wav = target(&s, &p, &tperf, "target.wav");
    let mut args = vec![
        p.as_str(),
        "--target",
        &wav,
        "--perf",
        &tperf,
        "--controls",
        "macro1",
        "--at",
        "0.6",
    ];
    args.extend_from_slice(FAST);
    let o = gesture(&args);
    assert_eq!(o.code, 2, "{}", o.stdout);
    let e: ErrorOut = serde_json::from_str(&o.stdout).unwrap();
    assert_eq!(e.error, "control_has_moves");
    args.push("--replace");
    let o = gesture(&args);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GestureOut = round_trip_keeping(&o, &["perf_json"]);
    assert!(out.controls[0].replaced);
    // Macro 2's drawn moves and the mod wheel are kept as they were; macro 1's are the fit's.
    let moves = &out.forms.perf.perf_json.controls;
    assert_eq!(
        moves.iter().filter(|m| m.control == "macro2").count(),
        BREATH.len()
    );
    assert_eq!(
        out.kept
            .iter()
            .map(|k| (k.control.as_str(), k.moves))
            .collect::<Vec<_>>(),
        vec![("modwheel", 1), ("macro2", BREATH.len())]
    );
    // A file's own performance (no --perf): the fitted macro's moves are the gesture, left out with a note.
    let o = gesture(&[
        &p,
        "--target",
        &wav,
        "--controls",
        "macro1",
        "--at",
        "0.6",
        "--hop",
        "0",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert!(
        o.stderr.contains("the gesture being fitted"),
        "{}",
        o.stderr
    );
    // A parameter: a carrier on the lowest macro nothing routes from or moves (macro 3), its ops listed.
    let o = gesture(&[
        &p,
        "--target",
        &wav,
        "--perf",
        &tperf,
        "--controls",
        "spectrum1.level",
        "--at",
        "0.3,0.9",
        "--hop",
        "0",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GestureOut = round_trip_keeping(&o, &["perf_json"]);
    if let Some(carrier) = &out.controls[0].carrier {
        assert_eq!(carrier, "macro3");
        assert_eq!(out.forms.perf.ops.len(), 3);
        assert_eq!(out.forms.perf.ops[1]["route"], "macro3 -> spectrum1.level");
    } else {
        // One frame: the curve is flat, set once.
        assert_eq!(out.forms.perf.ops.len(), 1);
        assert_eq!(out.forms.perf.ops[0]["set"], "spectrum1.level");
    }
}

fn err(s: &Scratch, args: &[&str], code: i32, error: &str) -> String {
    let o = gesture(args);
    assert_eq!(o.code, code, "{}", o.stdout);
    let e: ErrorOut = serde_json::from_str(&o.stdout).unwrap();
    assert_eq!(e.error, error, "{}", o.stdout);
    s.clean(&format!(
        "exit: {}\n--- stdout\n{}",
        o.code,
        pretty(&json(&o))
    ))
}

#[test]
fn gesture_errors() {
    let s = Scratch::new("gesture_errors");
    let p = patch(&s);
    let (main, tperf) = perfs(&s, 48, 1.2, 1.4, MORPH, BREATH);
    let wav = target(&s, &p, &tperf, "target.wav");
    let bare = s.new_patch("init", "bare.patch.json");
    let at_start = format!("{wav}@0.2");
    s.settings().bind(|| {
        assert_snapshot!(
            "err_gesture_unknown_control",
            err(
                &s,
                &[
                    &p,
                    "--target",
                    &wav,
                    "--perf",
                    &main,
                    "--controls",
                    "macro9"
                ],
                3,
                "unknown_control"
            )
        );
        assert_snapshot!(
            "err_gesture_not_continuous",
            err(
                &s,
                &[
                    &p,
                    "--target",
                    &wav,
                    "--perf",
                    &main,
                    "--controls",
                    "filter1.mode"
                ],
                3,
                "not_continuous"
            )
        );
        assert_snapshot!(
            "err_gesture_no_controls",
            err(
                &s,
                &[&bare, "--target", &wav, "--perf", &main],
                3,
                "no_controls"
            )
        );
        assert_snapshot!(
            "err_gesture_bad_at",
            err(
                &s,
                &[&p, "--target", &wav, "--perf", &main, "--at", "0.4,9"],
                2,
                "bad_at"
            )
        );
        assert_snapshot!(
            "err_gesture_bad_pin",
            err(
                &s,
                &[
                    &p,
                    "--target",
                    &wav,
                    "--perf",
                    &main,
                    "--controls",
                    "macro1",
                    "--pin",
                    "macro2@0.4=0.3"
                ],
                2,
                "bad_pin"
            )
        );
        assert_snapshot!(
            "err_gesture_perf_required",
            err(&s, &[&p, "--target", &at_start], 2, "perf_required")
        );
        assert_snapshot!(
            "err_gesture_bad_tolerance",
            err(
                &s,
                &[&p, "--target", &wav, "--tolerance", "0"],
                2,
                "bad_tolerance"
            )
        );
        assert_snapshot!(
            "err_gesture_target_perf_for_file",
            err(
                &s,
                &[&p, "--target", &wav, "--target-perf", &main],
                2,
                "target_perf_for_file"
            )
        );
    });
}

// ---------------------------------------------------------------------------------------------------------------
// The pass test (ignored; prints its numbers)
// ---------------------------------------------------------------------------------------------------------------

struct Recovery {
    median: f64,
    p90: f64,
    max: f64,
}

fn recovery(errs: &mut [f64]) -> Recovery {
    errs.sort_by(f64::total_cmp);
    let n = errs.len();
    Recovery {
        median: errs[n / 2],
        p90: errs[(n * 9) / 10],
        max: errs[n - 1],
    }
}

fn pass_case(key: u8, name: &str) {
    let s = Scratch::new(&format!("gesture_pass_{name}"));
    let p = patch(&s);
    let (main, tperf) = perfs(&s, key, 2.6, 3.0, PASS_MORPH, PASS_BREATH);
    let wav = target(&s, &p, &tperf, "target.wav");
    let dir = s.path("out");
    let o = gesture(&[
        &p,
        "--target",
        &wav,
        "--perf",
        &main,
        "--controls",
        "macro1,macro2",
        "--at",
        "0.5=open vowel,1.2=closing,1.9=air,2.4",
        "--tolerance",
        "3",
        "--full",
        "--out",
        &dir,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GestureOut = round_trip_keeping(&o, &["perf_json"]);
    let frames = out.frames.as_ref().unwrap();
    let mut em: Vec<f64> = frames
        .iter()
        .map(|f| (f.values[0] - at(PASS_MORPH, f.time_s)).abs())
        .collect();
    let mut eb: Vec<f64> = frames
        .iter()
        .map(|f| (f.values[1] - at(PASS_BREATH, f.time_s)).abs())
        .collect();
    let (rm, rb) = (recovery(&mut em), recovery(&mut eb));
    println!(
        "== pass test at {name} ({} frames, {} renders)",
        frames.len(),
        out.renders
    );
    println!(
        "morph (spectrum1.morph, %): median {:.2}, p90 {:.2}, max {:.2} | breath (noise1.level, %): median {:.2}, p90 {:.2}, max {:.2}",
        100.0 * rm.median,
        100.0 * rm.p90,
        100.0 * rm.max,
        30.0 * rb.median,
        30.0 * rb.p90,
        30.0 * rb.max
    );
    println!(
        "points: drawn {} + {}, dense {} + {}, simplified {} + {} ({})",
        PASS_MORPH.len(),
        PASS_BREATH.len(),
        out.controls[0].dense_points,
        out.controls[1].dense_points,
        out.controls[0].points.len(),
        out.controls[1].points.len(),
        out.lanes.text
    );
    let d = &out.distances;
    println!(
        "distance ({}): unmoved {:.4}, fit {:.4}, dense {:.4}, simplified {:.4}, worst growth {:.4} at {:.2} s",
        out.settings.metric,
        d.unmoved,
        d.fit,
        d.dense,
        d.simplified,
        d.worst_growth,
        d.worst_growth_at_s
    );
    for l in &out.loss.descriptors {
        println!(
            "loss: {} max growth {:.2} {} at {:.2} s, mean {:.2} (dense off {:.2}, simplified off {:.2})",
            l.descriptor,
            l.max_growth,
            l.unit,
            l.at_s,
            l.mean_growth,
            l.dense_off,
            l.simplified_off
        );
    }
    for w in &out.loss.windows {
        println!(
            "window {:.2} s: dense {:.4} simplified {:.4} {:?}",
            w.time_s, w.dense, w.simplified, w.grew
        );
    }
    for c in &out.controls {
        println!(
            "{}: {:?}",
            c.control,
            c.points
                .iter()
                .map(|p| (p.time_s, p.macro_value.unwrap_or(-1.0)))
                .collect::<Vec<_>>()
        );
    }
    let wheel: Vec<_> = out
        .forms
        .perf
        .perf_json
        .controls
        .iter()
        .filter(|m| m.control == "modwheel")
        .collect();
    println!("modwheel moves in the merged performance: {wheel:?}");
    println!("listen: {}", out.audition.clone().unwrap_or_default());
    assert_eq!(wheel.len(), 1);
    assert_eq!((wheel[0].time_s, wheel[0].value), (0.2, 0.5));
    // The default (causal) fit's bounds (lane GFD). The held fit's were 0.04 and 0.2: it measured medians of 0.009
    // to 0.015 (of the macro's range) and a simplified distance of 0.032 to 0.033 of the unmoved one; the causal fit
    // 0.0017 to 0.0035 and 0.0076 to 0.0077.
    assert_eq!(out.settings.fit, "causal");
    assert!(
        rm.median < 0.01 && rb.median < 0.01,
        "morph {:.3} breath {:.3}",
        rm.median,
        rb.median
    );
    assert!(
        d.simplified < 0.02 * d.unmoved,
        "{} {}",
        d.simplified,
        d.unmoved
    );
}

#[test]
#[ignore = "the brief's pass test: about 4 s; run with --ignored --nocapture for its numbers"]
fn pass_test_c3() {
    pass_case(48, "c3");
}

#[test]
#[ignore = "the brief's pass test: about 4 s; run with --ignored --nocapture for its numbers"]
fn pass_test_g4() {
    pass_case(67, "g4");
}

/// The interaction case's files: the patch fitted, the target's patch (a third macro on the cutoff), the target's
/// performance, the performance fitted, and the cutoff's normalised base.
struct Interaction {
    p: String,
    tp: String,
    tperf: String,
    main: String,
    n0: f64,
}

fn interaction(s: &Scratch) -> Interaction {
    let p = s.new_patch("init", "inter.patch.json");
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"remove": "osc1"},
            {"add": "spectrum", "id": "spectrum1"},
            {"set": "spectrum1.a", "to": "0 -6 0 off -12 -14"},
            {"set": "spectrum1.b", "to": "0 -6 off 0 -12 -14"},
            {"add": "svf", "id": "filter1", "params": {"cutoff": 400}},
            {"set": "env1.sustain", "to": 100},
            {"route": "macro1 -> spectrum1.morph", "depth": "100%"}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let tp = s.path("inter-target.patch.json");
    std::fs::copy(&p, &tp).unwrap();
    let o = run(&[
        "apply",
        &tp,
        "--ops",
        r#"[{"route": "macro3 -> filter1.cutoff", "depth": "25%"}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let notes = serde_json::json!([{"note": 48, "vel": 100, "on_s": 0.0, "off_s": 2.6}]);
    let mut controls = Vec::new();
    for (name, curve) in [("macro1", MORPH_I), ("macro3", CUT_I)] {
        for (i, (t, v)) in curve.iter().enumerate() {
            controls
                .push(serde_json::json!({"control": name, "time_s": t, "value": v, "ramp": i > 0}));
        }
    }
    let tperf = s.write(
        "inter-target.perf.json",
        &serde_json::json!({"notes": notes, "dur_s": 3.0, "controls": controls}).to_string(),
    );
    let main = s.write(
        "inter.perf.json",
        &serde_json::json!({"notes": notes, "dur_s": 3.0}).to_string(),
    );
    // The cutoff's normalised position: 20 Hz .. 20 kHz on a log scale, 400 Hz plus 25 % of the range per macro.
    let n0 = f64::from(
        enth_patch::ModuleKind::Svf
            .param("cutoff")
            .unwrap()
            .to_norm(400.0),
    );
    Interaction {
        p,
        tp,
        tperf,
        main,
        n0,
    }
}

#[test]
#[ignore = "the brief's interaction case: run with --ignored --nocapture for its numbers"]
fn pass_test_interaction() {
    // Morph and a low-pass cutoff both move the balance of harmonics 3 and 4: the target moves both along curves
    // timed differently; the fit is given the morph alone, then both.
    let s = Scratch::new("gesture_interaction");
    let Interaction {
        p,
        tp,
        tperf,
        main,
        n0,
    } = interaction(&s);
    for controls in ["macro1", "macro1,filter1.cutoff"] {
        let o = gesture(&[
            &p,
            "--target",
            &tp,
            "--target-perf",
            &tperf,
            "--perf",
            &main,
            "--controls",
            controls,
            "--at",
            "0.4,1.0,1.6,2.2",
            "--tolerance",
            "3",
            "--full",
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let out: GestureOut = round_trip_keeping(&o, &["perf_json"]);
        let frames = out.frames.as_ref().unwrap();
        let mut em: Vec<f64> = frames
            .iter()
            .map(|f| (f.values[0] - at(MORPH_I, f.time_s)).abs())
            .collect();
        let rm = recovery(&mut em);
        let cut = if frames[0].values.len() > 1 {
            let mut ec: Vec<f64> = frames
                .iter()
                .map(|f| (f.values[1] - (n0 + 0.25 * at(CUT_I, f.time_s))).abs())
                .collect();
            let rc = recovery(&mut ec);
            format!(
                "cutoff error (normalised, 1 = three decades): median {:.4}, p90 {:.4}, max {:.4}",
                rc.median, rc.p90, rc.max
            )
        } else {
            "cutoff not fitted".to_owned()
        };
        let d = &out.distances;
        println!(
            "== interaction, controls {controls}: morph error median {:.2} %, p90 {:.2} %, max {:.2} %; {cut}; distance unmoved {:.4}, fit {:.4}, dense {:.4}, simplified {:.4}; {}",
            100.0 * rm.median,
            100.0 * rm.p90,
            100.0 * rm.max,
            d.unmoved,
            d.fit,
            d.dense,
            d.simplified,
            out.lanes.text
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Held against causal (lane GFT; ignored, prints one table)
// ---------------------------------------------------------------------------------------------------------------

/// A drawn curve with fast moves, one 3 s block repeated (lane GFT): holds, rises and drops of 50 to 100 ms, and a
/// 2 Hz wobble of ±0.25 (morph); short puffs and steps (breath). `len` seconds, blocks every 3 s.
fn fast_curve(block: &[(f64, f64)], len: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    let mut b = 0.0;
    while b < len - 1e-9 {
        for &(t, v) in block {
            let t = b + t;
            if out.last().is_some_and(|l| t <= l.0 + 1e-9) || t > len + 1e-9 {
                continue;
            }
            out.push((t, v));
        }
        b += 3.0;
    }
    out
}

fn fast_morph_block() -> Vec<(f64, f64)> {
    let mut v = vec![
        (0.0, 0.10),
        (0.40, 0.10),
        (0.48, 0.85),
        (0.90, 0.85),
        (0.95, 0.30),
        (1.50, 0.35),
        (1.60, 0.90),
        (1.80, 0.90),
        (1.85, 0.60),
    ];
    for i in 1..=40 {
        let t = 1.85 + 0.025 * f64::from(i);
        v.push((
            t,
            0.6 + 0.25 * (2.0 * std::f64::consts::PI * 2.0 * (t - 1.85)).sin(),
        ));
    }
    v.extend([(2.95, 0.10), (3.0, 0.10)]);
    v
}

const FAST_BREATH_BLOCK: &[(f64, f64)] = &[
    (0.0, 0.0),
    (0.20, 0.0),
    (0.26, 0.7),
    (0.60, 0.7),
    (0.66, 0.05),
    (1.20, 0.05),
    (1.30, 0.5),
    (1.35, 0.1),
    (2.00, 0.1),
    (2.10, 0.6),
    (2.60, 0.6),
    (2.70, 0.0),
    (3.0, 0.0),
];

/// One control's truth: its name in the table, its drawn position at a time, and the scale of its error (% of the
/// parameter it moves per unit of position).
struct Truth<'a> {
    name: &'a str,
    at: &'a dyn Fn(f64) -> f64,
    scale: f64,
}

/// The time shift (ms) that best lines the fitted frames up with the drawn curve: positive when the fit is late.
fn lag_ms(frames: &[(f64, f64)], truth: &dyn Fn(f64) -> f64) -> f64 {
    let mut best = (f64::INFINITY, 0.0);
    for k in -40..=40 {
        let sh = f64::from(k) * 0.0025;
        let e = frames
            .iter()
            .map(|(t, v)| (v - truth(t - sh)).abs())
            .sum::<f64>()
            / frames.len() as f64;
        if e < best.0 - 1e-12 {
            best = (e, sh);
        }
    }
    1000.0 * best.1
}

/// Run one case in one mode and print its row (and append it to `$GFT_TABLE` when set).
fn mode_row(case: &str, fit: &str, workers: &str, args: &[&str], truths: &[Truth<'_>]) {
    let mut all: Vec<&str> = args.to_vec();
    // `causal2`: the causal fit with --sweeps 2; `causal` the default 3.
    let (mode, sweeps) = match fit.strip_prefix("causal") {
        Some(n) if !n.is_empty() => ("causal", n),
        _ => (fit, "3"),
    };
    all.extend_from_slice(&[
        "--fit",
        mode,
        "--sweeps",
        sweeps,
        "--full",
        "--workers",
        workers,
    ]);
    let t0 = std::time::Instant::now();
    let o = gesture(&all);
    let wall = t0.elapsed().as_secs_f64();
    assert_eq!(o.code, 0, "{case} {fit}: {}", o.stdout);
    let out: GestureOut = serde_json::from_str(&o.stdout).unwrap();
    let frames = out.frames.as_ref().unwrap();
    let mut cols = Vec::new();
    let mut lag = String::new();
    for (c, tr) in truths.iter().enumerate() {
        let mut e: Vec<f64> = frames
            .iter()
            .map(|f| (f.values[c] - (tr.at)(f.time_s)).abs())
            .collect();
        let r = recovery(&mut e);
        cols.push(format!(
            "{} {:.2} / {:.2} / {:.2}",
            tr.name,
            tr.scale * r.median,
            tr.scale * r.p90,
            tr.scale * r.max
        ));
        if c == 0 {
            let fv: Vec<(f64, f64)> = frames.iter().map(|f| (f.time_s, f.values[0])).collect();
            lag = format!("{:+.1}", lag_ms(&fv, tr.at));
        }
    }
    let d = &out.distances;
    let points: Vec<String> = out
        .controls
        .iter()
        .map(|c| format!("{}/{}", c.points.len(), c.dense_points))
        .collect();
    let row = format!(
        "| {case} | {fit} | {} | {lag} | {:.4} | {:.4} | {:.4} | {:.4} | {} | {} | {:.0} | {:.1} |",
        cols.join("; "),
        d.unmoved,
        d.fit,
        d.dense,
        d.simplified,
        points.join(", "),
        out.renders,
        out.rendered_s,
        wall
    );
    println!("{row}");
    if let Ok(path) = std::env::var("GFT_TABLE") {
        use std::io::Write as _;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(f, "{row}").unwrap();
    }
}

/// A one-macro patch whose macro reaches the sound through something with memory (lane GFT): `resonant` (a
/// low-pass at resonance 95 % whose cutoff the macro sweeps), `follower` (the macro sets the level into a compressor
/// with a 1 s release), `echo` (the macro sweeps a low-pass before a 250 ms delay with 70 % feedback), `integrator`
/// (the macro sets an LFO's rate; the LFO wobbles the cutoff, its phase the integral of the rate).
fn memory_patch(s: &Scratch, kind: &str) -> String {
    let p = s.new_patch("init", &format!("{kind}.patch.json"));
    let ops = match kind {
        "resonant" => {
            r#"[{"add": "svf", "id": "filter1", "params": {"cutoff": 300, "resonance": 95}},
                {"set": "env1.sustain", "to": 100},
                {"route": "macro1 -> filter1.cutoff", "depth": "50%"}]"#
        }
        "follower" => {
            r#"[{"set": "osc1.level", "to": 10},
                {"add": "comp", "id": "comp1",
                 "params": {"threshold": -40, "ratio": 20, "attack": 20, "release": 1000, "makeup": 12}},
                {"set": "env1.sustain", "to": 100},
                {"route": "macro1 -> osc1.level", "depth": "90%"}]"#
        }
        "echo" => {
            r#"[{"add": "svf", "id": "filter1", "params": {"cutoff": 300, "resonance": 20}},
                {"add": "delay", "id": "delay1"},
                {"set": "delay1.sync", "to": "off"},
                {"set": "delay1.time", "to": 250},
                {"set": "delay1.feedback", "to": 70},
                {"set": "delay1.mix", "to": 50},
                {"set": "env1.sustain", "to": 100},
                {"route": "macro1 -> filter1.cutoff", "depth": "60%"}]"#
        }
        "integrator" => {
            r#"[{"add": "svf", "id": "filter1", "params": {"cutoff": 1000, "resonance": 30}},
                {"add": "lfo", "id": "lfo1", "params": {"rate": "1Hz"}},
                {"set": "env1.sustain", "to": 100},
                {"route": "lfo1 -> filter1.cutoff", "depth": "30%"},
                {"route": "macro1 -> lfo1.rate", "depth": "30%"}]"#
        }
        _ => unreachable!(),
    };
    let o = run(&["apply", &p, "--ops", ops]);
    assert_eq!(o.code, 0, "{kind}: {}", o.stdout);
    p
}

/// Held against causal on every case of the brief, one table (lane GFT). `GFT_WORKERS` (default 4) sets
/// `--workers`; `GFT_CASES` (comma-separated prefixes) picks cases; `GFT_MODES` the fits (default `held,causal`;
/// `causal1` is `--fit causal --sweeps 1`); `GFT_TABLE` appends the rows to a file.
#[test]
#[ignore = "lane GFT's measurement: many minutes; run with --ignored --nocapture"]
fn fit_modes_table() {
    let workers = std::env::var("GFT_WORKERS").unwrap_or_else(|_| "4".to_owned());
    let pick = std::env::var("GFT_CASES").unwrap_or_default();
    let wanted = |name: &str| pick.is_empty() || pick.split(',').any(|p| name.starts_with(p));
    let modes_env = std::env::var("GFT_MODES").unwrap_or_else(|_| "held,causal".to_owned());
    let modes: Vec<&str> = modes_env.split(',').collect();
    println!(
        "| case | fit | error median / p90 / max (% of the parameter) | lag ms | unmoved | fit | dense | simplified | points kept/dense | renders | audio s | wall s |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
    let s = Scratch::new("gesture_fit_modes");
    let p = patch(&s);
    // The pass tests (3 s, four marked moments).
    for (key, name) in [(48u8, "pass C3"), (67, "pass G4")] {
        if !wanted(name) {
            continue;
        }
        let (main, tperf) = perfs(&s, key, 2.6, 3.0, PASS_MORPH, PASS_BREATH);
        let wav = target(&s, &p, &tperf, &format!("pass-{key}.wav"));
        let args = [
            p.as_str(),
            "--target",
            &wav,
            "--perf",
            &main,
            "--controls",
            "macro1,macro2",
            "--at",
            "0.5=open vowel,1.2=closing,1.9=air,2.4",
            "--tolerance",
            "3",
        ];
        let (m, b) = (|t| at(PASS_MORPH, t), |t| at(PASS_BREATH, t));
        let truths = [
            Truth {
                name: "morph",
                at: &m,
                scale: 100.0,
            },
            Truth {
                name: "breath",
                at: &b,
                scale: 30.0,
            },
        ];
        for &fit in &modes {
            mode_row(name, fit, &workers, &args, &truths);
        }
    }
    // The interaction case.
    if wanted("interaction") {
        let Interaction {
            p: ip,
            tp,
            tperf,
            main,
            n0,
        } = interaction(&s);
        let m = |t| at(MORPH_I, t);
        let c = move |t| n0 + 0.25 * at(CUT_I, t);
        for controls in ["macro1", "macro1,filter1.cutoff"] {
            let args = [
                ip.as_str(),
                "--target",
                &tp,
                "--target-perf",
                &tperf,
                "--perf",
                &main,
                "--controls",
                controls,
                "--at",
                "0.4,1.0,1.6,2.2",
                "--tolerance",
                "3",
            ];
            let mut truths = vec![Truth {
                name: "morph",
                at: &m,
                scale: 100.0,
            }];
            if controls.contains(',') {
                truths.push(Truth {
                    name: "cutoff",
                    at: &c,
                    scale: 100.0,
                });
            }
            for &fit in &modes {
                mode_row(
                    &format!("interaction {controls}"),
                    fit,
                    &workers,
                    &args,
                    &truths,
                );
            }
        }
    }
    // Longer phrases: the pass curves stretched, and new curves with fast moves.
    for len in [6.0, 12.0, 24.0] {
        let k = len / 3.0;
        let sm: Vec<(f64, f64)> = PASS_MORPH.iter().map(|(t, v)| (t * k, *v)).collect();
        let sb: Vec<(f64, f64)> = PASS_BREATH.iter().map(|(t, v)| (t * k, *v)).collect();
        let fm = fast_curve(&fast_morph_block(), len);
        let fb = fast_curve(FAST_BREATH_BLOCK, len);
        let stretched_at = [0.5, 1.2, 1.9, 2.4]
            .iter()
            .map(|t| format!("{:.2}", t * k))
            .collect::<Vec<_>>()
            .join(",");
        let fast_at = (0..(len / 3.0) as usize)
            .flat_map(|b| [3.0 * b as f64 + 0.7, 3.0 * b as f64 + 2.3])
            .map(|t| format!("{t:.2}"))
            .collect::<Vec<_>>()
            .join(",");
        for (kind, morph, breath, at_s) in [
            ("stretched", &sm, &sb, &stretched_at),
            ("fast", &fm, &fb, &fast_at),
        ] {
            let name = format!("{kind} {len:.0} s");
            if !wanted(&name) {
                continue;
            }
            let (main, tperf) = perfs(&s, 48, len - 0.4, len, morph, breath);
            let wav = target(&s, &p, &tperf, &format!("{kind}-{len}.wav"));
            let args = [
                p.as_str(),
                "--target",
                &wav,
                "--perf",
                &main,
                "--controls",
                "macro1,macro2",
                "--at",
                at_s,
                "--tolerance",
                "3",
            ];
            let (m, b) = (|t| at(morph, t), |t| at(breath, t));
            let truths = [
                Truth {
                    name: "morph",
                    at: &m,
                    scale: 100.0,
                },
                Truth {
                    name: "breath",
                    at: &b,
                    scale: 30.0,
                },
            ];
            for &fit in &modes {
                mode_row(&name, fit, &workers, &args, &truths);
            }
        }
    }
    // Controls with memory: one macro, the fast morph curve over 6 s.
    let fm = fast_curve(&fast_morph_block(), 6.0);
    for kind in ["resonant", "follower", "echo", "integrator"] {
        let name = format!("memory {kind}");
        if !wanted(&name) {
            continue;
        }
        let mp = memory_patch(&s, kind);
        let notes = serde_json::json!([{"note": 48, "vel": 100, "on_s": 0.0, "off_s": 5.6}]);
        let controls: Vec<Value> = fm
            .iter()
            .enumerate()
            .map(|(i, (t, v))| serde_json::json!({"control": "macro1", "time_s": t, "value": v, "ramp": i > 0}))
            .collect();
        let tperf = s.write(
            &format!("{kind}-target.perf.json"),
            &serde_json::json!({"schema": "enth.perf/1", "notes": notes, "dur_s": 6.0, "controls": controls})
                .to_string(),
        );
        let main = s.write(
            &format!("{kind}.perf.json"),
            &serde_json::json!({"schema": "enth.perf/1", "notes": notes, "dur_s": 6.0}).to_string(),
        );
        let wav = target(&s, &mp, &tperf, &format!("{kind}.wav"));
        let args = [
            mp.as_str(),
            "--target",
            &wav,
            "--perf",
            &main,
            "--controls",
            "macro1",
            "--at",
            "0.70,2.30,3.70,5.30",
            "--tolerance",
            "3",
        ];
        let m = |t| at(&fm, t);
        let truths = [Truth {
            name: "macro",
            at: &m,
            scale: 100.0,
        }];
        for &fit in &modes {
            mode_row(&name, fit, &workers, &args, &truths);
        }
    }
}
