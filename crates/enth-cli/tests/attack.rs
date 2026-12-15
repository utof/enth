//! The hidden `attack` generator in the CLI (lane TEX, 2026-12-15): not listed, but usable by its key and address in
//! every command (`params`, `apply` with `add`, `set`, `route` and `use_asset`, `asset add --to`, `get`, `render`,
//! `audition`); with its asset stripped the patch still renders (the layer is silent) and says how to recover it. The
//! sound is synthesised here (no outside audio).
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, round_trip, round_trip_keeping, run};
use enth_cli::schema::{AUDITION_EXACT, AssetAddOut, AuditionOut, GetOut, ParamsOut, Reading};

fn text(out: &GetOut, key: &str) -> String {
    match out.values.get(key) {
        Some(Reading::Text(t)) => t.clone(),
        Some(other) => format!("{other:?}"),
        None => panic!("{key} missing"),
    }
}

/// A synthesised noise-and-click, 30 ms at 48 kHz: a full-scale first sample, then a decaying pseudo-random burst.
fn click() -> Vec<i16> {
    let mut x: u32 = 2024;
    (0..1_440)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from((x >> 16) as u16 as i16) / 32_768.0;
            let d = 1.0 - f64::from(i) / 1_440.0;
            let decay = d * d * d;
            if i == 0 {
                30_000
            } else {
                (noise * decay * 20_000.0) as i16
            }
        })
        .collect()
}

fn write_wav(path: &str, samples: &[i16]) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for &s in samples {
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
}

/// The peak of a rendered WAV (32-bit float or 16-bit).
fn peak(path: &str) -> f64 {
    let mut r = hound::WavReader::open(path).unwrap();
    match r.spec().sample_format {
        hound::SampleFormat::Float => r
            .samples::<f32>()
            .map(|s| f64::from(s.unwrap()).abs())
            .fold(0.0, f64::max),
        hound::SampleFormat::Int => r
            .samples::<i32>()
            .map(|s| f64::from(s.unwrap()).abs() / 32_768.0)
            .fold(0.0, f64::max),
    }
}

#[test]
fn the_hidden_attack_kind_works_by_key() {
    let params: ParamsOut = round_trip(&run(&["params", "attack"]));
    assert_eq!(params.kind, "attack");
    assert_eq!(params.section.as_deref(), Some("generators"));
    assert_eq!(params.params.len(), 9);
    let s = Scratch::new("attack_ops");
    let p = s.new_patch("init", "pluck.patch.json");
    let ops = r#"[
        {"set": "osc1.level", "to": "0%"},
        {"add": "attack", "id": "attack1", "params": {"length": "25ms", "fade": "5ms", "velocity": "0%"}},
        {"set": "attack1.track", "to": "on"},
        {"set": "attack1.root", "to": "57"},
        {"add": "lfo", "id": "lfo1"}, {"route": "lfo1 -> attack1.semi", "depth": "1%"}
    ]"#;
    let o = run(&["apply", &p, "--ops", ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&[
        "get",
        &p,
        "attack1.length",
        "attack1.fade",
        "attack1.track",
        "attack1.root",
        "attack1.velocity",
    ]));
    assert_eq!(text(&out, "attack1.length"), "25ms");
    assert_eq!(text(&out, "attack1.fade"), "5ms");
    assert_eq!(text(&out, "attack1.track"), "on");
    assert_eq!(text(&out, "attack1.velocity"), "0%");

    // Without its asset it renders silence (the oscillator is at 0 % too).
    let silent = s.path("silent.wav");
    let o = run(&[
        "render", &p, "--note", "A3", "--hold", "0.2", "--dur", "0.4", "--out", &silent,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(peak(&silent), 0.0);

    // `asset add --to` puts the sound in and gives it to the module; the render plays it.
    let wav = s.path("click.wav");
    write_wav(&wav, &click());
    let o = run(&[
        "asset",
        "add",
        &p,
        &wav,
        "--to",
        "attack1",
        "--source",
        "synthesised by the enth-cli tests",
        "--licence",
        "CC0-1.0",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let added: AssetAddOut = round_trip(&o);
    assert_eq!(added.outcome, "added");
    let id = added.asset.id.clone();
    let heard = s.path("heard.wav");
    let o = run(&[
        "render", &p, "--note", "A3", "--hold", "0.2", "--dur", "0.4", "--out", &heard,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let loud = peak(&heard);
    assert!(loud > 0.1, "{loud}");
    let clips = s.path("clips");
    let o = run(&[
        "audition", &p, "--note", "E3", "--hold", "0.2s", "--dur", "0.5s", "--out", &clips,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let a: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(a.clips.len(), 1);

    // `use_asset` by prefix takes it away and gives it back through `apply`.
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"use_asset": "attack1", "to": null}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&[
        "apply",
        &p,
        "--ops",
        &format!(r#"[{{"use_asset": "attack1", "to": "{}"}}]"#, &id[..10]),
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);

    // Stripped: it still renders (the layer is silent) and every command says how to recover it.
    let stripped = s.path("stripped.patch.json");
    let o = run(&["asset", "strip", &p, "--out", &stripped]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let quiet = s.path("quiet.wav");
    let o = run(&[
        "render", &stripped, "--note", "A3", "--hold", "0.2", "--dur", "0.4", "--out", &quiet,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(peak(&quiet), 0.0);
    let said = format!("{}{}", o.stdout, o.stderr);
    assert!(
        said.contains("attack1") && said.contains("enth asset add"),
        "{said}"
    );
    let o = run(&["asset", "add", &stripped, &wav]);
    let rec: AssetAddOut = round_trip(&o);
    assert_eq!(rec.outcome, "recovered");
    let back = s.path("back.wav");
    let o = run(&[
        "render", &stripped, "--note", "A3", "--hold", "0.2", "--dur", "0.4", "--out", &back,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(
        std::fs::read(&back).unwrap(),
        std::fs::read(&heard).unwrap()
    );

    // A near miss of the hidden key suggests nothing of it.
    let unknown = run(&["params", "atack"]);
    assert_ne!(unknown.code, 0);
    assert!(!unknown.stdout.contains("\"attack\""), "{}", unknown.stdout);
}
