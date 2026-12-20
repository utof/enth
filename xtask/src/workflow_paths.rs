//! Part of `cargo xtask check-layers` (lane GTW, row 10 of the 2026-12-20 workflow report): the workflows that run
//! only for some crates list, in their `paths:` filters, exactly the directories of the crates they build and run and
//! of everything those build on (their dependency cone), so the lists cannot drift from the crate graph. A crate that
//! joins the cone (a new dependency) and is missing from the list would let a change slip past the workflow; a crate
//! outside it would start the workflow for nothing (budget.yml ran on every `crates/**` change while it measures
//! enth-engine: 4 of 6 merges on 2026-12-19/20 paid 11 to 20 runner-minutes for nothing).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The checked workflows and the crates whose cone each one's `paths:` must list: the crates it builds and runs (every
/// `-p`/`--package` in the file must be one of them) and `xtask`, whose commands drive it. Other path entries (the root
/// manifest, the lock file, the toolchain, the workflow itself) are free.
pub const CONES: &[(&str, &[&str])] = &[
    // `cargo xtask bench`: enth-engine's gungraun benches.
    ("budget.yml", &["enth-engine", "xtask"]),
    // `cargo xtask golden` (enth-golden's binary) and the `cargo test -p` lines of every leg.
    (
        "golden.yml",
        &[
            "enth-golden",
            "enth-dsp",
            "enth-music",
            "enth-analysis",
            "enth-challenge",
            "enth-solver",
            "xtask",
        ],
    ),
];

/// A workspace member as the check sees it.
pub struct Crate {
    pub name: String,
    /// Directory relative to the workspace root, with `/` separators.
    pub dir: String,
    /// The workspace members it depends on, with the dependency kind (`None` normal, `dev`, `build`).
    pub deps: Vec<(String, Option<String>)>,
}

/// The errors of every checked workflow under `<root>/.github/workflows/`.
pub fn check(root: &Path, crates: &[Crate]) -> Vec<String> {
    let mut errors = Vec::new();
    for (file, roots) in CONES {
        let path = root.join(".github/workflows").join(file);
        match std::fs::read_to_string(&path) {
            Ok(text) => errors.extend(check_one(file, &text, roots, crates)),
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    errors
}

/// The errors of one workflow's text.
fn check_one(file: &str, text: &str, roots: &[&str], crates: &[Crate]) -> Vec<String> {
    let mut errors = Vec::new();
    for name in packages(text) {
        if !roots.contains(&name.as_str()) {
            errors.push(format!(
                "{file} builds or runs -p {name}, which is not among its cone's crates in xtask/src/workflow_paths.rs \
                 (CONES): add it there and its cone's directories to the file's paths"
            ));
        }
    }
    let cone = cone(roots, crates);
    let entries = path_entries(text);
    let covered = |c: &Crate, entry: &str| {
        entry.strip_suffix("**").is_some_and(|prefix| {
            prefix.ends_with('/') && format!("{}/", c.dir).starts_with(prefix)
        })
    };
    for c in crates.iter().filter(|c| cone.contains(c.name.as_str())) {
        if !entries.iter().any(|e| covered(c, e)) {
            errors.push(format!(
                "{file}: paths do not list \"{}/**\", though {} is in the dependency cone of {}",
                c.dir,
                c.name,
                roots.join(", ")
            ));
        }
    }
    for entry in &entries {
        let outside: Vec<&str> = crates
            .iter()
            .filter(|c| !cone.contains(c.name.as_str()) && covered(c, entry))
            .map(|c| c.name.as_str())
            .collect();
        if !outside.is_empty() {
            errors.push(format!(
                "{file}: paths entry \"{entry}\" covers {}, outside the dependency cone of {}",
                outside.join(", "),
                roots.join(", ")
            ));
        }
    }
    errors
}

/// `roots`, their dependencies of every kind and, below those, every normal and build dependency, transitively.
fn cone<'a>(roots: &[&'a str], crates: &'a [Crate]) -> BTreeSet<&'a str> {
    let by_name: BTreeMap<&str, &Crate> = crates.iter().map(|c| (c.name.as_str(), c)).collect();
    let mut cone: BTreeSet<&str> = BTreeSet::new();
    let mut queue: Vec<&str> = Vec::new();
    for root in roots {
        if let Some(c) = by_name.get(root) {
            cone.insert(c.name.as_str());
            // A root's dev-dependencies are built for its tests and benches.
            queue.extend(c.deps.iter().map(|(d, _)| d.as_str()));
        }
    }
    while let Some(name) = queue.pop() {
        if let Some(c) = by_name.get(name)
            && cone.insert(c.name.as_str())
        {
            queue.extend(
                c.deps
                    .iter()
                    .filter(|(_, kind)| kind.as_deref() != Some("dev"))
                    .map(|(d, _)| d.as_str()),
            );
        }
    }
    cone
}

/// The list entries of the file's `on:` block (its `paths:` filters), unquoted, comments dropped.
fn path_entries(text: &str) -> Vec<String> {
    let mut entries = Vec::new();
    let mut in_on = false;
    for line in text.lines() {
        if line.starts_with("on:") {
            in_on = true;
            continue;
        }
        let starts_top_level = line
            .chars()
            .next()
            .is_some_and(|c| !c.is_whitespace() && c != '#');
        if in_on && starts_top_level {
            break;
        }
        if !in_on {
            continue;
        }
        let body = line.split(" #").next().unwrap_or("").trim();
        if let Some(item) = body.strip_prefix("- ") {
            let item = item.trim().trim_matches('"').trim_matches('\'');
            if !item.is_empty() {
                entries.push(item.to_owned());
            }
        }
    }
    entries
}

/// Every package the file names with `-p` or `--package`, outside comments.
fn packages(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for line in text.lines() {
        let code = line.split('#').next().unwrap_or("");
        let mut words = code.split_whitespace();
        while let Some(word) = words.next() {
            if (word == "-p" || word == "--package")
                && let Some(name) = words.next()
            {
                names.insert(
                    name.trim_matches(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
                        .to_owned(),
                );
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn krate(name: &str, dir: &str, deps: &[(&str, Option<&str>)]) -> Crate {
        Crate {
            name: name.to_owned(),
            dir: dir.to_owned(),
            deps: deps
                .iter()
                .map(|(d, k)| ((*d).to_owned(), k.map(str::to_owned)))
                .collect(),
        }
    }

    fn crates() -> Vec<Crate> {
        vec![
            krate("dsp", "crates/dsp", &[]),
            krate("params", "crates/params", &[]),
            krate(
                "engine",
                "crates/engine",
                &[("dsp", None), ("params", None), ("helper", Some("dev"))],
            ),
            krate("helper", "crates/helper", &[("ui", Some("dev"))]),
            krate("ui", "crates/ui", &[("engine", None)]),
            krate("golden", "tests/golden", &[("engine", None)]),
            krate("xtask", "xtask", &[("params", None)]),
        ]
    }

    const WORKFLOW: &str = r#"name: budget

on:
  # a comment
  push:
    branches: [main]
    paths:  # a docs-only push runs nothing
      - "crates/dsp/**"
      - "crates/params/**"
      - "crates/engine/**"
      - "crates/helper/**"   # the engine's dev-dependency
      - "xtask/**"
      - "Cargo.toml"
  workflow_dispatch:

jobs:
  b:
    steps:
      - run: cargo bench --locked -p engine   # not -p ui
"#;

    #[test]
    fn the_cone_takes_the_roots_dev_dependencies_and_no_deeper_ones() {
        let crates = crates();
        let got: Vec<&str> = cone(&["engine", "xtask"], &crates).into_iter().collect();
        assert_eq!(got, ["dsp", "engine", "helper", "params", "xtask"]);
    }

    #[test]
    fn a_list_that_is_the_cone_passes() {
        assert_eq!(
            check_one("budget.yml", WORKFLOW, &["engine", "xtask"], &crates()),
            Vec::<String>::new()
        );
        assert_eq!(
            path_entries(WORKFLOW),
            [
                "crates/dsp/**",
                "crates/params/**",
                "crates/engine/**",
                "crates/helper/**",
                "xtask/**",
                "Cargo.toml"
            ]
        );
        assert_eq!(
            packages(WORKFLOW).into_iter().collect::<Vec<_>>(),
            ["engine"]
        );
    }

    #[test]
    fn a_missing_cone_crate_a_wide_entry_and_an_unlisted_package_fail() {
        let crates = crates();
        let missing = WORKFLOW.replace("      - \"crates/params/**\"\n", "");
        let errors = check_one("budget.yml", &missing, &["engine", "xtask"], &crates);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("\"crates/params/**\""), "{errors:?}");

        let wide = WORKFLOW.replace("\"crates/dsp/**\"", "\"crates/**\"");
        let errors = check_one("budget.yml", &wide, &["engine", "xtask"], &crates);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("\"crates/**\" covers ui"), "{errors:?}");

        let more = WORKFLOW.replace("-p engine", "-p engine -p ui");
        let errors = check_one("budget.yml", &more, &["engine", "xtask"], &crates);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("-p ui"), "{errors:?}");
    }
}
