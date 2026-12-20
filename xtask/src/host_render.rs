//! `cargo xtask host-render [--package <pkg>] [--release] [--no-build] [--update]`: the plugin-level golden render.
//!
//! Bundles the package (default: see `plugin::default_package`), builds `enth-test-host`, renders each case in
//! `tools/test-host/golden/<package>.toml` through the plugin's real CLAP entry point (offline, fixed
//! block size, `process()` on one thread, no display), and compares the SHA-256 of the samples with the
//! committed hash. A mismatch means the plugin's sound, its parameter handling, its state loading or the
//! test host changed: update the golden deliberately with `--update` and say why in the commit message.
//!
//! Then, for a package with a `crates/<package>/tests/cli-equal.profile.toml` (enth-plugin), **CLI = plugin**: every
//! one of the engine's own golden cases (`tests/golden/cases`) rendered through the plugin at host blocks 1, 64, 100
//! and 4096 must give the engine's hashes, unless the profile excludes it with a reason (`[exclude]`: what a plugin
//! cannot be given, such as another render seed or the automation of an engine address) or lists it as known to
//! differ (`[differs]`: under investigation, rendered and reported but not failing). `enth-test-host cli-equal
//! --every-case` fails on a case that is neither compared nor excluded, and the floor is the number of case files
//! minus the exclusions, counted here (lane TST, 2026-12-15: the profile was a hand-kept list of 100 cases to run and
//! the floor a constant 60, so no case added after the list was written was compared). P1b lane INT wired it here, so
//! `gate.sh full` and CI's `host-render` job check it on every plugin change instead of only by hand. Since lane PLG
//! the starting patches' checks (`content/starters/checks`) run the same way, all seven compared.
//!
//! Linux only: the bundle layout (a bare `.clap` file) and the CI job are Linux's.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use crate::{bundle, plugin};

const TEST_HOST_PACKAGE: &str = "enth-test-host";

#[derive(Deserialize)]
struct Golden {
    sample_rate: f64,
    block: u32,
    duration: f64,
    #[serde(rename = "case")]
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    notes: String,
    /// A state blob in the golden directory, loaded before the render.
    state: Option<String>,
    /// Repeated `--param NAME=VALUE` options.
    #[serde(default)]
    params: Vec<String>,
    sha256: String,
}

const USAGE: &str =
    "usage: cargo xtask host-render [--package <pkg>] [--release] [--no-build] [--update]";

struct Options {
    package: String,
    release: bool,
    build: bool,
    update: bool,
}

fn parse_options(args: &[String], root: &Path) -> Result<Options, String> {
    let (package, rest) = plugin::one_package(plugin::split_packages(args, false)?, root)?;
    let mut options = Options {
        package,
        release: false,
        build: true,
        update: false,
    };
    for arg in &rest {
        match arg.as_str() {
            "--release" => options.release = true,
            "--no-build" => options.build = false,
            "--update" => options.update = true,
            other => {
                return Err(format!("unknown option {other:?}; {USAGE}"));
            }
        }
    }
    Ok(options)
}

pub fn host_render(args: &[String]) -> Result<(), String> {
    if !cfg!(target_os = "linux") {
        return Err("host-render is Linux-only".to_owned());
    }
    let meta = crate::metadata()?;
    let options = parse_options(args, &meta.workspace_root)?;
    plugin::require_member(&meta, &options.package)?;
    let package = options.package.as_str();
    let root = meta.workspace_root;
    let target = meta.target_directory;
    let profile = if options.release { "release" } else { "debug" };
    println!("host-render: package {package}");

    if options.build {
        let mut bundle_args = vec![package.to_owned(), "--locked".to_owned()];
        let mut build = crate::cargo();
        build
            .current_dir(&root)
            .args(["build", "--locked", "-p", TEST_HOST_PACKAGE]);
        if options.release {
            bundle_args.push("--release".to_owned());
            build.arg("--release");
        }
        bundle::bundle(&bundle_args)?;
        let status = build
            .status()
            .map_err(|e| format!("cannot run cargo build: {e}"))?;
        if !status.success() {
            return Err(format!("cargo build -p {TEST_HOST_PACKAGE} failed"));
        }
    }

    let clap = plugin::clap_bundle(&target, package)?;
    let host = target.join(profile).join(TEST_HOST_PACKAGE);
    if !host.exists() {
        return Err(format!(
            "{} does not exist (run without --no-build)",
            host.display()
        ));
    }

    let golden_file = plugin::host_golden(package);
    let golden_path = root.join(&golden_file);
    let golden_text = std::fs::read_to_string(&golden_path).map_err(|e| {
        format!(
            "{}: {e} (host-render compares {package} with the committed hashes in {golden_file})",
            golden_path.display()
        )
    })?;
    let golden: Golden =
        toml::from_str(&golden_text).map_err(|e| format!("{}: {e}", golden_path.display()))?;
    let golden_dir = golden_path.parent().unwrap_or(Path::new("."));
    let out_dir = target.join("host-render");
    std::fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

    let mut new_hashes = Vec::new();
    let mut failures = Vec::new();
    for case in &golden.cases {
        let hash = render_case(&host, &clap, &golden, case, golden_dir, &out_dir)?;
        let verdict = if hash == case.sha256 { "ok" } else { "DIFFERS" };
        println!("host-render: {:<14} {verdict}  {hash}", case.name);
        if hash != case.sha256 {
            failures.push(format!(
                "{}: expected {}, got {hash}",
                case.name, case.sha256
            ));
        }
        new_hashes.push((case.name.clone(), hash));
    }

    if options.update {
        let updated = rewrite_hashes(&golden_text, &new_hashes);
        std::fs::write(&golden_path, updated)
            .map_err(|e| format!("{}: {e}", golden_path.display()))?;
        println!(
            "host-render: updated {} hashes in {golden_file}",
            new_hashes.len()
        );
        return Ok(());
    }
    if failures.is_empty() {
        println!(
            "host-render: ok ({} cases, {profile} bundle, {} Hz, block {})",
            golden.cases.len(),
            golden.sample_rate,
            golden.block
        );
        let profile_file = root
            .join("crates")
            .join(package)
            .join("tests")
            .join("cli-equal.profile.toml");
        if profile_file.exists() {
            cli_equal(&host, &clap, &root, &profile_file)?;
        }
        let starters = root.join("content").join("starters").join("checks");
        if package == "enth-plugin" && starters.join("cases").is_dir() {
            starter_checks(&host, &clap, &root, &starters)?;
        }
        Ok(())
    } else {
        Err(format!(
            "host-render failed:\n  {}\nIf the change is deliberate, run `cargo xtask host-render --update` and explain it in the commit message.",
            failures.join("\n  ")
        ))
    }
}

/// What the profile leaves out of CLI = plugin (lane TST): `[exclude]` (not rendered, each with its reason) and
/// `[differs]` (known to differ, under investigation: rendered and reported). No `cases` list: every other golden case
/// is compared. (The test host reads the other keys, `state_field`, `blocks`.)
#[derive(Debug, Default, Deserialize)]
pub(crate) struct CliEqualProfile {
    #[serde(default)]
    pub(crate) exclude: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) differs: std::collections::BTreeMap<String, String>,
    /// Host parameter events standing in for a case's engine automation: such a case is rendered.
    #[serde(default)]
    pub(crate) automation: std::collections::BTreeMap<String, String>,
    /// The old shape, a list of the cases to run: refused.
    pub(crate) cases: Option<toml::Value>,
}

/// The golden case names (`tests/golden/cases/*.toml`), sorted.
pub(crate) fn golden_case_names(root: &Path) -> Result<Vec<String>, String> {
    let dir = root.join("tests").join("golden").join("cases");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "toml").then(|| path.file_stem()?.to_str().map(str::to_owned))?
        })
        .collect();
    names.sort();
    Ok(names)
}

/// The floor of CLI = plugin: every golden case that the profile does not exclude (the known-to-differ ones are
/// rendered, so they count). Errors on a profile entry that names no case.
pub(crate) fn cli_equal_floor(
    names: &[String],
    profile: &CliEqualProfile,
) -> Result<usize, String> {
    if profile.cases.is_some() {
        return Err(
            "cli-equal profile: `cases` (a list of the cases to run) is gone; every golden case is compared unless \
             [exclude] names it with a reason"
                .to_owned(),
        );
    }
    if let Some(name) = profile
        .automation
        .keys()
        .find(|name| profile.exclude.contains_key(*name))
    {
        return Err(format!(
            "cli-equal profile: {name} has host automation in [automation] and is excluded: one or the other"
        ));
    }
    for (table, entries) in [
        ("exclude", &profile.exclude),
        ("differs", &profile.differs),
        ("automation", &profile.automation),
    ] {
        for (name, reason) in entries {
            if !names.contains(name) {
                return Err(format!(
                    "cli-equal profile: [{table}] names {name:?}, which is no golden case"
                ));
            }
            if reason.trim().is_empty() {
                return Err(format!("cli-equal profile: [{table}] {name} has no reason"));
            }
        }
    }
    Ok(names.len() - profile.exclude.len())
}

fn cli_equal(host: &Path, clap: &Path, root: &Path, profile: &Path) -> Result<(), String> {
    let text =
        std::fs::read_to_string(profile).map_err(|e| format!("{}: {e}", profile.display()))?;
    let parsed: CliEqualProfile =
        toml::from_str(&text).map_err(|e| format!("{}: {e}", profile.display()))?;
    let floor = cli_equal_floor(&golden_case_names(root)?, &parsed)?.to_string();
    let output = Command::new(host)
        .current_dir(root)
        .arg("cli-equal")
        .arg(clap)
        .arg("--profile")
        .arg(profile)
        .args(["--every-case", "--min-compared", &floor])
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .map_err(|e| format!("cannot run {}: {e}", host.display()))?;
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let summary = summary_line(&report);
    let known: Vec<&str> = report["cases"]
        .as_array()
        .map(|cases| {
            cases
                .iter()
                .filter(|c| c["status"] == "known-differs")
                .filter_map(|c| c["name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    if output.status.success() {
        println!(
            "host-render: cli-equal ok ({summary}; every golden case of the engine through the plugin, floor {floor})"
        );
        if !known.is_empty() {
            println!(
                "host-render: cli-equal: {} case(s) DIFFER from the CLI and are listed as under investigation \
                 (the profile's [differs]): {}",
                known.len(),
                known.join(", ")
            );
        }
        Ok(())
    } else {
        let failing: Vec<String> = report["cases"]
            .as_array()
            .map(|cases| {
                cases
                    .iter()
                    .filter(|c| {
                        matches!(
                            c["status"].as_str(),
                            Some("differs" | "block-dependent" | "error")
                        )
                    })
                    .map(|c| {
                        format!(
                            "{} {}: {}",
                            c["name"].as_str().unwrap_or("?"),
                            c["status"].as_str().unwrap_or("?"),
                            c["reason"].as_str().unwrap_or("")
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Err(format!(
            "host-render: cli-equal failed ({}; {summary}): the plugin no longer renders the engine's golden cases like \
             the CLI, or a case is neither compared nor excluded.\n  {}\nRerun: enth-test-host cli-equal {} --profile {} \
             --every-case --min-compared {floor}\n{}",
            output.status,
            failing.join("\n  "),
            clap.display(),
            profile.display(),
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

/// The counts of a cli-equal report, in one line.
fn summary_line(report: &serde_json::Value) -> String {
    let count = |key: &str| {
        report[key]
            .as_u64()
            .map_or("?".to_owned(), |n| n.to_string())
    };
    format!(
        "{} compared, {} equal, {} differ, {} known to differ, {} excluded, {} skipped",
        count("compared"),
        count("equal"),
        count("differs"),
        count("known_differs"),
        count("excluded"),
        count("skipped")
    )
}

/// The starting patches' checks (`content/starters/checks`, lane PST): each starter's performance, with a jump of every
/// macro, the mod wheel, a bend, channel pressure and CC 74, through the plugin at every host block size must give the
/// hash of `enth render`'s WAV of it (lane PLG wired it here, so a change that makes the plugin play a starter unlike
/// the CLI fails `host-render`).
fn starter_checks(host: &Path, clap: &Path, root: &Path, checks: &Path) -> Result<(), String> {
    let output = Command::new(host)
        .current_dir(root)
        .arg("cli-equal")
        .arg(clap)
        .arg("--cases")
        .arg(checks.join("cases"))
        .arg("--expected")
        .arg(checks.join("expected"))
        .args([
            "--every-case",
            "--min-compared",
            STARTER_CHECKS_MIN_COMPARED,
        ])
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .map_err(|e| format!("cannot run {}: {e}", host.display()))?;
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    let summary = summary_line(&report);
    if output.status.success() {
        println!(
            "host-render: starter checks ok ({summary}; content/starters/checks through the plugin)"
        );
        Ok(())
    } else {
        Err(format!(
            "host-render: starter checks failed ({}; {summary}): the plugin no longer plays the starting patches like \
             the CLI. Rerun: enth-test-host cli-equal {} --cases {} --expected {} --min-compared {STARTER_CHECKS_MIN_COMPARED}\n{}",
            output.status,
            clap.display(),
            checks.join("cases").display(),
            checks.join("expected").display(),
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

/// All seven starters (lane PST).
const STARTER_CHECKS_MIN_COMPARED: &str = "7";

fn render_case(
    host: &Path,
    clap: &Path,
    golden: &Golden,
    case: &Case,
    golden_dir: &Path,
    out_dir: &Path,
) -> Result<String, String> {
    let wav: PathBuf = out_dir.join(format!("{}.wav", case.name));
    let mut cmd = Command::new(host);
    cmd.arg("render")
        .arg(clap)
        .args(["--notes", &case.notes])
        .args(["--sr", &golden.sample_rate.to_string()])
        .args(["--block", &golden.block.to_string()])
        .args(["--dur", &golden.duration.to_string()])
        .arg("--out")
        .arg(&wav)
        // Rendering needs no display; make sure nothing in the plugin can reach one.
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY");
    if let Some(state) = &case.state {
        cmd.arg("--state").arg(golden_dir.join(state));
    }
    for param in &case.params {
        cmd.args(["--param", param]);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("cannot run {}: {e}", host.display()))?;
    if !output.status.success() {
        return Err(format!(
            "case {}: render failed ({}):\n{}",
            case.name,
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let report: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("case {}: bad JSON from the test host: {e}", case.name))?;
    let out = &report["output"];
    if out["non_finite_samples"] != 0 {
        return Err(format!(
            "case {}: the render has NaN or infinite samples",
            case.name
        ));
    }
    if out["peak"].as_f64().unwrap_or(0.0) <= 0.0 {
        return Err(format!(
            "case {}: the render is silent; a golden of silence proves nothing",
            case.name
        ));
    }
    report["sha256"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("case {}: no sha256 in the report", case.name))
}

/// Replaces each case's `sha256 = "…"` line in the golden file text, leaving comments and layout alone.
fn rewrite_hashes(text: &str, hashes: &[(String, String)]) -> String {
    let mut current: Option<&str> = None;
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let trimmed = line.trim_start();
        if line.trim() == "[[case]]" {
            current = None;
        } else if let Some(name) = trimmed
            .strip_prefix("name = \"")
            .and_then(|r| r.strip_suffix('"'))
        {
            current = hashes
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, h)| h.as_str());
        }
        if let (Some(_), Some(hash)) = (trimmed.strip_prefix("sha256 = "), current) {
            out.push_str("sha256 = \"");
            out.push_str(hash);
            out.push_str("\"\n");
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn profile() -> CliEqualProfile {
        let path = root().join("crates/enth-plugin/tests/cli-equal.profile.toml");
        toml::from_str(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// Why the test host cannot play a case, read from the case file the way it reads it: `None` when it can.
    fn rule_skip(case: &toml::Value) -> Option<String> {
        let source = &case["source"];
        let kind = source["kind"].as_str().unwrap_or("?");
        if kind != "patch" {
            return Some(format!("source kind {kind}"));
        }
        if let Some(seed) = source.get("seed").and_then(toml::Value::as_integer)
            && seed != 0x0E17_5EED
        {
            return Some(format!("render seed {seed}"));
        }
        let automation = source.get("automation").and_then(toml::Value::as_array)?;
        let addr = automation.first()?["addr"].as_str().unwrap_or("?");
        Some(format!("engine-address automation ({addr})"))
    }

    /// Lane TST (F1 of the 2026-12-15 test review): the CLI = plugin profile is a list of EXCLUSIONS, and each one is
    /// true of its case file. Every golden case the test host would skip by its own rule (a render seed, a source
    /// that is not a patch, automation of an engine address) is excluded with that rule as its reason, and nothing
    /// else is excluded: a case that a plugin can play cannot be quietly left out. The floor is every case minus the
    /// exclusions. It fails today's main (04d64e07), whose profile listed 99 cases to run and none of the 136 others.
    #[test]
    fn the_cli_equal_profile_excludes_exactly_what_a_plugin_cannot_play() {
        let names = golden_case_names(&root()).unwrap();
        assert!(names.len() > 200, "{} golden cases", names.len());
        let profile = profile();
        let floor = cli_equal_floor(&names, &profile).unwrap();
        assert_eq!(floor, names.len() - profile.exclude.len());
        let mut wrong = Vec::new();
        for name in &names {
            let path = root().join(format!("tests/golden/cases/{name}.toml"));
            let case: toml::Value =
                toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            let rule = rule_skip(&case).filter(|_| !profile.automation.contains_key(name));
            match (rule, profile.exclude.get(name)) {
                (None, None) => {}
                (Some(rule), Some(reason)) if reason.starts_with(&rule) => {}
                (Some(rule), Some(reason)) => wrong.push(format!(
                    "{name}: excluded for {reason:?}, but the case file says {rule:?}"
                )),
                (Some(rule), None) => wrong.push(format!(
                    "{name}: the test host cannot play it ({rule}): list it under [exclude] with that reason"
                )),
                (None, Some(reason)) => wrong.push(format!(
                    "{name}: a plugin can play it, but it is excluded ({reason:?}); a case that differs belongs under \
                     [differs] with its measured difference"
                )),
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        for (name, measured) in &profile.differs {
            assert!(
                measured.contains("under investigation"),
                "[differs] {name}: say what was measured and that it is under investigation"
            );
        }
    }

    fn case_file(name: &str) -> Option<toml::Value> {
        let path = root().join(format!("tests/golden/cases/{name}.toml"));
        let text = std::fs::read_to_string(&path).ok()?;
        Some(toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
    }

    fn expected_hash(name: &str) -> Option<String> {
        let path = root().join(format!("tests/golden/expected/{name}.toml"));
        let expected: toml::Value = toml::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        expected["hash"].as_str().map(str::to_owned)
    }

    /// A TOML number (a float, or an integer such as an enum's index) as the `f64` the case readers take.
    fn number(v: &toml::Value) -> f64 {
        v.as_float()
            .or_else(|| v.as_integer().map(|i| i as f64))
            .unwrap_or(f64::NAN)
    }

    /// The host's normalised value for one point of slot automation, and the plain value the engine sets for it
    /// (`resolve` is the engine's `SlotTarget::resolve`): the `f32` nearest `start` (`to_norm` of the point's value)
    /// whose plain value is `value` bit for bit, else the one whose plain value is nearest. `from_norm` rounds once
    /// to `f32` from a curve whose slope can exceed one `f32` step per normalised step, so not every plain value is
    /// reachable.
    fn slot_norm(start: f32, resolve: &dyn Fn(f32) -> f32, value: f32) -> (f32, f32) {
        let gap = |plain: f32| (f64::from(plain) - f64::from(value)).abs();
        let mut best = (start, resolve(start));
        let (mut up, mut down) = (start, start);
        for _ in 0..4096 {
            if best.1.to_bits() == value.to_bits() {
                return best;
            }
            up = up.next_up();
            down = down.next_down();
            for n in [down, up] {
                if (0.0..=1.0).contains(&n) {
                    let plain = resolve(n);
                    if plain.to_bits() == value.to_bits() || gap(plain) < gap(best.1) {
                        best = (n, plain);
                    }
                }
            }
        }
        best
    }

    /// Lane AUT: the cases that automate an engine address stay excluded (they are the engine's own checks), and each
    /// has a **slot twin** `<case>-slot` that CLI = plugin plays: the same case file with every automated address
    /// bound to a host automation slot (the patch's `slots`) and the same automation, which the profile's
    /// `[automation]` entry gives the plugin as the host's `Slot N` moves. This test is what makes that entry the
    /// case's automation and not a hand-written guess: per point the same time, a slot bound to the point's address,
    /// and a normalised value (exactly an `f32`, as nice-plug reads the host's `f64`) for which the engine sets exactly
    /// the twin's plain value. Where no normalised value gives the original's plain value, the twin automates to the
    /// nearest one a slot reaches (the failure message says which); where every value is the original's, the twin
    /// must render the original's bits, so the slot binding itself changes nothing the engine plays. On a failure
    /// the message gives the entries and values to write.
    #[test]
    fn every_engine_address_exclusion_has_a_slot_twin_the_plugin_plays() {
        let profile = profile();
        let mut wrong = Vec::new();
        let mut twins = BTreeSet::new();
        for (name, reason) in &profile.exclude {
            if !reason.starts_with("engine-address automation") {
                continue;
            }
            let twin = format!("{name}-slot");
            twins.insert(twin.clone());
            let original = case_file(name).unwrap();
            let Some(copy) = case_file(&twin) else {
                let mut addrs: Vec<&str> = Vec::new();
                for point in original["source"]["automation"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let addr = point["addr"].as_str().unwrap_or("?");
                    if !addrs.contains(&addr) {
                        addrs.push(addr);
                    }
                }
                let slots: Vec<String> = addrs
                    .iter()
                    .enumerate()
                    .map(|(i, addr)| format!("{} = \"{addr}\"", i + 1))
                    .collect();
                wrong.push(format!(
                    "{name} automates an engine address: write its slot twin tests/golden/cases/{twin}.toml, a copy \
                     with its own description and `slots = {{ {} }}` at the end of [source.patch], then run this test \
                     again for its [automation] entry and any value to move",
                    slots.join(", ")
                ));
                continue;
            };
            // Everything but the description, the automation values and the slots is the original's.
            let strip = |case: &toml::Value| {
                let mut case = case.clone();
                let table = case.as_table_mut().unwrap();
                table.remove("description");
                let source = table["source"].as_table_mut().unwrap();
                source.remove("automation");
                source["patch"].as_table_mut().unwrap().remove("slots");
                case
            };
            if strip(&original) != strip(&copy) {
                wrong.push(format!(
                    "{twin}: differs from {name} in more than its description, its slots and its automation values"
                ));
                continue;
            }
            let points =
                |case: &toml::Value| case["source"]["automation"].as_array().unwrap().clone();
            let (old, new) = (points(&original), points(&copy));
            let slots: BTreeMap<String, String> = copy["source"]["patch"]
                .get("slots")
                .and_then(toml::Value::as_table)
                .map(|t| {
                    t.iter()
                        .map(|(slot, addr)| (addr.as_str().unwrap_or("?").to_owned(), slot.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let automated: BTreeSet<&str> = old.iter().filter_map(|p| p["addr"].as_str()).collect();
            if slots.keys().map(String::as_str).collect::<BTreeSet<_>>() != automated {
                wrong.push(format!(
                    "{twin}: `slots` must bind each automated address once, and nothing else: {automated:?}"
                ));
                continue;
            }
            // Through JSON, as the plugin reads it: a `toml::Value` table does not give its keys as the slot numbers
            // `PatchFile` wants (the golden harness reads the case text, which does).
            let patch = serde_json::to_value(&copy["source"]["patch"])
                .and_then(serde_json::from_value::<enth_patch::file::PatchFile>)
                .map_err(|e| e.to_string())
                .and_then(|f| f.to_patch().map_err(|e| e.to_string()))
                .unwrap_or_else(|e| panic!("{twin}: {e}"));
            let mut entries = Vec::new();
            let mut values = Vec::new();
            let mut moved = false;
            for (i, (o, t)) in old.iter().zip(&new).enumerate() {
                let time = number(&o["time_s"]);
                let addr_text = o["addr"].as_str().unwrap_or("?");
                if number(&t["time_s"]).to_bits() != time.to_bits()
                    || t["addr"].as_str() != Some(addr_text)
                {
                    wrong.push(format!(
                        "{twin}: automation point {i} must keep {name}'s time and address"
                    ));
                }
                let addr: enth_patch::ParamAddr = addr_text.parse().unwrap();
                let spec = patch.spec(&addr).unwrap();
                let base = patch.value(&addr).unwrap();
                let base_norm = spec.to_norm(base);
                let resolve = |n: f32| {
                    if n.to_bits() == base_norm.to_bits() {
                        base
                    } else {
                        spec.from_norm(n)
                    }
                };
                let value = number(&o["value"]) as f32;
                let (norm, plain) = slot_norm(spec.to_norm(value), &resolve, value);
                moved |= plain.to_bits() != value.to_bits();
                if (number(&t["value"]) as f32).to_bits() != plain.to_bits() {
                    values.push(format!("\"{i}\": {plain}"));
                }
                entries.push(format!(
                    "Slot {}={}@{time}",
                    slots[addr_text],
                    f64::from(norm)
                ));
            }
            if old.len() != new.len() {
                wrong.push(format!(
                    "{twin}: {name} has {} automation points",
                    old.len()
                ));
            }
            if !values.is_empty() {
                wrong.push(format!(
                    "{twin}: no slot reaches every one of {name}'s values exactly; automate to the nearest it reaches: \
                     {{\"{twin}\": {{{}}}}}",
                    values.join(", ")
                ));
            }
            let line = entries.join(", ");
            match profile.automation.get(&twin) {
                Some(given) if *given == line => {}
                _ => wrong.push(format!("[automation]\n{twin} = \"{line}\"")),
            }
            match (moved, expected_hash(name), expected_hash(&twin)) {
                (_, _, None) => wrong.push(format!(
                    "{twin}: no tests/golden/expected/{twin}.toml (cargo xtask golden --update writes it)"
                )),
                (false, Some(a), Some(b)) if a != b => wrong.push(format!(
                    "{twin}: plays {name}'s automation with {name}'s values, so it must render {name}'s bits ({a}), \
                     not {b}: binding a slot changed what the engine plays"
                )),
                _ => {}
            }
        }
        for name in profile.automation.keys() {
            if !twins.contains(name) {
                wrong.push(format!(
                    "[automation] {name}: only the slot twin of an excluded case belongs here (this test checks it)"
                ));
            }
        }
        assert!(twins.len() >= 20, "{} twins", twins.len());
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_profile_entry_that_names_no_case_or_gives_no_reason_is_refused() {
        let names = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        let mut profile = CliEqualProfile::default();
        profile
            .exclude
            .insert("a".to_owned(), "render seed 7".to_owned());
        profile.differs.insert(
            "b".to_owned(),
            "1 of 2 samples; under investigation".to_owned(),
        );
        assert_eq!(
            cli_equal_floor(&names, &profile),
            Ok(2),
            "the differing case is still rendered"
        );
        profile
            .exclude
            .insert("gone".to_owned(), "render seed 7".to_owned());
        assert!(
            cli_equal_floor(&names, &profile)
                .unwrap_err()
                .contains("gone")
        );
        profile.exclude.remove("gone");
        profile.differs.insert("c".to_owned(), " ".to_owned());
        assert!(
            cli_equal_floor(&names, &profile)
                .unwrap_err()
                .contains("no reason")
        );
        // The old shape, a list of cases to run, is refused outright.
        profile.differs.remove("c");
        profile.cases = Some(toml::Value::Array(Vec::new()));
        assert!(
            cli_equal_floor(&names, &profile)
                .unwrap_err()
                .contains("`cases`")
        );
    }

    #[test]
    fn rewrite_replaces_only_the_named_cases_hash() {
        let text = "# header\nsample_rate = 48000\n\n[[case]]\nname = \"a\"\nnotes = \"C4@0+1\"\nsha256 = \"old-a\"\n\n[[case]]\nname = \"b\"\nsha256 = \"old-b\"\n";
        let got = rewrite_hashes(
            text,
            &[("a".into(), "new-a".into()), ("b".into(), "new-b".into())],
        );
        assert!(got.contains("sha256 = \"new-a\""));
        assert!(got.contains("sha256 = \"new-b\""));
        assert!(!got.contains("old-"));
        assert!(got.starts_with("# header\n"));
        assert!(got.contains("notes = \"C4@0+1\""));
    }
}
