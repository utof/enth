//! `cargo xtask affected [--base <rev>]`: the workspace crates a change touches, plus every crate that depends on
//! one of them (normal, dev and build dependencies), one package name per line on stdout. `scripts/gate.sh lane`
//! tests exactly these.
//!
//! The change is the working tree against the merge base of `HEAD` and the base revision (default `main`, else
//! `origin/main`): committed work, uncommitted edits and untracked files all count. A file inside a crate's
//! directory touches that crate. A change to the workspace's build configuration (the root manifest, the lock
//! file, the toolchain, the lint and tool configs) or to a file outside every crate that is not known to be
//! documentation or tooling (for example `content/`) touches every crate: unknown means everything. A page some tests
//! read selects the crates whose tests read it ([`READ_BY`]): every page under `docs/` and `AGENTS.md` select
//! `enth-cli` (`doc_schema_ids`, the command table, the judge's table), the GR1 pages also `xtask` (lane FIX,
//! 2026-12-15: a docs-only lane gate ran none of them). A file inside a crate that another crate's tests read selects
//! both (lane TST: the REAPER scripts, which `enth-cli` embeds, and the fingerprint vectors under `xtask/`, which
//! `enth-cli`'s unit test reads, selected no test or only `xtask`).
//!
//! `cargo xtask affected --not-run lane|full` prints instead the checks the project promises for this change that
//! the gate of that mode does not run, one per line as `<check>\t<why>` ([`not_run`]); `scripts/gate.sh` names them in
//! its last line, so "GATE PASSED" is not read as "the plugin and the REAPER scripts were checked" (lane TST).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// A workspace member as the closure sees it.
#[derive(Debug)]
struct Member {
    name: String,
    /// Directory relative to the workspace root, with `/` separators; empty for a crate at the root.
    dir: String,
    /// Names of the workspace members this one depends on.
    deps: Vec<String>,
}

/// Pages (files or directory prefixes) that some crates' tests read, and those crates: a change selects them (and not
/// their dependants, which do not read the page). Checked before [`INERT`]; a name no workspace member has is skipped.
const READ_BY: &[(&str, &str)] = &[
    // `tests/doc_schema_ids.rs` reads every page and AGENTS.md, `tests/doc_commands.rs` the command table, and
    // `judge/facts.rs` includes `docs/agent-cli.md`.
    ("docs/", "enth-cli"),
    ("AGENTS.md", "enth-cli"),
    // `gr1_report/docs_sync.rs`: the GR1 pages and the page they link to.
    ("docs/gr1.md", "xtask"),
    ("docs/gr1-owner.md", "xtask"),
    ("docs/gr1-friends.md", "xtask"),
    ("docs/friends-install.md", "xtask"),
    // Lane TST: `enth-cli` embeds the shipped REAPER scripts (`src/rpp_scripts.rs`) and tests them
    // (`tests/rpp_scripts.rs`); `xtask`'s REAPER harness loads them (`src/reaper/`).
    ("scripts/reaper/", "enth-cli"),
    ("scripts/reaper/", "xtask"),
    // `enth-cli`'s `the_shared_vectors_hold` reads the CLI-Lua fingerprint vectors; the file is `xtask`'s too.
    ("xtask/reaper/fingerprint-vectors.json", "enth-cli"),
    // `xtask`'s test of the CLI = plugin profile reads every golden case and the profile.
    ("tests/golden/cases/", "xtask"),
    ("crates/enth-plugin/tests/cli-equal.profile.toml", "xtask"),
    // `enth-ui`'s `tests/drop_equals_command.rs` compares a drop with what `enth asset add` wrote there.
    ("crates/enth-cli/tests/data/editor-drop/", "enth-ui"),
    // The decoder fixtures: `enth-import`'s decoder tests (lane FXD) and `enth-cli`'s `create`, `audition` and
    // `audition_source` tests read them; neither crate depends on `enth-plugin`.
    ("crates/enth-plugin/tests/fixtures/create/", "enth-import"),
    ("crates/enth-plugin/tests/fixtures/create/", "enth-cli"),
];

/// Paths (files or directory prefixes) that cannot change what a Rust crate builds or tests.
const INERT: &[&str] = &[
    "_local/",
    ".github/",
    "scripts/",
    "CLAUDE.md",
    "README.md",
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
    ".gitignore",
    ".gitattributes",
];

const USAGE: &str = "usage: cargo xtask affected [--base <rev>] [--not-run lane|full]";

pub fn affected(args: &[String]) -> Result<(), String> {
    let mut base = None;
    let mut not_run_mode = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--base" => base = Some(rest.next().ok_or(USAGE)?.clone()),
            "--not-run" => {
                not_run_mode = Some(match rest.next().map(String::as_str) {
                    Some("lane") => Gate::Lane,
                    Some("full") => Gate::Full,
                    _ => return Err(USAGE.to_owned()),
                });
            }
            _ => return Err(USAGE.to_owned()),
        }
    }
    let meta = crate::metadata()?;
    let names: BTreeSet<&str> = meta
        .packages
        .iter()
        .filter(|p| meta.workspace_members.contains(&p.id))
        .map(|p| p.name.as_str())
        .collect();
    let members: Vec<Member> = meta
        .packages
        .iter()
        .filter(|p| meta.workspace_members.contains(&p.id))
        .map(|p| Member {
            name: p.name.clone(),
            dir: p
                .manifest_path
                .parent()
                .and_then(|dir| dir.strip_prefix(&meta.workspace_root).ok())
                .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default(),
            deps: p
                .dependencies
                .iter()
                .filter(|d| d.path.is_some() && names.contains(d.name.as_str()))
                .map(|d| d.name.clone())
                .collect(),
        })
        .collect();
    let changed = changed_files(&meta.workspace_root, base.as_deref())?;
    let result = compute(&changed, &members);
    if let Some(gate) = not_run_mode {
        for (check, why) in not_run(&changed, &result, gate) {
            println!("{check}\t{why}");
        }
        return Ok(());
    }
    eprintln!(
        "affected: {} changed file(s) touch {} of {} crates",
        changed.len(),
        result.len(),
        members.len()
    );
    for name in result {
        println!("{name}");
    }
    Ok(())
}

/// The files that differ from the merge base, relative to the workspace root.
fn changed_files(root: &Path, base: Option<&str>) -> Result<Vec<String>, String> {
    let merge_base = merge_base(root, base)?;
    // `--no-renames`: a moved file counts at both its old and its new path.
    let tracked = git(root, &["diff", "--name-only", "--no-renames", &merge_base])?;
    let untracked = git(root, &["ls-files", "--others", "--exclude-standard"])?;
    let mut files: Vec<String> = tracked
        .lines()
        .chain(untracked.lines())
        .map(str::to_owned)
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

fn merge_base(root: &Path, base: Option<&str>) -> Result<String, String> {
    let candidates: Vec<&str> = match base {
        Some(rev) => vec![rev],
        None => vec!["main", "origin/main"],
    };
    for rev in &candidates {
        if let Ok(out) = git(root, &["merge-base", "HEAD", rev]) {
            return Ok(out.trim().to_owned());
        }
    }
    Err(format!(
        "no merge base of HEAD with {}: pass --base <rev>",
        candidates.join(" or ")
    ))
}

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "core.quotepath=false"])
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn under(path: &str, prefix: &str) -> bool {
    path == prefix || (prefix.ends_with('/') && path.starts_with(prefix))
}

/// The two gates of `scripts/gate.sh`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate {
    Lane,
    Full,
}

/// The checks the project promises for this change (AGENTS.md, "Done means") that the gate does not run, each with why
/// it is promised and where it does run. `changed` is the change, `affected` what [`compute`] made of it.
///
/// - `host-render` (the plugin goldens, CLI = plugin over every golden case, the starter checks): promised for a
///   change to the plugin or below it, to the test host, to a golden case or to the starters. `gate.sh full` and CI's
///   `host-render` job run it; the lane gate does not.
/// - `reaper-test` (headless REAPER: the only run of the shipped Lua scripts, the plugin in a real host): promised for
///   a change to the plugin or below it, to the scripts or to the harness. No gate and no CI job runs it.
fn not_run(changed: &[String], affected: &[String], gate: Gate) -> Vec<(&'static str, String)> {
    let is = |name: &str| affected.iter().any(|a| a == name);
    let touches = |prefixes: &[&str]| {
        changed
            .iter()
            .find(|path| prefixes.iter().any(|p| under(path, p)))
            .cloned()
    };
    let mut out = Vec::new();
    if gate == Gate::Lane {
        let why = if is("enth-plugin") {
            Some("enth-plugin is affected".to_owned())
        } else if is("enth-test-host") {
            Some("the test host is affected".to_owned())
        } else {
            touches(&["tests/golden/cases/", "content/starters/"]).map(|p| format!("{p} changed"))
        };
        if let Some(why) = why {
            out.push((
                "host-render",
                format!(
                    "{why}: the plugin goldens, CLI = plugin over every golden case and the starter checks run in \
                     `gate.sh full` and CI's host-render job, not here"
                ),
            ));
        }
    }
    let why = touches(&[
        "scripts/reaper/",
        "xtask/reaper/",
        "xtask/src/reaper/",
        "xtask/src/reaper.rs",
    ])
    .map(|p| format!("{p} changed"))
    .or_else(|| is("enth-plugin").then(|| "enth-plugin is affected".to_owned()));
    if let Some(why) = why {
        out.push((
            "reaper-test",
            format!(
                "{why}: the shipped REAPER scripts run only in `cargo xtask reaper-test` (headless REAPER, local), \
                 which no gate and no CI job runs"
            ),
        ));
    }
    out
}

/// The crates touched by `changed` and everything that depends on them, sorted.
fn compute(changed: &[String], members: &[Member]) -> Vec<String> {
    let mut touched: BTreeSet<&str> = BTreeSet::new();
    let mut read: BTreeSet<&str> = BTreeSet::new();
    for path in changed {
        let readers: Vec<&str> = READ_BY
            .iter()
            .filter(|(p, _)| under(path, p))
            .map(|(_, name)| *name)
            .collect();
        // The crate with the longest directory prefix owns the file.
        let owner = members
            .iter()
            .filter(|m| !m.dir.is_empty() && path.starts_with(&format!("{}/", m.dir)))
            .max_by_key(|m| m.dir.len());
        if !readers.is_empty() {
            read.extend(
                members
                    .iter()
                    .map(|m| m.name.as_str())
                    .filter(|n| readers.contains(n)),
            );
            // A file inside a crate is still that crate's (and its dependants'), whoever else reads it.
            if let Some(m) = owner {
                touched.insert(m.name.as_str());
            }
            continue;
        }
        if INERT.iter().any(|p| under(path, p)) {
            continue;
        }
        match owner {
            Some(m) => {
                touched.insert(m.name.as_str());
            }
            None => {
                return members
                    .iter()
                    .map(|m| m.name.clone())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
            }
        }
    }
    // Reverse-dependency closure.
    let mut dependants: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for m in members {
        for dep in &m.deps {
            dependants
                .entry(dep.as_str())
                .or_default()
                .push(m.name.as_str());
        }
    }
    let mut result: BTreeSet<&str> = BTreeSet::new();
    let mut queue: Vec<&str> = touched.into_iter().collect();
    while let Some(name) = queue.pop() {
        if result.insert(name) {
            queue.extend(dependants.get(name).into_iter().flatten());
        }
    }
    result.extend(read);
    result.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, dir: &str, deps: &[&str]) -> Member {
        Member {
            name: name.to_owned(),
            dir: dir.to_owned(),
            deps: deps.iter().map(|d| (*d).to_owned()).collect(),
        }
    }

    fn workspace() -> Vec<Member> {
        vec![
            member("dsp", "crates/dsp", &[]),
            member("engine", "crates/engine", &["dsp"]),
            member("session", "crates/session", &["engine"]),
            member("ui", "crates/ui", &["session"]),
            member("plugin", "crates/plugin", &["session", "ui"]),
            member("tool", "tools/tool", &[]),
            member("xtask", "xtask", &[]),
        ]
    }

    fn changed(paths: &[&str]) -> Vec<String> {
        compute(
            &paths.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>(),
            &workspace(),
        )
    }

    #[test]
    fn a_change_touches_its_crate_and_every_dependant() {
        assert_eq!(
            changed(&["crates/session/src/lib.rs"]),
            ["plugin", "session", "ui"]
        );
        assert_eq!(
            changed(&["crates/dsp/Cargo.toml"]),
            ["dsp", "engine", "plugin", "session", "ui"]
        );
        assert_eq!(changed(&["crates/plugin/src/lib.rs"]), ["plugin"]);
    }

    #[test]
    fn leaf_tools_touch_only_themselves() {
        assert_eq!(
            changed(&["tools/tool/src/main.rs", "xtask/layers.toml"]),
            ["tool", "xtask"]
        );
    }

    /// In a workspace with no crate whose tests read the pages (the next test has those).
    #[test]
    fn documentation_and_scripts_touch_nothing() {
        assert_eq!(
            changed(&[
                "docs/design.md",
                "scripts/gate.sh",
                ".github/workflows/ci.yml",
                "AGENTS.md"
            ]),
            Vec::<String>::new()
        );
        assert_eq!(changed(&[]), Vec::<String>::new());
    }

    /// Lane FIX (2026-12-15, lane DOC's decision 1): a page the tests read selects the crate whose tests read it, so
    /// a docs-only lane gate still runs them (`enth-cli`'s `doc_schema_ids` and the command-table check over every
    /// page and `AGENTS.md`, the judge's table in `agent-cli.md`; `xtask`'s check of the GR1 pages). Only that crate:
    /// nothing that depends on it reads the page.
    #[test]
    fn pages_the_tests_read_select_their_crate() {
        let mut members = workspace();
        members.push(member("enth-cli", "crates/enth-cli", &[]));
        members.push(member("uses-cli", "crates/uses-cli", &["enth-cli"]));
        let got = |paths: &[&str]| {
            compute(
                &paths.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>(),
                &members,
            )
        };
        assert_eq!(got(&["docs/agent-cli.md"]), ["enth-cli"]);
        assert_eq!(got(&["docs/dsp/pad.md", "AGENTS.md"]), ["enth-cli"]);
        assert_eq!(
            got(&["crates/enth-cli/src/guide/listen.md"]),
            ["enth-cli", "uses-cli"]
        );
        assert_eq!(got(&["docs/gr1-owner.md"]), ["enth-cli", "xtask"]);
        assert_eq!(got(&["docs/friends-install.md"]), ["enth-cli", "xtask"]);
        assert_eq!(
            got(&["scripts/gate.sh", ".github/workflows/ci.yml", "CLAUDE.md"]),
            Vec::<String>::new()
        );
    }

    /// Lane TST (F2 of the 2026-12-15 test review): a change to the shipped REAPER scripts selects `enth-cli`, which
    /// embeds and tests them, and `xtask`, whose harness loads them; the CLI-Lua fingerprint vectors select `enth-cli`,
    /// whose unit test reads them, as well as `xtask`, whose directory holds them. Both selected nothing, or only
    /// `xtask`, before (a Lua-only fix branch passed the lane gate with zero tests). A golden case or the CLI = plugin
    /// profile selects `xtask`, whose test checks the profile against the cases, besides the golden crate; the files
    /// `enth asset add` wrote for the editor's drop test select `enth-ui`.
    #[test]
    fn the_reaper_scripts_and_the_shared_vectors_select_the_tests_that_read_them() {
        let mut members = workspace();
        members.push(member("enth-cli", "crates/enth-cli", &[]));
        members.push(member("enth-golden", "tests/golden", &[]));
        members.push(member("enth-plugin", "crates/enth-plugin", &[]));
        members.push(member("enth-ui", "crates/enth-ui", &[]));
        let got = |paths: &[&str]| {
            compute(
                &paths.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>(),
                &members,
            )
        };
        assert_eq!(
            got(&["scripts/reaper/enth_exchange.lua"]),
            ["enth-cli", "xtask"]
        );
        assert_eq!(
            got(&["xtask/reaper/fingerprint-vectors.json"]),
            ["enth-cli", "xtask"]
        );
        assert_eq!(got(&["xtask/reaper/exchange.lua"]), ["xtask"]);
        assert_eq!(got(&["scripts/gate.sh"]), Vec::<String>::new());
        assert_eq!(
            got(&["tests/golden/cases/pad-choir.toml"]),
            ["enth-golden", "xtask"]
        );
        assert_eq!(
            got(&["crates/enth-plugin/tests/cli-equal.profile.toml"]),
            ["enth-plugin", "xtask"]
        );
        assert_eq!(
            got(&["crates/enth-cli/tests/data/editor-drop/grain1.patch.json"]),
            ["enth-cli", "enth-ui"]
        );
    }

    /// Lane TST: the gate names the promised checks it did not run. A Lua-only change: the REAPER harness (no gate
    /// runs it). A plugin change: `host-render` (only the full gate) and the REAPER harness. A docs change: nothing.
    #[test]
    fn the_gate_names_the_promised_checks_it_did_not_run() {
        let names = |changed: &[&str], affected: &[&str], gate| {
            let changed: Vec<String> = changed.iter().map(|p| (*p).to_owned()).collect();
            let affected: Vec<String> = affected.iter().map(|p| (*p).to_owned()).collect();
            not_run(&changed, &affected, gate)
                .into_iter()
                .map(|(check, _)| check)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(
                &["scripts/reaper/enth_exchange.lua"],
                &["enth-cli", "xtask"],
                Gate::Lane
            ),
            ["reaper-test"]
        );
        assert_eq!(
            names(
                &["crates/enth-session/src/lib.rs"],
                &["enth-plugin", "enth-session", "enth-ui"],
                Gate::Lane
            ),
            ["host-render", "reaper-test"]
        );
        assert_eq!(
            names(
                &["crates/enth-session/src/lib.rs"],
                &["enth-plugin", "enth-session"],
                Gate::Full
            ),
            ["reaper-test"]
        );
        assert_eq!(
            names(
                &["tests/golden/cases/pad-choir.toml"],
                &["enth-golden", "xtask"],
                Gate::Lane
            ),
            ["host-render"]
        );
        assert_eq!(
            names(&["docs/plugin.md"], &["enth-cli"], Gate::Lane),
            Vec::<&str>::new()
        );
        let (_, why) = &not_run(
            &["xtask/src/reaper/checks.rs".to_owned()],
            &["xtask".to_owned()],
            Gate::Lane,
        )[0];
        assert!(why.contains("no gate and no CI job"), "{why}");
    }

    #[test]
    fn build_configuration_and_unknown_files_touch_everything() {
        for path in [
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            "clippy.toml",
            ".cargo/config.toml",
            "content/presets/a.json",
        ] {
            assert_eq!(changed(&[path]).len(), 7, "{path}");
        }
    }

    #[test]
    fn a_nested_crate_owns_its_files() {
        let mut members = workspace();
        members.push(member("golden", "crates/engine/golden", &["engine"]));
        let got = compute(&["crates/engine/golden/src/lib.rs".to_owned()], &members);
        assert_eq!(got, ["golden"]);
    }
}
