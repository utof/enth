//! `cargo xtask cost [--write] [--from <file.jsonl>] [--save <file.jsonl>]`: the CPU budget table (lane SAF).
//!
//! Runs the gungraun bench `crates/enth-engine/benches/cost.rs` under callgrind (one case per module kind in a
//! standard setting and one per reference patch, all at 16 voices, 1 s at 48 kHz) with JSON output, and prints the
//! table of `docs/dsp/cost.md`: instructions per frame, each kind's own cost over the base patch, per frame and, for
//! the per-voice kinds, per voice-sample. `--write` replaces the table between the page's `cost-table` markers;
//! `--save` keeps the raw JSON lines and `--from` builds the table from such a file without running anything.
//!
//! Refuses (exit 1) when a catalogue kind has no case in the bench, and reports any case over its hard limit (the
//! bench's own budgets, measured + 10 %). Needs valgrind and a `gungraun-runner` of the pinned version, like
//! `cargo xtask bench` (`GUNGRAUN_RUNNER` names it when it is not on `PATH`). About 3.5 minutes on the dev laptop.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use enth_patch::ModuleKind;
use enth_patch::catalogue::Rate;
use serde_json::Value;

const USAGE: &str = "usage: cargo xtask cost [--write] [--from <file.jsonl>] [--save <file.jsonl>]";

/// The page the table lives in, relative to the workspace root.
const PAGE: &str = "docs/dsp/cost.md";
const BEGIN: &str = "<!-- cost-table:begin -->";
const END: &str = "<!-- cost-table:end -->";

/// Frames per case (1 s at 48 kHz) and voices per case (`benches/cost.rs`).
const FRAMES: f64 = 48_000.0;
const VOICES: f64 = 16.0;
/// G1's cap: 12,000 instructions per stereo frame (`benches/g1.rs`).
const G1_CAP_PER_FRAME: f64 = 12_000.0;

/// The base case every kind's own cost is measured against.
const BASE: &str = "base_16v";

/// The reference cases, in table order, with what each one is.
const REFERENCES: &[(&str, &str)] = &[
    (
        BASE,
        "Base: one saw, the default envelope at 100 % sustain (subtracted from every kind below)",
    ),
    (
        "init_16v",
        "Init (`content/presets/init.patch.json`): a plain subtractive voice, its effects off",
    ),
    (
        "g1_16v",
        "G1: two oscillators and noise into a resonant filter, LFOs, comp and reverb",
    ),
    (
        "heavy_16v",
        "Heavy: S2a's G2 growl (7-copy unison `wt`, `dist`, `ladder`, `formant`, `ott`, `chorus`, `delay`)",
    ),
    (
        "heavy_safety_16v",
        "Heavy plus a `safety` stage at its defaults (run last, after `master.level`)",
    ),
];

/// One case of the bench.
#[derive(Clone, Debug, PartialEq)]
struct Case {
    id: String,
    ir: u64,
    over_limit: bool,
}

pub fn cost(args: &[String]) -> Result<(), String> {
    let mut write = false;
    let mut from: Option<PathBuf> = None;
    let mut save: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--write" => write = true,
            "--from" => from = Some(it.next().ok_or(USAGE)?.into()),
            "--save" => save = Some(it.next().ok_or(USAGE)?.into()),
            _ => return Err(USAGE.to_owned()),
        }
    }
    let meta = super::metadata()?;
    let root = meta.workspace_root;
    let (jsonl, bench_ok) = match &from {
        Some(path) => (
            std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?,
            true,
        ),
        None => run_bench(&root)?,
    };
    if let Some(path) = &save {
        std::fs::write(path, &jsonl).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let cases = parse(&jsonl)?;
    let zero: Vec<&str> = cases
        .iter()
        .filter(|c| c.ir == 0)
        .map(|c| c.id.as_str())
        .collect();
    if !zero.is_empty() {
        return Err(format!(
            "callgrind counted 0 instructions for {}: valgrind read no symbols from the bench, so gungraun's toggle \
             never fired (crates/enth-engine/build.rs links the benches with GNU ld for this reason; check that it \
             still does, e.g. `valgrind -v <bench> | grep 'Reading syms'`)",
            zero.join(", ")
        ));
    }
    let missing: Vec<&str> = ModuleKind::ALL
        .iter()
        .map(|k| k.key())
        .filter(|key| !cases.iter().any(|c| c.id == *key))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "benches/cost.rs has no case for {}: add a `#[bench::<key>(args = (ModuleKind::<Kind>,), setup = kind)]` line",
            missing.join(", ")
        ));
    }
    let table = table(&cases, &commit(&root))?;
    println!("{table}");
    if write {
        write_page(&root.join(PAGE), &table)?;
        println!("cost: wrote the table into {PAGE}");
    }
    let over: Vec<&str> = cases
        .iter()
        .filter(|c| c.over_limit)
        .map(|c| c.id.as_str())
        .collect();
    if !over.is_empty() {
        return Err(format!(
            "over their hard limit in benches/cost.rs: {} (a deliberate change re-bases them: measured + 10 %)",
            over.join(", ")
        ));
    }
    if !bench_ok {
        return Err("the bench run failed (report above)".to_owned());
    }
    Ok(())
}

/// Run the bench with JSON on stdout (the runner's other output goes to stderr, shown as it comes).
fn run_bench(root: &Path) -> Result<(String, bool), String> {
    let want = super::bench::pinned_gungraun_version(root)?;
    super::bench::preflight(&want)?;
    let out = super::cargo()
        .current_dir(root)
        .args([
            "bench",
            "--locked",
            "--package",
            "enth-engine",
            "--bench",
            "cost",
            "--",
            "--output-format=json",
        ])
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo bench: {e}"))?;
    Ok((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.success(),
    ))
}

/// The cases of gungraun's JSON lines (one summary object per line).
fn parse(jsonl: &str) -> Result<Vec<Case>, String> {
    let mut cases = Vec::new();
    for (n, line) in jsonl.lines().enumerate() {
        let line = line.trim();
        if !line.starts_with('{') {
            continue;
        }
        let v: Value =
            serde_json::from_str(line).map_err(|e| format!("line {}: bad JSON: {e}", n + 1))?;
        let id = v["id"]
            .as_str()
            .ok_or_else(|| format!("line {}: no `id`", n + 1))?
            .to_owned();
        let total = &v["profiles"][0]["data"]["total"];
        let ir = total["metrics"]["Ir"]["values"]["new"]
            .as_u64()
            .ok_or_else(|| format!("line {}: no Ir count for {id}", n + 1))?;
        let over_limit = total["regressions"]
            .as_array()
            .is_some_and(|r| !r.is_empty());
        cases.push(Case { id, ir, over_limit });
    }
    if cases.is_empty() {
        return Err("no benchmark results in the output".to_owned());
    }
    Ok(cases)
}

fn commit(root: &Path) -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    match (
        git(&["rev-parse", "--short=12", "HEAD"]),
        git(&["status", "--porcelain"]),
    ) {
        (Some(r), Some(d)) if !d.is_empty() => format!("{r}+dirty"),
        (Some(r), _) => r,
        _ => "unknown".to_owned(),
    }
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The Markdown table (both parts), for `--write` and stdout.
fn table(cases: &[Case], commit: &str) -> Result<String, String> {
    let get = |id: &str| cases.iter().find(|c| c.id == id);
    let base = get(BASE).ok_or("no base_16v case")?.ir;
    let mut t = String::new();
    let flag = |c: &Case| {
        if c.over_limit {
            " **(over its limit)**"
        } else {
            ""
        }
    };
    let _ = writeln!(
        t,
        "Regenerated by `cargo xtask cost --write` at `{commit}`: callgrind instruction counts (gungraun), 16 voices \
         holding a chord, 1 s at 48 kHz in 512-frame blocks. Deterministic: the same build gives the same numbers on \
         any x86_64 Linux machine."
    );
    t.push('\n');
    t.push_str("| Reference patch | Instructions (1 s) | Per frame | Share of G1's cap (12,000 per frame) |\n");
    t.push_str("| --- | --- | --- | --- |\n");
    for (id, what) in REFERENCES {
        let Some(c) = get(id) else { continue };
        let per_frame = c.ir as f64 / FRAMES;
        let _ = writeln!(
            t,
            "| `{id}`: {what}{} | {} | {:.0} | {:.0} % |",
            flag(c),
            thousands(c.ir),
            per_frame,
            100.0 * per_frame / G1_CAP_PER_FRAME
        );
    }
    t.push('\n');
    t.push_str(
        "| Kind | Section | Rate | Instructions (1 s) | Own cost per frame | Own cost per voice-sample |\n",
    );
    t.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for kind in ModuleKind::ALL {
        let key = kind.key();
        let c = get(key).ok_or_else(|| format!("no case for {key}"))?;
        let own = c.ir as f64 - base as f64;
        let rate = kind.rate(&kind.defaults());
        let per_voice = match rate {
            Rate::Voice => format!("{:.1}", own / FRAMES / VOICES),
            Rate::Global => "(global)".to_owned(),
        };
        let hidden = if kind.is_hidden() { " (hidden)" } else { "" };
        let _ = writeln!(
            t,
            "| `{key}`{hidden}{} | `{}` | {} | {} | {:.1} | {per_voice} |",
            flag(c),
            kind.section().key(),
            match rate {
                Rate::Voice => "voice",
                Rate::Global => "global",
            },
            thousands(c.ir),
            own / FRAMES,
        );
    }
    Ok(t)
}

fn write_page(path: &Path, table: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (Some(a), Some(b)) = (text.find(BEGIN), text.find(END)) else {
        return Err(format!(
            "{}: no `{BEGIN}` … `{END}` markers",
            path.display()
        ));
    };
    if b < a {
        return Err(format!(
            "{}: the markers are in the wrong order",
            path.display()
        ));
    }
    let new = format!(
        "{}{BEGIN}\n\n{}\n{}",
        &text[..a],
        table.trim_end(),
        &text[b..]
    );
    std::fs::write(path, new).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, ir: u64, regressions: &str) -> String {
        format!(
            r#"{{"id":"{id}","function_name":"f","profiles":[{{"data":{{"total":{{"metrics":{{"Ir":{{"values":{{"new":{ir}}}}}}},"regressions":[{regressions}]}}}}}}]}}"#
        )
    }

    #[test]
    fn parses_gungraun_json_lines() {
        let text = format!(
            "{}\nnoise on stdout\n{}\n",
            line("base_16v", 1_000, ""),
            line("osc", 2_500, r#"{"Hard":{}}"#)
        );
        let cases = parse(&text).unwrap();
        assert_eq!(
            cases,
            [
                Case {
                    id: "base_16v".into(),
                    ir: 1_000,
                    over_limit: false
                },
                Case {
                    id: "osc".into(),
                    ir: 2_500,
                    over_limit: true
                }
            ]
        );
        assert!(parse("").is_err());
    }

    #[test]
    fn the_table_has_a_row_per_kind_and_per_reference() {
        let mut cases = vec![Case {
            id: BASE.into(),
            ir: 48_000_000,
            over_limit: false,
        }];
        for k in ModuleKind::ALL {
            cases.push(Case {
                id: k.key().into(),
                ir: 48_000_000 + 48_000 * 16,
                over_limit: false,
            });
        }
        let t = table(&cases, "abc").unwrap();
        assert!(t.contains("| `base_16v`: Base"), "{t}");
        assert!(t.contains("| 1000 | 8 % |"), "{t}");
        assert!(
            t.contains("| `svf` | `voice_fx` | voice | 48,768,000 | 16.0 | 1.0 |"),
            "{t}"
        );
        assert!(
            t.contains("| `reverb` | `fx` | global | 48,768,000 | 16.0 | (global) |"),
            "{t}"
        );
        assert_eq!(t.matches("\n| `").count(), 1 + ModuleKind::ALL.len());
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(999), "999");
    }

    #[test]
    fn writes_between_the_markers() {
        let dir = std::env::temp_dir().join(format!("enth-cost-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let page = dir.join("cost.md");
        std::fs::write(&page, format!("# T\n\n{BEGIN}\nold\n{END}\n\nafter\n")).unwrap();
        write_page(&page, "| new |\n").unwrap();
        let text = std::fs::read_to_string(&page).unwrap();
        assert_eq!(text, format!("# T\n\n{BEGIN}\n\n| new |\n{END}\n\nafter\n"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
