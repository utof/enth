//! `overlap` (lane HRN, 2026-12-19; C1 of the fourth review): two notes of one key that overlap in a REAPER MIDI item,
//! what the plugin plays of them, and `enth render` of the same passage as the shipped capture reads it.
//!
//! `overlap.lua` builds the item (pair A overlapping: 127 from 0.5 to 1.5 s, 40 from 1.0 to 2.5 s; pair B nested: 127
//! from 3.5 to 6.0 s, 40 from 4.0 to 4.5 s; a sine whose level follows velocity, so 127 plays 1.0 and 40 plays 0.315),
//! captures 0.25-7.0 s with the shipped "enth: export patch" action, and saves the project. Here: REAPER renders it,
//! and the level of each stretch is read (relative to the 127 note alone):
//!
//! | stretch | A (project s) | B (project s) | what it tells |
//! | --- | --- | --- | --- |
//! | 1 | 0.6-0.9 | 3.6-3.9 | the 127 note alone: the reference |
//! | 2 | 1.1-1.4 | 4.1-4.4 | both notes |
//! | 3 | 1.6-2.4 | 4.6-5.9 | after the first note-off: 0 when it ended both (no note ids: the engine's wildcard), 0.315 when only the 127 note ended, 1.0 when only the 40 note ended |
//! | 4 | 2.6-3.4 | 6.1-6.9 | after the second note-off: silence |
//!
//! Pair B tells a note-off paired by REAPER's own notes (the 40 note ends at 4.5 s, the 127 note plays on: 1.0) from
//! one paired with the oldest open note (0.315). The CLI's render of the captured performance must give the same
//! level in every stretch (`cli-matches-reaper-*`, within 1 dB, or both below -60 dB of the reference).
//!
//! **Measured (REAPER 7.82, Linux, CLAP and VST3, 2026-12-19):** stretch 3 is silent in both pairs: REAPER sends the
//! notes with no note id, and the first note-off ends both notes (the engine's wildcard of channel and key). REAPER's
//! own `MIDI_GetNote` reads the take the same way (pair A: 127 0.5-1.5, 40 1.0-1.5; pair B: 127 3.5-4.5, 40
//! 4.0-4.5), though the item plays on, on, off, off. Before the fix the CLI's reader paired a note-off with the oldest
//! open note (0.315 in stretch 3 of both pairs, -10 dB against REAPER's silence); `crate::phrase` in enth-cli now ends
//! every held note of the key, from any item, as the plugin does.

use std::path::PathBuf;

use super::audio::{Wav, rms};
use super::exchange::{enth, enth_binary};
use super::{Format, Report, Sandbox, chunk_env, render_project, run_script};

/// The scenario's patch: a reset-phase sine, its level following velocity fully.
pub const PATCH: &str = include_str!("../../reaper/enth-overlap.patch.json");

/// The first note-on (project s): REAPER's render and the CLI's are aligned on it.
const FIRST_ON_S: f64 = 0.5;
/// The stretches, relative to the first note-on: (name, from, to).
const STRETCHES: [(&str, f64, f64); 8] = [
    ("a1-127-alone", 0.1, 0.4),
    ("a2-both", 0.6, 0.9),
    ("a3-after-first-off", 1.1, 1.9),
    ("a4-after-both-offs", 2.1, 2.9),
    ("b1-127-alone", 3.1, 3.4),
    ("b2-both", 3.6, 3.9),
    ("b3-after-first-off", 4.1, 5.4),
    ("b4-after-both-offs", 5.6, 6.4),
];
/// Velocity 40 against 127 through the patch's velocity-following envelope.
const VEL_40: f64 = 40.0 / 127.0;

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// The first sample whose magnitude passes `threshold`, in seconds.
fn onset(w: &Wav, threshold: f32) -> Option<f64> {
    w.left
        .iter()
        .position(|s| s.abs() > threshold)
        .map(|i| i as f64 / f64::from(w.rate))
}

/// Each stretch's RMS (left channel) relative to the first stretch's, from `at` (the first note-on in the file).
fn levels(w: &Wav, at: f64) -> Vec<f64> {
    let raw: Vec<f64> = STRETCHES
        .iter()
        .map(|&(_, a, b)| rms(w.window(at + a, at + b)))
        .collect();
    raw.iter().map(|r| r / raw[0].max(1e-12)).collect()
}

/// What a stretch after the first note-off says about the note-off.
fn verdict(level: f64) -> &'static str {
    if level < 0.05 {
        "it ended both notes (no note id: the engine's wildcard)"
    } else if (level - VEL_40).abs() < 0.1 {
        "it ended the 127 note only (the 40 note played on)"
    } else if (level - 1.0).abs() < 0.15 {
        "it ended the 40 note only (the 127 note played on)"
    } else {
        "unclear"
    }
}

pub(super) fn run(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    chunk: Option<&String>,
) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/overlap");
    let bin = enth_binary(sb)?;
    let mut extra = chunk_env(chunk, None);
    extra.push(("ENTH_BIN", bin.display().to_string()));
    let log = run_script(sb, report, format, "overlap", "overlap", "build", &extra);
    for key in ["take-notes", "take-events"] {
        report.info(&scope, key, log.data.get(key).cloned().unwrap_or_default());
    }
    render_project(sb, report, format, "overlap", &format!("overlap-{tag}.rpp"))?;
    let Some(base) = log.data.get("capture-base").map(PathBuf::from) else {
        report.add(
            &scope,
            "capture",
            false,
            "the script did not report its capture",
        );
        return Ok(());
    };
    let file = |ext: &str| PathBuf::from(format!("{}.{ext}", base.display()));
    let cli_wav = sb.out.join(format!("overlap-{tag}-cli.wav"));
    let (code, v) = enth(
        &bin,
        &[
            "render",
            &file("patch.json").display().to_string(),
            "--perf",
            &file("perf.json").display().to_string(),
            "--out",
            &cli_wav.display().to_string(),
        ],
    );
    report.add(
        &scope,
        "cli-render",
        code == 0,
        format!("exit {code} {}", v["error"]),
    );
    let reaper_wav = sb.out.join(format!("render-overlap-{tag}.wav"));
    let (r, c) = match (Wav::read(&reaper_wav), Wav::read(&cli_wav)) {
        (Ok(r), Ok(c)) => (r, c),
        (r, c) => {
            report.add(
                &scope,
                "renders",
                false,
                format!(
                    "REAPER: {}, CLI: {}",
                    r.err().unwrap_or_default(),
                    c.err().unwrap_or_default()
                ),
            );
            return Ok(());
        }
    };
    let (Some(r_on), Some(c_on)) = (onset(&r, 0.005), onset(&c, 0.005)) else {
        report.add(&scope, "renders-sound", false, "a render is silent");
        return Ok(());
    };
    report.add(
        &scope,
        "reaper-onset",
        (r_on - FIRST_ON_S).abs() < 0.01,
        format!("first note-on at {r_on:.4} s in REAPER's render (project {FIRST_ON_S} s)"),
    );
    let rl = levels(&r, r_on);
    let cl = levels(&c, c_on);
    let show = |l: &[f64]| {
        STRETCHES
            .iter()
            .zip(l)
            .map(|((n, _, _), v)| format!("{n} {v:.3}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    report.info(&scope, "reaper-levels", show(&rl));
    report.info(&scope, "cli-levels", show(&cl));
    report.info(
        &scope,
        "first-note-off-in-reaper",
        format!(
            "pair A (overlapping): {}; pair B (nested): {}",
            verdict(rl[2]),
            verdict(rl[6])
        ),
    );
    for (i, (name, _, _)) in STRETCHES.iter().enumerate().skip(1) {
        let (a, b) = (rl[i], cl[i]);
        let same = (db(a) - db(b)).abs() < 1.0 || (db(a) < -60.0 && db(b) < -60.0);
        report.add(
            &scope,
            &format!("cli-matches-reaper-{name}"),
            same,
            format!(
                "REAPER {a:.3} ({:.1} dB), CLI {b:.3} ({:.1} dB) of the 127 note alone",
                db(a),
                db(b)
            ),
        );
    }
    Ok(())
}
