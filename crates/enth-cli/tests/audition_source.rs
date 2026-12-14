//! `enth.audition/2` (lane PRF, 2026-12-14): a clip says what kind of sound it is (`source.signal`, stated with
//! `--signals` for files), and a patch clip carries enough to be made again bit for bit: the performance as played
//! (its tempo and seed in it, printed exactly), the render settings with the engine version, the patch's exact hash.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read the clips and manifests they write"
)]

mod common;

use common::{Scratch, json, run};
use enth_cli::schema::{AuditionOut, PerfFile};
use enth_patch::catalogue::{Beats, LfoParam};
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch, Route};

/// The init saw with an LFO synced to the tempo on its pitch (the tempo is heard) and a macro on its level.
fn synced() -> Patch {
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
    p.routes.push(Route {
        src: "macro1".parse().unwrap(),
        dst: "osc1.level".parse().unwrap(),
        depth: 50.0,
    });
    p
}

/// Run `enth audition` and parse its object (exact under `perf` and `render`).
fn audition(args: &[&str]) -> (AuditionOut, serde_json::Value) {
    let mut all = vec!["audition"];
    all.extend_from_slice(args);
    let o = run(&all);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    let out: AuditionOut = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(
        enth_cli::out::to_value_keeping(&out, enth_cli::schema::AUDITION_EXACT),
        v,
        "the printed object is the type's"
    );
    (out, v)
}

#[test]
fn a_patch_clip_carries_what_it_takes_to_make_it_again() {
    let s = Scratch::new("audition_again");
    let patch = s.write("synced.patch.json", &synced().to_json());
    // Times and values no 4-digit rounding keeps, a ramp, and a tempo and a seed from the flags.
    let perf = s.write(
        "odd.perf.json",
        r#"{"notes":[{"note":"A2","vel":101,"on_s":0.0123456789,"off_s":1.23456789}],"dur_s":1.87654321,
            "controls":[{"control":"macro1","time_s":0.1,"value":0.123456789},
                        {"control":"macro1","time_s":0.9,"value":0.87654321,"ramp":true}]}"#,
    );
    let dir = s.path("clips");
    let (out, v) = audition(&[
        &patch, "--perf", &perf, "--bpm", "133.333", "--seed", "7", "--embed", "--out", &dir,
    ]);
    assert_eq!(out.schema, "enth.audition/2");
    let src = &out.clips[0].source;
    assert_eq!(src.signal, "synth");
    let played = src.perf.as_ref().unwrap();
    assert_eq!((played.bpm, played.seed), (Some(133.333), Some(7)));
    assert_eq!(played.notes[0].on_s.to_bits(), 0.0123456789f64.to_bits());
    assert_eq!(played.controls[0].value.to_bits(), 0.123456789f64.to_bits());
    assert_eq!(
        v["clips"][0]["source"]["perf"]["dur_s"].as_f64(),
        Some(1.87654321)
    );
    let render = src.render.as_ref().unwrap();
    assert_eq!(
        (render.sample_rate, render.seed, render.bpm),
        (48_000, 7, 133.333)
    );
    assert_eq!(render.engine, enth_patch::file::ENGINE_VERSION);
    // The manifest keeps the same exact numbers.
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/audition.json")).unwrap())
            .unwrap();
    assert_eq!(
        manifest["clips"][0]["source"]["perf"],
        v["clips"][0]["source"]["perf"]
    );
    // The recorded performance alone, no flags, makes the same clip; without its tempo it would not.
    let again = s.write("again.perf.json", &serde_json::to_string(played).unwrap());
    let (out2, _) = audition(&[&patch, "--perf", &again, "--embed"]);
    assert_eq!(out2.clips[0].data_uri, out.clips[0].data_uri);
    assert_eq!(out2.clips[0].source.perf.as_ref(), Some(played));
    let mut no_tempo: PerfFile = played.clone();
    no_tempo.bpm = None;
    let other = s.write(
        "other.perf.json",
        &serde_json::to_string(&no_tempo).unwrap(),
    );
    let (out3, _) = audition(&[&patch, "--perf", &other, "--seed", "7", "--embed"]);
    assert_ne!(
        out3.clips[0].data_uri, out.clips[0].data_uri,
        "the tempo is heard"
    );
    // A default render records no tempo or seed: the performance as given.
    let (plain, _) = audition(&[&patch, "--note", "A2", "--embed"]);
    let p = plain.clips[0].source.perf.as_ref().unwrap();
    assert_eq!((p.bpm, p.seed), (None, None));
}

#[test]
fn files_say_what_they_are() {
    let s = Scratch::new("audition_signals");
    let patch = s.new_patch("pluck_1osc", "p.patch.json");
    let rendered = s.path("p.wav");
    let o = run(&[
        "render", &patch, "--note", "A3", "--dur", "2s", "--out", &rendered,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let tone = s.path("tone.wav");
    std::fs::copy(
        format!(
            "{}/../enth-plugin/tests/fixtures/create/tone.wav",
            env!("CARGO_MANIFEST_DIR")
        ),
        &tone,
    )
    .unwrap();
    let kinds = |o: &AuditionOut| -> Vec<String> {
        o.clips.iter().map(|c| c.source.signal.clone()).collect()
    };
    // Unsaid: a patch is the synth, a WAV `enth render` wrote is too, any other file is unstated (and a note says so).
    let (o, _) = audition(&[&patch, &rendered, &tone, "--dur", "0.5", "--embed"]);
    assert_eq!(kinds(&o), ["synth", "synth", "unstated"]);
    assert!(
        o.notes
            .iter()
            .any(|n| n.starts_with("not said what C: tone.wav is")),
        "{:?}",
        o.notes
    );
    // Said: a mix beside the synth gets a note to judge the synth's part.
    let (o, _) = audition(&[
        &patch,
        &rendered,
        &tone,
        "--dur",
        "0.5",
        "--embed",
        "--signals",
        "-,track,mix",
    ]);
    assert_eq!(kinds(&o), ["synth", "track", "mix"]);
    assert!(
        o.notes
            .iter()
            .any(|n| n.starts_with("B: p.wav, C: tone.wav carry more than the synth")),
        "{:?}",
        o.notes
    );
    assert!(!o.notes.iter().any(|n| n.starts_with("not said")));
    let (o, _) = audition(&[&tone, "--signals", "reference", "--embed"]);
    assert_eq!(kinds(&o), ["reference"]);
    // Errors: a count that is not one per source, a kind that is not one, a patch said to be a mix.
    for (signals, want) in [
        ("mix", "--signals names 1 of 2 sources"),
        ("synth,mixx", "--signals: 'mixx' is not a kind of sound"),
        (
            "mix,-",
            "is a patch, rendered here as the synth alone, not 'mix'",
        ),
    ] {
        let o = run(&["audition", &patch, &tone, "--embed", "--signals", signals]);
        let v = json(&o);
        assert_eq!(
            (o.code, v["error"].as_str()),
            (2, Some("bad_signals")),
            "{signals}"
        );
        assert!(v["message"].as_str().unwrap().contains(want), "{v}");
    }
    let v = json(&run(&["audition", &tone, "--embed", "--signals", "mixx"]));
    assert_eq!(v["did_you_mean"][0], "mix");
}
