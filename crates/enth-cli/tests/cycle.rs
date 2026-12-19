//! `enth spectrum FILE --cycle` (lane TEX, docs/agent-cli.md): a single-cycle wave or one frame of a frame set read as
//! a harmonic list, what a list cannot hold, and the op that sets it into a `spectrum` module. The waves are
//! synthesised here (no outside audio).
#![allow(
    clippy::disallowed_methods,
    reason = "tests read and write scratch files"
)]

mod common;

use common::{Scratch, json, round_trip, run};
use enth_cli::schema::{ErrorOut, SpectrumCycleOut};

const TAU: f64 = core::f64::consts::TAU;

/// One period of `n` samples: `Σ amp_k · sin(2π k t + phase_k)`, scaled to a peak of 0.9, as 16-bit.
fn wave(n: usize, harmonics: &[(usize, f64, f64)]) -> Vec<i16> {
    let x: Vec<f64> = (0..n)
        .map(|j| {
            let t = j as f64 / n as f64;
            harmonics
                .iter()
                .map(|&(k, a, ph)| a * (TAU * k as f64 * t + ph).sin())
                .sum()
        })
        .collect();
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter()
        .map(|v| (v / peak * 0.9 * 32767.0).round() as i16)
        .collect()
}

/// A band-limited saw: harmonics 1 to `top` at `1/k`, in sine phase.
fn saw(n: usize, top: usize) -> Vec<i16> {
    let h: Vec<(usize, f64, f64)> = (1..=top).map(|k| (k, 1.0 / k as f64, 0.0)).collect();
    wave(n, &h)
}

fn write_wav(path: &str, rate: u32, channels: &[Vec<i16>]) {
    let spec = hound::WavSpec {
        channels: channels.len() as u16,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..channels[0].len() {
        for ch in channels {
            w.write_sample(ch[i]).unwrap();
        }
    }
    w.finalize().unwrap();
}

fn cycle(args: &[&str]) -> SpectrumCycleOut {
    let mut all = vec!["spectrum"];
    all.extend_from_slice(args);
    all.push("--cycle");
    let o = run(&all);
    assert_eq!(o.code, 0, "{}", o.stdout);
    round_trip(&o)
}

fn refused(args: &[&str]) -> (i32, String) {
    let o = run(args);
    let e: ErrorOut = round_trip(&o);
    (o.code, e.error)
}

#[test]
fn a_band_limited_saw_is_its_list_and_fits() {
    let s = Scratch::new("cycle_saw");
    let f = s.path("saw.wav");
    write_wav(&f, 48_000, &[saw(2048, 24)]);
    let out = cycle(&[&f]);
    assert_eq!(out.schema, "enth.spectrum-cycle/1");
    assert_eq!(
        (out.source.frame_length, out.source.frames, out.source.frame),
        (2048, 1, 1)
    );
    // 1/k: 0, -6.0, -9.5, -12.0, … to -27.6 dB at 24 (16-bit quantising moves none by 0.05 dB).
    let want: Vec<String> = (1..=24)
        .map(|k: u32| {
            let db = -20.0 * f64::from(k).log10();
            let r = ((db * 10.0).round() / 10.0) as f32;
            if r == 0.0 {
                "0".to_owned()
            } else {
                format!("{r}")
            }
        })
        .collect();
    assert_eq!(out.list, want.join(" "));
    assert_eq!(out.set, format!("spectrum1.a={}", out.list));
    assert!(out.fits, "{:?}", out.needs_sampled_cycle);
    assert!(out.band.above_24_share < 1e-4, "{:?}", out.band);
    // A saw's spectrum in sine phase is a saw: the shape survives.
    assert!(
        (out.band.crest_24_db - out.band.crest_sine_db).abs() < 0.1,
        "{:?}",
        out.band
    );
    // 23.4375 Hz, printed to 4 significant digits.
    assert!((out.source.f0_hz - 48_000.0 / 2048.0).abs() < 0.01);
}

#[test]
fn what_a_list_cannot_hold_is_named() {
    let s = Scratch::new("cycle_reasons");
    // A naive (stepped) saw: 2.5 % of its power lies above harmonic 24.
    let naive: Vec<i16> = (0..2048)
        .map(|j| ((f64::from(j) / 2048.0 * 2.0 - 1.0) * 0.9 * 32767.0).round() as i16)
        .collect();
    let f = s.path("naive.wav");
    write_wav(&f, 48_000, &[naive]);
    let out = cycle(&[&f]);
    assert!(!out.fits);
    assert!(
        (0.02..0.03).contains(&out.band.above_24_share),
        "{:?}",
        out.band
    );
    assert_eq!(
        out.needs_sampled_cycle.len(),
        1,
        "{:?}",
        out.needs_sampled_cycle
    );
    assert!(out.needs_sampled_cycle[0].contains("above harmonic 24"));
    // The same magnitudes as the saw, every harmonic in cosine phase: a spike, not a ramp.
    let h: Vec<(usize, f64, f64)> = (1..=24).map(|k| (k, 1.0 / k as f64, TAU / 4.0)).collect();
    let f = s.path("spike.wav");
    write_wav(&f, 48_000, &[wave(2048, &h)]);
    let out = cycle(&[&f]);
    let saw_list = cycle(&[&{
        let g = s.path("saw.wav");
        write_wav(&g, 48_000, &[saw(2048, 24)]);
        g
    }])
    .list;
    assert_eq!(out.list, saw_list, "the same magnitudes, the same list");
    assert!(!out.fits);
    assert!(
        out.band.crest_24_db - out.band.crest_sine_db > 3.0,
        "{:?}",
        out.band
    );
    assert!(out.needs_sampled_cycle[0].contains("phases"));
}

#[test]
fn a_frame_set_reads_one_frame() {
    let s = Scratch::new("cycle_frames");
    // Four frames of 256 samples: harmonic 1, then 1+2, 1+3, 1+4 (equal levels).
    let mut table = Vec::new();
    for f in 0..4 {
        let mut h = vec![(1, 1.0, 0.0)];
        if f > 0 {
            h.push((f + 1, 1.0, 0.0));
        }
        table.extend(wave(256, &h));
    }
    // And 100 samples of a fifth frame that is not whole.
    table.extend(std::iter::repeat_n(0i16, 100));
    let f = s.path("table.wav");
    write_wav(&f, 44_100, &[table]);
    let out = cycle(&[&f, "--frame-length", "256", "--frame", "3"]);
    assert_eq!((out.source.frames, out.source.frame), (4, 3));
    assert_eq!(out.list, "0 off 0");
    assert!(
        out.notes.iter().any(|n| n.contains("100 samples")),
        "{:?}",
        out.notes
    );
    assert!(
        out.needs_sampled_cycle
            .iter()
            .any(|r| r.contains("scan of 4 frames"))
    );
    let last = cycle(&[&f, "--frame-length", "256", "--frame", "last"]);
    assert_eq!((last.source.frame, last.list.as_str()), (4, "0 off off 0"));
    let first = cycle(&[&f, "--frame-length", "256"]);
    assert_eq!(first.list, "0");
    // A pad's profile takes it too.
    let pad = cycle(&[&f, "--frame-length", "256", "--into", "pad1.b"]);
    assert_eq!(pad.op.set, "pad1.b");
    assert!(pad.hint.contains("\"add\": \"pad\""), "{}", pad.hint);
}

#[test]
fn channels_are_averaged_and_partials_take_the_first_sixteen() {
    let s = Scratch::new("cycle_stereo");
    let l = saw(1024, 24);
    let silent = vec![0i16; 1024];
    let f = s.path("stereo.wav");
    write_wav(&f, 48_000, &[l, silent]);
    let out = cycle(&[&f, "--partials"]);
    assert!(
        out.notes.iter().any(|n| n.contains("2 channels")),
        "{:?}",
        out.notes
    );
    let p = out.partials.expect("--partials");
    assert_eq!(p.into, "partials1");
    assert_eq!(p.ratios, "1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16");
    let first16: Vec<&str> = out.list.split(' ').take(16).collect();
    assert_eq!(p.levels, first16.join(" "));
    assert_eq!(p.decays, "hold");
    assert_eq!(
        p.set[1],
        format!("partials1.levels={}", p.levels),
        "{:?}",
        p.set
    );
}

#[test]
fn the_list_goes_into_a_spectrum_module() {
    let s = Scratch::new("cycle_apply");
    let f = s.path("saw.wav");
    write_wav(&f, 48_000, &[saw(600, 12)]);
    let out = cycle(&[&f, "--into", "spectrum1.b"]);
    let p = s.new_patch("init", "p.patch.json");
    let o = run(&[
        "apply",
        &p,
        "--ops",
        r#"[{"add": "spectrum", "id": "spectrum1"}]"#,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&["apply", &p, "--set", &out.set]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let o = run(&["get", &p, "spectrum1.b"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(
        json(&o)["values"]["spectrum1.b"],
        out.list.as_str(),
        "{}",
        o.stdout
    );
}

#[test]
fn refusals() {
    let s = Scratch::new("cycle_refusals");
    let f = s.path("saw.wav");
    write_wav(&f, 48_000, &[saw(512, 8)]);
    assert_eq!(
        refused(&["spectrum", &format!("{f}@0.001"), "--cycle"]),
        (2, "bad_start".to_owned())
    );
    assert_eq!(
        refused(&[
            "spectrum",
            &f,
            "--cycle",
            "--frame-length",
            "128",
            "--frame",
            "5"
        ]),
        (2, "bad_frame".to_owned())
    );
    assert_eq!(
        refused(&["spectrum", &f, "--cycle", "--frame-length", "1024"]),
        (3, "bad_cycle".to_owned())
    );
    assert_eq!(
        refused(&["spectrum", &f, "--cycle", "--into", "spectrum1.c"]),
        (2, "bad_into".to_owned())
    );
    // The window and the pitch are a snapshot's, not a cycle's.
    assert_eq!(run(&["spectrum", &f, "--cycle", "--window", "1s"]).code, 2);
    // Without --cycle the frame flags mean nothing.
    assert_eq!(run(&["spectrum", &f, "--frame", "2"]).code, 2);
    let quiet = s.path("dc.wav");
    write_wav(&quiet, 48_000, &[vec![1000i16; 256]]);
    assert_eq!(
        refused(&["spectrum", &quiet, "--cycle"]),
        (4, "silent_window".to_owned())
    );
}

/// D1 (fourth review, 2026-12-15): without `--frame-length`, a file longer than any single cycle (a wavetable of four
/// 2048-sample frames) is refused with the frame-length hint, never read as one period of 0.17 s; `--frame-length`
/// the file's own length still reads it whole, on purpose.
#[test]
fn a_frame_set_without_a_frame_length_is_refused() {
    let s = Scratch::new("cycle_long");
    let mut table = Vec::new();
    for k in 1..=4 {
        table.extend(wave(2048, &[(k, 1.0, 0.0)]));
    }
    let f = s.path("table.wav");
    write_wav(&f, 48_000, &[table]);
    let o = run(&["spectrum", &f, "--cycle"]);
    let e: ErrorOut = round_trip(&o);
    assert_eq!((o.code, e.error.as_str()), (3, "bad_cycle"), "{}", o.stdout);
    assert!(e.hint.contains("--frame-length 2048"), "{}", e.hint);
    assert!(e.message.contains("8192"), "{}", e.message);
    // Asked for: one period of the whole file.
    let whole = cycle(&[&f, "--frame-length", "8192"]);
    assert_eq!((whole.source.frames, whole.source.frame_length), (1, 8192));
    // A frame of it, as the hint says.
    let one = cycle(&[&f, "--frame-length", "2048", "--frame", "2"]);
    assert_eq!(one.list, "off 0");
    // A single cycle of 4096 samples (an 11.7 Hz period at 48 kHz) still reads as one.
    let long = s.path("long.wav");
    write_wav(&long, 48_000, &[saw(4096, 8)]);
    assert_eq!(cycle(&[&long]).source.frames, 1);
}
