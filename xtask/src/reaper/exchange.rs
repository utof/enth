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
//! - Lane HRN: an apply that a Recreate round open in the instance refuses (`refused`: a starter with experimental
//!   modules applied over the duel scenario's saved round): the apply action says the round's patch plays on, not the
//!   init patch; the state and the record carry `experimental_refused`; one undo takes it back, the round stays.
//!   Review 8 (F1): the state keeps the round's patch and the flag names the refused text; the project saved then
//!   reopens with the round and its patch, and the CLI reads that patch from it with the flag.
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

/// The duel scenario's saved round (`enth-duel-round.state.json`: a round in play) as a state chunk for this format.
fn round_chunk(sb: &Sandbox, format: Format) -> Result<String, String> {
    let fields: serde_json::Value = serde_json::from_str(super::DUEL_ROUND_STATE)
        .map_err(|e| format!("enth-duel-round.state.json: {e}"))?;
    super::chunk::write_state_fields(&sb.out, "exchange-round", format, &fields)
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
    automate_checks(sb, report, format, &bin, &project)?;
    watch_checks(sb, report, format)?;
    // Lane FXA, for lane FXB (review F3): REAPER's own save of an enth inside an FX container.
    run_script(
        sb,
        report,
        format,
        "patch-exchange",
        "exchange",
        "container",
        &chunk_env(chunk_a, None),
    );

    // Lane HRN (FXC's follow-up): the apply a Recreate round refuses (`experimental_refused`), and what the action says.
    let mut refused = vec![
        ("ENTH_ROUND_CHUNK_FILE", round_chunk(sb, format)?),
        (
            "ENTH_HIDDEN_PATCH",
            show(&sb.root.join("content/starters/choir-pad.patch.json")),
        ),
    ];
    refused.extend(chunk_env(chunk_a, None));
    let refused_log = run_script(
        sb,
        report,
        format,
        "patch-exchange",
        "exchange",
        "refused",
        &refused,
    );
    // Review 8, F1: the project saved after the refusal holds the round's patch, with the flag naming the text.
    let saved = sb.out.join(format!("exchange-{tag}-refused.rpp"));
    let (code, v) = enth(&bin, &["rpp", "list", &show(&saved)]);
    let inst = &v["instances"][0];
    let round = refused_log
        .data
        .get("refused-round-fingerprint")
        .cloned()
        .unwrap_or_default();
    report.add(
        &scope,
        "cli-refused-project-holds-the-rounds-patch",
        code == 0
            && !round.is_empty()
            && inst["fingerprint"] == round.as_str()
            && inst["patch_unloaded"]["code"] == "experimental_refused"
            && inst["patch_unloaded"]["refused"]
                .as_str()
                .is_some_and(|r| r.starts_with("fnv1a64:")),
        format!(
            "exit {code}, {} (round {round}), flag {}",
            inst["fingerprint"], inst["patch_unloaded"]
        ),
    );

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

/// Lane FXA (review F6): two plans for the instance, as a musician following the sandbox guide gets them. Plan 1
/// (`perf-1.json`) goes into the folder the `ExtState` names (`--exchange-dir`), plan 2 (`perf-2.json`), made later
/// without the flag, beside the project. `exchange.lua`'s `automate` phase runs "enth: write automation" there with the
/// `ExtState` set. Here: what `rpp automate --live` tells the musician about where the plan went and where the action
/// looks.
fn automate_checks(
    sb: &Sandbox,
    report: &mut Report,
    format: Format,
    bin: &Path,
    saved: &Path,
) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/patch-exchange");
    let dir = sb.out.join(format!("exchange-{tag}-auto"));
    let ext = sb.out.join(format!("exchange-{tag}-ext"));
    for d in [&dir, &ext] {
        let _ = std::fs::remove_dir_all(d);
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let project = dir.join("song.rpp");
    std::fs::copy(saved, &project).map_err(|e| format!("{}: {e}", saved.display()))?;
    // Macro 2 (no envelope in the project) moved by each performance; `--replace`, so a plan used twice would be
    // written twice.
    for (name, moves) in [
        ("perf-1.json", [(0.0, 0.2), (1.0, 0.8)]),
        ("perf-2.json", [(0.0, 0.6), (1.0, 0.1)]),
    ] {
        let perf = serde_json::json!({
            "schema": "enth.perf/1",
            "dur_s": 2.0,
            "notes": [{ "note": "A3", "vel": 100, "on_s": 0.0, "off_s": 0.5 }],
            "controls": moves.iter().map(|(t, v)| serde_json::json!({ "control": "macro2", "time_s": t, "value": v })).collect::<Vec<_>>(),
        });
        std::fs::write(dir.join(name), perf.to_string()).map_err(|e| format!("{name}: {e}"))?;
    }
    let automate = |perf: &str, more: &[&str]| {
        let mut args = vec![
            "rpp".to_owned(),
            "automate".to_owned(),
            show(&project),
            show(&dir.join(perf)),
            "--at".to_owned(),
            "0".to_owned(),
            "--controls".to_owned(),
            "macro2".to_owned(),
            "--replace".to_owned(),
            "--live".to_owned(),
        ];
        args.extend(more.iter().map(|s| (*s).to_owned()));
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        enth(bin, &refs)
    };
    let (c1, v1) = automate("perf-1.json", &["--exchange-dir", &show(&ext)]);
    let (c2, v2) = automate("perf-2.json", &[]);
    let plan2 = v2["plan"].as_str().unwrap_or_default().to_owned();
    report.add(
        &scope,
        "f6-two-plans-written",
        c1 == 0
            && c2 == 0
            && v1["plan"]
                .as_str()
                .is_some_and(|p| p.starts_with(&show(&ext)))
            && plan2.starts_with(&show(&dir.join("enth-exchange"))),
        format!("exit {c1} {}, exit {c2} {plan2}", v1["plan"]),
    );
    // The CLI says where it wrote the plan and where the action will look for it (the ExtState first).
    let said = format!("{} {}", v2["notes"], v2["hint"]);
    report.add(
        &scope,
        "f6-cli-says-where-the-action-looks",
        said.contains("exchange_dir") && said.contains(&show(&dir.join("enth-exchange"))),
        said,
    );
    let extra = vec![
        ("ENTH_AUTO_PROJECT", show(&project)),
        ("ENTH_AUTO_EXT", show(&ext)),
    ];
    run_script(
        sb,
        report,
        format,
        "patch-exchange",
        "exchange",
        "automate",
        &extra,
    );
    Ok(())
}

/// The largest patch the plugin takes for `watch` (review F12): A with an `attack` module playing 131,072 frames of
/// stored sound (the asset cap, `enth_patch::asset::MAX_FRAMES`: 2.7 s at 48 kHz; a 30 s sound is over the cap at
/// any rate), in the plugin's own serialisation. Noise from a fixed LCG, so the base64 does not compress.
fn watch_patch() -> Result<String, String> {
    let frames = enth_patch::asset::MAX_FRAMES as usize;
    let mut x: u32 = 0x0E17_5EED;
    let samples: Vec<i16> = (0..frames)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 16) as u16 as i16
        })
        .collect();
    let asset = enth_patch::asset::Asset::from_pcm(48_000, samples).map_err(|e| e.to_string())?;
    let id = asset.id().to_hex();
    let mut v: serde_json::Value =
        serde_json::from_str(PATCH_A).map_err(|e| format!("patch A: {e}"))?;
    v["meta"]["name"] = "reaper-test watch (asset cap)".into();
    v["generators"]
        .as_array_mut()
        .ok_or("patch A has no generators")?
        .push(serde_json::json!({ "id": "attack1", "kind": "attack", "asset": id, "params": { "level": 0.0 } }));
    v["assets"] = serde_json::json!([{
        "id": id, "rate": 48_000, "frames": frames, "name": "noise", "source": "synthesised: LCG noise, cargo xtask reaper-test",
        "licence": "CC0-1.0", "pcm16": asset.pcm16().unwrap_or_default(),
    }]);
    let loaded = enth_patch::file::load(&v.to_string()).map_err(|e| format!("watch patch: {e}"))?;
    Ok(loaded.patch.to_json())
}

/// Lane FXA (review F12): the watch's cost per edit on the largest patch (`exchange.lua`'s `watch` phase), against
/// [`WATCH_LUA_MS`], [`WATCH_SLICE_MS`] and [`WATCH_READS`].
fn watch_checks(sb: &Sandbox, report: &mut Report, format: Format) -> Result<(), String> {
    let tag = format.tag();
    let scope = format!("{tag}/patch-exchange");
    let patch = watch_patch()?;
    let path = sb.out.join(format!("watch-{tag}.patch.json"));
    std::fs::write(&path, &patch).map_err(|e| format!("{}: {e}", path.display()))?;
    let chunk = super::chunk::write_state_chunk(&sb.out, "watch", format, &patch)?;
    let mut extra = chunk_env(Some(&chunk), None);
    extra.push(("ENTH_WATCH_PATCH", show(&path)));
    let log = run_script(
        sb,
        report,
        format,
        "patch-exchange",
        "exchange",
        "watch",
        &extra,
    );
    let get = |k: &str| log.data.get(k).cloned().unwrap_or_default();
    // Per edit: ms in the watch's calls, the longest call, calls, ms REAPER spent handing the state out, how often,
    // ms of the watch's own Lua work, its longest stretch in one call.
    let edits: Vec<[f64; 7]> = (1..=20)
        .filter_map(|k| {
            let v = get(&format!("watch-edit-{k}"));
            let w: Vec<f64> = v
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            <[f64; 7]>::try_from(w).ok()
        })
        .collect();
    let col = |i: usize| -> Vec<f64> {
        let mut v: Vec<f64> = edits.iter().map(|e| e[i]).collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let median = |v: &[f64]| v.get(v.len() / 2).copied().unwrap_or(f64::NAN);
    let max = |v: &[f64]| v.last().copied().unwrap_or(f64::NAN);
    let (spent, longest, host, fetches, lua, lua_longest) =
        (col(0), col(1), col(3), col(4), col(5), col(6));
    let detail = format!(
        "{} edits of a {}-byte patch ({} bytes of state as REAPER hands it out; one whole read {} ms, of which REAPER and the plugin handing the state out {} ms). Per edit, median (max): the watch's calls {:.1} ({:.1}) ms, the longest call {:.1} ({:.1}) ms; REAPER handing out {:.1} ({:.1}) ms in {} ({}) hand-outs; the watch's own Lua work {:.1} ({:.1}) ms, its longest stretch {:.1} ({:.1}) ms. Quiet gap after: {} (ms, longest ms, calls, hand-out ms, hand-outs, Lua ms, longest Lua ms)",
        edits.len(),
        get("watch-patch-bytes"),
        get("watch-state-b64-bytes"),
        get("watch-read-ms"),
        get("watch-chunk-ms"),
        median(&spent),
        max(&spent),
        median(&longest),
        max(&longest),
        median(&host),
        max(&host),
        median(&fetches),
        max(&fetches),
        median(&lua),
        max(&lua),
        median(&lua_longest),
        max(&lua_longest),
        get("watch-quiet"),
    );
    report.info(&scope, "watch-cost", detail.clone());
    report.add(
        &scope,
        "watch-within-budget",
        edits.len() == 20
            && median(&lua) <= WATCH_LUA_MS
            && median(&lua_longest) <= WATCH_SLICE_MS
            && max(&fetches) <= WATCH_READS,
        format!(
            "budget per edit: the watch's own Lua work {WATCH_LUA_MS} ms (median), no stretch of it over {WATCH_SLICE_MS} ms (median of each edit's longest), at most {WATCH_READS} hand-outs of the state (every edit); {detail}"
        ),
    );
    Ok(())
}

/// The watch's budget per project change on the largest patch (review F12), for what the watch decides: its own Lua
/// work in all its deferred calls (ms, the median of 20 edits: a laptop shared with builds stretches single edits;
/// one decode of this patch measured about 80 ms alone, of which base64 about 58), the longest stretch of it in one
/// call (ms, the median of each edit's longest: one frame of REAPER's 30 Hz UI), and the hand-outs of the state it
/// asks REAPER for (every edit). What one hand-out costs is REAPER's and the plugin's (the plugin serialises its
/// state), measured and reported beside it, not budgeted here: the debug bundle the scenarios run takes several times
/// a release one's. Before lane FXA the watch spent about 2.2 s per edit here, its longest call 316-463 ms.
const WATCH_LUA_MS: f64 = 150.0;
const WATCH_SLICE_MS: f64 = 33.0;
const WATCH_READS: f64 = 3.0;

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
