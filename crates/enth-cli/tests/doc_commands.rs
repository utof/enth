//! The command table of `docs/agent-cli.md` ("## Commands") and the CLI name the same commands (lane FIX, 2026-12-15,
//! lane DOC's decision 7: DOC compared them by hand and found four rows wrong).
//!
//! - The CLI's commands are what `enth --help` lists, and for a command with subcommands what `enth <command> --help`
//!   lists (`rpp list`, `perf from-midi`, …).
//! - The table's are the `enth …` spans in each row's first cell: `enth rpp list\|export\|apply …`,
//!   `enth phrase judge <patch> \| rank <patch>… \| refine …`, one span per form (`enth ear list` / `enth ear start …`).
//! - A row whose purpose holds the marker `*Not built` names commands that do not exist yet: they are left out of the
//!   comparison, and must really be unknown to the CLI (a marker cannot outlive the command being built).
#![allow(
    clippy::disallowed_methods,
    reason = "the test reads the page it checks"
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::run;

/// The marker of a row naming commands that are not built.
const NOT_BUILT: &str = "*Not built";

/// The commands a `--help` lists under "Commands:".
fn listed(args: &[&str]) -> Vec<String> {
    let o = run(args);
    assert_eq!(o.code, 0, "{args:?}: {}", o.stdout);
    let text = format!("{}{}", o.stdout, o.stderr);
    text.lines()
        .skip_while(|l| l.trim() != "Commands:")
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

/// The CLI: each command, with its subcommands (empty for a command without).
fn cli() -> BTreeMap<String, BTreeSet<String>> {
    listed(&["--help"])
        .into_iter()
        .map(|c| {
            let help = run(&[c.as_str(), "--help"]);
            let subs = if format!("{}{}", help.stdout, help.stderr)
                .lines()
                .any(|l| l.trim() == "Commands:")
            {
                listed(&[c.as_str(), "--help"]).into_iter().collect()
            } else {
                BTreeSet::new()
            };
            (c, subs)
        })
        .collect()
}

/// The backticked spans of a cell.
fn spans(cell: &str) -> Vec<&str> {
    cell.split('`').skip(1).step_by(2).collect()
}

/// The table's rows: their first cell's `enth …` spans, and whether the row carries the marker.
fn rows(page: &str) -> Vec<(Vec<String>, bool)> {
    page.lines()
        .skip_while(|l| l.trim() != "## Commands")
        .skip(1)
        .skip_while(|l| !l.starts_with('|'))
        .take_while(|l| l.starts_with('|'))
        .skip(2) // the header and its rule
        .map(|l| {
            // The first cell ends at the first `|` that is not escaped as `\|`.
            let body = &l[1..];
            let mut end = body.len();
            let bytes = body.as_bytes();
            for (i, b) in bytes.iter().enumerate() {
                if *b == b'|' && (i == 0 || bytes[i - 1] != b'\\') {
                    end = i;
                    break;
                }
            }
            let first = &body[..end];
            let forms = spans(first)
                .into_iter()
                .filter(|s| s.starts_with("enth "))
                .map(str::to_owned)
                .collect();
            (forms, body[end..].contains(NOT_BUILT))
        })
        .collect()
}

/// A plain command word.
fn word(w: &str) -> bool {
    w.starts_with(|c: char| c.is_ascii_lowercase())
        && w.chars().all(|c| c.is_ascii_lowercase() || c == '-')
}

/// The command and the subcommands a form names: the words before its first flag or option bracket, one after
/// `enth <command>` and one after each `\|` (`rpp list\|export`, `phrase judge <patch> \| rank <patch>…`).
fn named(form: &str, cli: &BTreeMap<String, BTreeSet<String>>) -> (String, Vec<String>) {
    let rest = &form["enth ".len()..];
    let cmd = rest.split_whitespace().next().unwrap_or("").to_owned();
    if cli.get(&cmd).is_none_or(BTreeSet::is_empty) {
        return (cmd, Vec::new());
    }
    let after = rest[cmd.len()..].trim_start();
    let head = after
        .find(['[', '('])
        .into_iter()
        .chain(after.find(" --"))
        .chain(after.starts_with("--").then_some(0))
        .min()
        .map_or(after, |i| &after[..i]);
    let subs = head
        .split("\\|")
        .filter_map(|part| part.split_whitespace().next())
        .filter(|w| word(w))
        .map(str::to_owned)
        .collect();
    (cmd, subs)
}

#[test]
fn the_command_table_names_the_commands_the_cli_has() {
    let page = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/agent-cli.md"
    ))
    .unwrap();
    let cli = cli();
    assert!(cli.len() > 20 && cli["rpp"].contains("check"), "{cli:?}");
    let table = rows(&page);
    assert!(table.len() > 20, "the table was not found: {table:?}");
    let mut documented: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut problems = Vec::new();
    for (forms, not_built) in &table {
        if forms.is_empty() {
            problems.push("a row names no `enth …` command in its first cell".to_owned());
        }
        for form in forms {
            let (cmd, subs) = named(form, &cli);
            if *not_built {
                if cli.contains_key(&cmd) {
                    problems.push(format!(
                        "`{form}` is marked {NOT_BUILT:?}, but `enth {cmd}` exists: describe it"
                    ));
                }
                continue;
            }
            if cli.get(&cmd).is_some_and(|s| !s.is_empty()) && subs.is_empty() {
                problems.push(format!("`{form}` names none of `enth {cmd}`'s subcommands"));
            }
            documented.entry(cmd).or_default().extend(subs);
        }
    }
    for (cmd, subs) in &cli {
        match documented.get(cmd) {
            None => problems.push(format!("`enth {cmd}` has no row in the command table")),
            Some(doc) => {
                for s in subs.difference(doc) {
                    problems.push(format!(
                        "`enth {cmd} {s}` is in no row of the command table"
                    ));
                }
                for s in doc.difference(subs) {
                    problems.push(format!(
                        "the table names `enth {cmd} {s}`, which the CLI does not have (or mark the row {NOT_BUILT:?})"
                    ));
                }
            }
        }
    }
    for cmd in documented.keys() {
        if !cli.contains_key(cmd) {
            problems.push(format!(
                "the table names `enth {cmd}`, which the CLI does not have (or mark the row {NOT_BUILT:?})"
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "docs/agent-cli.md's command table and the CLI differ:\n{}",
        problems.join("\n")
    );
}

/// The reader itself, on a small table: the forms, the marker, and subcommands between arguments.
#[test]
fn the_reader_finds_forms_subcommands_and_the_marker() {
    let page = "## Commands\n\n| Command | Purpose |\n| --- | --- |\n\
        | `enth rpp list\\|export <P> [--x a\\|b]` / `enth rpp check <A>` | x \\| y |\n\
        | `enth phrase judge <p> \\| rank <p>… \\| refine <p> --spec S [--bounds penalty\\|constraints]` | z |\n\
        | `enth perf from-midi <F> [--mpe off\\|lower]` | m |\n\
        | `enth random --seed 7` | r *Not built (checked).* |\n\nafter\n";
    let r = rows(page);
    assert_eq!(r.len(), 4, "{r:?}");
    assert!(!r[0].1 && r[3].1);
    let cli: BTreeMap<String, BTreeSet<String>> = [
        ("rpp", &["list", "export", "check"][..]),
        ("phrase", &["judge", "rank", "refine"][..]),
        ("perf", &["from-midi"][..]),
    ]
    .into_iter()
    .map(|(c, s)| (c.to_owned(), s.iter().map(|x| (*x).to_owned()).collect()))
    .collect();
    assert_eq!(
        named(&r[0].0[0], &cli),
        (
            "rpp".to_owned(),
            vec!["list".to_owned(), "export".to_owned()]
        )
    );
    assert_eq!(named(&r[0].0[1], &cli).1, ["check"]);
    assert_eq!(named(&r[1].0[0], &cli).1, ["judge", "rank", "refine"]);
    assert_eq!(named(&r[2].0[0], &cli).1, ["from-midi"]);
    assert_eq!(named(&r[3].0[0], &cli), ("random".to_owned(), Vec::new()));
}
