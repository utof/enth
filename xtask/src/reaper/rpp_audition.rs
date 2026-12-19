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

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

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
pub(super) fn template(sb: &Sandbox, label: &str) -> Result<String, String> {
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

/// What a folder holds (lane EXC): each file's size and modification time by its path under the folder, and the text
/// of its `.ini` files, so a REAPER run's writes into its resource folder can be listed.
#[derive(Default)]
struct Snapshot {
    files: BTreeMap<String, (u64, SystemTime)>,
    ini: BTreeMap<String, String>,
}

fn snapshot(dir: &Path) -> Snapshot {
    fn walk(root: &Path, dir: &Path, s: &mut Snapshot) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.filter_map(Result::ok) {
            let path = e.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                walk(root, &path, s);
                continue;
            }
            let rel = path.strip_prefix(root).map_or_else(|_| show(&path), show);
            if path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("ini"))
            {
                s.ini.insert(
                    rel.clone(),
                    std::fs::read_to_string(&path).unwrap_or_default(),
                );
            }
            s.files.insert(
                rel,
                (
                    meta.len(),
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                ),
            );
        }
    }
    let mut s = Snapshot::default();
    walk(dir, dir, &mut s);
    s
}

/// An `.ini` text as `[section] key` → value.
fn ini_keys(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            line.clone_into(&mut section);
        } else if let Some((k, v)) = line.split_once('=') {
            out.insert(format!("{section} {k}"), v.to_owned());
        }
    }
    out
}

/// The files `before` and `after` disagree on (`+` added, `-` removed, `~` changed), and for an `.ini` file the keys
/// that changed, with their values (to 60 characters).
fn changes(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let cut = |v: &str| v.chars().take(60).collect::<String>();
    let mut out = Vec::new();
    for (f, meta) in &after.files {
        match before.files.get(f) {
            None => out.push(format!("+{f}")),
            Some(old) if old != meta => out.push(format!("~{f}")),
            Some(_) => continue,
        }
        if let Some(text) = after.ini.get(f) {
            let (a, b) = (
                ini_keys(before.ini.get(f).map_or("", String::as_str)),
                ini_keys(text),
            );
            let mut keys: Vec<String> = Vec::new();
            for (k, v) in &b {
                match a.get(k) {
                    None => keys.push(format!("+{k}={}", cut(v))),
                    Some(o) if o != v => keys.push(format!("~{k}: {} -> {}", cut(o), cut(v))),
                    Some(_) => {}
                }
            }
            keys.extend(
                a.keys()
                    .filter(|k| !b.contains_key(*k))
                    .map(|k| format!("-{k}")),
            );
            if let Some(last) = out.last_mut() {
                let _ = write!(last, " ({} keys: {})", keys.len(), keys.join("; "));
            }
        }
    }
    out.extend(
        before
            .files
            .keys()
            .filter(|f| !after.files.contains_key(*f))
            .map(|f| format!("-{f}")),
    );
    out
}

/// `enth` run under Xvfb from the sandbox's folder with an empty home, as REAPER itself is: for `--reaper PATH`,
/// whose REAPER inherits the display.
fn enth_under_xvfb(
    bin: &Path,
    sb: &Sandbox,
    home: &Path,
    args: &[&str],
) -> (i32, serde_json::Value) {
    let _ = std::fs::create_dir_all(home);
    match Command::new("xvfb-run")
        .args(["-a", "-s", "-screen 0 1920x1080x24", "timeout", "-k", "5", "600"])
        .arg(bin)
        .args(args)
        .current_dir(&sb.home)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("GDK_BACKEND", "x11")
        .env("HOME", home)
        .stdin(Stdio::null())
        .output()
    {
        Ok(o) => (
            o.status.code().unwrap_or(-1),
            serde_json::from_slice(&o.stdout).unwrap_or_else(|_| {
                serde_json::json!({ "error": String::from_utf8_lossy(&o.stderr).chars().take(400).collect::<String>() })
            }),
        ),
        Err(e) => (-1, serde_json::json!({ "error": e.to_string() })),
    }
}

/// The largest sample difference between two renders, in dB below full scale (`-inf` when identical).
fn max_diff_db(a: &Wav, b: &Wav) -> f64 {
    let d = a
        .left
        .iter()
        .zip(&b.left)
        .chain(a.right.iter().zip(&b.right))
        .fold(0.0_f64, |m, (x, y)| m.max(f64::from((x - y).abs())));
    if a.left.len() != b.left.len() {
        return f64::INFINITY;
    }
    db(d)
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
    let reaper_home = sb.out.join(format!("{tag}-rpp-audition-reaper.home"));
    let (config_before, home_before) = (snapshot(&sb.home), snapshot(&reaper_home));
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
    // Lane EXC: what six command-line renders wrote into REAPER's resource folder (the portable sandbox: its config
    // lives beside the binary) and into the empty home it ran with.
    report.info(
        &scope,
        "config-written",
        format!("{:?}", changes(&config_before, &snapshot(&sb.home))),
    );
    report.info(
        &scope,
        "home-written",
        format!("{:?}", changes(&home_before, &snapshot(&reaper_home))),
    );
    report.add(
        &scope,
        "audition-ran",
        code == 0 && v["schema"] == "enth.rpp-audition/4",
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
    direct_and_throwaway(sb, report, format, &bin, &project, &candidate, (bm, cm));
    Ok(())
}

/// Lane EXC. `--reaper PATH` (REAPER run directly, the command itself under Xvfb), and `--reaper-config` (the template
/// with `-cfgfile {config}`) pointing at a throwaway copy of the config: both render the mix of the baseline and the candidate, which
/// must be what the template gave (`mix`: the main run's mix renders); and what each wrote into the sandbox's REAPER
/// folder.
fn direct_and_throwaway(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    bin: &Path,
    project: &Path,
    candidate: &Path,
    mix: (&Wav, &Wav),
) {
    let tag = format.tag();
    let scope = format!("{tag}/rpp-audition");
    let (start, end) = (START_S.to_string(), END_S.to_string());
    let reaper = sb.home.join(sb.reaper.file_name().unwrap_or_default());
    let same_as_template = |v: &serde_json::Value| -> Result<String, String> {
        let b = render(v, "baseline mix")?;
        let c = render(v, "brighter mix")?;
        let (db_b, db_c) = (max_diff_db(&b, mix.0), max_diff_db(&c, mix.1));
        if db_b < -100.0 && db_c < -100.0 {
            Ok(format!(
                "largest sample difference from the template's renders: {db_b:.1} and {db_c:.1} dBFS"
            ))
        } else {
            Err(format!(
                "the renders differ from the template's by up to {db_b:.1} and {db_c:.1} dBFS"
            ))
        }
    };

    // --reaper PATH, the command under Xvfb from the sandbox folder.
    let out = sb.out.join(format!("rpp-audition-direct-{tag}"));
    let _ = std::fs::remove_dir_all(&out);
    let before = snapshot(&sb.home);
    let began = std::time::Instant::now();
    let (code, v) = enth_under_xvfb(
        bin,
        sb,
        &sb.out.join(format!("{tag}-rpp-audition-direct.home")),
        &[
            "rpp",
            "audition",
            &show(project),
            &show(candidate),
            "--labels",
            "brighter",
            "--sources",
            "mix",
            "--start",
            &start,
            "--end",
            &end,
            "--reaper",
            &show(&reaper),
            "--out",
            &show(&out),
        ],
    );
    let wall = began.elapsed().as_secs_f64();
    let same = if code == 0 {
        same_as_template(&v)
    } else {
        Err(String::new())
    };
    report.add(
        &scope,
        "direct-reaper-path",
        code == 0
            && v["renders"]["reaper"] == show(&reaper).as_str()
            && v["renders"]["count"] == 2
            && same.is_ok(),
        format!(
            "exit {code} {} {}; {}; {wall:.1} s",
            v["error"],
            v["message"],
            same.clone().unwrap_or_else(|e| e)
        ),
    );
    report.info(
        &scope,
        "direct-config-written",
        format!("{:?}", changes(&before, &snapshot(&sb.home))),
    );

    // The template with -cfgfile: REAPER's resource folder is a throwaway one holding a copy of reaper.ini.
    let throwaway = sb.out.join(format!("{tag}-rpp-audition-cfgfile"));
    let _ = std::fs::remove_dir_all(&throwaway);
    if let Err(e) = std::fs::create_dir_all(&throwaway).and_then(|()| {
        std::fs::copy(sb.home.join("reaper.ini"), throwaway.join("reaper.ini")).map(|_| ())
    }) {
        report.add(
            &scope,
            "throwaway-config",
            false,
            format!("{}: {e}", show(&throwaway)),
        );
        return;
    }
    let Ok(command) = template(sb, &format!("{tag}-rpp-audition-cfgfile-reaper")) else {
        return;
    };
    let command = command.replace(" -nosplash ", " -cfgfile {config} -nosplash ");
    let out = sb.out.join(format!("rpp-audition-cfgfile-{tag}"));
    let _ = std::fs::remove_dir_all(&out);
    let (before, before_t) = (snapshot(&sb.home), snapshot(&throwaway));
    let began = std::time::Instant::now();
    let (code, v) = enth(
        bin,
        &[
            "rpp",
            "audition",
            &show(project),
            &show(candidate),
            "--labels",
            "brighter",
            "--sources",
            "mix",
            "--start",
            &start,
            "--end",
            &end,
            "--reaper-command",
            &command,
            "--reaper-config",
            &show(&throwaway.join("reaper.ini")),
            "--out",
            &show(&out),
        ],
    );
    let wall = began.elapsed().as_secs_f64();
    let written = changes(&before, &snapshot(&sb.home));
    let same = if code == 0 {
        same_as_template(&v)
    } else {
        Err(String::new())
    };
    report.add(
        &scope,
        "throwaway-config",
        code == 0 && same.is_ok() && written.is_empty(),
        format!(
            "exit {code} {} {}; {}; the sandbox's REAPER folder: {written:?}; {wall:.1} s",
            v["error"],
            v["message"],
            same.unwrap_or_else(|e| e)
        ),
    );
    report.info(
        &scope,
        "throwaway-config-written",
        format!("{:?}", changes(&before_t, &snapshot(&throwaway))),
    );
}
