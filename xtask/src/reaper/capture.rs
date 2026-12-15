//! `capture` (lane CAP, 2026-12-14): the passage an enth instance played over a REAPER time selection, captured by
//! the shipped "enth: export patch" action and built into a performance by `enth perf from-reaper`.
//!
//! `capture.lua` builds the project (an instance with no items of its own, fed by a MIDI send from a track holding a
//! note held across the span's start and a bend that starts before it; two macro envelopes) and captures it three
//! times: as built, after one envelope point moved, and with a JS gain stage after the instance and a JS MIDI
//! transposer before it. Here: the performance holds the sent notes with the held note's real note-on as a lead-in,
//! the bend and both macro curves; the moved point changes the performance's fingerprint and not the patch's; the
//! third receipt names both JS stages. Then REAPER's offline render of the passage is set against `enth render` of
//! the captured patch and performance: pitch and level over time, the onsets, and the residual of a sample-by-sample
//! comparison after alignment.

use std::path::{Path, PathBuf};

use super::audio::{Wav, rms, sine_hz};
use super::exchange::{enth, enth_binary};
use super::{Format, Report, Sandbox, chunk_env, render_project, run_script};

/// The scenario's patch: a reset-phase sine, macro 1 turning osc1 down, macro 2 tuning it up to 25 cents.
pub const PATCH: &str = include_str!("../../reaper/enth-capture.patch.json");
/// Patch B: macro 2 renamed ("Shimmer") and remapped (osc1.fine at 50 %).
pub const PATCH_B: &str = include_str!("../../reaper/enth-capture-b.patch.json");

/// Where the performance starts in the project (A3's note-on), and the span's end.
const WINDOW_START_S: f64 = 0.5;
const SPAN_END_S: f64 = 3.5;
/// The span's start in performance time.
const LEAD_IN_S: f64 = 1.0;
/// Stretches of the passage (performance time, s) for the sample comparison, with the residual a stretch must stay
/// under at lag 0 (dB below REAPER's level), or none when it is only reported.
const SEGMENTS: [(&str, f64, f64, Option<f64>); 5] = [
    ("a3-before-the-bend", 0.01, 0.49, Some(-60.0)),
    ("bend-and-macro1-ramp", 0.5, 1.3, None),
    ("bend-held", 1.3, 1.69, None),
    ("after-the-macro2-step", 1.71, 2.09, None),
    ("c4-with-the-macro2-curve", 2.31, 2.89, Some(-30.0)),
];
/// The measuring windows (s).
const WIN_S: f64 = 0.04;
const HOP_S: f64 = 0.02;

fn show(p: &Path) -> String {
    p.display().to_string()
}

fn read_json(path: &Path) -> serde_json::Value {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(serde_json::Value::Null)
}

fn near(v: &serde_json::Value, want: f64, tol: f64) -> bool {
    v.as_f64().is_some_and(|x| (x - want).abs() <= tol)
}

pub(super) fn run(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    chunk: Option<&String>,
    chunk_b: Option<&String>,
) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/capture");
    let bin = enth_binary(sb)?;
    let mut extra = chunk_env(chunk, chunk_b);
    extra.push(("ENTH_BIN", show(&bin)));
    let log = run_script(sb, report, format, "capture", "capture", "build", &extra);
    let base = |n: u32| log.data.get(&format!("capture-{n}")).map(PathBuf::from);
    let (Some(b1), Some(b2), Some(b3), Some(b4)) = (base(1), base(2), base(3), base(4)) else {
        report.add(
            &scope,
            "captures",
            false,
            "the script did not report four captures",
        );
        return Ok(());
    };
    let file = |b: &Path, ext: &str| PathBuf::from(format!("{}.{ext}", b.display()));
    let perf = read_json(&file(&b1, "perf.json"));
    let r1 = read_json(&file(&b1, "receipt.json"));
    let r2 = read_json(&file(&b2, "receipt.json"));
    let r3 = read_json(&file(&b3, "receipt.json"));
    let r4 = read_json(&file(&b4, "receipt.json"));
    perf_checks(report, &scope, &perf, &r1);

    // The moved point: the performance's fingerprint changes, the patch's does not.
    let fp =
        |r: &serde_json::Value, k: &str| r["fingerprints"][k].as_str().unwrap_or("").to_owned();
    let live = log
        .data
        .get("patch-fingerprint")
        .cloned()
        .unwrap_or_default();
    report.add(
        &scope,
        "patch-fingerprint-is-the-instance's",
        fp(&r1, "patch") == live && !live.is_empty(),
        format!("receipt {} / live {live}", fp(&r1, "patch")),
    );
    report.add(
        &scope,
        "envelope-edit-changes-perf-fingerprint-only",
        fp(&r1, "perf") != fp(&r2, "perf")
            && !fp(&r2, "perf").is_empty()
            && fp(&r1, "patch") == fp(&r2, "patch"),
        format!(
            "perf {} -> {}, patch {} -> {}",
            fp(&r1, "perf"),
            fp(&r2, "perf"),
            fp(&r1, "patch"),
            fp(&r2, "patch")
        ),
    );

    stale_check(sb, report, format, &bin, &log, (&b1, &b2), (&r1, &r2));

    // The chain: before the edit nothing is reported; with the JS stages, both are.
    let codes = |r: &serde_json::Value| -> Vec<(String, String)> {
        r["unrepresented"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|u| {
                        (
                            u["what"].as_str().unwrap_or("").to_owned(),
                            u["detail"].as_str().unwrap_or("").to_lowercase(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let c1 = codes(&r1);
    let c3 = codes(&r3);
    let has = |c: &[(String, String)], what: &str, word: &str| {
        c.iter().any(|(w, d)| w == what && d.contains(word))
    };
    report.add(
        &scope,
        "plain-chain-reports-nothing",
        c1.is_empty(),
        format!("{c1:?}"),
    );
    report.add(
        &scope,
        "fx-after-reported",
        has(&c3, "fx_after", "volume"),
        format!("{c3:?}"),
    );
    report.add(
        &scope,
        "midi-fx-before-reported",
        has(&c3, "fx_before", "transpose"),
        format!("{c3:?}"),
    );

    // Patch B: macro 2 was "Detune" (osc1.fine +25 %) at capture 3, and is "Shimmer" (+50 %) now.
    let c4 = codes(&r4);
    report.add(
        &scope,
        "remapped-macro-flagged",
        has(&c4, "macro_changed", "shimmer") && has(&c4, "macro_changed", "detune"),
        format!("{c4:?}"),
    );
    report.info(
        &scope,
        "lane-names",
        format!(
            "as drawn: {}; after the rename: {}",
            log.data.get("lane-names").cloned().unwrap_or_default(),
            log.data
                .get("lane-names-after-rename")
                .cloned()
                .unwrap_or_default()
        ),
    );

    // REAPER's render of the passage against `enth render` of the capture.
    render_project(sb, report, format, "capture", &format!("capture-{tag}.rpp"))?;
    let cli_wav = sb.out.join(format!("capture-{tag}-cli.wav"));
    let (code, v) = enth(
        &bin,
        &[
            "render",
            &show(&file(&b1, "patch.json")),
            "--perf",
            &show(&file(&b1, "perf.json")),
            "--out",
            &show(&cli_wav),
        ],
    );
    report.add(
        &scope,
        "cli-render",
        code == 0,
        format!("exit {code} {}", v["error"]),
    );
    let reaper_wav = sb.out.join(format!("render-capture-{tag}.wav"));
    match (Wav::read(&reaper_wav), Wav::read(&cli_wav)) {
        (Ok(r), Ok(c)) => compare(report, &scope, &r, &c),
        (r, c) => report.add(
            &scope,
            "renders",
            false,
            format!(
                "REAPER: {}, CLI: {}",
                r.err().unwrap_or_default(),
                c.err().unwrap_or_default()
            ),
        ),
    }
    Ok(())
}

/// The performance and the receipt of the first capture.
fn perf_checks(report: &mut Report, scope: &str, perf: &serde_json::Value, r: &serde_json::Value) {
    let notes = perf["notes"].as_array().cloned().unwrap_or_default();
    let note = |i: usize, k: &str| {
        notes
            .get(i)
            .map_or(serde_json::Value::Null, |n| n[k].clone())
    };
    report.add(
        scope,
        "sent-notes-with-lead-in",
        notes.len() == 2
            && note(0, "note") == "A3"
            && near(&note(0, "on_s"), 0.0, 1e-6)
            && near(&note(0, "off_s"), 2.1, 1e-6)
            && note(1, "note") == "C4"
            && near(&note(1, "on_s"), 2.3, 1e-6)
            && near(&note(1, "off_s"), 2.9, 1e-6)
            && near(&perf["dur_s"], 3.0, 1e-6),
        format!("{notes:?}, dur {}", perf["dur_s"]),
    );
    let route = r["sources"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["track_index"] == 1))
        .cloned()
        .unwrap_or_default();
    report.add(
        scope,
        "receipt-span-and-source",
        near(&r["lead_in_s"], LEAD_IN_S, 1e-6)
            && near(&r["window"]["start_s"], WINDOW_START_S, 1e-6)
            && r["counts"]["held_at_span_start"] == 1
            && route["route"] == "send 1 -> 2"
            && route["items"][0]["notes"] == 2,
        format!(
            "lead-in {}, window {}, held {}, route {} ({} notes), bend range {} ({})",
            r["lead_in_s"],
            r["window"],
            r["counts"]["held_at_span_start"],
            route["route"],
            route["items"][0]["notes"],
            r["bend_range"],
            r["bend_range_from"]
        ),
    );
    // The bend: a line from centre at 0.5 s to +100 cents at 1.3 s, back to centre at 2.1 s; 62.5 cents at the span.
    let bend = perf["bend"].as_array().cloned().unwrap_or_default();
    let at = |t: f64| {
        bend.iter()
            .filter(|p| near(&p["time_s"], t, 1e-6))
            .map(|p| p["cents"].as_f64().unwrap_or(f64::NAN))
            .collect::<Vec<_>>()
    };
    let start = &r["at_span_start"]["bend"][0]["cents"];
    report.add(
        scope,
        "bend-from-before-the-span",
        at(0.5).first().is_some_and(|c| c.abs() < 0.01)
            && at(1.3).iter().any(|c| (c - 100.0).abs() < 0.1)
            && at(2.1).last().is_some_and(|c| c.abs() < 0.01)
            && near(start, 62.5, 0.1),
        format!("{bend:?}; at the span's start {start} cents"),
    );
    let controls = perf["controls"].as_array().cloned().unwrap_or_default();
    let moves = |c: &str| {
        controls
            .iter()
            .filter(|m| m["control"] == c)
            .cloned()
            .collect::<Vec<_>>()
    };
    let m1 = moves("macro1");
    let m2 = moves("macro2");
    let macros_at = &r["at_span_start"]["macros"];
    report.add(
        scope,
        "macro1-line",
        near(
            &m1.first()
                .map_or(serde_json::Value::Null, |m| m["value"].clone()),
            0.2,
            1e-9,
        ) && m1.iter().any(|m| {
            m["ramp"] == true && near(&m["time_s"], 2.5, 1e-6) && near(&m["value"], 0.7, 1e-9)
        }) && near(&macros_at[0]["value"], 0.325, 1e-6),
        format!("{m1:?}; at the span's start {}", macros_at[0]),
    );
    let env2 = r["envelopes"]
        .as_array()
        .and_then(|e| e.iter().find(|e| e["target"] == "macro2"))
        .cloned()
        .unwrap_or_default();
    report.add(
        scope,
        "macro2-step-and-curve",
        m2.iter().any(|m| {
            m["ramp"].is_null() && near(&m["time_s"], 1.7, 1e-6) && near(&m["value"], 0.5, 1e-9)
        }) && m2.iter().filter(|m| m["ramp"] == true).count() >= 50
            && m2
                .iter()
                .any(|m| near(&m["time_s"], 2.7, 1e-6) && near(&m["value"], 1.0, 1e-9))
            && env2["how"] == "sampled",
        format!(
            "{} moves ({} ramps), how {}; first {:?}",
            m2.len(),
            m2.iter().filter(|m| m["ramp"] == true).count(),
            env2["how"],
            m2.iter().take(3).collect::<Vec<_>>()
        ),
    );
}

/// The frequency of each window, or `None` when it is too quiet.
fn track(x: &[f32], rate: u32) -> Vec<(f64, Option<f64>)> {
    let n = (WIN_S * f64::from(rate)) as usize;
    let hop = (HOP_S * f64::from(rate)) as usize;
    let mut out = Vec::new();
    let mut i = 0;
    while i + n <= x.len() {
        let w = &x[i..i + n];
        let level = rms(w);
        out.push((level, (level > 0.01).then(|| sine_hz(w, rate)).flatten()));
        i += hop;
    }
    out
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// The first sample after `from` (s) whose magnitude passes `threshold`, in seconds.
fn onset(x: &[f32], rate: u32, from: f64, threshold: f32) -> Option<f64> {
    let start = (from * f64::from(rate)) as usize;
    x.iter()
        .skip(start)
        .position(|s| s.abs() > threshold)
        .map(|i| (start + i) as f64 / f64::from(rate))
}

fn percentile(mut v: Vec<f64>, p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// REAPER's render from the window's start against the CLI's from 0.
fn compare(report: &mut Report, scope: &str, r: &Wav, c: &Wav) {
    let rate = r.rate;
    let reaper = r.window(WINDOW_START_S, SPAN_END_S);
    let cli = c.window(0.0, SPAN_END_S - WINDOW_START_S);
    if c.rate != rate || reaper.len() < cli.len().saturating_sub(64) || cli.is_empty() {
        report.add(
            scope,
            "renders",
            false,
            format!(
                "REAPER {} Hz, {:.3} s; CLI {} Hz, {:.3} s",
                rate,
                r.seconds(),
                c.rate,
                c.seconds()
            ),
        );
        return;
    }
    let len = reaper.len().min(cli.len());
    let (reaper, cli) = (&reaper[..len], &cli[..len]);
    // Pitch and level over time.
    let (tr, tc) = (track(reaper, rate), track(cli, rate));
    let mut cents = Vec::new();
    let mut levels = Vec::new();
    for ((lr, fr), (lc, fc)) in tr.iter().zip(&tc) {
        if let (Some(fr), Some(fc)) = (fr, fc) {
            cents.push((1200.0 * (fr / fc).log2()).abs());
        }
        if *lr > 0.003 || *lc > 0.003 {
            levels.push((db(*lr) - db(*lc)).abs());
        }
    }
    let (c50, c95, cmax) = (
        percentile(cents.clone(), 0.5),
        percentile(cents.clone(), 0.95),
        percentile(cents.clone(), 1.0),
    );
    report.add(
        scope,
        "pitch-matches-reaper",
        cents.len() > 80 && c50 < 1.0 && c95 < 5.0,
        format!(
            "|REAPER - CLI| over {} windows of {} ms: median {c50:.3} ct, 95th {c95:.3} ct, max {cmax:.3} ct",
            cents.len(),
            WIN_S * 1000.0
        ),
    );
    let (l50, l95, lmax) = (
        percentile(levels.clone(), 0.5),
        percentile(levels.clone(), 0.95),
        percentile(levels.clone(), 1.0),
    );
    report.add(
        scope,
        "level-matches-reaper",
        levels.len() > 80 && l50 < 0.5 && l95 < 2.0,
        format!(
            "|REAPER - CLI| level over {} windows: median {l50:.3} dB, 95th {l95:.3} dB, max {lmax:.3} dB",
            levels.len()
        ),
    );
    // Onsets: A3 at 0, C4 at 2.3 s.
    let mut detail = Vec::new();
    let mut ok = true;
    for (name, from) in [("A3", 0.0), ("C4", 2.2)] {
        let (a, b) = (
            onset(reaper, rate, from, 0.01),
            onset(cli, rate, from, 0.01),
        );
        if let (Some(a), Some(b)) = (a, b) {
            ok &= (a - b).abs() < 0.001;
            detail.push(format!(
                "{name} REAPER {a:.5} s, CLI {b:.5} s ({:+.3} ms)",
                (a - b) * 1000.0
            ));
        } else {
            ok = false;
            detail.push(format!("{name}: no onset"));
        }
    }
    report.add(scope, "onsets-match-reaper", ok, detail.join("; "));
    // Sample by sample, per stretch of the passage: at lag 0, and at the best lag within +-64 samples. A stretch
    // after a pitch glide keeps whatever phase the glide left, so only the stretches from a note-on with nothing
    // gliding before them are judged: there the two renders are the same samples.
    let mut whole = Vec::new();
    for (name, from, to, limit) in SEGMENTS {
        let (i, j) = (
            (from * f64::from(rate)) as usize,
            ((to * f64::from(rate)) as usize).min(len),
        );
        let a = &reaper[i..j];
        let res = |lag: i64| -> f64 {
            let d: Vec<f32> = a
                .iter()
                .enumerate()
                .map(|(k, x)| {
                    let b = usize::try_from((i + k) as i64 + lag)
                        .ok()
                        .and_then(|n| cli.get(n))
                        .copied()
                        .unwrap_or(0.0);
                    x - b
                })
                .collect();
            db(rms(&d) / rms(a).max(1e-12))
        };
        let at0 = res(0);
        let (lag, best) = (-64_i64..=64)
            .map(|l| (l, res(l)))
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .unwrap_or((0, at0));
        let detail = format!(
            "{from:.2}-{to:.2} s: {at0:.1} dB below REAPER's level at lag 0, {best:.1} dB at lag {lag} ({:+.3} ms)",
            lag as f64 * 1000.0 / f64::from(rate)
        );
        whole.push(format!("{name} {detail}"));
        match limit {
            Some(limit) => report.add(
                scope,
                &format!("same-samples-{name}"),
                at0 < limit,
                format!("{detail}; must be under {limit} dB"),
            ),
            None => report.info(scope, &format!("samples-{name}"), detail),
        }
    }
    let diff: Vec<f32> = reaper.iter().zip(cli).map(|(x, y)| x - y).collect();
    report.info(
        scope,
        "sample-residual",
        format!(
            "whole passage {:.1} dB below REAPER's level at lag 0",
            db(rms(&diff) / rms(reaper).max(1e-12))
        ),
    );
}

/// Lane EXC: `enth rpp audition` of the first save, made against capture 1's receipt, then `enth rpp check`: against
/// the same project and receipt every clip is fresh; against the project saved after one envelope point moved and
/// capture 2's receipt every clip is stale because the performance changed, and only that (the patch fingerprint is
/// the same).
fn stale_check(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    bin: &Path,
    log: &super::Log,
    (b1, b2): (&Path, &Path),
    (r1, r2): (&serde_json::Value, &serde_json::Value),
) {
    let tag = format.tag();
    let scope = format!("{tag}/capture");
    let file = |b: &Path, ext: &str| PathBuf::from(format!("{}.{ext}", b.display()));
    let (Some(project), Some(moved)) = (log.data.get("project"), log.data.get("moved-project"))
    else {
        report.add(&scope, "stale-check", false, "the script saved no projects");
        return;
    };
    let candidate = sb.out.join(format!("capture-b-{tag}.patch.json"));
    let out = sb.out.join(format!("capture-audition-{tag}"));
    let _ = std::fs::remove_dir_all(&out);
    let Ok(command) = super::rpp_audition::template(sb, &format!("{tag}-capture-audition-reaper"))
    else {
        return;
    };
    if std::fs::write(&candidate, PATCH_B).is_err() {
        report.add(&scope, "stale-check", false, "cannot write the candidate");
        return;
    }
    let span = |k: &str| r1["span"][k].as_f64().unwrap_or(0.0).to_string();
    let (start, end) = (span("start_s"), span("end_s"));
    let (code, v) = enth(
        bin,
        &[
            "rpp",
            "audition",
            project,
            &show(&candidate),
            "--labels",
            "shimmer",
            "--sources",
            "mix",
            "--start",
            &start,
            "--end",
            &end,
            "--performance",
            &show(&file(b1, "receipt.json")),
            "--reaper-command",
            &command,
            "--out",
            &show(&out),
        ],
    );
    report.add(
        &scope,
        "audition-records-fingerprints",
        code == 0
            && v["performance"]["fingerprint"] == r1["fingerprints"]["perf"]
            && v["patches"][0]["fingerprint"] == r1["fingerprints"]["patch"]
            && out.join("rpp-audition.json").exists(),
        format!(
            "exit {code} {} {}; performance {}, baseline {}",
            v["error"],
            v["message"],
            v["performance"]["fingerprint"],
            v["patches"][0]["fingerprint"]
        ),
    );
    if code != 0 {
        return;
    }
    let verdict = |c: &serde_json::Value| -> Vec<String> {
        c["clips"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|x| {
                        format!(
                            "{} {} {} {}",
                            x["label"].as_str().unwrap_or(""),
                            x["state"].as_str().unwrap_or(""),
                            x["why"],
                            x["unchecked"]
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let (code, same) = enth(
        bin,
        &[
            "rpp",
            "check",
            &show(&out),
            "--performance",
            &show(&file(b1, "receipt.json")),
        ],
    );
    report.add(
        &scope,
        "check-fresh-when-nothing-changed",
        code == 0
            && same["schema"] == "enth.rpp-check/2"
            && same["all_fresh"] == true
            && same["clips"].as_array().is_some_and(|c| {
                c.len() == 2
                    && c.iter()
                        .all(|x| x["unchecked"].as_array().is_some_and(Vec::is_empty))
            }),
        format!("exit {code} {}; {:?}", same["error"], verdict(&same)),
    );
    let (code, after) = enth(
        bin,
        &[
            "rpp",
            "check",
            &show(&out),
            "--project",
            moved,
            "--performance",
            &show(&file(b2, "receipt.json")),
        ],
    );
    report.add(
        &scope,
        "check-stale-for-the-performance-only",
        code == 0
            && after["stale"] == 2
            && after["clips"].as_array().is_some_and(|c| {
                c.iter()
                    .all(|x| x["why"] == serde_json::json!(["performance_changed"]))
            })
            && after["patch_now"]["fingerprint"] == v["patches"][0]["fingerprint"]
            && r2["fingerprints"]["patch"] == r1["fingerprints"]["patch"],
        format!(
            "exit {code} {}; {:?}; patch now {} (rendered {}); performance {} -> {}",
            after["error"],
            verdict(&after),
            after["patch_now"]["fingerprint"],
            v["patches"][0]["fingerprint"],
            r1["fingerprints"]["perf"],
            r2["fingerprints"]["perf"]
        ),
    );
}
