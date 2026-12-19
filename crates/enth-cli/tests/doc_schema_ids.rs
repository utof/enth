//! Schema ids in the docs (lane DOC, 2026-12-15): every `enth.<name>/<version>` that a doc page names must be one the
//! code has, so a doc cannot drift to an id or a version that does not exist.
//!
//! - A name `enth schema` lists (the CLI's registry, `enth_cli::schema::ENTRIES`) must carry the version the binary
//!   prints. An older version is allowed only where a page tells history on purpose: those mentions are listed in
//!   `HISTORICAL`, by file.
//! - Any other id (a plugin's state, a lesson pack, a Lua script's exchange file, an xtask report, a dataset shard)
//!   must appear, as written, somewhere in the code or data the repository ships (Rust, Lua, Python, shell, TOML and
//!   JSON files outside `target/`, `vendor/` and `_local/`).
//!
//! The pages read: every `.md` under `docs/` and `content/`, the CLI's guide (`crates/enth-cli/src/guide/`), and
//! `AGENTS.md`. It reads files only, with the standard library, in well under a second.
#![allow(
    clippy::disallowed_methods,
    reason = "the test reads the repository's pages and code"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Older versions of registry names that pages name on purpose, as history (file relative to the repo root, id).
const HISTORICAL: &[(&str, &str)] = &[
    // `step --no-wav` arrived within `/2` and stayed in `/3`; an old record of `rpp audition` is still read.
    ("docs/agent-cli.md", "enth.step/2"),
    ("docs/agent-cli.md", "enth.rpp-audition/2"),
    // Lane FXA: "enth: write automation" refuses a plan of version 1 (no base, no time), and the page says so.
    ("docs/agent-cli.md", "enth.rpp-automation/1"),
    // The December 14 entry records what the CLI printed then.
    ("docs/agent-feedback-backlog.md", "enth.audition/1"),
    ("docs/agent-feedback-backlog.md", "enth.step/2"),
    // Lane GFD's note of December 15 names the versions its change made (lane FXJ moved them on the same day).
    ("docs/recreation-wishlist.md", "enth.phrase-judge/3"),
    // Phase 0's probe and P1a's hint design quote the outputs of their time.
    ("docs/spikes/agent-probe.md", "enth.check/1"),
    ("docs/spikes/agent-probe.md", "enth.step/1"),
    ("docs/dsp/hints.md", "enth.check/1"),
];

/// Folders never read.
const SKIP_DIRS: &[&str] = &[
    "target",
    "vendor",
    "_local",
    ".git",
    "node_modules",
    "__pycache__",
];

/// Extensions of the files whose ids count as "the code has it".
const CODE_EXTENSIONS: &[&str] = &["rs", "lua", "py", "sh", "toml", "json", "jsonl"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root")
}

fn walk(dir: &Path, keep: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !SKIP_DIRS.contains(&name.as_ref()) {
                walk(&path, keep, out);
            }
        } else if keep(&path) {
            out.push(path);
        }
    }
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| extensions.contains(&e))
}

/// Every `enth.<name>/<digits>` in `text`, with its 1-based line, as (line, id, name, version).
fn ids(text: &str) -> Vec<(usize, String, String, u32)> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let bytes = line.as_bytes();
        let mut from = 0;
        while let Some(at) = line[from..].find("enth.") {
            let start = from + at;
            from = start + 5;
            if start > 0 {
                let before = bytes[start - 1];
                if before.is_ascii_alphanumeric() || before == b'_' || before == b'-' {
                    continue;
                }
            }
            let rest = &line[start + 5..];
            let name_len = rest
                .bytes()
                .take_while(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
                .count();
            if name_len == 0 || !rest[name_len..].starts_with('/') {
                continue;
            }
            let digits = &rest[name_len + 1..];
            let digits_len = digits.bytes().take_while(u8::is_ascii_digit).count();
            if digits_len == 0 {
                continue;
            }
            let name = &rest[..name_len];
            let Ok(version) = digits[..digits_len].parse::<u32>() else {
                continue;
            };
            found.push((
                index + 1,
                format!("enth.{name}/{version}"),
                name.to_owned(),
                version,
            ));
        }
    }
    found
}

#[test]
fn every_schema_id_a_doc_names_is_one_the_code_has() {
    let root = root();

    let mut pages = Vec::new();
    let is_md = |p: &Path| has_extension(p, &["md"]);
    walk(&root.join("docs"), &is_md, &mut pages);
    walk(&root.join("content"), &is_md, &mut pages);
    walk(&root.join("crates/enth-cli/src/guide"), &is_md, &mut pages);
    pages.push(root.join("AGENTS.md"));
    pages.sort();
    assert!(
        pages.len() > 100,
        "found only {} pages: is the root right?",
        pages.len()
    );

    let mut code = Vec::new();
    let is_code = |p: &Path| has_extension(p, CODE_EXTENSIONS);
    for dir in [
        "crates", "xtask", "scripts", "ml", "tools", "tests", "content",
    ] {
        walk(&root.join(dir), &is_code, &mut code);
    }
    let mut known = BTreeSet::new();
    for file in &code {
        if let Ok(text) = fs::read_to_string(file) {
            known.extend(ids(&text).into_iter().map(|(_, id, _, _)| id));
        }
    }

    let registry: BTreeMap<&str, &str> = enth_cli::schema::ENTRIES
        .iter()
        .map(|e| (e.id.split('/').next().unwrap_or(e.id), e.id))
        .collect();
    let historical: BTreeSet<(&str, &str)> = HISTORICAL.iter().copied().collect();

    let mut problems = Vec::new();
    let mut named = 0;
    let mut used_historical = BTreeSet::new();
    for page in &pages {
        let rel = page
            .strip_prefix(&root)
            .unwrap_or(page)
            .to_string_lossy()
            .replace('\\', "/");
        let text = fs::read_to_string(page).expect("a readable page");
        for (line, id, name, _) in ids(&text) {
            named += 1;
            let full = format!("enth.{name}");
            if let Some(current) = registry.get(full.as_str()) {
                if id == *current {
                    continue;
                }
                if historical.contains(&(rel.as_str(), id.as_str())) {
                    used_historical.insert((rel.clone(), id.clone()));
                    continue;
                }
                problems.push(format!(
                    "{rel}:{line}: {id}, but `enth schema` has {current} (an old mention on purpose goes in HISTORICAL)"
                ));
            } else if !known.contains(&id) {
                problems.push(format!(
                    "{rel}:{line}: {id} is not in `enth schema` and appears nowhere in the code or data"
                ));
            }
        }
    }
    assert!(named > 200, "found only {named} ids in the docs");
    for (file, id) in HISTORICAL {
        assert!(
            used_historical.contains(&((*file).to_owned(), (*id).to_owned())),
            "HISTORICAL lists {file} {id}, which the page no longer names: remove the entry"
        );
    }
    assert!(
        problems.is_empty(),
        "{} schema id(s) in the docs do not match the code:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

#[test]
fn the_scanner_reads_ids_and_nothing_else() {
    let found = ids(
        "a `enth.check/2` and enth.rpp-audition/3; not xenth.check/1, enth-asset-a1, enth.check/x\n\
                     enth.plugin-state/99",
    );
    let ids: Vec<(usize, &str)> = found
        .iter()
        .map(|(l, id, _, _)| (*l, id.as_str()))
        .collect();
    assert_eq!(
        ids,
        [
            (1, "enth.check/2"),
            (1, "enth.rpp-audition/3"),
            (2, "enth.plugin-state/99")
        ]
    );
}
