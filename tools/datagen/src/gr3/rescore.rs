//! **Owner: lane EVB** (S2b). The families of a run that was recorded without them.
//!
//! ```text
//! enth-datagen gr3 rescore --job JOB.json --runs RUNS.jsonl --patches PATCHES.jsonl [--out FAMILIES.jsonl] [--workers N]
//! ```
//!
//! A run recorded before the kit measured the families (lane BAS's `base0`, built at `fb2ce13`) keeps its checkpoint
//! patches in the sidecar (`patches_out`). This command reads them back, moves each by the target's recorded
//! `register_shift` and scores it again exactly as [`score_checkpoint`] does inside a run, then appends one line per
//! target, `record = "families"`, that `cargo xtask gr3-report` merges into the run's checkpoints by run id, target
//! and mark. Nothing is rerun through create and the records themselves are never rewritten.
//!
//! **The check:** every patch must hash to the checkpoint's recorded `patch_sha256`, and its `sound/1` score now must
//! be the recorded one, bit for bit. A line says `"checked": "same"` only when both hold for every checkpoint;
//! otherwise its notes say which differed. Each checkpoint also carries the score this build gives it (`score`), so a
//! report reads both arms of an A/B with one scorer: `sound/1` depends on the mask rules (its JND scale, the
//! nuisance parameters and the module pairing), and lane MSK's rules for the S2a kinds moved it on targets with S2a
//! modules between `base0`'s build and F1b.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use serde::Serialize;
use serde_json::Value;

use super::arm::score_checkpoint;
use super::job::{Job, TargetJob};
use super::machine::now_utc;
use super::record::SCHEMA;
use super::target::{Families, Gr3Target, ScoreOut, family_ids, patch_sha256};

const USAGE: &str = "usage: enth-datagen gr3 rescore --job JOB.json --runs RUNS.jsonl --patches PATCHES.jsonl [--out FAMILIES.jsonl] [--workers N]";

fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// One rescored checkpoint.
#[derive(Debug, Serialize)]
struct CheckpointFamilies {
    mark: f64,
    patch_sha256: String,
    families: Option<Families>,
    /// The score this build gives the patch (moved by the register shift), as a run records it.
    score: Option<ScoreOut>,
}

/// One target's line.
#[derive(Debug, Serialize)]
struct FamiliesLine {
    schema: &'static str,
    record: &'static str,
    run_id: String,
    date: String,
    target: String,
    /// The families' ids, in record order.
    ids: Vec<&'static str>,
    /// `same` when every patch hashed to its record and scored its recorded `sound/1`; `differs` otherwise.
    checked: &'static str,
    checkpoints: Vec<CheckpointFamilies>,
    notes: Vec<String>,
}

/// A recorded target line, as far as the rescore reads it.
struct Recorded {
    shift: i32,
    /// (mark, patch SHA-256, recorded `sound/1` %).
    checkpoints: Vec<(f64, String, Option<f64>)>,
}

fn read_lines(path: &Path) -> Result<Vec<Value>, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    text.lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
        .map(|(i, l)| {
            serde_json::from_str(l)
                .map_err(|e| format!("{}:{}: not JSON: {e}", path.display(), i + 1))
        })
        .collect()
}

/// The run's target lines in `runs`, by target id.
fn recorded(runs: &[Value], run_id: &str) -> BTreeMap<String, Recorded> {
    let mut out = BTreeMap::new();
    for v in runs {
        if v.get("record").and_then(Value::as_str) != Some("target")
            || v.get("run_id").and_then(Value::as_str) != Some(run_id)
        {
            continue;
        }
        let Some(id) = v.pointer("/target/id").and_then(Value::as_str) else {
            continue;
        };
        let shift = v.get("register_shift").and_then(Value::as_i64).unwrap_or(0) as i32;
        let checkpoints = v
            .get("checkpoints")
            .and_then(Value::as_array)
            .map(|cs| {
                cs.iter()
                    .map(|c| {
                        (
                            c.get("mark").and_then(Value::as_f64).unwrap_or(f64::NAN),
                            c.get("patch_sha256")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned(),
                            c.pointer("/score/percent").and_then(Value::as_f64),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.insert(id.to_owned(), Recorded { shift, checkpoints });
    }
    out
}

/// The run's checkpoint patches in the sidecar, by target id: (mark, the patch's JSON).
fn sidecar(patches: &[Value], run_id: &str) -> BTreeMap<String, Vec<(f64, Value)>> {
    let mut out = BTreeMap::new();
    for v in patches {
        if v.get("run_id").and_then(Value::as_str) != Some(run_id) {
            continue;
        }
        let Some(id) = v.get("target").and_then(Value::as_str) else {
            continue;
        };
        let cps = v
            .get("checkpoints")
            .and_then(Value::as_array)
            .map(|cs| {
                cs.iter()
                    .filter_map(|c| {
                        let pair = c.as_array()?;
                        Some((pair.first()?.as_f64()?, pair.get(1)?.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.insert(id.to_owned(), cps);
    }
    out
}

/// Rescore one target.
fn one(
    run_id: &str,
    t: &TargetJob,
    rec: &Recorded,
    patches: &[(f64, Value)],
) -> Result<FamiliesLine, String> {
    let target = Gr3Target::build(t)?;
    let scorer = target.scorer()?;
    let mut notes = Vec::new();
    let mut same = true;
    let mut cache: BTreeMap<String, (Option<ScoreOut>, Option<Families>)> = BTreeMap::new();
    let mut out = Vec::new();
    for (mark, sha, percent) in &rec.checkpoints {
        if sha.is_empty() {
            // No candidate yet at this mark: nothing to score, as in the run.
            out.push(CheckpointFamilies {
                mark: *mark,
                patch_sha256: String::new(),
                families: None,
                score: None,
            });
            continue;
        }
        let (now, fam) = if let Some(c) = cache.get(sha) {
            c.clone()
        } else {
            let json = patches
                .iter()
                .find(|(m, _)| m == mark)
                .map(|(_, p)| p.clone())
                .ok_or_else(|| format!("{}: no patch at mark {mark} in the sidecar", t.id))?;
            let patch = enth_patch::file::load_value(json)
                .map_err(|e| format!("{}: the patch at {mark} does not load: {e}", t.id))?
                .patch;
            let got = patch_sha256(&patch);
            if &got != sha {
                same = false;
                notes.push(format!(
                    "mark {mark}: the sidecar's patch hashes to {got}, the record says {sha}"
                ));
            }
            let (score, _, fam) =
                score_checkpoint(Some(&scorer), &patch, rec.shift, *mark, &mut notes);
            let c = (score, fam);
            cache.insert(sha.clone(), c.clone());
            c
        };
        if now.map(|s| s.percent) != *percent {
            same = false;
            notes.push(format!(
                "mark {mark}: sound/1 {:?} now, {percent:?} in the record",
                now.map(|s| s.percent)
            ));
        }
        out.push(CheckpointFamilies {
            mark: *mark,
            patch_sha256: sha.clone(),
            families: fam,
            score: now,
        });
    }
    Ok(FamiliesLine {
        schema: SCHEMA,
        record: "families",
        run_id: run_id.to_owned(),
        date: now_utc(),
        target: t.id.clone(),
        ids: family_ids(),
        checked: if same { "same" } else { "differs" },
        checkpoints: out,
        notes,
    })
}

/// `gr3 rescore`.
pub fn run(args: &[String]) -> Result<(), String> {
    let job_path = arg(args, "--job").ok_or(USAGE)?;
    let runs_path = PathBuf::from(arg(args, "--runs").ok_or(USAGE)?);
    let patches_path = PathBuf::from(arg(args, "--patches").ok_or(USAGE)?);
    let workers: usize = arg(args, "--workers")
        .map(str::parse)
        .transpose()
        .map_err(|_| "--workers: not a number")?
        .unwrap_or(1);
    let text =
        fs::read_to_string(job_path).map_err(|e| format!("cannot read the job {job_path}: {e}"))?;
    let job: Job = serde_json::from_str(&text).map_err(|e| format!("the job {job_path}: {e}"))?;
    let runs = read_lines(&runs_path)?;
    let patches = read_lines(&patches_path)?;
    let rec = recorded(&runs, &job.run_id);
    let side = sidecar(&patches, &job.run_id);
    let todo: Vec<&TargetJob> = job
        .targets
        .iter()
        .filter(|t| rec.contains_key(&t.id))
        .collect();
    eprintln!(
        "gr3 rescore: run {}: {} of {} targets recorded, {} in the sidecar, {workers} workers",
        job.run_id,
        todo.len(),
        job.targets.len(),
        side.len()
    );
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(workers.max(1))
        .build()
        .map_err(|e| format!("cannot start {workers} threads: {e}"))?;
    let empty = Vec::new();
    let lines: Vec<Result<FamiliesLine, String>> = pool.install(|| {
        todo.par_iter()
            .map(|t| {
                one(
                    &job.run_id,
                    t,
                    &rec[&t.id],
                    side.get(&t.id).unwrap_or(&empty),
                )
            })
            .collect()
    });
    let mut failed = 0usize;
    let mut differs = 0usize;
    for (t, line) in todo.iter().zip(lines) {
        match line {
            Ok(l) => {
                differs += usize::from(l.checked != "same");
                match arg(args, "--out") {
                    Some(out) => super::append(Path::new(out), &l)?,
                    None => println!("{}", serde_json::to_string(&l).map_err(|e| e.to_string())?),
                }
            }
            Err(e) => {
                eprintln!("gr3 rescore: {}: {e}", t.id);
                failed += 1;
            }
        }
    }
    eprintln!(
        "gr3 rescore: run {} done: {} targets, {differs} not the same as recorded, {failed} failed",
        job.run_id,
        todo.len() - failed
    );
    if failed > 0 {
        return Err(format!("{failed} target(s) failed"));
    }
    Ok(())
}
