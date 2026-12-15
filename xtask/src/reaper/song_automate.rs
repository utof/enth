//! `song-roundtrip`, steps 15 and 16 (lane ENV, 2026-12-15): the gesture's Edge curve (step 8) written into REAPER as
//! the bass's macro 1 envelope with `enth rpp automate`, offline into a copy and live with "enth: write automation".
//!
//! The proof: (a) the points REAPER reads from the copy are the ones the CLI wrote, and the live write gives the same;
//! (b) REAPER's render of the copy is `enth render` of the gesture's performance, within the bound the capture is held
//! to (`same_as_capture`), by level and by brightness, and the brightness tells it from the performance before; (c) a new capture of the span gives back the gesture's moves (and Tide's as before);
//! (d) one undo takes the live write back; (e) every other envelope, item, chain, send and the lead are untouched.

use std::path::{Path, PathBuf};

use super::audio::Wav;
use super::song::{Cli, SPAN, f, file, levels, median, read_json, same_as_capture, show};
use super::{Format, Log, Report, Sandbox, run_script};

/// What the round trip has made by step 14.
pub(super) struct Song<'a> {
    pub scope: &'a str,
    /// The project (`song-<tag>.rpp`, after the musician's last change).
    pub project: &'a str,
    pub bass_guid: &'a str,
    /// The bass's capture base (`…/enth-exchange/<guid>`): its receipt is the latest capture's.
    pub capture: &'a Path,
    /// `enth gesture --out`'s `gesture.perf.json` (Edge fitted, Tide kept).
    pub gesture: &'a Path,
    pub work: &'a Path,
    pub extra: &'a [(&'static str, String)],
    /// The build phase's survey (`built-…`).
    pub built: &'a Log,
}

/// A point list "t=v/shape …" as the Lua phases write it.
fn parse_points(text: &str) -> Vec<(f64, f64, u8)> {
    text.split_whitespace()
        .filter_map(|p| {
            let (t, rest) = p.split_once('=')?;
            let (v, s) = rest.split_once('/')?;
            Some((t.parse().ok()?, v.parse().ok()?, s.parse().ok()?))
        })
        .collect()
}

/// The `PT` points of macro 1's envelope (`<PARMENV 0:…`) after the instance with FX GUID `guid` in a project's text:
/// its envelope blocks follow its `FXID` line, up to `WAK`.
fn file_points(text: &str, guid: &str) -> Vec<(f64, f64, u8)> {
    let mut out = Vec::new();
    let mut lines = text.lines().map(str::trim);
    if !lines.any(|l| l.eq_ignore_ascii_case(&format!("FXID {guid}"))) {
        return out;
    }
    // Inside an envelope block: whether it is macro 1's.
    let mut block: Option<bool> = None;
    for l in lines {
        match block {
            None if l.starts_with("<PARMENV") => block = Some(l.starts_with("<PARMENV 0:")),
            None => break,
            Some(_) if l == ">" => block = None,
            Some(true) => {
                if let Some(rest) = l.strip_prefix("PT ") {
                    let w: Vec<&str> = rest.split_whitespace().collect();
                    if let (Some(t), Some(v), Some(s)) = (
                        w.first().and_then(|x| x.parse().ok()),
                        w.get(1).and_then(|x| x.parse().ok()),
                        w.get(2).and_then(|x| x.parse().ok()),
                    ) {
                        out.push((t, v, s));
                    }
                }
            }
            Some(false) => {}
        }
    }
    out
}

/// The largest difference between two point lists of the same length and shapes, or None.
fn points_apart(a: &[(f64, f64, u8)], b: &[(f64, f64, u8)]) -> Option<f64> {
    (a.len() == b.len() && !a.is_empty() && a.iter().zip(b).all(|(x, y)| x.2 == y.2)).then(|| {
        a.iter()
            .zip(b)
            .map(|(x, y)| (x.0 - y.0).abs().max((x.1 - y.1).abs()))
            .fold(0.0, f64::max)
    })
}

/// A performance's moves of `control`: `(time_s, value, ramp)`.
fn moves(perf: &serde_json::Value, control: &str) -> Vec<(f64, f64, bool)> {
    perf["controls"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|m| m["control"] == control)
                .map(|m| (f(&m["time_s"]), f(&m["value"]), m["ramp"] == true))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether two move lists are the same (times within a microsecond, values within 1e-9), and how far apart.
fn same_moves(a: &[(f64, f64, bool)], b: &[(f64, f64, bool)]) -> (bool, String) {
    let dt = a
        .iter()
        .zip(b)
        .map(|(x, y)| (x.0 - y.0).abs())
        .fold(0.0, f64::max);
    let dv = a
        .iter()
        .zip(b)
        .map(|(x, y)| (x.1 - y.1).abs())
        .fold(0.0, f64::max);
    let ramps = a.iter().zip(b).all(|(x, y)| x.2 == y.2);
    (
        a.len() == b.len() && !a.is_empty() && ramps && dt < 1e-6 && dv < 1e-9,
        format!(
            "{} moves back, {} written; largest difference {dt:.1e} s, {dv:.1e} in value; jumps and glides {}",
            a.len(),
            b.len(),
            if ramps { "the same" } else { "differ" }
        ),
    )
}

/// The survey keys (`prefix` + what) on which `a` and `b` differ, `except` left out.
fn survey_diff(a: &Log, pa: &str, b: &Log, pb: &str, except: &[&str]) -> (usize, Vec<String>) {
    let mut n = 0;
    let mut out = Vec::new();
    for (k, v) in &a.data {
        let Some(what) = k.strip_prefix(pa) else {
            continue;
        };
        if except.contains(&what) {
            continue;
        }
        n += 1;
        let w = b.data.get(&format!("{pb}{what}"));
        if w != Some(v) {
            out.push(format!(
                "{what}: {v} -> {}",
                w.map_or("(none)", String::as_str)
            ));
        }
    }
    (n, out)
}

/// The level of the first difference of `x` (the signal tilted up 6 dB per octave, so the brightness a low-pass sets
/// shows) over windows of 250 ms from 0 to `dur` s, in dB.
fn bright_levels(x: &Wav, dur: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let mut t = 0.0;
    while t + 0.25 <= dur + 1e-9 {
        let w = x.window(t, t + 0.25);
        let n = w.len().saturating_sub(1).max(1) as f64;
        let e: f64 = w
            .windows(2)
            .map(|p| f64::from(p[1] - p[0]).powi(2))
            .sum::<f64>()
            / n;
        out.push(10.0 * e.max(1e-24).log10());
        t += 0.25;
    }
    out
}

/// How far two renders are apart over `dur` s in 250 ms windows, by level or by brightness (`bright`): (windows,
/// median, largest) in dB, over the windows where either sounds.
fn gap(a: &Path, b: &Path, dur: f64, bright: bool) -> Option<(usize, f64, f64)> {
    let (x, y) = (Wav::read(a).ok()?, Wav::read(b).ok()?);
    let (lx, ly) = (levels(&x, 0.0, dur, 0.25), levels(&y, 0.0, dur, 0.25));
    let (mx, my) = if bright {
        (bright_levels(&x, dur), bright_levels(&y, dur))
    } else {
        (lx.clone(), ly.clone())
    };
    let diffs: Vec<f64> = mx
        .iter()
        .zip(&my)
        .zip(lx.iter().zip(&ly))
        .filter(|(_, (p, q))| **p > -60.0 || **q > -60.0)
        .map(|((p, q), _)| (p - q).abs())
        .collect();
    let worst = diffs.iter().copied().fold(0.0, f64::max);
    Some((diffs.len(), median(diffs), worst))
}

fn show_gap(g: Option<(usize, f64, f64)>) -> String {
    g.map_or_else(
        || "no render".to_owned(),
        |(n, med, worst)| format!("{n} windows, median {med:.3} dB, largest {worst:.3} dB"),
    )
}

#[expect(
    clippy::too_many_lines,
    reason = "the two steps in the order a user walks them, each with its checks"
)]
pub(super) fn run(sb: &Sandbox, report: &mut Report, format: Format, cli: &mut Cli, s: &Song<'_>) {
    let scope = s.scope;
    let tag = format.tag();
    let w = |name: &str| s.work.join(name);
    let receipt_file = file(s.capture, "receipt.json");
    let receipt = show(&receipt_file);
    let gesture = show(s.gesture);
    let gperf = read_json(s.gesture);

    // 15. Offline: both macros move in the gesture's performance and both have envelopes, so the bare command refuses;
    // Edge alone, replacing its points over the performance's window, goes into a copy.
    let (code, refused) = cli.run(
        "rpp automate (refused: envelopes exist)",
        &[
            "rpp",
            "automate",
            s.project,
            &gesture,
            "--performance",
            &receipt,
        ],
    );
    report.add(
        scope,
        "automate-refuses-existing-envelopes",
        code == 2 && refused["error"] == "envelope_exists",
        format!("exit {code} {}: {}", refused["error"], refused["message"]),
    );
    let copy = w("automated.rpp");
    let (code, au) = cli.run(
        "rpp automate (Edge, copy)",
        &[
            "rpp",
            "automate",
            s.project,
            &gesture,
            "--performance",
            &receipt,
            "--controls",
            "Edge",
            "--replace",
            "--out",
            &show(&copy),
        ],
    );
    let env0 = &au["envelopes"][0];
    report.add(
        scope,
        "automate-offline",
        code == 0
            && au["verified"] == true
            && env0["control"] == "macro1"
            && env0["shapes"] == "exact"
            && (f(&au["range"]["from_s"]) - (SPAN.0 - 1.0)).abs() < 1e-9
            && (f(&au["range"]["to_s"]) - SPAN.1).abs() < 1e-9
            && au["range"]["lead_in"] == true
            && au["fingerprint"] == au["fingerprint_before"],
        format!(
            "exit {code} {} {}: range {}, {} moves as {} points ({} replaced, {} kept before, {} after), joins {}",
            au["error"],
            au["message"],
            au["range"],
            env0["moves"],
            env0["points"],
            env0["replaced"],
            env0["kept_before"],
            env0["kept_after"],
            env0["joins"]
        ),
    );
    let mut ex = s.extra.to_vec();
    ex.push(("ENTH_SONG_AUTOMATED", show(&copy)));
    let opened = run_script(
        sb,
        report,
        format,
        "song-roundtrip",
        "song",
        "automated",
        &ex,
    );
    let get = |log: &Log, k: &str| log.data.get(k).cloned().unwrap_or_default();

    // (a) What REAPER reads from the copy is what the CLI wrote.
    let text = std::fs::read_to_string(&copy).unwrap_or_default();
    let written = file_points(&text, s.bass_guid);
    let read = parse_points(&get(&opened, "auto-edge"));
    let apart = points_apart(&written, &read);
    report.add(
        scope,
        "automate-points-read-back",
        apart.is_some_and(|d| d < 1e-9),
        format!(
            "{} points in the copy, {} as REAPER reads them, largest difference {apart:?}; REAPER: {}",
            written.len(),
            read.len(),
            get(&opened, "auto-edge")
        ),
    );

    // (e) Everything else in the copy is as built (Edge is the musician's edit plus the write).
    let (n, changed) = survey_diff(s.built, "built-", &opened, "auto-", &["macro1-bass"]);
    report.add(
        scope,
        "automate-rest-untouched",
        n >= 10 && changed.is_empty(),
        if changed.is_empty() {
            format!("{n} facts as built: items, chains, sends, Tide, the lead's Vowel, both fingerprints")
        } else {
            changed.join("; ")
        },
    );

    // (c) A new capture of the span gives the gesture's moves back.
    let base = PathBuf::from(get(&opened, "auto-capture"));
    let back = read_json(&file(&base, "perf.json"));
    let back_receipt = read_json(&file(&base, "receipt.json"));
    let (same1, d1) = same_moves(&moves(&back, "macro1"), &moves(&gperf, "macro1"));
    let (same2, d2) = same_moves(&moves(&back, "macro2"), &moves(&gperf, "macro2"));
    report.add(
        scope,
        "automate-capture-gives-the-moves",
        same1 && same2 && back_receipt["fingerprints"]["patch"] == au["fingerprint"],
        format!(
            "Edge: {d1}. Tide: {d2}. Patch {}",
            back_receipt["fingerprints"]["patch"]
        ),
    );

    // (b) REAPER's render of the copy is `enth render` of the gesture's performance with the instance's patch.
    let now = w("bass-now.patch.json");
    let (c1, _) = cli.run(
        "rpp export (the bass as the project has it)",
        &[
            "rpp",
            "export",
            s.project,
            "--fx",
            s.bass_guid,
            "--out",
            &show(&now),
        ],
    );
    let cli_wav = w("automated-cli.wav");
    let (c2, _) = cli.run(
        "render (the gesture's performance)",
        &[
            "render",
            &show(&now),
            "--perf",
            &gesture,
            "--out",
            &show(&cli_wav),
        ],
    );
    let before_wav = w("unautomated-cli.wav");
    let (c3, _) = cli.run(
        "render (the captured performance, before the write)",
        &[
            "render",
            &show(&now),
            "--perf",
            &show(&file(s.capture, "perf.json")),
            "--out",
            &show(&before_wav),
        ],
    );
    let clips = w("automated-clips");
    let template = super::rpp_audition::template(sb, &format!("{tag}-song-automated-reaper"));
    let (code, av) = match &template {
        Ok(t) => cli.run(
            "rpp audition (the automated copy)",
            &[
                "rpp",
                "audition",
                &show(&copy),
                "--performance",
                &receipt,
                "--reaper-command",
                t,
                "--out",
                &show(&clips),
            ],
        ),
        Err(e) => (-1, serde_json::json!({ "error": e })),
    };
    let synth = av["clips"]
        .as_array()
        .and_then(|a| a.iter().find(|c| c["label"] == "baseline synth"))
        .and_then(|c| c["render"].as_str())
        .map(PathBuf::from)
        .unwrap_or_default();
    report.add(
        scope,
        "automate-renders",
        c1 == 0 && c2 == 0 && c3 == 0 && code == 0,
        format!(
            "export {c1}, render {c2}, render before {c3}, audition {code} {}",
            av["error"]
        ),
    );
    let dur = f(&gperf["dur_s"]);
    same_as_capture(
        report,
        scope,
        "automate-reaper-render-is-the-gesture",
        &synth,
        &cli_wav,
        dur,
    );
    // The level hardly hears a low-pass moving: brightness does, and tells the written curve from the one before.
    let (now, before) = (
        gap(&synth, &cli_wav, dur, true),
        gap(&synth, &before_wav, dur, true),
    );
    let level_before = gap(&synth, &before_wav, dur, false);
    report.add(
        scope,
        "automate-reaper-brightness-is-the-gesture",
        now.is_some_and(|(n, med, worst)| n + 2 >= (dur / 0.25) as usize && med < 0.2 && worst < 1.0)
            && before.is_some_and(|(_, med, _)| med > 1.0),
        format!(
            "brightness (the first difference's level) per 250 ms, REAPER's render of the copy against `enth render`: \
             {}; against `enth render` of the performance before the write (Edge as captured): {} (by level alone: {})",
            show_gap(now),
            show_gap(before),
            show_gap(level_before)
        ),
    );

    // 16. Live: the plan for the running REAPER, "enth: write automation", one undo.
    let (code, lv) = cli.run(
        "rpp automate --live (Edge)",
        &[
            "rpp",
            "automate",
            s.project,
            &gesture,
            "--performance",
            &receipt,
            "--controls",
            "Edge",
            "--replace",
            "--live",
        ],
    );
    report.add(
        scope,
        "automate-live-plan",
        code == 0
            && lv["plan"]
                .as_str()
                .is_some_and(|p| p.ends_with(".automation.json"))
            && lv["out"].is_null(),
        format!(
            "exit {code} {} {}: plan {}",
            lv["error"], lv["message"], lv["plan"]
        ),
    );
    let live = run_script(
        sb,
        report,
        format,
        "song-roundtrip",
        "song",
        "automate-live",
        s.extra,
    );
    let after = parse_points(&get(&live, "al-edge-after"));
    let apart = points_apart(&after, &read);
    report.add(
        scope,
        "automate-live-same-points",
        apart.is_some_and(|d| d < 1e-12),
        format!(
            "{} points live, {} in the offline copy, largest difference {apart:?}; said: {}",
            after.len(),
            read.len(),
            get(&live, "al-said")
        ),
    );
    let (_, moved) = survey_diff(&live, "al-before-", &live, "al-after-", &["macro1-bass"]);
    let (n, undone) = survey_diff(&live, "al-before-", &live, "al-undone-", &[]);
    report.add(
        scope,
        "automate-live-one-undo",
        get(&live, "al-undo-after") == "enth: write automation"
            && get(&live, "al-edge-undone") == get(&live, "al-edge-before")
            && !get(&live, "al-edge-before").is_empty()
            && get(&live, "al-edge-after") != get(&live, "al-edge-before")
            && undone.is_empty()
            && moved.is_empty()
            && n >= 10,
        format!(
            "undo point '{}' (before: '{}', after the undo: '{}'); Edge restored: {}; {n} other facts: changed by the write {moved:?}, by the undo {undone:?}",
            get(&live, "al-undo-after"),
            get(&live, "al-undo-before"),
            get(&live, "al-undo-undone"),
            get(&live, "al-edge-undone") == get(&live, "al-edge-before")
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copy_points_are_found_after_the_instance() {
        let text = "  FXID {A}\n  <PARMENV 1:2 0 1 0.5\n    PT 5 5 5\n  >\n  <PARMENV 0:1 0 1 0.5\n    PT 0 0.2 0\n    PT 1.5 0.3 1\n  >\n  WAK 0 0\n  FXID {B}\n  <PARMENV 0:1 0 1 0.5\n    PT 9 9 9\n  >\n";
        assert_eq!(file_points(text, "{A}"), vec![(0.0, 0.2, 0), (1.5, 0.3, 1)]);
        assert_eq!(file_points(text, "{B}"), vec![(9.0, 9.0, 9)]);
        assert_eq!(
            parse_points("0=0.2/0 1.5=0.29999999999999999/1"),
            vec![(0.0, 0.2, 0), (1.5, 0.3, 1)]
        );
    }
}
