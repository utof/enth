//! `patch-exchange` (lane PRF, 2026-12-14): a patch out of REAPER and back in, both ways the owner can do it.
//!
//! - **Live** (`scripts/reaper/enth_exchange.lua`, what the shipped "enth: export patch" and "enth: apply patch"
//!   scripts run), in `exchange.lua`'s `build` phase: the export is the injected patch byte for byte; a host move
//!   makes the export stale and an apply then is refused; the apply is one undo point and undo restores the patch.
//! - **The project file** (`enth rpp export|apply`, the CLI built here): on the project the build phase saved, the
//!   export has the live export's fingerprint and text; a stale fingerprint is refused and writes nothing; the apply
//!   writes a verified copy.
//! - Lane EXC: the edit cursor. The build phase saves the instance with the cursor at 0 s and at 3 s, macro 1 and slot
//!   2 automated: the saved texts differ, and the CLI reads one fingerprint from both, the live one (`cursor_checks`).
//! - Then, in a new REAPER process (`reopen`), the live save and the CLI's copy both hold B with the macro 1 envelope and
//!   the MIDI. The three projects are rendered: A plays A3, and the two B projects play what `enth render` of B plays
//!   (the CLI's prediction, a fifth up) to within 2 cents; in all three the macro 1 envelope still silences the notes
//!   after 2.5 s.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::audio::{Notes, Wav, median_at, sine_hz};
use super::{Format, Report, Sandbox, chunk_env, render_project, run_script};

/// Patch A, in the plugin's own serialisation: the pitch-bend sine with macro 1 routed to osc1's level at -100 %.
pub const PATCH_A: &str = include_str!("../../reaper/enth-exchange-a.patch.json");
/// Patch B: A a fifth up (`osc1.semi` 7).
pub const PATCH_B: &str = include_str!("../../reaper/enth-exchange-b.patch.json");

/// A3, the key `exchange.lua`'s notes play.
const A3_HZ: f64 = 220.0;
/// The notes `exchange.lua` writes (every 0.125 s), and the ones measured: before the envelope moves (the first two
/// are skipped: REAPER's offline render restarts the plugin about 30 ms in) and after it reached 1 at 2.5 s.
const NOTES: usize = 32;
const BEFORE: [usize; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13];
const AFTER: [usize; 10] = [21, 22, 23, 24, 25, 26, 27, 28, 29, 30];

/// The `enth` binary: built here (debug) unless `ENTH_BIN` names one.
pub(super) fn enth_binary(sb: &Sandbox) -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("ENTH_BIN") {
        return Ok(PathBuf::from(p));
    }
    let status = crate::cargo()
        .current_dir(&sb.root)
        .args(["build", "--locked", "-p", "enth-cli", "--bin", "enth"])
        .status()
        .map_err(|e| format!("cannot run cargo build: {e}"))?;
    if !status.success() {
        return Err("cargo build -p enth-cli failed".to_owned());
    }
    Ok(sb.target.join("debug/enth"))
}

/// One `enth` call: its exit code and its JSON.
pub(super) fn enth(bin: &Path, args: &[&str]) -> (i32, serde_json::Value) {
    match Command::new(bin).args(args).output() {
        Ok(o) => (
            o.status.code().unwrap_or(-1),
            serde_json::from_slice(&o.stdout).unwrap_or(serde_json::Value::Null),
        ),
        Err(e) => (-1, serde_json::json!({ "error": e.to_string() })),
    }
}

fn show(p: &Path) -> String {
    p.display().to_string()
}

pub(super) fn run(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    chunk_a: Option<&String>,
) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/patch-exchange");
    let a = sb.lua.join("enth-exchange-a.patch.json");
    let b = sb.lua.join("enth-exchange-b.patch.json");
    let mut extra = chunk_env(chunk_a, None);
    extra.push(("ENTH_EXCHANGE_A", show(&a)));
    extra.push(("ENTH_EXCHANGE_B", show(&b)));
    let log = run_script(
        sb,
        report,
        format,
        "patch-exchange",
        "exchange",
        "build",
        &extra,
    );

    // The project-file half, on the project the build phase saved (patch A).
    let bin = enth_binary(sb)?;
    let project = sb.out.join(format!("exchange-{tag}-a.rpp"));
    let copy = sb.out.join(format!("exchange-{tag}-cli.rpp"));
    let exported = sb.out.join(format!("exchange-{tag}-cli-a.patch.json"));
    let _ = std::fs::remove_file(&copy);
    let (code, v) = enth(
        &bin,
        &["rpp", "export", &show(&project), "--out", &show(&exported)],
    );
    let fp = v["fingerprint"].as_str().unwrap_or_default().to_owned();
    let live = log
        .data
        .get("live-fingerprint-a")
        .cloned()
        .unwrap_or_default();
    let text = std::fs::read_to_string(&exported).unwrap_or_default();
    report.add(
        &scope,
        "cli-export-equals-live",
        code == 0 && fp == live && text == PATCH_A,
        format!(
            "exit {code}, {fp} (live {live}), text is A: {}",
            text == PATCH_A
        ),
    );
    let (code, v) = enth(
        &bin,
        &[
            "rpp",
            "apply",
            &show(&project),
            &show(&b),
            "--fingerprint",
            "fp2:0000000000000000",
            "--out",
            &show(&copy),
        ],
    );
    report.add(
        &scope,
        "cli-stale-refused",
        code == 3 && v["error"] == "stale_fingerprint" && !copy.exists(),
        format!("exit {code}, {}", v["error"]),
    );
    let (code, v) = enth(
        &bin,
        &[
            "rpp",
            "apply",
            &show(&project),
            &show(&b),
            "--fingerprint",
            &fp,
            "--out",
            &show(&copy),
        ],
    );
    let envelopes = v["instance"]["envelopes"].as_array().map_or(0, Vec::len);
    report.add(
        &scope,
        "cli-apply-verified",
        code == 0 && v["verified"] == true && v["changed"] == true && envelopes == 1,
        format!(
            "exit {code}, {} -> {}, lines {}, envelopes {envelopes}",
            v["fingerprint_before"], v["fingerprint"], v["lines"]
        ),
    );
    let held = sb.out.join(format!("exchange-{tag}-cli-b.patch.json"));
    let (code, _) = enth(
        &bin,
        &["rpp", "export", &show(&copy), "--out", &show(&held)],
    );
    report.add(
        &scope,
        "cli-copy-holds-b",
        code == 0 && std::fs::read_to_string(&held).unwrap_or_default() == PATCH_B,
        format!("exit {code}: the copy's instance holds B byte for byte"),
    );
    // What the CLI predicts B plays: one A3 note rendered by `enth render`.
    let predicted = sb.out.join(format!("exchange-{tag}-predicted.wav"));
    let (code, _) = enth(
        &bin,
        &[
            "render",
            &show(&b),
            "--note",
            "A3",
            "--vel",
            "100",
            "--hold",
            "0.11",
            "--dur",
            "0.3",
            "--out",
            &show(&predicted),
        ],
    );
    report.add(&scope, "cli-render", code == 0, format!("exit {code}"));
    cursor_checks(sb, report, format, &bin, &log, &b);

    run_script(
        sb,
        report,
        format,
        "patch-exchange",
        "exchange",
        "reopen",
        &extra,
    );

    // The copy keeps A's render name: render it first and move its file.
    render_project(
        sb,
        report,
        format,
        "patch-exchange",
        &format!("exchange-{tag}-cli.rpp"),
    )?;
    let a_name = sb.out.join(format!("render-exchange-{tag}-a.wav"));
    let cli_name = sb.out.join(format!("render-exchange-{tag}-cli.wav"));
    let _ = std::fs::rename(&a_name, &cli_name);
    render_project(
        sb,
        report,
        format,
        "patch-exchange",
        &format!("exchange-{tag}-a.rpp"),
    )?;
    render_project(
        sb,
        report,
        format,
        "patch-exchange",
        &format!("exchange-{tag}-live.rpp"),
    )?;
    checks(&sb.out, report, format, &predicted);
    Ok(())
}

/// Lane EXC: the instance saved with the edit cursor at 0 s and at 3 s (macro 1 and slot 2 automated). The saved
/// patch texts differ (the envelopes' values at the cursor), and the CLI reads one fingerprint from both, the live
/// one; an apply on the later save with the earlier export's fingerprint is accepted.
fn cursor_checks(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    bin: &Path,
    log: &super::Log,
    b: &Path,
) {
    let tag = format.tag();
    let scope = format!("{tag}/patch-exchange");
    let get = |k: &str| log.data.get(k).cloned().unwrap_or_default();
    let at = |n: u32| sb.out.join(format!("exchange-{tag}-cursor{n}.rpp"));
    let (k0, l0) = enth(bin, &["rpp", "list", &show(&at(0))]);
    let (k3, l3) = enth(bin, &["rpp", "list", &show(&at(3))]);
    let fp = |l: &serde_json::Value| {
        l["instances"][0]["fingerprint"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let live = get("cursor0-fingerprint");
    report.add(
        &scope,
        "cli-cursor-fingerprint-equals-live",
        k0 == 0 && k3 == 0 && fp(&l0) == fp(&l3) && fp(&l0) == live && live.starts_with("fp2:"),
        format!("cursor 0 s {}, 3 s {}, live {live}", fp(&l0), fp(&l3)),
    );
    report.add(
        &scope,
        "cli-host-driven",
        l0["instances"][0]["host_driven"] == serde_json::json!(["macro1", "slot2 osc1.pw"]),
        format!("{}", l0["instances"][0]["host_driven"]),
    );
    let text = |n: u32| {
        let out = sb.out.join(format!("exchange-{tag}-cursor{n}.patch.json"));
        let (code, _) = enth(bin, &["rpp", "export", &show(&at(n)), "--out", &show(&out)]);
        (code, std::fs::read_to_string(&out).unwrap_or_default())
    };
    let ((c0, t0), (c3, t3)) = (text(0), text(3));
    report.add(
        &scope,
        "cli-cursor-texts-differ",
        c0 == 0 && c3 == 0 && !t0.is_empty() && t0 != t3,
        format!(
            "the two saves' patch texts differ (scheme 1: {} and {})",
            get("cursor0-scheme1"),
            get("cursor3-scheme1")
        ),
    );
    let copy = sb.out.join(format!("exchange-{tag}-cursor3-cli.rpp"));
    let _ = std::fs::remove_file(&copy);
    let (code, v) = enth(
        bin,
        &[
            "rpp",
            "apply",
            &show(&at(3)),
            &show(b),
            "--fingerprint",
            &fp(&l0),
            "--out",
            &show(&copy),
        ],
    );
    report.add(
        &scope,
        "cli-cursor-apply-accepted",
        code == 0 && v["forced"] == false && v["verified"] == true,
        format!("exit {code} {}", v["error"]),
    );
    report.info(
        &scope,
        "cursor-push",
        format!(
            "REAPER put the envelopes' values at the new cursor into the saved patch within {} s",
            get("cursor-push-s")
        ),
    );
}

fn checks(out: &Path, report: &mut Report, format: Format, predicted: &Path) {
    let tag = format.tag();
    let scope = format!("{tag}/patch-exchange");
    let cents_of = |hz: f64| 1200.0 * (hz / A3_HZ).log2();
    let Some(want) = Wav::read(predicted)
        .ok()
        .and_then(|w| sine_hz(w.window(0.01, 0.10), w.rate))
        .map(cents_of)
    else {
        report.add(
            &scope,
            "cli-prediction",
            false,
            "the CLI's render has no steady pitch",
        );
        return;
    };
    report.add(
        &scope,
        "cli-prediction",
        (want - 700.0).abs() < 2.0,
        format!("enth render of B plays {want:+.2} ct from A3 (a fifth: +700)"),
    );
    for (which, target, name) in [
        ("a", 0.0, "a-plays-a"),
        ("live", want, "live-apply-sounds-as-the-cli-predicts"),
        ("cli", want, "cli-copy-sounds-as-the-cli-predicts"),
    ] {
        let path = out.join(format!("render-exchange-{tag}-{which}.wav"));
        let wav = match Wav::read(&path) {
            Ok(w) if w.finite() && w.seconds() >= 3.9 => w,
            Ok(w) => {
                report.add(
                    &scope,
                    name,
                    false,
                    format!("{}: {:.2} s", path.display(), w.seconds()),
                );
                continue;
            }
            Err(e) => {
                report.add(&scope, name, false, e);
                continue;
            }
        };
        let cents = Notes::cents(&wav, NOTES, A3_HZ);
        let mut sounded: Vec<f64> = BEFORE.iter().filter_map(|&i| cents[i]).collect();
        sounded.sort_by(f64::total_cmp);
        let got = (!sounded.is_empty()).then(|| sounded[sounded.len() / 2]);
        report.add(
            &scope,
            name,
            got.is_some_and(|c| (c - target).abs() < 2.0),
            match got {
                Some(c) => format!(
                    "{c:+.2} ct from A3 over {} notes (want {target:+.2})",
                    sounded.len()
                ),
                None => "silent".to_owned(),
            },
        );
        let notes = Notes::measure(&wav, NOTES);
        let (before, after) = (
            median_at(&notes.rms, &BEFORE),
            median_at(&notes.rms, &AFTER),
        );
        report.add(
            &scope,
            &format!("envelope-acts-{which}"),
            before > 0.01 && after < 0.02 * before,
            format!("note level {before:.4} before the macro 1 envelope moves, {after:.6} after it reached 1"),
        );
    }
}
