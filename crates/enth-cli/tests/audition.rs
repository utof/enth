//! `enth audition` and `enth create --listen` (lane AUD, 2026-12-14): the clips are mono 16-bit PCM WAVs at 24 kHz
//! of one length, level-matched within a tenth of a dB, the same bytes on every run and for any `--workers`, and the
//! output round-trips into `enth.audition/2` (and `enth.create/1` with its `listen`). The JSON snapshot is masked
//! (levels are the DSP's); the error snapshots pin each code's message and hint.
#![allow(
    clippy::disallowed_methods,
    reason = "tests read the clips and manifests they write"
)]

mod common;

use common::{Scratch, json, record, round_trip, round_trip_keeping, run, run_tty};
use enth_cli::schema::{AUDITION_EXACT, AuditionOut, CreateOut, ErrorOut};
use insta::assert_snapshot;
use serde_json::Value;

/// The create fixtures (lane S0s): `tone.wav` is 0.6 s of an A3 pluck, 16-bit mono at 48 kHz.
fn fixture(name: &str) -> String {
    format!(
        "{}/../enth-plugin/tests/fixtures/create/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// `tone.wav`, copied into the scratch directory (so the paths in the output are under `[TMP]`).
fn tone(s: &Scratch) -> String {
    let to = s.path("tone.wav");
    std::fs::copy(fixture("tone.wav"), &to).unwrap();
    to
}

/// A 2 s stereo WAV that `enth render` writes (f32, 48 kHz, with its `enth` chunk).
fn rendered(s: &Scratch) -> String {
    let p = s.new_patch("pluck_1osc", "ref.patch.json");
    let wav = s.path("ref.wav");
    let o = run(&[
        "render", &p, "--note", "A3", "--hold", "0.3s", "--dur", "2s", "--out", &wav,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    wav
}

/// A WAV's spec and samples.
fn read_wav(path: &str) -> (hound::WavSpec, Vec<i16>) {
    let mut r = hound::WavReader::open(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let spec = r.spec();
    let pcm = r.samples::<i16>().map(Result::unwrap).collect();
    (spec, pcm)
}

/// Check every clip file: mono, 16-bit integer PCM at `rate`, `frames` long; the files' bytes in order.
fn check_files(out: &AuditionOut, rate: u32, frames: usize) -> Vec<Vec<u8>> {
    out.clips
        .iter()
        .map(|c| {
            let f = c.file.as_deref().expect("--out writes every clip");
            let (spec, pcm) = read_wav(f);
            assert_eq!(
                (spec.channels, spec.bits_per_sample, spec.sample_rate),
                (1, 16, rate),
                "{f}"
            );
            assert_eq!(spec.sample_format, hound::SampleFormat::Int, "{f}");
            assert_eq!(pcm.len(), frames, "{f}");
            std::fs::read(f).unwrap()
        })
        .collect()
}

/// The spread of the clips' output loudness (dB).
fn spread(out: &AuditionOut) -> f64 {
    let l: Vec<f64> = out.clips.iter().map(|c| c.out.lufs.unwrap()).collect();
    l.iter().copied().fold(f64::MIN, f64::max) - l.iter().copied().fold(f64::MAX, f64::min)
}

#[test]
fn audition_is_listed_and_its_help_is_pinned() {
    let help = run(&["--help"]).stdout;
    assert!(help.contains("audition"), "{help}");
    let o = run(&["audition", "--help"]);
    let flags = o
        .stdout
        .split_once("Usage:")
        .map_or(o.stdout.as_str(), |(_, f)| f);
    Scratch::new("audition_help")
        .settings()
        .bind(|| assert_snapshot!("audition_help", flags));
    let v = json(&run(&["schema", "audition"]));
    assert_eq!(v["$id"], "enth.audition/2");
    for field in ["format", "level", "clips", "window_s", "notes", "hint"] {
        assert!(v["properties"][field].is_object(), "{field}: {v}");
    }
}

#[test]
fn two_templates_and_a_wav_become_matched_clips_of_one_length() {
    let s = Scratch::new("audition_three");
    let pluck = s.new_patch("pluck_1osc", "pluck.patch.json");
    let pad = s.new_patch("pad_2osc", "pad.patch.json");
    let wav = rendered(&s);
    let dir = s.path("clips");
    let o = run(&[
        "audition", &pluck, &pad, &wav, "--note", "A2", "--out", &dir, "--embed",
    ]);
    assert_eq!(o.code, 0, "{}\n{}", o.stdout, o.stderr);
    let out: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(out.schema, "enth.audition/2");
    assert_eq!(out.window_s, 3.0, "the default performance's length");
    let labels: Vec<&str> = out.clips.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        labels,
        ["A: pluck.patch.json", "B: pad.patch.json", "C: ref.wav"]
    );
    let files = check_files(&out, 24_000, 72_000);
    // Matched: every clip within a tenth of a dB of the target less the common cut; no sample above the ceiling.
    for c in &out.clips {
        let want = -20.0 + out.level.cut_db;
        assert!(
            (c.out.lufs.unwrap() - want).abs() < 0.1,
            "{}: {:?}",
            c.label,
            c.out
        );
        assert!(c.out.peak_dbfs.unwrap() <= -1.0 + 1e-3, "{:?}", c.out);
    }
    assert!(spread(&out) < 0.1, "{}", spread(&out));
    // Sources: a patch by its hash, performance and render; the WAV by how it was read and its `enth` chunk.
    let a = &out.clips[0].source;
    assert_eq!(a.kind, "patch");
    assert_eq!(a.patch_hash.as_ref().map(String::len), Some(64));
    assert_eq!(a.render.as_ref().unwrap().sample_rate, 48_000);
    assert_eq!(a.perf.as_ref().unwrap().dur_s, 3.0);
    let c = &out.clips[2];
    assert_eq!(c.source.kind, "audio");
    assert_eq!(
        c.source.decoded.as_deref(),
        Some("WAV, 32-bit, 48000 Hz, stereo")
    );
    assert!(c.source.wavmeta.is_some());
    assert!((c.source_s - 2.0).abs() < 1e-9 && !c.fade_out);
    assert!(out.notes.iter().any(|n| n.contains("ends 2.00 s into")));
    // The data URIs are the files.
    for (c, bytes) in out.clips.iter().zip(&files) {
        assert_eq!(
            c.data_uri.as_deref(),
            Some(enth_cli::listen::data_uri(bytes).as_str())
        );
    }
    // The manifest is the output without the data URIs.
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(s.path("clips/audition.json")).unwrap()).unwrap();
    let mut bare = json(&o);
    for c in bare["clips"].as_array_mut().unwrap() {
        c.as_object_mut().unwrap().remove("data_uri");
    }
    assert_eq!(manifest, bare);
    // Pinned without the data URIs (masked: the levels are the DSP's).
    let o = run(&[
        "audition", &pluck, &pad, &wav, "--note", "A2", "--out", &dir,
    ]);
    let mut settings = s.settings();
    settings.add_filter(r"lowered \d+\.\d dB", "lowered <num> dB");
    settings.bind(|| assert_snapshot!("audition_json", record(&s, &o, true)));
    // A terminal gets one line per clip.
    let t = run_tty(&["audition", &pluck, &wav, "--out", &s.path("tty")]);
    assert_eq!(t.code, 0, "{}", t.stdout);
    assert!(t.stdout.contains("A: pluck.patch.json"), "{}", t.stdout);
    assert!(t.stdout.contains("matched to -20 LUFS"), "{}", t.stdout);
}

#[test]
fn the_same_sources_give_the_same_bytes_for_any_worker_count() {
    let s = Scratch::new("audition_workers");
    let pluck = s.new_patch("pluck_1osc", "pluck.patch.json");
    let bass = s.new_patch("bass_sub", "bass.patch.json");
    let wav = tone(&s);
    let go = |dir: &str, workers: &str| {
        let d = s.path(dir);
        let o = run(&[
            "audition",
            &pluck,
            &bass,
            &wav,
            "--out",
            &d,
            "--workers",
            workers,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
        let out: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
        let files = check_files(&out, 24_000, 72_000);
        (o.stdout.replace(&d, "DIR"), files)
    };
    let one = go("w1", "1");
    assert_eq!(one, go("w1-again", "1"));
    assert_eq!(one, go("w3", "3"));
}

#[test]
fn starts_bands_sides_and_joins() {
    let s = Scratch::new("audition_views");
    let pluck = s.new_patch("pluck_1osc", "pluck.patch.json");
    let wav = rendered(&s);
    // A start inside the file: the window begins there, faded in; files alone take the shortest rest.
    let o = run(&["audition", &format!("{wav}@0.5"), &wav, "--embed"]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(out.window_s, 1.5);
    assert_eq!((out.clips[0].start_s, out.clips[0].fade_in), (0.5, true));
    assert_eq!((out.clips[1].start_s, out.clips[1].fade_in), (0.0, false));
    // Not matched: the level difference stays (one gain for every clip: `--gain` and the common cut).
    let bass = s.new_patch("bass_sub", "bass.patch.json");
    let o = run(&[
        "audition",
        &pluck,
        &bass,
        "--embed",
        "--no-match",
        "--gain",
        "-6",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let flat: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert!(!flat.level.matched && flat.level.target_lufs.is_none());
    assert_eq!(flat.level.extra_db, -6.0);
    assert!(
        flat.clips
            .iter()
            .all(|c| c.gain_db == flat.clips[0].gain_db)
    );
    let (p, b) = (&flat.clips[0], &flat.clips[1]);
    let heard = p.heard.lufs.unwrap() - b.heard.lufs.unwrap();
    let out = p.out.lufs.unwrap() - b.out.lufs.unwrap();
    assert!(
        heard.abs() > 1.0 && (heard - out).abs() < 0.05,
        "{heard} {out}"
    );
    // A band: high-passed at 1.5 kHz, said in the output; the side of a mono file is silent and noted.
    let o = run(&["audition", &pluck, "--embed", "--band", "1.5k-"]);
    let band: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    let b = band.band.as_ref().unwrap();
    assert_eq!((b.lo_hz, b.hi_hz), (Some(1500.0), None));
    let t = tone(&s);
    let o = run(&["audition", &t, "--embed", "--side"]);
    let side: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(side.view, "side");
    assert!(side.clips[0].out.lufs.is_none(), "{:?}", side.clips[0].out);
    assert!(
        side.notes.iter().any(|n| n.contains("mono")),
        "{:?}",
        side.notes
    );
    // Joined: one file, the parts at their offsets with the gap between.
    let dir = s.path("joined");
    let o = run(&[
        "audition", &pluck, &wav, "--dur", "1.5", "--concat", "--gap", "0.5", "--out", &dir,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let joined: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    let c = joined.concat.as_ref().unwrap();
    assert_eq!((c.gap_s, c.dur_s), (0.5, 3.5));
    let at: Vec<Option<f64>> = joined.clips.iter().map(|c| c.at_s).collect();
    assert_eq!(at, [Some(0.0), Some(2.0)]);
    assert!(joined.clips.iter().all(|c| c.file.is_none()));
    let (spec, pcm) = read_wav(c.file.as_deref().unwrap());
    assert_eq!(
        (
            spec.channels,
            spec.bits_per_sample,
            spec.sample_rate,
            pcm.len()
        ),
        (1, 16, 24_000, 84_000)
    );
}

/// Run `enth audition`, expecting the error `code` with exit `exit` and a hint; the snapshot text.
fn err(s: &Scratch, args: &[&str], exit: i32, code: &str) -> String {
    let mut a = vec!["audition"];
    a.extend_from_slice(args);
    let o = run(&a);
    let e: ErrorOut = round_trip(&o);
    assert_eq!(
        (o.code, e.exit, e.error.as_str()),
        (exit, exit, code),
        "{args:?}: {}",
        o.stdout
    );
    assert_ne!(e.hint, "", "{args:?}");
    record(s, &o, false)
}

#[test]
fn errors_say_what_to_do() {
    let s = Scratch::new("audition_errors");
    let p = s.new_patch("init", "p.patch.json");
    let wav = tone(&s);
    let text = s.write("notes.txt", "not a sound\n");
    let many: Vec<&str> = std::iter::repeat_n(p.as_str(), 17).collect();
    let mut many_args = many.clone();
    many_args.push("--embed");
    s.settings().bind(|| {
        assert_snapshot!("err_audition_no_output", err(&s, &[&p], 2, "no_output"));
        assert_snapshot!(
            "err_audition_bad_start",
            err(&s, &[&format!("{wav}@soon"), "--embed"], 2, "bad_start")
        );
        assert_snapshot!(
            "err_audition_bad_band",
            err(&s, &[&p, "--embed", "--band", "2k-200"], 2, "bad_band")
        );
        assert_snapshot!(
            "err_audition_bad_labels",
            err(
                &s,
                &[&p, &wav, "--embed", "--labels", "one"],
                2,
                "bad_labels"
            )
        );
        assert_snapshot!(
            "err_audition_past_the_end",
            err(&s, &[&format!("{wav}@1:00"), "--embed"], 3, "past_the_end")
        );
        assert_snapshot!(
            "err_audition_unknown_format",
            err(&s, &[&text, "--embed"], 3, "unknown_format")
        );
    });
    err(&s, &[&p, "--embed", "--rate", "96000"], 2, "bad_rate");
    err(&s, &[&p, "--embed", "--dur", "61"], 2, "bad_dur");
    err(&s, &[&p, "--embed", "--gain", "99"], 2, "bad_gain");
    err(&s, &[&p, "--embed", "--concat", "--gap", "9"], 2, "bad_gap");
    err(&s, &[&p, "--embed", "--workers", "0"], 2, "bad_workers");
    err(&s, &many_args, 2, "too_many_sources");
    err(&s, &[&s.path("none.wav"), "--embed"], 5, "file_not_found");
    // `--gap` needs `--concat` (clap's usage error).
    err(&s, &[&p, "--embed", "--gap", "1"], 2, "usage");
}

// ---------------------------------------------------------------------------------------------------------------
// `enth create --listen DIR`

/// `enth.create/1` prints its numbers exactly: the typed round trip without the rounding.
fn create_out(o: &enth_cli::Output) -> CreateOut {
    assert_eq!(o.code, 0, "{}\n{}", o.stdout, o.stderr);
    let v = json(o);
    let out: CreateOut = serde_json::from_value(v.clone())
        .unwrap_or_else(|e| panic!("does not match CreateOut: {e}\n{}", o.stdout));
    assert_eq!(
        serde_json::to_value(&out).unwrap(),
        v,
        "the typed object changed the output"
    );
    out
}

/// The record less `keys` and what depends on the clock (`elapsed_s`, each round's `seconds`).
fn without(v: &Value, keys: &[&str]) -> Value {
    let mut v = v.clone();
    let m = v.as_object_mut().unwrap();
    m.remove("elapsed_s");
    for k in keys {
        m.remove(*k);
    }
    if let Some(Value::Array(rounds)) = m.get_mut("rounds") {
        for r in rounds {
            r.as_object_mut().unwrap().remove("seconds");
        }
    }
    v
}

#[test]
fn create_listen_writes_the_target_and_the_candidates_aligned_and_matched() {
    let s = Scratch::new("create_listen");
    let wav = tone(&s);
    let base = [
        "create",
        "--target",
        wav.as_str(),
        "--candidates",
        "3",
        "--budget",
        "60",
        "--seed",
        "1",
    ];
    let dir = s.path("heard");
    let record_path = s.path("run.json");
    let mut a = base.to_vec();
    a.extend(["--listen", &dir, "--record", &record_path]);
    let o = run(&a);
    assert_eq!(o.code, 0, "{}\n{}", o.stdout, o.stderr);
    let out = create_out(&o);
    let heard = out.listen.as_ref().expect("--listen adds `listen`");
    let roles: Vec<&str> = heard.clips.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(roles[..2], ["target", "best"], "{roles:?}");
    assert!(heard.clips.len() >= 3, "{roles:?}");
    assert_eq!(heard.clips[0].source.scored, Some(true));
    let best = heard.clips[1].source.candidate.as_ref().unwrap();
    assert_eq!((best.role.as_str(), best.rank), ("best", Some(1)));
    assert_eq!(
        heard.clips[1].source.perf.as_ref(),
        Some(&out.played),
        "rendered with `played`"
    );
    // Every clip: the target's scored window, mono 16-bit at 24 kHz, the same length, matched within 0.1 dB.
    let frames = (heard.window_s * 24_000.0).round() as usize;
    check_files(heard, 24_000, frames);
    assert!(spread(heard) < 0.1, "{}", spread(heard));
    // The manifest is in `wrote` and the record carries the same `listen`.
    assert!(out.wrote.iter().any(|w| w.ends_with("heard/audition.json")));
    let rec: Value = serde_json::from_slice(&std::fs::read(&record_path).unwrap()).unwrap();
    assert_eq!(rec["listen"], json(&o)["listen"]);
    // Nothing else moves: the same job without --listen prints the same object and record less `listen` (and
    // `wrote` less the manifest).
    let plain_path = s.path("plain.json");
    let mut p = base.to_vec();
    p.extend(["--record", &plain_path]);
    let plain = json(&run(&p));
    let keys = ["listen", "wrote"];
    assert_eq!(without(&plain, &keys), without(&json(&o), &keys));
    let plain_rec: Value = serde_json::from_slice(&std::fs::read(&plain_path).unwrap()).unwrap();
    assert_eq!(without(&plain_rec, &keys), without(&rec, &keys));
    // The manifest is `listen` itself.
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(s.path("heard/audition.json")).unwrap()).unwrap();
    assert_eq!(manifest, rec["listen"]);
    // And the clips are the same bytes again.
    let again = s.path("again");
    let mut b = base.to_vec();
    b.extend(["--listen", &again, "--workers", "1"]);
    let o2 = run(&b);
    assert_eq!(o2.code, 0, "{}", o2.stdout);
    let out2 = create_out(&o2);
    let again_clips = &out2.listen.as_ref().unwrap().clips;
    assert_eq!(again_clips.len(), heard.clips.len(), "the same clips");
    for (x, y) in heard.clips.iter().zip(again_clips) {
        assert_eq!(
            std::fs::read(x.file.as_ref().unwrap()).unwrap(),
            std::fs::read(y.file.as_ref().unwrap()).unwrap(),
            "{}",
            x.label
        );
    }
}

#[test]
fn create_listen_into_a_file_is_refused_before_the_job() {
    let s = Scratch::new("create_listen_file");
    let wav = tone(&s);
    let file = s.write("taken.txt", "x\n");
    let o = run(&["create", "--target", &wav, "--listen", &file]);
    let e: ErrorOut = round_trip(&o);
    assert_eq!((o.code, e.error.as_str()), (2, "bad_out"), "{}", o.stdout);
}
