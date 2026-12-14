//! Timed macro and mod-wheel moves, and a tempo and seed, in `enth.perf/1` (lane PRF; the December 14 backlog's
//! request 2, "Preserve the performance"): what the file carries reaches the render, the WAV chunk and every command
//! that plays a performance, the flags win over the file, and a performance without them reads and renders as before.
//!
//! CLI = plugin: the golden case `mod-controls` holds a macro move and two mod-wheel moves, and `enth-test-host
//! cli-equal` plays it through the plugin as host macro automation and MIDI CC 1 at host blocks 1, 64, 100 and 4096,
//! giving the engine's hash. The first test shows a performance file plays exactly that case's controls.
#![allow(clippy::disallowed_methods, reason = "tests do file I/O")]

mod common;

use common::{Scratch, json, round_trip, run};
use enth_cli::perf::{Perf, Source, mod_wheel_grid};
use enth_cli::schema::{ErrorOut, PerfFile, RenderOut};
use enth_patch::catalogue::{Beats, LfoParam};
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch, Route};
use enth_render::{Controller, Note, Performance, RenderSpec, render};

const SR: f64 = 48_000.0;

fn perf(text: &str) -> Perf {
    let f: PerfFile = serde_json::from_str(text).expect("the test's perf parses");
    Perf::from_file(&f, Source::Flag).expect("the test's perf is valid")
}

/// The golden case `mod-controls`: its patch as JSON text and its performance.
fn golden_mod_controls() -> (String, Performance) {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/golden/cases/mod-controls.toml"
    );
    let case: toml::Value = toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let source = &case["source"];
    let patch = serde_json::to_string(&source["patch"]).unwrap();
    let f = |v: &toml::Value| v.as_float().unwrap();
    let notes = source["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            Note::new(
                u8::try_from(n["key"].as_integer().unwrap()).unwrap(),
                f(&n["velocity"]) as f32,
                f(&n["on_s"]),
                f(&n["off_s"]),
            )
        })
        .collect();
    let controls = source["controls"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| enth_render::Control {
            time_s: f(&c["time_s"]),
            controller: c["source"].as_str().unwrap().parse().unwrap(),
            value: f(&c["value"]) as f32,
        })
        .collect();
    let perf = Performance {
        notes,
        controls,
        duration_s: f(&case["seconds"]),
        ..Performance::default()
    };
    (patch, perf)
}

/// The golden case's moves, as a performance file writes them.
const MOD_CONTROLS: &str = r#"[
    {"control":"macro3","time_s":0.1,"value":0.5},
    {"control":"macro1","time_s":0.25,"value":1.0},
    {"control":"modwheel","time_s":0.4,"value":1.0},
    {"control":"modwheel","time_s":0.6,"value":0.0},
    {"control":"macro1","time_s":0.75,"value":0.3}]"#;

fn mod_controls_perf() -> String {
    // The case's velocities are 1.0 and 0.6; a MIDI velocity gives 127/127 and 76/127.
    format!(
        r#"{{"notes":[{{"note":48,"vel":127,"on_s":0,"off_s":0.9}},{{"note":60,"vel":76,"on_s":0.05,"off_s":0.9}}],
            "dur_s":1.0,"controls":{MOD_CONTROLS}}}"#
    )
}

/// Stereo f32 samples of a WAV `enth render` wrote.
fn samples(path: &str) -> (Vec<f32>, Vec<f32>) {
    let mut r = hound::WavReader::open(path).unwrap();
    let all: Vec<f32> = r.samples::<f32>().map(Result::unwrap).collect();
    let left = all.iter().step_by(2).copied().collect();
    let right = all.iter().skip(1).step_by(2).copied().collect();
    (left, right)
}

fn rms(x: &[f32], from_s: f64, to_s: f64) -> f64 {
    let w = &x[(from_s * SR) as usize..(to_s * SR) as usize];
    (w.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / w.len() as f64).sqrt()
}

#[test]
fn a_perf_file_plays_the_golden_mod_controls_case_exactly() {
    let (patch_text, case) = golden_mod_controls();
    let p = perf(&mod_controls_perf());
    let r = p.to_render();
    // The very controls the plugin plays in `cli-equal` (host macro automation and MIDI CC 1), bit for bit.
    assert_eq!(r.controls.len(), case.controls.len());
    for (a, b) in r.controls.iter().zip(&case.controls) {
        assert_eq!(a.time_s.to_bits(), b.time_s.to_bits());
        assert_eq!(a.controller, b.controller);
        assert_eq!(a.value.to_bits(), b.value.to_bits());
    }
    // `enth render` writes exactly the engine's render of that performance (with the file's MIDI velocities).
    let s = Scratch::new("perf_controls_golden");
    let patch = s.write("case.patch.json", &patch_text);
    let file = s.write("perf.json", &mod_controls_perf());
    let wav = s.path("case.wav");
    let o = run(&["render", &patch, "--perf", &file, "--out", &wav]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let engine = Performance {
        notes: case
            .notes
            .iter()
            .zip([127.0f32, 76.0])
            .map(|(n, vel)| Note::new(n.key, vel / 127.0, n.on_s, n.off_s))
            .collect(),
        ..case
    };
    let loaded = enth_patch::file::load(&patch_text).unwrap().patch;
    let want = render(&loaded, &engine, &RenderSpec::default()).unwrap();
    let (left, right) = samples(&wav);
    assert_eq!((left.clone(), right.clone()), (want.left, want.right));
    // And the moves are heard: macro 1 lowers osc1's level from 0.25 s, the mod wheel pans right from 0.4 s to 0.6 s.
    let before = rms(&left, 0.15, 0.24) + rms(&right, 0.15, 0.24);
    let after = rms(&left, 0.30, 0.39) + rms(&right, 0.30, 0.39);
    assert!(after < 0.6 * before, "macro1: {before} -> {after}");
    let balance = |a: f64, b: f64| rms(&right, a, b) / rms(&left, a, b);
    assert!(
        balance(0.45, 0.58) > 1.5 * balance(0.30, 0.39),
        "the mod wheel pans right: {} -> {}",
        balance(0.30, 0.39),
        balance(0.45, 0.58)
    );
}

#[test]
fn a_ramp_steps_every_segment_and_the_mod_wheel_lands_on_the_midi_grid() {
    let p = perf(
        r#"{"notes":[{"note":"A3","off_s":1}],"dur_s":1.5,"controls":[
            {"control":"macro2","time_s":0.1,"value":0},
            {"control":"modwheel","time_s":0.3,"value":0.5},
            {"control":"macro2","time_s":0.2,"value":1,"ramp":true},
            {"control":"modwheel","time_s":0.4,"value":1,"ramp":true},
            {"control":"macro2","time_s":2.0,"value":0}]}"#,
    );
    let r = p.to_render();
    let macro2: Vec<_> = r
        .controls
        .iter()
        .filter(|c| c.controller == Controller::Macro(enth_patch::MacroIndex::new(1).unwrap()))
        .collect();
    // 0 at 0.1 s, then one step at every 32-frame boundary strictly inside (0.1, 0.2), then 1 at 0.2 s; the move at
    // 2.0 s is past the clip's end and left out.
    let inside = (0..)
        .map(|k| f64::from(k) * 32.0 / SR)
        .skip_while(|t| *t <= 0.1)
        .take_while(|t| *t < 0.2)
        .count();
    assert_eq!(macro2.len(), inside + 2);
    assert_eq!((macro2[0].time_s, macro2[0].value), (0.1, 0.0));
    assert_eq!(macro2.last().map(|c| (c.time_s, c.value)), Some((0.2, 1.0)));
    assert!(macro2.windows(2).all(|w| w[1].value > w[0].value));
    // The mod wheel: every value is k/127 (what CC 1 gives the plugin), rising to 127/127.
    let wheel: Vec<_> = r
        .controls
        .iter()
        .filter(|c| c.controller == Controller::ModWheel)
        .collect();
    assert_eq!(wheel[0].value, 64.0 / 127.0);
    assert_eq!(wheel.last().unwrap().value, 1.0);
    for c in &wheel {
        assert_eq!(c.value, mod_wheel_grid(f64::from(c.value)), "{c:?}");
        assert!((0.3..=0.4).contains(&c.time_s));
    }
    // At most one step per 7-bit value: no repeated value in a row.
    assert!(wheel.windows(2).all(|w| w[0].value != w[1].value));
    // The segment the steps follow is the engine's.
    assert_eq!(enth_engine::SEG, 32);
}

/// The init saw with an LFO synced to the tempo on its pitch (`render_bpm.rs`'s).
fn synced_patch() -> Patch {
    let mut p = Patch::init();
    let mut lfo = ModuleInstance::new(ModuleId::new("lfo1").unwrap(), ModuleKind::Lfo);
    lfo.values[LfoParam::Sync.index()] = 1.0;
    lfo.values[LfoParam::Beats.index()] = Beats::EighthDotted.index() as f32;
    p.modulators.push(lfo);
    p.routes.push(Route {
        src: "lfo1".parse().unwrap(),
        dst: "osc1.fine".parse().unwrap(),
        depth: 80.0,
    });
    p
}

fn render_bytes(s: &Scratch, name: &str, patch: &str, perf: &str, extra: &[&str]) -> Vec<u8> {
    let out = s.path(&format!("{name}.wav"));
    let mut args = vec!["render", patch, "--perf", perf, "--out", &out];
    args.extend_from_slice(extra);
    let o = run(&args);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let _: RenderOut = round_trip(&o);
    std::fs::read(&out).unwrap()
}

#[test]
fn a_tempo_and_a_seed_in_the_file_play_like_the_flags_and_the_flags_win() {
    let s = Scratch::new("perf_controls_tempo_seed");
    let synced = s.write("synced.patch.json", &synced_patch().to_json());
    let plain = r#"{"notes":[{"note":"A3","off_s":1}],"dur_s":1.5}"#;
    let at_174 = r#"{"notes":[{"note":"A3","off_s":1}],"dur_s":1.5,"bpm":174}"#;
    let by_flag = render_bytes(&s, "a", &synced, plain, &["--bpm", "174"]);
    // The whole file is the same: the audio, and the chunk, which records the tempo either way.
    assert_eq!(render_bytes(&s, "b", &synced, at_174, &[]), by_flag);
    assert_ne!(render_bytes(&s, "c", &synced, plain, &[]), by_flag);
    let flag_wins = render_bytes(&s, "d", &synced, at_174, &["--bpm", "90"]);
    assert_eq!(
        flag_wins,
        render_bytes(&s, "e", &synced, plain, &["--bpm", "90"])
    );
    // The seed: the init saw's free-running phase comes from it.
    let init = s.new_patch("init", "init.patch.json");
    let seeded = r#"{"notes":[{"note":"A3","off_s":1}],"dur_s":1.5,"seed":7}"#;
    let by_seed = render_bytes(&s, "f", &init, plain, &["--seed", "7"]);
    assert_eq!(render_bytes(&s, "g", &init, seeded, &[]), by_seed);
    assert_ne!(render_bytes(&s, "h", &init, plain, &[]), by_seed);
    assert_eq!(
        render_bytes(&s, "i", &init, seeded, &["--seed", "9"]),
        render_bytes(&s, "j", &init, plain, &["--seed", "9"])
    );
    // A bad tempo in the file is the performance's error.
    let o = run(&[
        "render",
        &init,
        "--perf",
        r#"{"notes":[{"note":"A3","off_s":1}],"dur_s":1.5,"bpm":1000}"#,
    ]);
    assert_eq!(json(&o)["error"], "bad_perf", "{}", o.stdout);
}

#[test]
fn the_wav_chunk_keeps_the_moves_the_tempo_and_the_seed() {
    let s = Scratch::new("perf_controls_chunk");
    let (patch_text, _) = golden_mod_controls();
    let patch = s.write("case.patch.json", &patch_text);
    let text = mod_controls_perf().replace(r#""dur_s":1.0"#, r#""dur_s":1.0,"bpm":128,"seed":11"#);
    let file = s.write("perf.json", &text);
    let wav = s.path("a.wav");
    let o = run(&["render", &patch, "--perf", &file, "--out", &wav]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(json(&o)["seed"], 11);
    let meta = enth_cli::wav::decode(&std::fs::read(&wav).unwrap())
        .unwrap()
        .meta
        .expect("the enth chunk");
    let given: PerfFile = serde_json::from_str(&text).unwrap();
    assert_eq!(meta.perf.controls, given.controls);
    assert_eq!(
        (meta.perf.bpm, meta.perf.seed, meta.seed),
        (Some(128.0), Some(11), 11)
    );
    // The chunk's performance renders the same clip again, with no flag.
    let again = s.path("b.wav");
    let chunk = serde_json::to_string(&meta.perf).unwrap();
    let o = run(&["render", &patch, "--perf", &chunk, "--out", &again]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(samples(&wav), samples(&again));
    // Flags given at render time are recorded as played.
    let flagged = s.path("c.wav");
    let o = run(&[
        "render", &patch, "--perf", &file, "--bpm", "100", "--seed", "3", "--out", &flagged,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let meta = enth_cli::wav::decode(&std::fs::read(&flagged).unwrap())
        .unwrap()
        .meta
        .unwrap();
    assert_eq!((meta.perf.bpm, meta.perf.seed), (Some(100.0), Some(3)));
}

#[test]
fn a_performance_without_them_reads_renders_and_records_as_before() {
    let s = Scratch::new("perf_controls_old");
    let init = s.new_patch("init", "init.patch.json");
    let wav = s.path("a.wav");
    let o = run(&["render", &init, "--out", &wav]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let bytes = std::fs::read(&wav).unwrap();
    for key in [&b"controls"[..], b"\"bpm\"", b"\"seed\":", b"ramp"] {
        // The chunk holds the top-level `seed` of `enth.wavmeta/1`, once; the performance adds none.
        let count = bytes.windows(key.len()).filter(|w| *w == key).count();
        let want = usize::from(key == b"\"seed\":");
        assert_eq!(count, want, "{}", String::from_utf8_lossy(key));
    }
    let p = Perf::default_perf();
    let r = p.to_render();
    assert_eq!(r.controls, Vec::new());
    assert_eq!(
        r.tempo_bpm.to_bits(),
        enth_render::DEFAULT_TEMPO_BPM.to_bits()
    );
    let f = serde_json::to_string(&p.to_file()).unwrap();
    assert!(
        !f.contains("controls") && !f.contains("bpm") && !f.contains("seed"),
        "{f}"
    );
}

#[test]
fn bad_control_moves_are_usage_errors() {
    let s = Scratch::new("perf_controls_bad");
    let p = s.new_patch("init", "p.patch.json");
    let wrap = |controls: &str| {
        format!(r#"{{"notes":[{{"note":"A3","off_s":1}}],"dur_s":1.5,"controls":{controls}}}"#)
    };
    for bad in [
        r#"[{"control":"macro9","time_s":0,"value":0.5}]"#,
        r#"[{"control":"cutoff","time_s":0,"value":0.5}]"#,
        r#"[{"control":"macro1","time_s":-1,"value":0.5}]"#,
        r#"[{"control":"macro1","time_s":0,"value":1.5}]"#,
        r#"[{"control":"modwheel","time_s":0,"value":-0.1}]"#,
        r#"[{"control":"macro1","time_s":0.5,"value":0.1},{"control":"macro1","time_s":0.2,"value":0.3}]"#,
        r#"[{"control":"macro1","time_s":0.5,"value":0.1,"ramp":true}]"#,
        r#"[{"control":"macro1","time_s":0.5}]"#,
        r#"[{"control":"macro1","time_s":0.5,"value":0.1,"curve":"exp"}]"#,
    ] {
        let o = run(&["render", &p, "--perf", &wrap(bad)]);
        let e: ErrorOut = round_trip(&o);
        assert_eq!(
            (o.code, e.error.as_str()),
            (2, "bad_perf"),
            "{bad}: {}",
            o.stdout
        );
    }
    // Two controls interleave freely; only each one's own moves must be in order.
    let ok = wrap(
        r#"[{"control":"macro1","time_s":0.5,"value":0.1},{"control":"modwheel","time_s":0.2,"value":0.3},{"control":"macro1","time_s":0.6,"value":0.2,"ramp":true}]"#,
    );
    let o = run(&["render", &p, "--perf", &ok]);
    assert_eq!(o.code, 0, "{}", o.stdout);
}

#[test]
fn every_command_that_plays_a_performance_hears_the_moves() {
    let s = Scratch::new("perf_controls_commands");
    let (patch_text, _) = golden_mod_controls();
    let patch = s.write("case.patch.json", &patch_text);
    let moved = s.write("moved.json", &mod_controls_perf());
    let still = s.write(
        "still.json",
        r#"{"notes":[{"note":48,"vel":127,"on_s":0,"off_s":0.9},{"note":60,"vel":76,"on_s":0.05,"off_s":0.9}],"dur_s":1.0}"#,
    );
    let level = |args: &[&str]| {
        let o = run(args);
        assert_eq!(o.code, 0, "{args:?}: {}", o.stdout);
        json(&o)
    };
    // describe: macro 1 lowers the level for most of the clip.
    let lufs = |v: &serde_json::Value| v["loudness"]["lufs_i"].as_f64().unwrap();
    let d_moved = level(&["describe", &patch, "--perf", &moved]);
    let d_still = level(&["describe", &patch, "--perf", &still]);
    assert!(
        lufs(&d_moved) < lufs(&d_still) - 1.0,
        "{} vs {}",
        lufs(&d_moved),
        lufs(&d_still)
    );
    // check and step read the same.
    let expect = format!("loudness.lufs_i < {}", lufs(&d_still) - 1.0);
    for perf in [&moved, &still] {
        let o = run(&[
            "check", &patch, "--expect", &expect, "--perf", perf, "--no-fix",
        ]);
        assert_eq!(
            o.code,
            i32::from(perf != &moved),
            "check {perf}: {}",
            o.stdout
        );
    }
    let stepped = s.path("stepped.patch.json");
    let o = run(&[
        "step",
        &patch,
        "--set",
        "osc1.fine=0",
        "--expect",
        &expect,
        "--perf",
        &moved,
        "--out",
        &stepped,
        "--no-wav",
        "--no-fix",
    ]);
    assert_eq!(o.code, 0, "step: {}", o.stdout);
    // audition: the clip of the moved performance is quieter at its source and says how it was played.
    let dir = s.path("listen");
    let a = level(&[
        "audition",
        &patch,
        &patch,
        "--perf",
        &moved,
        "--labels",
        "moved,again",
        "--out",
        &dir,
    ]);
    let clip = &a["clips"][0];
    assert_eq!(
        clip["source"]["perf"]["controls"].as_array().unwrap().len(),
        5
    );
    let b = level(&[
        "audition",
        &patch,
        "--perf",
        &still,
        "--out",
        &s.path("listen2"),
    ]);
    let original = |v: &serde_json::Value| v["original"]["lufs"].as_f64().unwrap();
    assert!(original(clip) < original(&b["clips"][0]) - 1.0);
    // compare: the WAV rendered with the moves is the patch played with them (distance 0); its chunk carries them.
    let wav = s.path("moved.wav");
    level(&["render", &patch, "--perf", &moved, "--out", &wav]);
    let c = level(&["compare", "--target", &wav, &patch]);
    assert_eq!(c["distance"].as_f64(), Some(0.0), "{c}");
    // diff --describe and explain take it too.
    level(&["diff", &patch, &stepped, "--describe", "--perf", &moved]);
    level(&["explain", "osc1.level", "--patch", &patch, "--perf", &moved]);
}

#[test]
fn create_says_it_does_not_use_the_moves_the_tempo_or_the_seed() {
    let s = Scratch::new("perf_controls_create");
    let init = s.new_patch("init", "init.patch.json");
    let wav = s.path("t.wav");
    let o = run(&["render", &init, "--out", &wav]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let perf = r#"{"notes":[{"note":"C3","off_s":1.5}],"dur_s":3,"bpm":120,"seed":5,
        "controls":[{"control":"macro1","time_s":0.5,"value":1}]}"#;
    let o = run(&[
        "create",
        "--target",
        &wav,
        "--candidates",
        "2",
        "--budget",
        "8",
        "--perf",
        perf,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert!(
        o.stdout
            .contains("control moves (macros, mod wheel) are not used"),
        "{}",
        o.stdout
    );
    assert!(
        o.stdout.contains("bpm and seed are not used"),
        "{}",
        o.stdout
    );
}
