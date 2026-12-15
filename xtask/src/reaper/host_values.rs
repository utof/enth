//! `host-values` (lane PLG, 2026-12-15): what REAPER holds and shows for the macros after each way a patch reaches the
//! plugin, and what a later small move does (`xtask/reaper/host_values.lua` drives REAPER and logs; this module runs
//! the phases, `enth rpp apply` between them, the renders, and reads the results).
//!
//! The patches are two starters (`content/starters/`, lane PST) whose macros are not the host's defaults: P1
//! `bent-bass` (0.3, 0.5, 0.3, 0.4), P2 `sung-lead` (0.5, 0.2, 0.4, 0.3). For every step (a state load, a small move,
//! the live apply, REAPER's undo and redo of it, the `enth rpp apply` copy reopened) a row gives the 8 macros as the
//! host shows them, as the state saves them (`params`) and as the patch holds them, and whether the host shows the
//! patch. The renders after the load and after the move are set against `enth render` of P1 with macro 1 at the
//! patch's value, at the moved value and at the host's value plus the move: the note level and brightness (the
//! roughness, which follows the Edge macro's high band) say which one REAPER played.
//!
//! `modes`: an envelope on macro 1 in touch, latch and write mode while the transport plays and a load arrives (and,
//! as the control, a script's move of macro 1): the points the envelope has afterwards.
//!
//! [`HOST_SHOWS_THE_PATCH`] says whether the host is expected to show the patch's values after every load; while it is
//! `false` the rows are measurements (`info`), never failures.

use std::path::{Path, PathBuf};

use super::audio::{Notes, Wav, median_at};
use super::chunk::Saved;
use super::exchange::{enth, enth_binary};
use super::{Format, Log, Report, Sandbox, render_project, run_script};

/// Whether the plugin tells the host the patch's macro and slot values after every load (lane PLG). `false` reports
/// what the host shows as measurements; `true` makes them checks.
const HOST_SHOWS_THE_PATCH: bool = true;

/// The notes `host_values.lua` plays (every 0.125 s) and the ones measured (the first four are skipped: REAPER's offline
/// render may restart the plugin early).
const NOTES: usize = 32;
const MEASURED: [usize; 24] = [
    6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29,
];
/// The steps that dump a state, in order.
const STEPS: [&str; 6] = [
    "a-load", "a-touch", "b-apply", "d-undo", "d-redo", "b-touch",
];

fn show(p: &Path) -> String {
    p.display().to_string()
}

fn starter(sb: &Sandbox, name: &str) -> PathBuf {
    sb.root.join(format!("content/starters/{name}.patch.json"))
}

/// The patch's 8 macro values.
fn patch_macros(patch: &serde_json::Value) -> Vec<f64> {
    (0..8)
        .map(|i| patch["macros"][i]["value"].as_f64().unwrap_or(0.0))
        .collect()
}

fn list(v: &[f64]) -> String {
    v.iter()
        .map(|x| format!("{x:.3}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn parse(text: &str) -> Vec<f64> {
    text.split(',').filter_map(|x| x.parse().ok()).collect()
}

pub(super) fn run(sb: &Sandbox, report: &mut Report, format: Format) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/host-values");
    let (p1, p2) = (starter(sb, "bent-bass"), starter(sb, "sung-lead"));
    let p1_text = std::fs::read_to_string(&p1).map_err(|e| format!("{}: {e}", p1.display()))?;
    let chunk = super::chunk::write_state_chunk(&sb.out, "hv-p1", format, &p1_text)?;
    let extra = vec![
        ("ENTH_STATE_CHUNK_FILE", chunk),
        ("ENTH_HV_P1", show(&p1)),
        ("ENTH_HV_P2", show(&p2)),
    ];
    let live = run_script(
        sb,
        report,
        format,
        "host-values",
        "host_values",
        "live",
        &extra,
    );
    for name in ["load", "touch"] {
        render_project(
            sb,
            report,
            format,
            "host-values",
            &format!("hv-{tag}-{name}.rpp"),
        )?;
    }

    // `enth rpp apply`: P2's patch into the project saved with P1, then reopened.
    let bin = enth_binary(sb)?;
    let project = sb.out.join(format!("hv-{tag}-p1.rpp"));
    let copy = sb.out.join(format!("hv-{tag}-rpp.rpp"));
    let exported = sb.out.join(format!("hv-{tag}-p1-exported.patch.json"));
    let _ = std::fs::remove_file(&copy);
    let (code, v) = enth(
        &bin,
        &["rpp", "export", &show(&project), "--out", &show(&exported)],
    );
    let fp = v["fingerprint"].as_str().unwrap_or_default().to_owned();
    let (apply_code, _) = enth(
        &bin,
        &[
            "rpp",
            "apply",
            &show(&project),
            &show(&p2),
            "--fingerprint",
            &fp,
            "--out",
            &show(&copy),
        ],
    );
    report.add(
        &scope,
        "rpp-apply",
        code == 0 && apply_code == 0 && copy.exists(),
        format!("export exit {code} ({fp}), apply exit {apply_code}"),
    );
    let reopened = run_script(
        sb,
        report,
        format,
        "host-values",
        "host_values",
        "rpp",
        &extra,
    );
    let modes = run_script(
        sb,
        report,
        format,
        "host-values",
        "host_values",
        "modes",
        &extra,
    );

    facts(sb, report, format, &live, &reopened);
    renders(sb, report, format, &bin, &p1_text, &live);
    let p2_macro_1 = std::fs::read_to_string(&p2)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["macros"][0]["value"].as_f64())
        .unwrap_or(f64::NAN);
    automation(&sb.out, report, format, &modes, p2_macro_1);
    Ok(())
}

/// One row per step: the host's macros, the saved `params`, the patch's macros.
fn facts(sb: &Sandbox, report: &mut Report, format: Format, live: &Log, reopened: &Log) {
    let tag = format.tag();
    let scope = format!("{tag}/host-values");
    for step in STEPS.iter().copied().chain(["rpp"]) {
        let log = if step == "rpp" { reopened } else { live };
        let shown = parse(
            log.data
                .get(&format!("hv-{step}-host"))
                .map_or("", String::as_str),
        );
        let saved = Saved::read(&sb.out, format, &format!("hv-{step}"));
        let (params, patch) = match &saved {
            Ok(s) => (
                (1..=8)
                    .map(|i| s.param(&format!("macro_{i}")).unwrap_or(f64::NAN))
                    .collect::<Vec<_>>(),
                s.patch().map(|p| patch_macros(&p)).unwrap_or_default(),
            ),
            Err(_) => (Vec::new(), Vec::new()),
        };
        let agrees = shown.len() == 8
            && patch.len() == 8
            && shown.iter().zip(&patch).all(|(h, p)| (h - p).abs() < 1e-4);
        let text = log
            .data
            .get(&format!("hv-{step}-text"))
            .cloned()
            .unwrap_or_default();
        let detail = format!(
            "host shows {} (macro 1 \"{text}\"); saved params {}; patch {}",
            list(&shown),
            list(&params),
            list(&patch)
        );
        if HOST_SHOWS_THE_PATCH {
            report.add(&scope, &format!("{step}-host-shows-patch"), agrees, detail);
        } else {
            report.info(&scope, &format!("{step}-host-vs-patch"), detail);
        }
    }
    if let (Some(to), Ok(after)) = (
        live.data.get("hv-a-touch-to"),
        Saved::read(&sb.out, format, "hv-a-touch"),
    ) {
        let patch = after.patch().map(|p| patch_macros(&p)).unwrap_or_default();
        report.info(
            &scope,
            "a-touch-moves-macro-1-to",
            format!(
                "the host moved macro 1 to {to}; the patch now holds {:.4}",
                patch.first().copied().unwrap_or(f64::NAN)
            ),
        );
    }
}

/// REAPER's renders after the load and after the move, against `enth render` of P1 with macro 1 at several values.
fn renders(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    bin: &Path,
    p1_text: &str,
    live: &Log,
) {
    let tag = format.tag();
    let scope = format!("{tag}/host-values");
    let Ok(p1) = serde_json::from_str::<serde_json::Value>(p1_text) else {
        report.add(&scope, "p1-parses", false, "bent-bass is not JSON");
        return;
    };
    let own = p1["macros"][0]["value"].as_f64().unwrap_or(0.0);
    let moved_to: f64 = live
        .data
        .get("hv-a-touch-to")
        .and_then(|t| t.parse().ok())
        .unwrap_or(f64::NAN);
    // The CLI's one note (C3, 0.11 s) with macro 1 at `value`: its level and roughness.
    let cli = |value: f64| -> Option<(f64, f64)> {
        let mut p = p1.clone();
        p["macros"][0]["value"] = serde_json::json!(value);
        let file = sb.out.join(format!("hv-{tag}-cli-{value:.4}.patch.json"));
        let wav = sb.out.join(format!("hv-{tag}-cli-{value:.4}.wav"));
        std::fs::write(&file, p.to_string()).ok()?;
        let (code, _) = enth(
            bin,
            &[
                "render",
                &show(&file),
                "--note",
                "C3",
                "--vel",
                "100",
                "--hold",
                "0.11",
                "--dur",
                "0.3",
                "--out",
                &show(&wav),
            ],
        );
        if code != 0 {
            return None;
        }
        let w = Wav::read(&wav).ok()?;
        let n = Notes::measure(&w, 1);
        Some((n.rms[0], n.roughness[0]))
    };
    let mut candidates: Vec<(String, f64)> = vec![
        ("the patch's own".to_owned(), own),
        ("the patch's + 0.02".to_owned(), own + 0.02),
    ];
    if moved_to.is_finite() && (moved_to - own - 0.02).abs() > 1e-4 {
        candidates.push(("where the host moved it".to_owned(), moved_to));
    }
    let measured: Vec<_> = candidates
        .into_iter()
        .map(|(name, v)| {
            let m = cli(v);
            (name, v, m)
        })
        .collect();
    for which in ["load", "touch"] {
        let path = sb.out.join(format!("render-hv-{tag}-{which}.wav"));
        let Ok(wav) = Wav::read(&path) else {
            report.add(&scope, &format!("render-{which}"), false, show(&path));
            continue;
        };
        let notes = Notes::measure(&wav, NOTES);
        let (level, rough) = (
            median_at(&notes.rms, &MEASURED),
            median_at(&notes.roughness, &MEASURED),
        );
        let mut parts = Vec::new();
        let mut best: Option<(f64, f64)> = None;
        for (name, v, m) in &measured {
            if let Some((l, r)) = m {
                let db = 20.0 * (level / l).log10();
                let dr = (rough / r - 1.0) * 100.0;
                parts.push(format!(
                    "vs macro 1 = {v:.3} ({name}): level {db:+.2} dB, roughness {dr:+.1} %"
                ));
                let score = db.abs() + dr.abs() / 10.0;
                if best.is_none_or(|(s, _)| score < s) {
                    best = Some((score, *v));
                }
            }
        }
        report.info(
            &scope,
            &format!("render-{which}"),
            format!(
                "REAPER's notes: level {level:.4}, roughness {rough:.4}; {}; closest: macro 1 = {:.3}",
                parts.join("; "),
                best.map_or(f64::NAN, |(_, v)| v)
            ),
        );
    }
}

/// The values of a pass's envelope points (`"N points: t:v t:v ..."`).
fn point_values(points: &str) -> Vec<f64> {
    points
        .split_once(": ")
        .map(|(_, list)| {
            list.split_whitespace()
                .filter_map(|p| p.split_once(':').and_then(|(_, v)| v.parse().ok()))
                .collect()
        })
        .unwrap_or_default()
}

/// The envelope after each automation-mode pass. Checks (each pass loads P2 while the transport plays): the pass
/// played; the load recorded nothing: no point at P2's macro 1 in any mode, and in read, touch and latch mode the
/// envelope still has only its two points (write mode writes the parameter's value through the whole pass, as
/// REAPER does whatever happens).
fn automation(out: &Path, report: &mut Report, format: Format, modes: &Log, p2_macro_1: f64) {
    let scope = format!("{}/host-values", format.tag());
    report.info(
        &scope,
        "envelope-armed",
        modes
            .data
            .get("hv-envelope-arm")
            .cloned()
            .unwrap_or_default(),
    );
    for (mode, what) in [
        ("read", "load"),
        ("touch", "load"),
        ("touch", "script"),
        ("latch", "load"),
        ("latch", "script"),
        ("write", "load"),
        ("write", "script"),
    ] {
        let key = format!("hv-mode-{mode}-{what}");
        let patch_m1 = Saved::read(out, format, &key)
            .ok()
            .and_then(|s| s.patch())
            .and_then(|p| p["macros"][0]["value"].as_f64());
        report.info(
            &scope,
            &format!("{mode}-{what}"),
            format!(
                "played to {} s; {}; macro 1 after: host {}, patch {}",
                modes
                    .data
                    .get(&format!("{key}-played"))
                    .cloned()
                    .unwrap_or_default(),
                modes.data.get(&key).cloned().unwrap_or_default(),
                modes
                    .data
                    .get(&format!("{key}-host"))
                    .cloned()
                    .unwrap_or_default(),
                patch_m1.map_or("?".to_owned(), |v| format!("{v:.4}"))
            ),
        );
        let played: f64 = modes
            .data
            .get(&format!("{key}-played"))
            .and_then(|t| t.parse().ok())
            .unwrap_or(0.0);
        report.add(
            &scope,
            &format!("{mode}-{what}-played"),
            played >= 1.0,
            format!("the transport reached {played:.2} s (the action came at 0.6 s)"),
        );
        if what == "load" {
            let points = modes.data.get(&key).cloned().unwrap_or_default();
            let values = point_values(&points);
            let at_p2 = values
                .iter()
                .filter(|v| (*v - p2_macro_1).abs() < 1e-3)
                .count();
            let kept = mode == "write" || values.len() == 2;
            report.add(
                &scope,
                &format!("{mode}-load-records-nothing"),
                !values.is_empty() && at_p2 == 0 && kept,
                format!(
                    "{} points, {at_p2} at P2's macro 1 ({p2_macro_1}){}",
                    values.len(),
                    if mode == "write" {
                        ""
                    } else {
                        " (2 = the envelope as it was)"
                    }
                ),
            );
        }
    }
    let get = |k: &str| modes.data.get(k).cloned().unwrap_or_default();
    report.info(
        &scope,
        "read-mode-load",
        format!(
            "stopped at 1 s, envelope 0.25: macro 1 before the load {}, right after {}, 1 s later {}",
            get("hv-read-before"),
            get("hv-read-after-load"),
            get("hv-read-after-1s")
        ),
    );
}
