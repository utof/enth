//! The REAPER `ear` scenario (lane SKE, freeze point F2e; docs/plugin.md, "Ear games"): the two skeleton games,
//! Interval stacks and Spot the change, played through the plugin's minimal Ear panel with real clicks, the transport
//! stopped. `xtask/reaper/ear.lua` clicks and makes the checks; this file runs it twice per format.
//!
//! 1. **`play`**, on REAPER's defaults: a clip sounds with the transport stopped, plays once from the top, a second
//!    clip takes over, Stop silences, answers are judged at once (the ear log, `ENTH_EAR_LOG`), nothing crashes (the
//!    debug bundle aborts on an allocation in `process()`).
//! 2. **`fx-off`**, with REAPER's **"Run FX when stopped"** preference turned off for that one launch
//!    (`runallonstop=0` in the sandbox's `reaper.ini`, restored afterwards): one reading and no check, the answer to
//!    docs/phase-4.md's open check "Every REAPER setup runs effects with the transport stopped (Target ▶ already
//!    relies on it)". The report's `stopped-fx` row says what was measured, with what REAPER wrote back for the
//!    preference (so a key it ignored cannot pass for a reading), the track's record arm and monitoring.
//!
//! The scenario needs a bundle built with the `ear` feature, so it joins the default run only when `--features` names
//! `ear` (`cargo xtask reaper-test --features ear`); `--scenario ear` asks for it by name.

use std::path::PathBuf;

use super::{Format, Report, Sandbox, run_script};

/// Under this, a track's peak is silence (the scripts' threshold).
const SILENT: f64 = 0.001;

/// The sandbox's `reaper.ini` with "Run FX when stopped" off: the key replaced, or added under `[REAPER]`.
fn without_fx_when_stopped(ini: &str) -> String {
    let mut out = String::with_capacity(ini.len() + 32);
    let mut added = false;
    for line in ini.lines() {
        if line.starts_with("runallonstop=") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
        if !added && line.trim() == "[REAPER]" {
            out.push_str("runallonstop=0\n");
            added = true;
        }
    }
    if !added {
        out.push_str("[REAPER]\nrunallonstop=0\n");
    }
    out
}

/// Run the `ear` scenario for `format`.
pub(super) fn ear(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    beside_create: bool,
) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/ear");
    let dirs: Vec<PathBuf> = ["crashes", "home", "learn", "rounds"]
        .iter()
        .map(|d| sb.out.join(format!("ear-{d}-{tag}")))
        .collect();
    for dir in &dirs {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let env = |log: &PathBuf| {
        vec![
            ("ENTH_CRASH_DIR", dirs[0].display().to_string()),
            // An empty home, so no installed enth is loaded instead of the bundle under test (as `duel` does).
            ("HOME", dirs[1].display().to_string()),
            ("ENTH_LEARN_DIR", dirs[2].display().to_string()),
            ("ENTH_ROUNDS_DIR", dirs[3].display().to_string()),
            ("ENTH_EAR_LOG", log.display().to_string()),
            // A bundle built with `create` too has the Create entry in the header, and Ear sits left of it.
            (
                "ENTH_EAR_BESIDE_CREATE",
                if beside_create { "1" } else { "0" }.to_owned(),
            ),
        ]
    };
    let log = sb.out.join(format!("ear-log-{tag}.jsonl"));
    let _ = std::fs::remove_file(&log);
    let played = run_script(sb, report, format, "ear", "ear", "play", &env(&log));
    let get = |k: &str| played.data.get(k).cloned().unwrap_or_default();
    report.info(
        &scope,
        "ear-levels",
        format!(
            "transport stopped: ▶ Play peaked at {} (silent before: {}, after the clip: {}); A {}, B {}, after ■ Stop {}; \
             questions ready in {} s (Interval stacks) and {} s (Spot the change)",
            get("stacks-peak"),
            get("quiet-peak"),
            get("after-clip-peak"),
            get("spot-a-peak"),
            get("spot-b-peak"),
            get("stopped-peak"),
            get("stacks-prepare-s"),
            get("spot-prepare-s"),
        ),
    );

    // The second launch: "Run FX when stopped" off, for this launch only.
    let ini_path = sb.home.join("reaper.ini");
    let ini = std::fs::read_to_string(&ini_path).map_err(|e| format!("reaper.ini: {e}"))?;
    std::fs::write(&ini_path, without_fx_when_stopped(&ini))
        .map_err(|e| format!("reaper.ini: {e}"))?;
    let off_log = sb.out.join(format!("ear-log-fx-off-{tag}.jsonl"));
    let _ = std::fs::remove_file(&off_log);
    let off = run_script(sb, report, format, "ear", "ear", "fx-off", &env(&off_log));
    // What REAPER wrote back at exit says whether it took the preference.
    let written = std::fs::read_to_string(&ini_path).unwrap_or_default();
    let kept = written.lines().any(|l| l.trim() == "runallonstop=0");
    let _ = std::fs::write(
        sb.out.join(format!("ear-reaper-fx-off-{tag}.ini")),
        &written,
    );
    std::fs::write(&ini_path, ini).map_err(|e| format!("reaper.ini: {e}"))?;
    let got = |k: &str| off.data.get(k).cloned().unwrap_or_default();
    let reading = got("fx-off-peak");
    let setup = format!(
        "REAPER wrote the preference back as {}; record arm {}, monitoring {}; just after the plugin's window closed \
         the clip's tail peaked at {} (the meter may still hold)",
        if kept { "off" } else { "not off" },
        got("fx-off-armed"),
        got("fx-off-monitor"),
        got("fx-off-closed-peak"),
    );
    let said = match reading.parse::<f64>() {
        Ok(peak) if peak < SILENT => format!(
            "with REAPER's \"Run FX when stopped\" off, ▶ Play peaked at {reading} while stopped: silent ({setup}). \
             Ear clips (and Target ▶) need that preference on (REAPER's default) or the transport running"
        ),
        Ok(_) => format!(
            "with REAPER's \"Run FX when stopped\" off, ▶ Play still peaked at {reading} while stopped ({setup})"
        ),
        Err(_) => format!("no reading with \"Run FX when stopped\" off ({reading:?}; {setup})"),
    };
    report.info(&scope, "stopped-fx", said);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::without_fx_when_stopped;

    #[test]
    fn the_preference_is_set_once_under_its_section() {
        let ini = "[REAPER]\nvstpath=/x\nrunallonstop=1\n[other]\nk=v\n";
        assert_eq!(
            without_fx_when_stopped(ini),
            "[REAPER]\nrunallonstop=0\nvstpath=/x\n[other]\nk=v\n"
        );
        assert_eq!(without_fx_when_stopped(""), "[REAPER]\nrunallonstop=0\n");
    }
}
