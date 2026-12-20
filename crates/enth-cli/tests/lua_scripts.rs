//! The REAPER scripts' own tests (lane HRN, 2026-12-19; review rv7's F2: no gate or CI step ran a line of the shipped
//! Lua). Each file in `tests/lua/` is a Lua 5.4 program that loads `scripts/reaper/*.lua` against a stand-in for
//! REAPER's API (`tests/lua/lib/reaper_stub.lua`) and prints `ok` / `FAIL` per test; this file runs them with a real
//! Lua 5.4 interpreter and fails on any `FAIL`.
//!
//! **The interpreter.** `ENTH_LUA` names one, else `lua5.4`, `lua54` or `lua` on the PATH (the first that says
//! "Lua 5.4"). REAPER embeds Lua 5.4, and the scripts use its integers and bit operators, so another version does
//! not count. Without one each test prints why and passes, unless `ENTH_REQUIRE_LUA=1`: then a missing interpreter
//! fails, as in CI (`.github/workflows/ci.yml` installs `lua5.4`). No Lua is built from source here (building C Lua
//! through a crate needs the owner's approval, AGENTS.md "Choosing libraries").
//!
//! The scripts the actions run are the ones `enth rpp scripts --to` writes (the embedded copies), so the test also
//! shows the five files work together from the folder that command fills.
#![allow(
    clippy::disallowed_methods,
    clippy::print_stderr,
    reason = "tests run an interpreter and read scratch files, and say on stderr why they skip"
)]

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Scratch, json, run};
use serde_json::Value;

fn here() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn says_lua_54(program: &Path) -> bool {
    Command::new(program).arg("-v").output().is_ok_and(|o| {
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        o.status.success() && text.starts_with("Lua 5.4")
    })
}

/// The Lua 5.4 interpreter, or why there is none.
fn lua() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os("ENTH_LUA") {
        let p = PathBuf::from(p);
        return if says_lua_54(&p) {
            Ok(p)
        } else {
            Err(format!(
                "ENTH_LUA={} is not a Lua 5.4 interpreter",
                p.display()
            ))
        };
    }
    ["lua5.4", "lua54", "lua"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| says_lua_54(p))
        .ok_or_else(|| {
            "no Lua 5.4 interpreter (lua5.4, lua54 or lua on the PATH, or ENTH_LUA)".to_owned()
        })
}

/// The interpreter, or `None` after saying why the test is skipped; panics when `ENTH_REQUIRE_LUA=1`.
fn lua_or_skip(test: &str) -> Option<PathBuf> {
    match lua() {
        Ok(p) => Some(p),
        Err(why) => {
            assert!(
                std::env::var("ENTH_REQUIRE_LUA").as_deref() != Ok("1"),
                "{why}, and ENTH_REQUIRE_LUA=1 requires one: install lua5.4 (apt-get install lua5.4) or set ENTH_LUA"
            );
            eprintln!(
                "{test}: SKIPPED, {why}. Install lua5.4 (or set ENTH_LUA) to run the REAPER scripts' tests; CI sets \
                 ENTH_REQUIRE_LUA=1"
            );
            None
        }
    }
}

/// Runs `tests/lua/<file>` in `scratch` and checks that every test passed and at least `min` ran. Returns its output.
fn run_lua(
    test: &str,
    scratch: &Scratch,
    file: &str,
    min: usize,
    extra: &[(&str, String)],
) -> Option<String> {
    let lua = lua_or_skip(test)?;
    let installed = scratch.path("installed");
    let o = run(&["rpp", "scripts", "--to", &installed]);
    assert_eq!(o.code, 0, "{}", o.stdout);
    assert_eq!(json(&o)["schema"], "enth.rpp-scripts/1");
    let tests = here().join("tests/lua");
    let mut cmd = Command::new(&lua);
    cmd.arg(tests.join(file))
        .current_dir(&scratch.dir)
        .env("ENTH_LUA_TESTS", &tests)
        .env("ENTH_SCRIPTS", here().join("../../scripts/reaper"))
        .env("ENTH_INSTALLED", &installed)
        .env("ENTH_LUA_TMP", scratch.path("tmp"))
        .env(
            "ENTH_VECTORS",
            here().join("../../xtask/reaper/fingerprint-vectors.json"),
        );
    for (k, v) in extra {
        cmd.env(k, v);
    }
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("cannot run {}: {e}", lua.display()));
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr);
    let summary = stdout
        .lines()
        .find_map(|l| l.strip_prefix("summary\t"))
        .unwrap_or_else(|| panic!("{file} ended without a summary\n{stdout}\n{stderr}"));
    let (passed, failed) = summary.split_once('\t').expect("summary\tpassed\tfailed");
    let (passed, failed): (usize, usize) = (passed.parse().unwrap(), failed.parse().unwrap());
    assert!(
        out.status.success() && failed == 0,
        "{file}: {failed} failed\n{stdout}\n{stderr}"
    );
    assert!(
        passed >= min,
        "{file}: only {passed} tests ran, expected at least {min}\n{stdout}"
    );
    Some(stdout)
}

#[test]
fn the_exchange_library() {
    run_lua(
        "exchange",
        &Scratch::new("lua_exchange"),
        "exchange.lua",
        13,
        &[],
    );
}

#[test]
fn the_export_and_apply_actions() {
    run_lua(
        "actions",
        &Scratch::new("lua_actions"),
        "actions.lua",
        10,
        &[],
    );
}

const BASS: &str = "{2C06EA1E-404B-C1D3-54A6-B8951EEEE1AE}";

fn data(name: &str) -> PathBuf {
    here().join("tests/data").join(name)
}

fn ok(args: &[&str]) -> Value {
    let o = run(args);
    assert_eq!(o.code, 0, "{args:?}: {}", o.stdout);
    json(&o)
}

/// The project REAPER 7.82 saved for the `song-roundtrip` scenario, its bass's capture built, and a `--live` plan for
/// macro 3 made by `enth rpp automate` (as `tests/rpp_automate.rs` does): the plan the action reads, and what the
/// action's instance must hold for it (the bass's patch, the parameters automation drives, the CLI's fingerprint).
fn song_with_a_plan(scratch: &Scratch) -> Vec<(&'static str, String)> {
    let song = PathBuf::from(scratch.path("song"));
    let ex = song.join("enth-exchange");
    std::fs::create_dir_all(&ex).unwrap();
    std::fs::copy(data("reaper-7.82-song.rpp"), song.join("song.rpp")).unwrap();
    let stem = ex.join("2c06ea1e-404b-c1d3-54a6-b8951eeee1ae");
    let file = |ext: &str| format!("{}{ext}", stem.display());
    std::fs::copy(
        data("reaper-7.82-song-bass.capture.json"),
        file(".capture.json"),
    )
    .unwrap();
    ok(&[
        "perf",
        "from-reaper",
        &file(".capture.json"),
        "--out",
        &file(".perf.json"),
        "--receipt",
        &file(".receipt.json"),
    ]);
    let mut perf: Value =
        serde_json::from_slice(&std::fs::read(file(".perf.json")).unwrap()).unwrap();
    let controls = perf["controls"].as_array_mut().unwrap();
    controls.retain(|m| m["control"] != "macro3");
    for (t, v, ramp) in [
        (0.0, 0.0, false),
        (1.0, 0.8, true),
        (2.0, 0.6, false),
        (3.0, 0.4, false),
    ] {
        controls
            .push(serde_json::json!({"control": "macro3", "time_s": t, "value": v, "ramp": ramp}));
    }
    let m3 = song.join("m3.perf.json");
    std::fs::write(&m3, serde_json::to_string_pretty(&perf).unwrap()).unwrap();
    let project = song.join("song.rpp").display().to_string();
    let live = ok(&[
        "rpp",
        "automate",
        &project,
        &m3.display().to_string(),
        "--performance",
        &file(".receipt.json"),
        "--controls",
        "macro3",
        "--live",
    ]);
    let patch = scratch.path("bass.patch.json");
    let export = ok(&["rpp", "export", &project, "--fx", BASS, "--out", &patch]);
    assert_eq!(export["fingerprint"], live["fingerprint_before"]);
    let driven: Vec<String> = export["instance"]["host_driven"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            let d = d.as_str().unwrap();
            let (kind, n) = d.split_once(' ').map_or(d, |(a, _)| a).split_at(
                d.find(|c: char| c.is_ascii_digit())
                    .expect("macroN or slotN"),
            );
            let n: usize = n.parse().unwrap();
            match kind {
                "macro" => n - 1,
                "slot" => n + 7,
                other => panic!("unknown host parameter {other}"),
            }
            .to_string()
        })
        .collect();
    assert_eq!(
        driven,
        ["0", "1"],
        "the bass's macros 1 and 2 are automated"
    );
    vec![
        ("ENTH_SONG_DIR", song.display().to_string()),
        ("ENTH_PLAN_GUID", BASS.to_owned()),
        ("ENTH_PLAN_PATCH", patch),
        ("ENTH_PLAN_DRIVEN", driven.join(",")),
        (
            "ENTH_PLAN_FINGERPRINT",
            export["fingerprint"].as_str().unwrap().to_owned(),
        ),
    ]
}

#[test]
fn the_write_automation_action_and_the_clis_plan() {
    let scratch = Scratch::new("lua_write_automation");
    if lua_or_skip("write_automation").is_none() {
        return;
    }
    let extra = song_with_a_plan(&scratch);
    run_lua(
        "write_automation",
        &scratch,
        "write_automation.lua",
        5,
        &extra,
    );
}

#[test]
fn the_capture_is_what_the_cli_builds_from() {
    let scratch = Scratch::new("lua_capture");
    let bin = ("ENTH_BIN", env!("CARGO_BIN_EXE_enth").to_owned());
    if run_lua("capture", &scratch, "capture.lua", 2, &[bin]).is_none() {
        return;
    }
    let perf: Value =
        serde_json::from_slice(&std::fs::read(scratch.dir.join("tmp/capture-perf.json")).unwrap())
            .unwrap();
    // The span is 0.5-2.5 s; A2, held into it from 0.25 s, is its lead-in, so the performance starts at 0.25 s.
    let notes: Vec<(String, f64, f64, u64)> = perf["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            (
                n["note"].as_str().unwrap().to_owned(),
                n["on_s"].as_f64().unwrap(),
                n["off_s"].as_f64().unwrap(),
                n["vel"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        notes,
        [
            ("A2".to_owned(), 0.0, 0.75, 90),
            ("A3".to_owned(), 0.5, 1.0, 100),
            ("C4".to_owned(), 1.25, 1.75, 64)
        ],
        "{perf:#}"
    );
    assert_eq!(perf["dur_s"], 2.25, "{perf:#}");
    // Macro 1's straight line from 0 at the span's start (0.25) to 1 at its end (2.25).
    let last = perf["controls"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        last,
        serde_json::json!({"control": "macro1", "time_s": 2.25, "value": 1.0, "ramp": true}),
        "{perf:#}"
    );
}
