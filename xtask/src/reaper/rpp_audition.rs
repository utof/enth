//! `rpp-audition` (lane CAP, 2026-12-14): a passage rendered by REAPER itself, from copies of a saved project, with the
//! project's patch and a candidate, as the synth alone, its track and the mix (`enth rpp audition`).
//!
//! `rpp_audition.lua` builds and saves the project: the instance (a dark baseline: the low-pass at 400 Hz) on track 2
//! with a JS gain stage after it at -6 dB, fed two notes by a MIDI send from track 1, a MUTED track 3 holding a steady
//! JS tone, and a JS gain stage at -3 dB on the master; then the same project with the reference unmuted (the
//! control). Here `enth rpp audition` renders both through REAPER's
//! command line, the sandbox's REAPER under Xvfb given as `--reaper-command`. The checks: a brighter candidate (the
//! low-pass at 6 kHz) gives a track clip and a mix clip both brighter than the baseline's; the muted reference is not in
//! the mix (silence before the first note) while the unmuted one is; the synth clip skips the gain stage (6 dB louder
//! than the track) and the track skips the master's (3 dB louder than the mix); every clip covers the one window with
//! the notes at the same place; the project's bytes are the same afterwards and no copy is left beside it.

use std::path::{Path, PathBuf};

use super::audio::{Wav, rms, roughness};
use super::exchange::{enth, enth_binary};
use super::{Format, LAUNCH_TIMEOUT_SECS, Report, Sandbox, chunk_env, run_script};

/// The baseline, loaded into the instance: the sub bass with its low-pass at 400 Hz.
pub const PATCH: &str = include_str!("../../reaper/enth-rpp-audition.patch.json");
/// The candidate: the low-pass at 6 kHz.
pub const PATCH_BRIGHT: &str = include_str!("../../reaper/enth-rpp-audition-bright.patch.json");

/// The passage (project seconds): the first note-on to the last note-off; the window adds 0.5 s and 1.5 s.
const START_S: f64 = 0.6;
const END_S: f64 = 2.6;
const PRE_S: f64 = 0.5;
const TAIL_S: f64 = 1.5;
/// The render rate the command asks for.
const RATE: u32 = 48_000;

fn show(p: &Path) -> String {
    p.display().to_string()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

fn peak(x: &[f32]) -> f64 {
    x.iter().fold(0.0_f64, |m, s| m.max(f64::from(s.abs())))
}

/// The first sample at or after `from` (s) whose magnitude passes `threshold`, in seconds.
fn onset(x: &[f32], rate: u32, from: f64, threshold: f32) -> Option<f64> {
    let first = (from * f64::from(rate)) as usize;
    x.iter()
        .enumerate()
        .skip(first)
        .find(|(_, s)| s.abs() > threshold)
        .map(|(i, _)| i as f64 / f64::from(rate))
}

/// The sandbox's REAPER as a command template: as `run_reaper` launches it (Xvfb, no real display, an empty home).
fn template(sb: &Sandbox, label: &str) -> Result<String, String> {
    let home = sb.out.join(format!("{label}.home"));
    std::fs::create_dir_all(&home).map_err(|e| format!("{label}: {e}"))?;
    let q = |p: &Path| format!("'{}'", show(p).replace('\'', r"'\''"));
    Ok(format!(
        "cd {} && exec env -u DISPLAY -u WAYLAND_DISPLAY GDK_BACKEND=x11 HOME={} xvfb-run -a -s '-screen 0 1920x1080x24' timeout -k 5 {LAUNCH_TIMEOUT_SECS} {} -nosplash -newinst -renderproject {{project}}",
        q(&sb.home),
        q(&home),
        q(&sb.home.join(sb.reaper.file_name().unwrap_or_default())),
    ))
}

fn clip<'a>(v: &'a serde_json::Value, label: &str) -> Option<&'a serde_json::Value> {
    v["clips"]
        .as_array()
        .and_then(|c| c.iter().find(|c| c["label"] == label))
}

fn render(v: &serde_json::Value, label: &str) -> Result<Wav, String> {
    let path = clip(v, label)
        .and_then(|c| c["render"].as_str())
        .ok_or_else(|| format!("no clip '{label}'"))?;
    Wav::read(Path::new(path))
}

pub(super) fn run(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    chunk: Option<&String>,
) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/rpp-audition");
    let bin = enth_binary(sb)?;
    let log = run_script(
        sb,
        report,
        format,
        "rpp-audition",
        "rpp_audition",
        "build",
        &chunk_env(chunk, None),
    );
    let (Some(project), Some(unmuted)) = (
        log.data.get("project").map(PathBuf::from),
        log.data.get("unmuted").map(PathBuf::from),
    ) else {
        report.add(&scope, "projects", false, "the script saved no project");
        return Ok(());
    };
    let before = std::fs::read(&project).map_err(|e| format!("{}: {e}", show(&project)))?;
    let candidate = sb.out.join(format!("rpp-audition-bright-{tag}.patch.json"));
    std::fs::write(&candidate, PATCH_BRIGHT).map_err(|e| format!("{}: {e}", show(&candidate)))?;
    let out = sb.out.join(format!("rpp-audition-{tag}"));
    let _ = std::fs::remove_dir_all(&out);
    let command = template(sb, &format!("{tag}-rpp-audition-reaper"))?;
    let (start, end, pre, tail) = (
        START_S.to_string(),
        END_S.to_string(),
        PRE_S.to_string(),
        TAIL_S.to_string(),
    );
    let rate = RATE.to_string();
    let began = std::time::Instant::now();
    let (code, v) = enth(
        &bin,
        &[
            "rpp",
            "audition",
            &show(&project),
            &show(&candidate),
            "--labels",
            "brighter",
            "--start",
            &start,
            "--end",
            &end,
            "--pre",
            &pre,
            "--tail",
            &tail,
            "--render-rate",
            &rate,
            "--reaper-command",
            &command,
            "--out",
            &show(&out),
        ],
    );
    let wall = began.elapsed().as_secs_f64();
    report.add(
        &scope,
        "audition-ran",
        code == 0 && v["schema"] == "enth.rpp-audition/2",
        format!("exit {code} {} {}", v["error"], v["message"]),
    );
    if code != 0 {
        return Ok(());
    }
    let labels: Vec<String> = v["clips"]
        .as_array()
        .map(|c| {
            c.iter()
                .map(|c| c["label"].as_str().unwrap_or("").to_owned())
                .collect()
        })
        .unwrap_or_default();
    report.add(
        &scope,
        "six-clips",
        labels
            == [
                "baseline synth",
                "brighter synth",
                "baseline track",
                "brighter track",
                "baseline mix",
                "brighter mix",
            ],
        format!("{labels:?}"),
    );

    // The project: the same bytes, and no copy left beside it.
    let after = std::fs::read(&project).unwrap_or_default();
    let stem = project
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let left: Vec<String> = std::fs::read_dir(&sb.out)
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with(&format!("{stem}.enth-audition-")))
                .collect()
        })
        .unwrap_or_default();
    report.add(
        &scope,
        "project-bytes-unchanged",
        after == before && v["project_unchanged"] == true && left.is_empty(),
        format!(
            "{} bytes before, {} after, project_unchanged {}, copies left {left:?}",
            before.len(),
            after.len(),
            v["project_unchanged"]
        ),
    );
    let changes = &v["patches"][1]["changes"];
    report.add(
        &scope,
        "what-changed",
        changes.as_array().is_some_and(|c| {
            c.iter().any(|c| {
                c["target"] == "filter1.cutoff" && c["from"] == "400Hz" && c["to"] == "6kHz"
            })
        }),
        format!("{changes}"),
    );

    // The renders.
    let names = [
        "baseline synth",
        "brighter synth",
        "baseline track",
        "brighter track",
        "baseline mix",
        "brighter mix",
    ];
    let mut wavs = Vec::new();
    for n in names {
        match render(&v, n) {
            Ok(w) => wavs.push(w),
            Err(e) => {
                report.add(&scope, "renders-read", false, format!("{n}: {e}"));
                return Ok(());
            }
        }
    }
    let [bs, cs, bt, ct, bm, cm] = &wavs[..] else {
        return Ok(());
    };
    let window = END_S + TAIL_S - (START_S - PRE_S);
    let frames: Vec<usize> = wavs.iter().map(|w| w.left.len()).collect();
    let want = (window * f64::from(RATE)).round() as usize;
    report.add(
        &scope,
        "one-window",
        wavs.iter().all(|w| w.rate == RATE && w.finite())
            && frames.iter().all(|&f| f.abs_diff(want) <= 2),
        format!(
            "{frames:?} frames at {} Hz, want {want} ({window:.3} s)",
            wavs[0].rate
        ),
    );
    // The notes at the same place in every clip: A2's note-on is PRE_S into the window.
    let onsets: Vec<Option<f64>> = wavs
        .iter()
        .map(|w| onset(&w.left, w.rate, 0.0, 1e-3))
        .collect();
    let spread = onsets
        .iter()
        .flatten()
        .fold((f64::MAX, f64::MIN), |(lo, hi), &t| (lo.min(t), hi.max(t)));
    report.add(
        &scope,
        "aligned",
        onsets.iter().all(Option::is_some)
            && (spread.1 - spread.0) <= 0.001
            && (spread.0 - PRE_S).abs() <= 0.005,
        format!("first sound at {onsets:?} s (A2's note-on is at {PRE_S} s)"),
    );
    // Brighter where it should be: the first difference grows with the high end, whatever the level.
    let sound = |w: &Wav| w.window(PRE_S, END_S - START_S + PRE_S).to_vec();
    let bright = |a: &Wav, b: &Wav| roughness(&sound(b)) / roughness(&sound(a)).max(1e-12);
    let (rt, rm, rs) = (bright(bt, ct), bright(bm, cm), bright(bs, cs));
    report.add(
        &scope,
        "brighter-track",
        rt > 1.5,
        format!("roughness ratio candidate / baseline {rt:.3}"),
    );
    report.add(
        &scope,
        "brighter-mix",
        rm > 1.5,
        format!("roughness ratio candidate / baseline {rm:.3}"),
    );
    report.info(&scope, "brighter-synth", format!("roughness ratio {rs:.3}"));
    // The synth clip skips the -6 dB gain stage after the instance.
    let level = |w: &Wav| db(rms(&sound(w)));
    let (gs, gc) = (level(bs) - level(bt), level(cs) - level(ct));
    report.add(
        &scope,
        "synth-skips-the-gain-stage",
        (gs - 6.0).abs() < 0.2 && (gc - 6.0).abs() < 0.2,
        format!("synth minus track: baseline {gs:.3} dB, candidate {gc:.3} dB"),
    );
    // The master's gain stage (-3 dB) is in the mix and not in the track.
    let (ms, mc) = (level(bt) - level(bm), level(ct) - level(cm));
    report.add(
        &scope,
        "master-fx-in-the-mix-only",
        (ms - 3.0).abs() < 0.2 && (mc - 3.0).abs() < 0.2,
        format!("track minus mix: baseline {ms:.3} dB, candidate {mc:.3} dB"),
    );
    let bypassed = |i: usize| -> Vec<String> {
        v["sources"][i]["bypassed"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|x| x.as_str().unwrap_or("").to_owned())
                    .collect()
            })
            .unwrap_or_default()
    };
    report.add(
        &scope,
        "sources-say-what-was-bypassed",
        bypassed(0) == ["utility/volume", "master: utility/volume"]
            && bypassed(1) == ["master: utility/volume"]
            && bypassed(2).is_empty(),
        format!(
            "synth {:?}, track {:?}, mix {:?}",
            bypassed(0),
            bypassed(1),
            bypassed(2)
        ),
    );
    // The muted reference: nothing before the first note in the mix.
    let quiet = |w: &Wav| db(peak(w.window(0.0, PRE_S - 0.05)));
    report.add(
        &scope,
        "muted-reference-not-in-the-mix",
        quiet(bm) < -100.0 && quiet(cm) < -100.0,
        format!(
            "mix peak before the first note: baseline {:.1} dBFS, candidate {:.1} dBFS",
            quiet(bm),
            quiet(cm)
        ),
    );
    // The mix is the track through the master's -3 dB: what is left once that is taken out.
    let master = 10.0_f32.powf(-3.0 / 20.0);
    let residual = |m: &Wav, t: &Wav| {
        let d: Vec<f32> = m
            .left
            .iter()
            .zip(&t.left)
            .map(|(x, y)| x - y * master)
            .collect();
        db(rms(&d)) - db(rms(&m.left))
    };
    report.info(
        &scope,
        "mix-minus-track",
        format!(
            "baseline {:.1} dB, candidate {:.1} dB below the mix",
            residual(bm, bt),
            residual(cm, ct)
        ),
    );
    let gains: Vec<String> = v["clips"]
        .as_array()
        .map(|c| {
            c.iter()
                .map(|c| {
                    format!(
                        "{}: {} LUFS, peak {} dBFS, gain {} dB, {} s",
                        c["label"].as_str().unwrap_or(""),
                        c["original"]["lufs"],
                        c["original"]["peak_dbfs"],
                        c["gain_db"],
                        c["render_s"]
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    report.info(
        &scope,
        "clips",
        format!(
            "{}; {} renders in {} s ({wall:.1} s for the whole command)",
            gains.join("; "),
            v["renders"]["count"],
            v["renders"]["seconds"]
        ),
    );

    // The control: with the reference unmuted, its tone is in the mix before the first note.
    let out_u = sb.out.join(format!("rpp-audition-unmuted-{tag}"));
    let _ = std::fs::remove_dir_all(&out_u);
    let (code_u, u) = enth(
        &bin,
        &[
            "rpp",
            "audition",
            &show(&unmuted),
            "--sources",
            "mix",
            "--start",
            &start,
            "--end",
            &end,
            "--pre",
            &pre,
            "--tail",
            &tail,
            "--render-rate",
            &rate,
            "--reaper-command",
            &command,
            "--out",
            &show(&out_u),
        ],
    );
    let heard = (code_u == 0)
        .then(|| render(&u, "baseline mix").ok())
        .flatten()
        .map(|w| quiet(&w));
    report.add(
        &scope,
        "unmuted-reference-in-the-mix",
        heard.is_some_and(|d| d > -30.0),
        format!(
            "exit {code_u} {}; mix peak before the first note {heard:?} dBFS",
            u["error"]
        ),
    );
    Ok(())
}
