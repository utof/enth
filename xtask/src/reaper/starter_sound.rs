//! `starter-sound` (lane HRN, 2026-12-19): what a person does first in the plugin's window, in REAPER, with real X
//! events: a starter from the browser's Starters tab ("Choir Pad"), the "Experimental modules" switch, an `attack` from
//! the Experimental submenu, and a sound file dropped on its card from a file manager (an XDND version 5 drag:
//! `xinput.py dropfile`). `xtask/reaper/starter_sound.lua` makes the clicks, the drop and the checks on the saved state
//! at each step, then saves the project; a second REAPER process reopens it. Here: the reopened state holds the same
//! patch, byte for byte, as the saved one, the sound is the `attack`'s, and the switch is still on.
//!
//! What it does not cover: the drag source is the harness's own (a file manager's XDND as drop-probe measured it,
//! `vendor/tests/drop-probe`), not a real file manager's; the click and drop points are pinned on the editor by
//! `reaper_points_hit_their_controls` in `crates/enth-ui/tests/starter_sound_points.rs`.

use std::path::Path;

use super::chunk::Saved;
use super::{Format, Report, Sandbox, run_script};

/// The starter the scenario loads (its patch's `meta.name`).
const STARTER: &str = "Choir Pad";

/// A short mono WAV (48 kHz, 16-bit): a decaying 440 Hz tone, 0.2 s.
fn write_wav(path: &Path) -> Result<(), String> {
    const RATE: u32 = 48_000;
    let samples: Vec<i16> = (0..9600)
        .map(|i| {
            let t = f64::from(i) / f64::from(RATE);
            let env = (1.0 - t / 0.2).max(0.0);
            (env * 0.5 * (std::f64::consts::TAU * 440.0 * t).sin() * 32767.0) as i16
        })
        .collect();
    let data_len = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + samples.len() * 2);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, b).map_err(|e| format!("{}: {e}", path.display()))
}

/// The `ui.experimental` switch in a saved state's `enth` field.
fn switch(saved: &Saved) -> Option<bool> {
    let enth: serde_json::Value = serde_json::from_str(saved.0["fields"]["enth"].as_str()?).ok()?;
    Some(enth["ui"]["experimental"].as_bool().unwrap_or(false))
}

pub fn run(sb: &Sandbox, report: &mut Report, format: Format) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/starter-sound");
    // The file lives in a folder of its own, as a file manager would offer it.
    let dir = sb.out.join(format!("starter-sound-{tag}-files"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let sound = dir.join("hit.wav");
    write_wav(&sound)?;
    let extra = vec![
        ("ENTH_STARTER", STARTER.to_owned()),
        ("ENTH_SOUND", sound.display().to_string()),
    ];
    let created = run_script(
        sb,
        report,
        format,
        "starter-sound",
        "starter_sound",
        "create",
        &extra,
    );
    for key in ["drop", "drop-direct"] {
        if let Some(said) = created.data.get(key) {
            report.info(&scope, key, said.clone());
        }
    }
    let Ok(stored) = Saved::read(&sb.out, format, "starter-sound") else {
        report.add(
            &scope,
            "saved-state",
            false,
            "the create phase dumped no state after the drop",
        );
        return Ok(());
    };
    run_script(
        sb,
        report,
        format,
        "starter-sound",
        "starter_sound",
        "reload",
        &extra,
    );
    let Ok(reloaded) = Saved::read(&sb.out, format, "starter-reloaded") else {
        report.add(
            &scope,
            "reloaded-state",
            false,
            "the reload phase dumped no state",
        );
        return Ok(());
    };
    let patch = stored.patch();
    // The sound is stored once in `assets` and named by the module's `asset` (its id, a SHA-256).
    let attack_asset = patch.as_ref().and_then(|p| {
        p["generators"]
            .as_array()?
            .iter()
            .find(|g| g["id"] == "attack1")?["asset"]
            .as_str()
            .map(str::to_owned)
    });
    let stored_as = patch.as_ref().and_then(|p| {
        p["assets"]
            .as_array()?
            .iter()
            .find(|a| a["id"].as_str().is_some() && a["id"].as_str() == attack_asset.as_deref())
            .map(|a| format!("{} ({} frames at {} Hz)", a["name"], a["frames"], a["rate"]))
    });
    report.add(
        &scope,
        "saved-sound-is-the-attacks",
        stored_as.is_some(),
        stored_as.unwrap_or_else(|| {
            format!("attack1's asset {attack_asset:?} is not among the patch's assets")
        }),
    );
    report.add(
        &scope,
        "saved-patch-is-the-starter",
        patch
            .as_ref()
            .is_some_and(|p| p["meta"]["name"].as_str() == Some(STARTER)),
        STARTER,
    );
    let same = stored.patch_text().is_some() && stored.patch_text() == reloaded.patch_text();
    report.add(
        &scope,
        "reloaded-same-patch",
        same,
        format!(
            "{} bytes saved, {} reloaded",
            stored.patch_text().map_or(0, str::len),
            reloaded.patch_text().map_or(0, str::len)
        ),
    );
    report.add(
        &scope,
        "reloaded-switch-on",
        switch(&reloaded) == Some(true),
        format!(
            "saved {:?}, reloaded {:?}",
            switch(&stored),
            switch(&reloaded)
        ),
    );
    Ok(())
}
