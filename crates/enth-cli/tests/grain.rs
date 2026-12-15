//! The hidden `grain` generator in the CLI (lane TEX part 4, 2026-12-15): not listed, but usable by its key and address
//! in every command (`params`, `apply` with `add`, `set` and `route`, `asset add --to`, `get`, `render`, `audition`);
//! it renders in stereo, the same bits every time; with its asset stripped the patch still renders (the cloud is
//! silent) and says how to recover it, and recovering gives the same file. The sound is synthesised here.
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

/// A synthesised texture, 0.5 s at 48 kHz: two detuned partials under pseudo-random noise (a 32-bit LCG).
fn texture() -> Vec<i16> {
    let mut x: u32 = 77;
    (0..24_000)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from((x >> 16) as u16 as i16) / 32_768.0;
            let t = f64::from(i) / 48_000.0;
            let tone = enth_dsp::util::math::sin(2.0 * core::f64::consts::PI * 220.0 * t)
                + 0.5 * enth_dsp::util::math::sin(2.0 * core::f64::consts::PI * 331.0 * t);
            ((0.3 * tone + 0.2 * noise) * 20_000.0) as i16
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

/// The rendered WAV's channels and its peak and whether its channels differ.
fn read(path: &str) -> (u16, f64, bool) {
    let mut r = hound::WavReader::open(path).unwrap();
    let channels = r.spec().channels;
    let samples: Vec<f64> = match r.spec().sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().map(|s| f64::from(s.unwrap())).collect(),
        hound::SampleFormat::Int => r
            .samples::<i32>()
            .map(|s| f64::from(s.unwrap()) / 32_768.0)
            .collect(),
    };
    let peak = samples.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let differ = channels == 2 && samples.chunks(2).any(|f| f[0] != f[1]);
    (channels, peak, differ)
}

#[test]
fn the_hidden_grain_kind_works_by_key() {
    let params: ParamsOut = round_trip(&run(&["params", "grain"]));
    assert_eq!(params.kind, "grain");
    assert_eq!(params.section.as_deref(), Some("generators"));
    assert_eq!(params.params.len(), 13);
    let s = Scratch::new("grain_ops");
    let p = s.new_patch("init", "cloud.patch.json");
    let ops = r#"[
        {"set": "osc1.level", "to": "0%"},
        {"add": "grain", "id": "grain1", "params": {"length": "60ms", "density": "40Hz", "stereo_spread": "80%"}},
        {"set": "grain1.pitch_spread", "to": "0.3st"},
        {"set": "grain1.seed", "to": "7"},
        {"add": "lfo", "id": "lfo1"}, {"route": "lfo1 -> grain1.position", "depth": "20%"}
    ]"#;
    let o = run(&["apply", &p, "--ops", ops]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let out: GetOut = round_trip(&run(&[
        "get",
        &p,
        "grain1.length",
        "grain1.density",
        "grain1.stereo_spread",
        "grain1.seed",
        "grain1.track",
    ]));
    assert_eq!(text(&out, "grain1.length"), "60ms");
    assert_eq!(text(&out, "grain1.stereo_spread"), "80%");
    assert_eq!(text(&out, "grain1.track"), "on");

    // Without its asset it renders silence.
    let silent = s.path("silent.wav");
    let o = run(&[
        "render", &p, "--note", "A3", "--hold", "0.3", "--dur", "0.5", "--out", &silent,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(read(&silent).1, 0.0);

    // `asset add --to` gives it the sound: a stereo cloud, the same file on a second render.
    let wav = s.path("texture.wav");
    write_wav(&wav, &texture());
    let o = run(&[
        "asset",
        "add",
        &p,
        &wav,
        "--to",
        "grain1",
        "--source",
        "synthesised by the enth-cli tests",
        "--licence",
        "CC0-1.0",
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let added: AssetAddOut = round_trip(&o);
    assert_eq!(added.outcome, "added");
    let heard = s.path("heard.wav");
    let again = s.path("again.wav");
    for out in [&heard, &again] {
        let o = run(&[
            "render", &p, "--note", "A3", "--hold", "0.3", "--dur", "0.5", "--out", out,
        ]);
        assert_eq!(o.code, 0, "{}", o.stdout);
    }
    let (channels, loud, differ) = read(&heard);
    assert!(
        channels == 2 && loud > 0.05 && differ,
        "{channels} {loud} {differ}"
    );
    assert_eq!(
        std::fs::read(&heard).unwrap(),
        std::fs::read(&again).unwrap()
    );
    let clips = s.path("clips");
    let o = run(&[
        "audition", &p, "--note", "E3", "--hold", "0.2s", "--dur", "0.5s", "--out", &clips,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let a: AuditionOut = round_trip_keeping(&o, AUDITION_EXACT);
    assert_eq!(a.clips.len(), 1);

    // Stripped: it still renders (the cloud is silent) and says how to recover it; recovered, the same file.
    let stripped = s.path("stripped.patch.json");
    let o = run(&["asset", "strip", &p, "--out", &stripped]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    let quiet = s.path("quiet.wav");
    let o = run(&[
        "render", &stripped, "--note", "A3", "--hold", "0.3", "--dur", "0.5", "--out", &quiet,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(read(&quiet).1, 0.0);
    let said = format!("{}{}", o.stdout, o.stderr);
    assert!(
        said.contains("grain1") && said.contains("enth asset add"),
        "{said}"
    );
    let o = run(&["asset", "add", &stripped, &wav]);
    let rec: AssetAddOut = round_trip(&o);
    assert_eq!(rec.outcome, "recovered");
    let back = s.path("back.wav");
    let o = run(&[
        "render", &stripped, "--note", "A3", "--hold", "0.3", "--dur", "0.5", "--out", &back,
    ]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(
        std::fs::read(&back).unwrap(),
        std::fs::read(&heard).unwrap()
    );
}
