//! The starters' plugin checks play the starters that ship (lane TST, F4 of the 2026-12-15 test review).
//!
//! `cargo xtask host-render` plays each `content/starters/checks/cases/<name>.toml` through the plugin and requires
//! the hash in `checks/expected/<name>.toml`, the hash of `enth render` of the starter on `checks/<name>.perf.json`
//! (written by `content/starters/tools/make_checks.py`). Each case carries the starter's patch inline, as a copy: no
//! test read both the copy and `content/starters/<name>.patch.json`, so a starter edited without running the script
//! left "each starter plays bit for bit in the plugin as in `enth render`" true of a patch nobody ships.
//!
//! This test reads the files, it pins nothing: every starter has a check, every check's inline patch is its starter
//! file exactly (`canon::identical`, the engine stamp included), and the engine's render of the check case gives the
//! check's expected hash, so the case's events are the performance the hash was made of. A starter changed without
//! `make_checks.py` fails here, in `cargo test -p enth-golden` (a change under `content/` selects every crate in the
//! lane gate), not only in a `host-render` run.

use std::path::{Path, PathBuf};

use enth_golden::patch::patch_from_file;
use enth_golden::{Case, Measured, Source, root};
use enth_patch::canon;

fn starters() -> PathBuf {
    root().join("../../content/starters")
}

/// The `<name>` of every `<dir>/<name><suffix>`, sorted.
fn names(dir: &Path, suffix: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            name.strip_suffix(suffix).map(str::to_owned)
        })
        .collect();
    names.sort();
    names
}

#[test]
#[cfg_attr(
    target_family = "wasm",
    ignore = "reads content/starters, outside the WASI sandbox's preopened directory"
)]
fn every_starter_has_a_plugin_check_of_the_patch_that_ships() {
    let dir = starters();
    let checks = dir.join("checks");
    let shipped = names(&dir, ".patch.json");
    let cases = names(&checks.join("cases"), ".toml");
    assert!(shipped.len() >= 7, "{shipped:?}");
    assert_eq!(
        cases, shipped,
        "every starter has a plugin check and every check is a starter: run content/starters/tools/make_checks.py"
    );
    let mut wrong = Vec::new();
    for name in &shipped {
        let file = dir.join(format!("{name}.patch.json"));
        let text = std::fs::read_to_string(&file).unwrap();
        let starter = enth_patch::file::load(&text)
            .unwrap_or_else(|e| panic!("{}: {e}", file.display()))
            .patch;
        let case_file = checks.join(format!("cases/{name}.toml"));
        let case: Case = toml::from_str(&std::fs::read_to_string(&case_file).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", case_file.display()));
        let Source::Patch { patch, .. } = &case.source else {
            panic!("{}: not a patch case", case_file.display());
        };
        let copy = patch_from_file(patch).unwrap_or_else(|e| panic!("{name}: {e}"));
        if !canon::identical(&copy, &starter) {
            wrong.push(format!(
                "{name}: the check's inline patch is not content/starters/{name}.patch.json"
            ));
            continue;
        }
        // The case's events render, in the engine, to the hash the plugin is held to.
        let expected_file = checks.join(format!("expected/{name}.toml"));
        let expected: toml::Value =
            toml::from_str(&std::fs::read_to_string(&expected_file).unwrap()).unwrap();
        let rendered = case
            .source
            .render(case.sample_rate, case.frames())
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let got = Measured::new(case.sample_rate, &rendered);
        if Some(got.hash.as_str()) != expected["hash"].as_str() {
            wrong.push(format!(
                "{name}: the engine renders the check case to {}, but checks/expected/{name}.toml says {}",
                got.hash, expected["hash"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{}\nAfter changing a starter, run content/starters/tools/make_checks.py (it rewrites the check case, its \
         performance and the expected hash from `enth render`).",
        wrong.join("\n")
    );
}
