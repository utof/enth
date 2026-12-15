//! `enth spectrum` (lane SNP, 2026-12-14): a harmonic snapshot of a window of a sound, as the list of levels the
//! hidden `spectrum` oscillator takes. The round trip (render a known spectrum, snapshot the render, set the list
//! into a patch, read it back) at two pitches; a harmonic-rich tone under noise; an inharmonic glass; a second
//! instrument; the errors; the JSON shape.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, json, round_trip, run};
use enth_cli::schema::{GetOut, Reading, SpectrumSnapshotOut};
use insta::assert_json_snapshot;

/// A spectrum with levels across the range: strong, weak, off, and -55 dB near the bottom.
const LEVELS: &str = "0 -6 -9.5 off -12 -3 -20.5 -33.3 off -40 -18 -27 off -45 -50 -55 -30 -24 off -36 -42 -48 -21 -15";

/// `init` with its saw replaced by a spectrum holding `a`, phases reset (the same render every time).
fn spectrum_patch(s: &Scratch, name: &str, a: &str) -> String {
    let p = s.new_patch("init", name);
    let ops = format!(
        r#"[{{"remove": "osc1"}}, {{"add": "spectrum", "id": "spectrum1", "params": {{"phase_mode": "reset"}}}},
            {{"set": "spectrum1.a", "to": "{a}"}}]"#
    );
    let o = run(&["apply", &p, "--ops", &ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    p
}

fn levels(list: &str) -> Vec<Option<f64>> {
    let mut v: Vec<Option<f64>> = list
        .split_whitespace()
        .map(|e| {
            if e == "off" {
                None
            } else {
                Some(e.parse().unwrap())
            }
        })
        .collect();
    v.resize(24, None);
    v
}

fn get_text(p: &str, addr: &str) -> String {
    let out: GetOut = round_trip(&run(&["get", p, addr]));
    match out.values.get(addr) {
        Some(Reading::Text(t)) => t.clone(),
        other => panic!("{addr}: {other:?}"),
    }
}

/// Write a mono 32-bit float WAV at 48 kHz.
fn write_wav(path: &str, x: &[f32]) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for v in x {
        w.write_sample(*v).unwrap();
    }
    w.finalize().unwrap();
}

/// Partials `(ratio, dB)` on `f0` at 0.2 for 0 dB, plus white noise of standard deviation `noise` (a fixed LCG).
fn tone(f0: f64, partials: &[(f64, f64)], noise: f64, seconds: f64) -> Vec<f32> {
    let mut seed: u32 = 12345;
    (0..(seconds * 48_000.0) as usize)
        .map(|i| {
            let t = i as f64 / 48_000.0;
            let s: f64 = partials
                .iter()
                .enumerate()
                .map(|(j, (r, db))| {
                    0.2 * 10f64.powf(db / 20.0)
                        * (std::f64::consts::TAU * f0 * r * t + 0.3 * j as f64).sin()
                })
                .sum();
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let u = f64::from(seed >> 8) / f64::from(1u32 << 24) - 0.5;
            (s + noise * 12f64.sqrt() * u) as f32
        })
        .collect()
}

#[test]
fn a_rendered_spectrum_comes_back_through_a_snapshot_at_two_pitches() {
    let s = Scratch::new("spectrum_round_trip");
    let p = spectrum_patch(&s, "known.patch.json", LEVELS);
    let want = levels(LEVELS);
    for (note, start) in [("C3", "0.5"), ("G4", "800ms")] {
        let wav = s.path(&format!("known-{note}.wav"));
        let o = run(&[
            "render", &p, "--note", note, "--hold", "1.5", "--dur", "2", "--out", &wav,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let out: SpectrumSnapshotOut = round_trip(&run(&["spectrum", &format!("{wav}@{start}")]));
        assert_eq!(out.schema, "enth.spectrum/1");
        assert_eq!(out.pitch.note, note);
        assert_eq!(out.pitch.from, "yin");
        assert_eq!(out.confidence.level, "high", "{:?}", out.confidence);
        let mut worst = 0.0f64;
        for (h, w) in out.harmonics.iter().zip(&want) {
            match w {
                Some(db) => {
                    assert_eq!(h.status, "tracks", "{note} {h:?}");
                    let err = (h.level_db.unwrap() - db).abs();
                    worst = worst.max(err);
                    assert!(err < 0.05, "{note} h{}: {err} dB", h.k);
                }
                None => assert_eq!(h.listed, "off", "{note} {h:?}"),
            }
        }
        println!(
            "{note}: worst level error {worst:.4} dB over the {} set harmonics",
            want.iter().flatten().count()
        );
        // The list is the one that was set (rounded to 0.1 dB, which these levels are).
        assert_eq!(out.list, LEVELS, "{note}");
        // The op and the --set text put it into a patch; `get` reads the same list back.
        let q = s.new_patch("init", &format!("again-{note}.patch.json"));
        let o = run(&[
            "apply",
            &q,
            "--ops",
            r#"{"add": "spectrum", "id": "spectrum1"}"#,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let op = serde_json::to_string(&out.op).unwrap();
        let o = run(&["apply", &q, "--ops", &op]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        assert_eq!(get_text(&q, "spectrum1.a"), LEVELS);
        let o = run(&["apply", &q, "--set", &out.set.replace(".a=", ".b=")]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        assert_eq!(get_text(&q, "spectrum1.b"), LEVELS);
    }
}

#[test]
fn harmonics_under_noise_and_the_noise_beside_them() {
    let s = Scratch::new("spectrum_noise");
    // A saw-like series of 16 harmonics at 220 Hz, white noise of standard deviation 0.01 under it.
    let partials: Vec<(f64, f64)> = (1..=16)
        .map(|k| (f64::from(k), -20.0 * f64::from(k).log10()))
        .collect();
    let sigma = 0.01;
    let wav = s.path("noisy.wav");
    write_wav(&wav, &tone(220.0, &partials, sigma, 1.0));
    let out: SpectrumSnapshotOut = round_trip(&run(&[
        "spectrum",
        &format!("{wav}@0.3"),
        "--window",
        "300ms",
    ]));
    // The noise in a band one harmonic wide, against the loudest harmonic's power (0.2² / 2).
    let band = sigma * sigma * 220.0 / 24_000.0;
    let want_noise = 10.0 * (band / 0.02).log10();
    let mut noise_err = Vec::new();
    for (h, (_, db)) in out.harmonics.iter().zip(&partials) {
        assert_eq!(h.status, "tracks", "{h:?}");
        let snr = db - want_noise;
        let err = (h.level_db.unwrap() - db).abs();
        assert!(
            err < if snr > 30.0 { 0.1 } else { 0.5 },
            "h{} ({snr:.0} dB over the noise): {err}",
            h.k
        );
        noise_err.push(h.noise_db - want_noise);
    }
    let mean = noise_err.iter().sum::<f64>() / noise_err.len() as f64;
    println!(
        "noise: {want_noise:.2} dB per band expected, mean error {mean:+.2} dB, worst {:+.2}",
        noise_err
            .iter()
            .copied()
            .fold(0.0f64, |a, b| if b.abs() > a.abs() { b } else { a })
    );
    assert!(mean.abs() < 0.5, "{mean}");
    assert!(noise_err.iter().all(|e| e.abs() < 2.0), "{noise_err:?}");
    // Above harmonic 16 there is only noise; the list stops at 16.
    assert!(out.harmonics[16..].iter().all(|h| h.listed == "off"));
    assert_eq!(out.list.split_whitespace().count(), 16, "{}", out.list);
    let hnr = out.noise.hnr_db.unwrap();
    assert!(hnr > 25.0 && hnr < 40.0, "{hnr}");
}

#[test]
fn an_inharmonic_glass_is_reported_as_such() {
    let s = Scratch::new("spectrum_glass");
    let glass = [
        (1.0, 0.0),
        (2.32, -4.0),
        (4.25, -8.0),
        (6.63, -14.0),
        (9.38, -20.0),
    ];
    let wav = s.path("glass.wav");
    write_wav(&wav, &tone(523.25, &glass, 0.0, 0.6));
    let out: SpectrumSnapshotOut = round_trip(&run(&["spectrum", &format!("{wav}@0.1")]));
    assert_eq!(out.confidence.level, "low", "{:?}", out.confidence);
    assert!(
        out.confidence.reasons[0].starts_with("inharmonic"),
        "{:?}",
        out.confidence
    );
    // Only the first partial is a harmonic of the pitch; the others are not forced onto the grid.
    assert_eq!(out.list, "0");
    let ratios: Vec<f64> = out.peaks.off_grid.iter().map(|p| p.ratio).collect();
    for (r, _) in &glass[1..] {
        assert!(
            ratios.iter().any(|x| (x - r).abs() < 0.001),
            "{r}: {ratios:?}"
        );
    }
}

#[test]
fn a_second_instrument_is_named() {
    let s = Scratch::new("spectrum_mix");
    let a = tone(
        130.8128,
        &[(1.0, 0.0), (2.0, -6.0), (3.0, -10.0), (4.0, -14.0)],
        0.0,
        0.6,
    );
    let b = tone(369.99, &[(1.0, -3.0), (2.0, -9.0), (3.0, -13.0)], 0.0, 0.6);
    let wav = s.path("mix.wav");
    write_wav(
        &wav,
        &a.iter().zip(&b).map(|(x, y)| x + y).collect::<Vec<_>>(),
    );
    let out: SpectrumSnapshotOut = round_trip(&run(&["spectrum", &format!("{wav}@0.1")]));
    assert_eq!(out.pitch.note, "C3");
    let other = out.peaks.other_series.as_ref().expect("a second series");
    assert_eq!(other.note, "F#4");
    assert!(
        out.confidence
            .reasons
            .iter()
            .any(|r| r.contains("could come from a different instrument")),
        "{:?}",
        out.confidence
    );
    assert_ne!(out.confidence.level, "high");
}

#[test]
fn the_json_shape() {
    let s = Scratch::new("spectrum_shape");
    let p = spectrum_patch(&s, "choir.patch.json", "0 -6 0");
    let wav = s.path("choir.wav");
    let o = run(&[
        "render", &p, "--note", "A3", "--hold", "1", "--dur", "1.2", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&[
        "spectrum",
        &format!("{wav}@0.4"),
        "--window",
        "200ms",
        "--into",
        "spectrum2.b",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let v = json(&o);
    assert_eq!(v["list"], "0 -6 0");
    assert_eq!(v["op"]["set"], "spectrum2.b");
    s.settings()
        .bind(|| assert_json_snapshot!("spectrum_json", v));
    // The terminal view is a table.
    let t = run(&["spectrum", &format!("{wav}@0.4"), "--format", "table"]);
    assert!(
        t.stdout.contains("list") && t.stdout.contains("0 -6 0"),
        "{}",
        t.stdout
    );
}

#[test]
fn errors_teach() {
    let s = Scratch::new("spectrum_errors");
    let p = spectrum_patch(&s, "p.patch.json", "0 -6");
    let wav = s.path("p.wav");
    let o = run(&[
        "render", &p, "--note", "C3", "--hold", "0.5", "--dur", "1", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let cases: &[(&[&str], i32, &str)] = &[
        (&["--into", "spectrum1"], 2, "bad_into"),
        (&["--into", "spectrum1.c"], 2, "bad_into"),
        (&["--window", "5s"], 2, "bad_window"),
        (&["--window", "10ms"], 2, "bad_window"),
        (&["--note", "H9"], 2, "bad_note"),
        (&["--tolerance", "500ct"], 2, "bad_tolerance"),
    ];
    for (extra, code, err) in cases {
        let mut args = vec!["spectrum", wav.as_str()];
        args.extend_from_slice(extra);
        let o = run(&args);
        assert_eq!(o.code, *code, "{extra:?}: {}", o.stdout);
        assert_eq!(json(&o)["error"], *err, "{extra:?}");
        assert_ne!(json(&o)["hint"].as_str().unwrap(), "", "{extra:?}");
    }
    let o = run(&["spectrum", &format!("{wav}@0.99")]);
    assert_eq!(
        (o.code, json(&o)["error"].as_str().unwrap()),
        (3, "past_the_end"),
        "{}",
        o.stdout
    );
    let o = run(&["spectrum", &format!("{wav}@5")]);
    assert_eq!(
        (o.code, json(&o)["error"].as_str().unwrap()),
        (3, "past_the_end"),
        "{}",
        o.stdout
    );
    // After the release: silence.
    let long = s.path("long.wav");
    let o = run(&[
        "render", &p, "--note", "C3", "--hold", "0.2", "--dur", "3", "--out", &long,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&["spectrum", &format!("{long}@2.5")]);
    assert_eq!(
        (o.code, json(&o)["error"].as_str().unwrap()),
        (4, "silent_window"),
        "{}",
        o.stdout
    );
    let o = run(&["spectrum", &s.path("missing.wav")]);
    assert_eq!(o.code, 5, "{}", o.stdout);
    // A given pitch is used (and refined onto the harmonics).
    let out: SpectrumSnapshotOut =
        round_trip(&run(&["spectrum", &format!("{wav}@0.1"), "--note", "C3"]));
    assert_eq!(out.pitch.from, "note");
    assert_eq!(out.list, "0 -6");
    let out: SpectrumSnapshotOut =
        round_trip(&run(&["spectrum", &format!("{wav}@0.1"), "--hz", "130.8"]));
    assert_eq!(out.pitch.from, "hz");
}

/// Lane UIC: a sound file dropped on a `spectrum`'s profile or a `partials` table in the editor is measured by
/// `enth_import::run`, the code this command runs: the lists it prints are the ones the editor sets (the editor's side,
/// that it sets the shared code's lists in one undo step, is enth-ui's `tests/sounds.rs`).
#[test]
fn the_editors_drops_set_the_lists_this_command_prints() {
    let s = Scratch::new("spectrum_editor_drops");
    let harmonic = s.path("tone.wav");
    let partials: Vec<(f64, f64)> = (1..=8)
        .map(|k| (f64::from(k), -3.0 * f64::from(k - 1)))
        .collect();
    write_wav(&harmonic, &tone(220.0, &partials, 0.0, 1.0));
    let out: SpectrumSnapshotOut =
        round_trip(&run(&["spectrum", &harmonic, "--into", "spectrum1.b"]));
    let job = enth_import::Job::Harmonics {
        path: harmonic.clone().into(),
        start_s: 0.0,
    };
    match enth_import::run(&job, &|| false).unwrap() {
        enth_import::Read::Harmonics { list, moment } => {
            assert_eq!(list, out.list);
            assert!((moment.f0_hz - out.pitch.f0_hz).abs() < 0.01, "{moment:?}");
        }
        other => panic!("{other:?}"),
    }
    // A struck glass: its peaks decay, so the second window gives the decays.
    let glass = s.path("glass.wav");
    let ring: Vec<f32> = tone(
        523.25,
        &[(1.0, 0.0), (2.32, -4.0), (4.25, -8.0), (6.63, -14.0)],
        0.0,
        1.5,
    )
    .iter()
    .enumerate()
    .map(|(i, v)| v * (-(i as f32) / 48_000.0 / 0.6).exp())
    .collect();
    write_wav(&glass, &ring);
    let out: SpectrumSnapshotOut =
        round_trip(&run(&["spectrum", &glass, "--partials", "partials1"]));
    let bank = out.partials.expect("a bank");
    let job = enth_import::Job::Bank {
        path: glass.clone().into(),
        start_s: 0.0,
    };
    match enth_import::run(&job, &|| false).unwrap() {
        enth_import::Read::Bank {
            ratios,
            levels,
            decays,
            ..
        } => {
            assert_eq!(ratios, bank.ratios);
            assert_eq!(levels, bank.levels);
            assert_eq!(decays, bank.decays);
            assert!(decays.is_some(), "the second window read the decays");
        }
        other => panic!("{other:?}"),
    }
}
