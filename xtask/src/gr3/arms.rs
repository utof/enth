//! **Owner: lane EVK.** Pre-declared by lane S0s (R3).
//!
//! `cargo xtask gr3-run`: the four arms over a set of `content/gr3/` (docs/r3.md, "GR3 and its hygiene"; docs/gr3.md
//! has the protocol). They share the intake, the start set, the free set, the workers and the seeds: **A**, R3a's
//! best configuration tuned on dev (the baseline must be the best search, not GR1's 1,500-render floor); **B**, model
//! plus search from the same budget; **C**, the model's proposals unrefined (a diagnostic); **D**, A given the true
//! template (it separates structure error from parameter error). B's clock includes intake, features and inference.
//!
//! This file is the thin driver: it reads the manifest, picks the targets, **checks the freeze** (the manifest against
//! `hashes.txt`; no unfilled amendable item in a test run; a clean tree for a test run, so its build is a commit),
//! writes the job (`enth.gr3-job/1`), builds `enth-datagen` under `flock -s` and runs `enth-datagen gr3 run`, which
//! does the work with the engine crates and appends to the runs file. **Tuning happens on dev only** (dev runs go to
//! a scratch file, never to `content/gr3/runs.jsonl`); **every test run is appended to `content/gr3/runs.jsonl`**, and
//! a test run is never repeated to pick a winner.
//!
//! Do not wrap `gr3-run` in `flock`: in wall-clock mode the tool takes the quiet lock exclusively per target, and a
//! shared lock held by its own parent would deadlock it.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use super::runs::{self, Set};
use super::s2b::{self, Planned, Reading, SeedRule, Tier};

const USAGE: &str = "usage: cargo xtask gr3-run --arm A|B|C|D [--split test|dev] [--set core|rest|available|full]
       [--ids ID,ID...] [--mode wall|renders] [--seconds 60] [--budget N] [--twin-of RUN_ID [--at MARK]]
       [--workers 8] [--bank PATH|none] [--bank-entries N] [--proposals FILE (dev only)] [--model FILE (dev only)]
       [--k 8] [--first-rung 50] [--eta 2] [--finalists 2] [--neighbours 16] [--min-spread 0.25]
       [--lambda 0] [--seed 1] [--score-seconds 3] [--marks M,M...] [--out PATH (dev only)] [--runs PATH]
       [--note TEXT] [--no-lock] [--dry-run] [--tool PATH]
       [--endpoint RENDERS --equivalent-seconds S --rate-source TEXT]   (a render run standing for a timed one)
       cargo xtask gr3-run --rate-probe   (the idle-rate probe: 8 dev targets, 60 s each under flock -x, ~10 min)
Defaults: test split, core set, wall-clock mode at 60 s, 8 workers, the bank `cargo xtask bank` writes,
create's own settings (docs/gr3.md lists the tuned defaults). Test runs append to content/gr3/runs.jsonl.
--model (arms B and C, dev): `enth-datagen gr3 proposals` writes the model's proposals for the job's targets first
(target/gr3/proposals/RUN_ID.json), then the arms run on them: the fast create eval (ml/README.md, section Fast loop).";

/// The options.
#[derive(Debug, Default)]
struct Opts {
    pairs: Vec<(String, String)>,
    flags: Vec<String>,
}

const FLAGS: [&str; 4] = ["--no-lock", "--dry-run", "--help", "--rate-probe"];

/// The idle-rate probe's targets (`--rate-probe`): eight dev targets across the levels, a two-note phrase and three
/// presets (a pad with reverb, a kick, a lead), so the probe sees short dry clips and long wet ones.
pub const PROBE_IDS: [&str; 8] = [
    "gen-d-l2-02",
    "gen-d-l3-03",
    "gen-d-l4-02",
    "gen-d-l5-03",
    "gen-d-l5-05",
    "hand-d-velvet-pad-a",
    "hand-d-thump-kick-a",
    "hand-d-solar-lead-a",
];

impl Opts {
    fn parse(args: &[String]) -> Result<Opts, String> {
        let mut o = Opts::default();
        let mut i = 0;
        while i < args.len() {
            let a = &args[i];
            if FLAGS.contains(&a.as_str()) {
                o.flags.push(a.clone());
                i += 1;
            } else if a.starts_with("--") {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| format!("{a} needs a value\n{USAGE}"))?;
                o.pairs.push((a.clone(), v.clone()));
                i += 2;
            } else {
                return Err(format!("unexpected argument {a}\n{USAGE}"));
            }
        }
        Ok(o)
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }

    fn num<T: std::str::FromStr>(&self, name: &str, default: T) -> Result<T, String> {
        match self.get(name) {
            None => Ok(default),
            Some(v) => v.parse().map_err(|_| format!("{name}: not a number: {v}")),
        }
    }

    fn check_known(&self) -> Result<(), String> {
        const KNOWN: [&str; 31] = [
            "--arm",
            "--split",
            "--set",
            "--ids",
            "--mode",
            "--seconds",
            "--budget",
            "--twin-of",
            "--at",
            "--workers",
            "--bank",
            "--bank-entries",
            "--proposals",
            "--model",
            "--k",
            "--first-rung",
            "--eta",
            "--finalists",
            "--neighbours",
            "--min-spread",
            "--lambda",
            "--seed",
            "--score-seconds",
            "--marks",
            "--out",
            "--runs",
            "--note",
            "--tool",
            "--endpoint",
            "--equivalent-seconds",
            "--rate-source",
        ];
        for (k, _) in &self.pairs {
            if !KNOWN.contains(&k.as_str()) {
                return Err(format!("unknown option {k}\n{USAGE}"));
            }
        }
        Ok(())
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join(".."))
}

fn target_dir(root: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    // Trim the end only: `status --porcelain` lines start with a status column that may be a space.
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
}

/// The refusal a test run meets on a dirty tree (both GR3's test split and S2b's sealed read): its build must be a
/// commit. A dry run only prints the selection.
fn refuse_dirty(test: bool, dirty: bool, dry_run: bool) -> Result<(), String> {
    if test && dirty && !dry_run {
        return Err(
            "a test run needs a clean tree (its build must be a commit): commit or stash first"
                .to_owned(),
        );
    }
    Ok(())
}

/// The build a run records: the commit, whether the tree differs from it (the runs file itself aside), the
/// toolchain.
fn build_info(root: &Path) -> (Value, bool) {
    let commit = git(root, &["rev-parse", "HEAD"]).unwrap_or_default();
    let status = git(root, &["status", "--porcelain"]).unwrap_or_default();
    let dirty: Vec<&str> = status
        .lines()
        .filter(|l| {
            !l.ends_with("content/gr3/runs.jsonl") && !l.ends_with("content/s2b-eval/runs.jsonl")
        })
        .collect();
    let rustc = Command::new("rustc")
        .arg("-V")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    (
        json!({
            "commit": commit,
            "dirty": !dirty.is_empty(),
            "dirty_files": dirty.iter().take(20).map(|l| l.get(3..).unwrap_or(l)).collect::<Vec<_>>(),
            "rustc": rustc,
            "profile": "release",
        }),
        !dirty.is_empty(),
    )
}

fn load1() -> Option<f64> {
    std::fs::read_to_string("/proc/loadavg")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn now_id() -> String {
    let out = Command::new("date")
        .args(["-u", "+%Y%m%dT%H%M%SZ"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    format!("{out}-{:04x}", nanos & 0xffff)
}

/// Per-target budgets of a twin: each target's renders at `at` (or at the cap) in run `of`.
fn twin_budgets(
    runs_path: &Path,
    of: &str,
    at: Option<f64>,
) -> Result<(Vec<(String, usize)>, Value), String> {
    let (runs, _) = runs::read_runs(runs_path)?;
    let header = runs
        .headers
        .iter()
        .find(|r| r.run_id == of)
        .ok_or_else(|| format!("no run {of} in {}", runs_path.display()))?;
    let lines = runs
        .targets
        .get(of)
        .ok_or_else(|| format!("run {of} has no target lines"))?;
    let mut out = Vec::new();
    for t in lines {
        let c = match at {
            Some(m) => t.at(m),
            None => t.at_cap(),
        }
        .ok_or_else(|| format!("run {of}, {}: no checkpoint at {at:?}", t.target.id))?;
        out.push((t.target.id.clone(), c.renders.max(1)));
    }
    Ok((out, header.raw.clone()))
}

/// `cargo xtask gr3-run`.
pub fn gr3_run(args: &[String]) -> Result<(), String> {
    if args
        .iter()
        .any(|a| a == "--s2b" || a == "--s2b-budgets" || a == "--resume")
    {
        return s2b_run(args);
    }
    let mut o = Opts::parse(args)?;
    if o.flag("--rate-probe") {
        // The idle-rate probe (docs/gr3.md): arm A, wall-clock 60 s under the exclusive lock, 8 workers, on
        // PROBE_IDS of dev, into a scratch file. Its renders at 60 s are the machine's idle rate.
        for (k, v) in [
            ("--arm", "A".to_owned()),
            ("--split", "dev".to_owned()),
            ("--ids", PROBE_IDS.join(",")),
            ("--mode", "wall".to_owned()),
            ("--seconds", "60".to_owned()),
            ("--workers", "8".to_owned()),
            ("--note", "idle-rate probe".to_owned()),
        ] {
            if o.get(k).is_none() {
                o.pairs.push((k.to_owned(), v));
            }
        }
        if o.get("--out").is_none() {
            let out = target_dir(&root()).join("gr3/rate-probe.jsonl");
            o.pairs
                .push(("--out".to_owned(), out.display().to_string()));
        }
    }
    if o.flag("--help") {
        println!("{USAGE}");
        return Ok(());
    }
    o.check_known()?;
    let root = root();
    let gr3 = runs::gr3_dir(&root);
    let tdir = target_dir(&root);

    let twin = match o.get("--twin-of") {
        Some(of) => {
            let runs_path = o
                .get("--runs")
                .map_or_else(|| gr3.join("runs.jsonl"), PathBuf::from);
            let at = o
                .get("--at")
                .map(str::parse::<f64>)
                .transpose()
                .map_err(|_| "--at: not a number")?;
            Some((of.to_owned(), twin_budgets(&runs_path, of, at)?))
        }
        None => None,
    };
    // A twin copies its run's arm, split, settings and bank unless told otherwise.
    let base = twin.as_ref().map(|(_, (_, h))| h.clone());
    let from_base = |key: &str| base.as_ref().and_then(|b| b.get(key)).cloned();

    let arm = o
        .get("--arm")
        .map(str::to_owned)
        .or_else(|| from_base("arm").and_then(|v| v.as_str().map(str::to_owned)))
        .ok_or_else(|| format!("--arm is required\n{USAGE}"))?;
    if !["A", "B", "C", "D"].contains(&arm.as_str()) {
        return Err(format!("--arm {arm}: one of A, B, C, D"));
    }
    let split = o
        .get("--split")
        .map(str::to_owned)
        .or_else(|| from_base("split").and_then(|v| v.as_str().map(str::to_owned)))
        .unwrap_or_else(|| "test".to_owned());
    if split != "test" && split != "dev" {
        return Err(format!("--split {split}: test or dev"));
    }
    let set = Set::parse(o.get("--set").unwrap_or("core"))?;
    let mode = if twin.is_some() {
        "renders".to_owned()
    } else {
        o.get("--mode").unwrap_or("wall").to_owned()
    };
    if mode != "wall" && mode != "renders" {
        return Err(format!("--mode {mode}: wall or renders"));
    }
    let test = split == "test";

    // ---- the hygiene of a test run ----
    if test {
        if o.get("--out").is_some() {
            return Err(
                "a test run always appends to content/gr3/runs.jsonl: --out is for dev runs"
                    .to_owned(),
            );
        }
        if o.get("--proposals").is_some() || o.get("--model").is_some() {
            return Err(
                "a proposals file is a dry run of arms B and C, never a GR3 result: use it on dev"
                    .to_owned(),
            );
        }
    }
    // --model: the proposals file is written by `enth-datagen gr3 proposals` before the arms run (lane FTL).
    let model = o.get("--model").map(PathBuf::from);
    if let Some(m) = &model {
        if o.get("--proposals").is_some() {
            return Err("--model writes the proposals file itself: drop --proposals".to_owned());
        }
        if arm != "B" && arm != "C" {
            return Err(format!(
                "--model is for arms B and C (arm {arm} uses no proposals)"
            ));
        }
        if !m.is_file() {
            return Err(format!("no model file at {}", m.display()));
        }
    }
    let synth_sha = runs::check_freeze(&gr3)?;
    let manifest = runs::read_manifest(&gr3.join("synth.toml"))?;
    let ids: Option<Vec<String>> = match (&twin, o.get("--ids")) {
        (Some((_, (b, _))), None) => Some(b.iter().map(|(id, _)| id.clone()).collect()),
        (_, Some(s)) => Some(s.split(',').map(|x| x.trim().to_owned()).collect()),
        (None, None) => None,
    };
    let picked = runs::select(&manifest, &split, set, ids.as_deref())?;
    let (build, dirty) = build_info(&root);
    refuse_dirty(test, dirty, o.flag("--dry-run"))?;

    // ---- settings ----
    let base_cfg = from_base("cfg").unwrap_or(Value::Null);
    let cfg_num = |opt: &str, key: &str, default: f64| -> Result<f64, String> {
        match o.get(opt) {
            Some(v) => v.parse().map_err(|_| format!("{opt}: not a number: {v}")),
            None => Ok(base_cfg.get(key).and_then(Value::as_f64).unwrap_or(default)),
        }
    };
    let cfg = json!({
        "k": cfg_num("--k", "k", 8.0)? as usize,
        "first_rung": cfg_num("--first-rung", "first_rung", 50.0)? as usize,
        "eta": cfg_num("--eta", "eta", 2.0)? as usize,
        "finalists": cfg_num("--finalists", "finalists", 2.0)? as usize,
        "neighbours": cfg_num("--neighbours", "neighbours", 16.0)? as usize,
        "min_spread": cfg_num("--min-spread", "min_spread", 0.25)?,
        "lambda": cfg_num("--lambda", "lambda", 0.0)? as usize,
        "seed": cfg_num("--seed", "seed", 1.0)? as u64,
        "score_s": cfg_num("--score-seconds", "score_s", 3.0)?,
    });
    let workers: usize = o.num(
        "--workers",
        from_base("workers")
            .and_then(|v| v.as_u64())
            .map_or(8, |v| v as usize),
    )?;
    let base_bank = from_base("bank");
    let bank: Option<PathBuf> = match o.get("--bank") {
        Some("none") => None,
        Some(p) => Some(PathBuf::from(p)),
        None => match &base_bank {
            Some(Value::Null) => None,
            Some(b) => b.get("path").and_then(Value::as_str).map(PathBuf::from),
            None => Some(tdir.join("bank/enth-bank-v1.bin")),
        },
    };
    if let Some(b) = &bank
        && !b.is_file()
    {
        return Err(format!(
            "no bank at {}: build it with `cargo xtask bank`, pass --bank PATH, or run without one (--bank none)",
            b.display()
        ));
    }
    let bank_entries: Option<usize> = match o.get("--bank-entries") {
        Some(v) => Some(
            v.parse()
                .map_err(|_| format!("--bank-entries: not a number: {v}"))?,
        ),
        None => base_bank
            .as_ref()
            .and_then(|b| b.get("entries"))
            .and_then(Value::as_u64)
            .map(|v| v as usize),
    };
    let seconds: f64 = o.num("--seconds", 60.0)?;
    let budget: Option<usize> = o
        .get("--budget")
        .map(str::parse)
        .transpose()
        .map_err(|_| "--budget: not a number")?;
    if mode == "renders" && budget.is_none() && twin.is_none() {
        return Err("render mode needs --budget N (or --twin-of RUN_ID)".to_owned());
    }
    let marks: Vec<f64> = match o.get("--marks") {
        Some(s) => s
            .split(',')
            .map(|x| {
                x.trim()
                    .parse()
                    .map_err(|_| format!("--marks: bad number {x}"))
            })
            .collect::<Result<_, _>>()?,
        None => Vec::new(),
    };
    // A render-capped run that stands for a wall-clock one records the assumption, so the conversion can be applied
    // (or replaced by a measured idle rate) later without running again.
    let equivalence = match o.get("--equivalent-seconds") {
        Some(sec) => {
            if mode != "renders" {
                return Err("--equivalent-seconds is for render mode".to_owned());
            }
            let sec: f64 = sec
                .parse()
                .map_err(|_| format!("--equivalent-seconds: not a number: {sec}"))?;
            let endpoint: usize = o.num("--endpoint", budget.unwrap_or(0))?;
            if endpoint == 0 || sec <= 0.0 {
                return Err(
                    "--equivalent-seconds needs a positive time and an --endpoint (renders)"
                        .to_owned(),
                );
            }
            let source = o.get("--rate-source").ok_or(
                "--equivalent-seconds needs --rate-source (where the assumed rate comes from)",
            )?;
            json!({
                "kind": "estimate",
                "seconds": sec,
                "renders": endpoint,
                "rate_renders_per_s": endpoint as f64 / sec,
                "source": source,
            })
        }
        None => Value::Null,
    };
    let out = if test {
        gr3.join("runs.jsonl")
    } else {
        o.get("--out")
            .map_or_else(|| tdir.join("gr3/dev-runs.jsonl"), PathBuf::from)
    };
    let set_name = if ids.is_some() {
        "ids"
    } else if test {
        set.name()
    } else {
        "dev"
    };
    let cap = if mode == "wall" {
        format!("wall{seconds}")
    } else if twin.is_some() {
        "twin".to_owned()
    } else {
        format!("renders{}", budget.unwrap_or(0))
    };
    let run_id = format!("{}-{arm}-{cap}-{split}-{set_name}", now_id());
    let twin_of = twin.as_ref().map(|(of, _)| of.clone());
    let proposals_out = model
        .as_ref()
        .map(|_| tdir.join(format!("gr3/proposals/{run_id}.json")));
    let proposals: Option<String> = proposals_out
        .as_ref()
        .map(|p| p.display().to_string())
        .or_else(|| o.get("--proposals").map(str::to_owned));
    let budgets: std::collections::BTreeMap<String, usize> = twin
        .map(|(_, (b, _))| b.into_iter().collect())
        .unwrap_or_default();

    let mut targets: Vec<Value> = Vec::new();
    for t in &picked {
        // A dev preset reads the bytes it was frozen with (content/gr3/check.py's rule); a test preset's copy is
        // checked by the tool, which refuses a moved one.
        let file = match (&t.file, &t.sha256) {
            (Some(f), Some(sha)) if !test && sha != "pending" => Some(s2b::frozen_dev_file(
                &root,
                &tdir,
                f,
                sha,
                manifest.frozen_at_commit.as_deref(),
            )?),
            (Some(f), _) => Some(root.join(f)),
            _ => None,
        };
        let mut v = s2b::gr3_job_target(t, file.as_deref(), &t.split);
        if let Some(b) = budgets.get(&t.id) {
            v["budget"] = json!(b);
        }
        targets.push(v);
    }
    let header = json!({
        "build": build,
        "set": {
            "file": "content/gr3/synth.toml",
            "set_version": manifest.set_version,
            "sha256": synth_sha,
            "set": set_name,
            "ids": ids,
        },
        "twin_of": twin_of,
        "command": std::iter::once("cargo xtask gr3-run".to_owned()).chain(args.iter().cloned()).collect::<Vec<_>>().join(" "),
        "note": o.get("--note"),
        "equivalence": equivalence,
        "load1_at_start": load1(),
    });
    let job = json!({
        "schema": "enth.gr3-job/1",
        "run_id": run_id,
        "out": out,
        "patches_out": tdir.join(format!("gr3/patches/{run_id}.jsonl")),
        "arm": arm,
        "mode": mode,
        "seconds": (mode == "wall").then_some(seconds),
        "budget": budget,
        "marks": marks,
        "workers": workers,
        "lock": (mode == "wall" && !o.flag("--no-lock")).then(|| PathBuf::from("/tmp/enth-quiet.lock")),
        "cfg": cfg,
        "bank": bank,
        "bank_entries": bank_entries,
        "proposals": proposals,
        "split": split,
        "header": header,
        "targets": targets,
    });
    let job_path = tdir.join(format!("gr3/jobs/{run_id}.json"));
    std::fs::create_dir_all(job_path.parent().unwrap_or(&tdir))
        .map_err(|e| format!("cannot create {}: {e}", tdir.display()))?;
    std::fs::write(
        &job_path,
        serde_json::to_string_pretty(&job).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("cannot write {}: {e}", job_path.display()))?;
    println!(
        "gr3-run: {run_id}: arm {arm}, {mode}, {} targets of {split}, {workers} workers, out {}",
        picked.len(),
        out.display()
    );
    println!("gr3-run: job {}", job_path.display());
    if let (Some(m), Some(p)) = (&model, &proposals_out) {
        println!(
            "gr3-run: proposals of {} -> {} (enth-datagen gr3 proposals)",
            m.display(),
            p.display()
        );
    }
    if o.flag("--dry-run") {
        for t in &picked {
            println!("  {}", t.id);
        }
        return Ok(());
    }

    // ---- build (shared lock), then run (the tool locks per target in wall mode) ----
    if let Some(tool) = o.get("--tool") {
        // A frozen tool binary (a long sweep keeps one build however the tree moves meanwhile).
        if let (Some(m), Some(p)) = (&model, &proposals_out) {
            run_proposals(Path::new(tool), &job_path, m, p, None)?;
        }
        return run_tool(Path::new(tool), &job_path, &out);
    }
    let status = Command::new("flock")
        .args(["-s", "/tmp/enth-quiet.lock"])
        .arg(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "build",
            "--quiet",
            "--release",
            "--package",
            "enth-datagen",
            "--bin",
            "enth-datagen",
        ])
        .status()
        .map_err(|e| format!("cannot run flock and cargo build: {e}"))?;
    if !status.success() {
        return Err("building enth-datagen failed (report above)".to_owned());
    }
    let bin = tdir.join("release/enth-datagen");
    if let (Some(m), Some(p)) = (&model, &proposals_out) {
        run_proposals(&bin, &job_path, m, p, None)?;
    }
    run_tool(&bin, &job_path, &out)
}

/// `enth-datagen gr3 proposals`: the model's proposals for the job's targets, before the arms run (`--model`).
fn run_proposals(
    bin: &Path,
    job_path: &Path,
    model: &Path,
    out: &Path,
    joint: Option<&str>,
) -> Result<(), String> {
    let side = out.with_extension("side.json");
    let mut cmd = Command::new(bin);
    cmd.args(["gr3", "proposals", "--job"])
        .arg(job_path)
        .arg("--model")
        .arg(model)
        .arg("--out")
        .arg(out)
        .arg("--side")
        .arg(&side);
    // Lane CRE: the joint decode an S2b arm names (`--joint`; lane JNT's `enth-datagen gr3 proposals --joint`).
    if let Some(j) = joint {
        cmd.args(["--joint", j]);
    }
    let status = cmd
        .status()
        .map_err(|e| format!("cannot run {}: {e}", bin.display()))?;
    if status.success() {
        Ok(())
    } else {
        Err("enth-datagen gr3 proposals: failed (report above)".to_owned())
    }
}

fn run_tool(bin: &Path, job_path: &Path, out: &Path) -> Result<(), String> {
    let status = Command::new(bin)
        .args(["gr3", "run", "--job"])
        .arg(job_path)
        .status()
        .map_err(|e| format!("cannot run {}: {e}", bin.display()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "enth-datagen gr3 run: failed (report above; whatever ran is recorded in {})",
            out.display()
        ))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// S2b (lane EVB): lane EVD's sets as selections
// ---------------------------------------------------------------------------------------------------------------

const S2B_USAGE: &str = "usage: cargo xtask gr3-run --s2b flash|look|q24|q48|test|tq24 --name ARM_NAME
       [--seeds ab|gate] [--reading ab|gate] [--sets SET,SET...] [--ids ID,ID...]
       [--arm A|B] [--model FILE] [--joint off|keep-rR-eE] [--objective METRIC_ID] [--templates NAME,NAME...]
       [--bank PATH|none] [--bank-entries N] [--bank-s2a PATH|none]
       [--workers 8] [--k 8] [--first-rung 50] [--eta 2] [--finalists 2] [--neighbours 16] [--min-spread 0.25]
       [--lambda 0] [--score-seconds 3] [--out-dir DIR (dev)] [--sealed-read (test tiers)] [--note TEXT] [--dry-run] [--tool PATH]
       cargo xtask gr3-run --s2b-budgets --from PATH[,PATH...] [--machine TEXT] [--source TEXT] [--out FILE] [--force]
       cargo xtask gr3-run --resume DIR [--tool PATH]
Every run is in render mode, one per set and seed (docs/s2b-eval.md). Sets: pairs, gr3-dev, bass, synth-gen, synth-ds2.
Dev runs go to --out-dir (default $CARGO_TARGET_DIR/gr3/s2b/ARM_NAME), one file per run; a test tier appends to
content/s2b-eval/runs.jsonl and needs --sealed-read and a clean tree. Arm B (with --model) is create with the
model's proposals (a layout-1 or layout-2 model file; --joint names the joint decode, off by default); the objective
defaults to the product's (logmel-pool85-robust-guard/1). --bank-s2a adds the S2a bank's neighbours (ENTHBANK format 2,
enth-bank-v2.bin; none by default). The quality tiers label create's settings quality, the others flash (lane CRE).";

/// The options of an S2b command.
fn s2b_opts(args: &[String]) -> Result<Opts, String> {
    const KNOWN: [&str; 32] = [
        "--s2b",
        "--joint",
        "--bank-s2a",
        "--name",
        "--seeds",
        "--reading",
        "--sets",
        "--ids",
        "--arm",
        "--model",
        "--objective",
        "--templates",
        "--bank",
        "--bank-entries",
        "--workers",
        "--k",
        "--first-rung",
        "--eta",
        "--finalists",
        "--neighbours",
        "--min-spread",
        "--lambda",
        "--score-seconds",
        "--out-dir",
        "--note",
        "--tool",
        "--from",
        "--machine",
        "--source",
        "--out",
        "--resume",
        "--budgets",
    ];
    const FLAGS2: [&str; 6] = [
        "--sealed-read",
        "--dry-run",
        "--force",
        "--help",
        "--s2b-budgets",
        "--no-lock",
    ];
    let mut o = Opts::default();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if FLAGS2.contains(&a.as_str()) {
            o.flags.push(a.clone());
            i += 1;
        } else if a.starts_with("--") {
            let v = args
                .get(i + 1)
                .ok_or_else(|| format!("{a} needs a value\n{S2B_USAGE}"))?;
            o.pairs.push((a.clone(), v.clone()));
            i += 2;
        } else {
            return Err(format!("unexpected argument {a}\n{S2B_USAGE}"));
        }
    }
    for (k, _) in &o.pairs {
        if !KNOWN.contains(&k.as_str()) {
            return Err(format!("unknown option {k}\n{S2B_USAGE}"));
        }
    }
    Ok(o)
}

/// The tool binary: `--tool`, or `enth-datagen` built under the shared lock (as `gr3-run` builds it).
fn s2b_tool(o: &Opts, tdir: &Path) -> Result<PathBuf, String> {
    if let Some(t) = o.get("--tool") {
        return Ok(PathBuf::from(t));
    }
    let status = Command::new("flock")
        .args(["-s", "/tmp/enth-quiet.lock"])
        .arg(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "build",
            "--quiet",
            "--release",
            "--package",
            "enth-datagen",
            "--bin",
            "enth-datagen",
        ])
        .status()
        .map_err(|e| format!("cannot run flock and cargo build: {e}"))?;
    if !status.success() {
        return Err("building enth-datagen failed (report above)".to_owned());
    }
    Ok(tdir.join("release/enth-datagen"))
}

/// The runs of a file that ended (a `run_end` line).
fn ended_runs(out: &Path) -> std::collections::BTreeSet<String> {
    std::fs::read_to_string(out)
        .map(|t| {
            t.lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .filter(|v| v.get("record").and_then(Value::as_str) == Some("run_end"))
                .filter_map(|v| v.get("run_id").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn s2b_run(args: &[String]) -> Result<(), String> {
    let o = s2b_opts(args)?;
    if o.flag("--help") {
        println!("{S2B_USAGE}");
        return Ok(());
    }
    let root = root();
    let tdir = target_dir(&root);
    let dir = s2b::s2b_dir(&root);
    if o.flag("--s2b-budgets") {
        return s2b_budgets(&o, &root, &dir);
    }
    if let Some(d) = o.get("--resume") {
        return s2b_resume(&o, &root, &tdir, Path::new(d));
    }
    let tier = Tier::parse(o.get("--s2b").ok_or(S2B_USAGE)?)?;
    let name = o
        .get("--name")
        .ok_or_else(|| {
            format!("--name ARM_NAME is required (the arm the report reads)\n{S2B_USAGE}")
        })?
        .to_owned();
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    {
        return Err(format!(
            "--name {name}: letters, digits, '-', '_' and '.' only"
        ));
    }
    let test = tier.is_test();
    // ---- the hygiene of a sealed read ----
    let (build, dirty) = build_info(&root);
    if test {
        if !o.flag("--sealed-read") {
            return Err(format!(
                "tier {} reads the sealed test half: it is read once, at T3 (docs/s2b-eval.md, \"The seal\"); pass \
                 --sealed-read to mean it",
                tier.name()
            ));
        }
        if o.get("--out-dir").is_some() {
            return Err("a test run always appends to content/s2b-eval/runs.jsonl: --out-dir is for dev runs".to_owned());
        }
        refuse_dirty(test, dirty, o.flag("--dry-run"))?;
    }
    let sets_sha = s2b::check_freeze(&dir)?;
    let gr3_sha = runs::check_freeze(&runs::gr3_dir(&root))?;
    let sets = s2b::read_sets(&dir.join("sets.toml"))?;
    let gr3 = runs::read_manifest(&runs::gr3_dir(&root).join("synth.toml"))?;
    let reading = Reading::parse(o.get("--reading").unwrap_or("ab"))?;
    let seeds = match o.get("--seeds").unwrap_or("ab") {
        "ab" => SeedRule::Ab,
        "gate" => SeedRule::Gate,
        x => return Err(format!("--seeds {x}: ab or gate")),
    };
    let budgets_path = dir.join("quality-budgets.toml");
    let budgets = if tier.is_quality() {
        Some(s2b::read_budgets(
            &o.get("--budgets")
                .map_or(budgets_path.clone(), PathBuf::from),
        )?)
    } else {
        None
    };
    let list = |k: &str| -> Option<Vec<String>> {
        o.get(k)
            .map(|s| s.split(',').map(|x| x.trim().to_owned()).collect())
    };
    let (only_sets, only_ids) = (list("--sets"), list("--ids"));
    let planned: Vec<Planned> = s2b::plan(
        &sets,
        tier,
        &s2b::PlanIn {
            root: &root,
            tdir: &tdir,
            gr3: &gr3,
            gr3_commit: gr3.frozen_at_commit.as_deref(),
            budgets: budgets.as_ref(),
            reading,
            seeds,
            only_sets: only_sets.as_deref(),
            only_ids: only_ids.as_deref(),
        },
    )?;
    // ---- the arm ----
    let model = o.get("--model").map(PathBuf::from);
    if let Some(m) = &model
        && !m.is_file()
    {
        return Err(format!("no model file at {}", m.display()));
    }
    let arm = o.get("--arm").map_or_else(
        || if model.is_some() { "B" } else { "A" }.to_owned(),
        str::to_owned,
    );
    match (arm.as_str(), &model) {
        ("A", None) | ("B", Some(_)) => {}
        ("A", Some(_)) => return Err("--model is for arm B".to_owned()),
        ("B", None) => {
            return Err(
                "arm B needs --model (the model whose proposals join create's starts)".to_owned(),
            );
        }
        (x, _) => {
            return Err(format!(
                "--arm {x}: an S2b arm is A (create) or B (create with a model)"
            ));
        }
    }
    let objective = o
        .get("--objective")
        .unwrap_or(s2b::PRODUCT_OBJECTIVE)
        .to_owned();
    let bank: Option<PathBuf> = match o.get("--bank") {
        Some("none") => None,
        Some(p) => Some(PathBuf::from(p)),
        None => Some(tdir.join("bank/enth-bank-v1.bin")),
    };
    if let Some(b) = &bank
        && !b.is_file()
    {
        return Err(format!(
            "no bank at {}: build it with `cargo xtask bank`, pass --bank PATH, or --bank none",
            b.display()
        ));
    }
    // Lane CRE: the S2a bank (none unless named) and the joint decode (arm B only).
    let bank_s2a: Option<PathBuf> = match o.get("--bank-s2a") {
        None | Some("none") => None,
        Some(p) => Some(PathBuf::from(p)),
    };
    if let Some(b) = &bank_s2a
        && !b.is_file()
    {
        return Err(format!(
            "no S2a bank at {}: build it with `cargo xtask bank --format 2`, or --bank-s2a none",
            b.display()
        ));
    }
    let joint = o.get("--joint").filter(|j| *j != "off");
    if joint.is_some() && model.is_none() {
        return Err("--joint is for arm B (it decodes a model's proposals)".to_owned());
    }
    let create_mode = if tier.is_quality() {
        "quality"
    } else {
        "flash"
    };
    let num = |k: &str, d: f64| -> Result<f64, String> {
        o.get(k).map_or(Ok(d), |v| {
            v.parse().map_err(|_| format!("{k}: not a number: {v}"))
        })
    };
    let cfg = |seed: u64| -> Result<Value, String> {
        Ok(json!({
            "k": num("--k", 8.0)? as usize,
            "first_rung": num("--first-rung", 50.0)? as usize,
            "eta": num("--eta", 2.0)? as usize,
            "finalists": num("--finalists", 2.0)? as usize,
            "neighbours": num("--neighbours", 16.0)? as usize,
            "min_spread": num("--min-spread", 0.25)?,
            "lambda": num("--lambda", 0.0)? as usize,
            "seed": seed,
            "score_s": num("--score-seconds", 3.0)?,
        }))
    };
    let workers = num("--workers", 8.0)? as usize;
    let templates: Option<Vec<String>> = list("--templates");
    let batch = format!("{}-{name}-{}", now_id(), tier.name());
    let (out_dir, jobs_dir) = if test {
        let d = tdir.join(format!("gr3/s2b-test/{batch}"));
        (d.clone(), d.join("jobs"))
    } else {
        let d = o
            .get("--out-dir")
            .map_or_else(|| tdir.join(format!("gr3/s2b/{name}")), PathBuf::from);
        (d.clone(), d.join("jobs"))
    };
    std::fs::create_dir_all(&jobs_dir)
        .map_err(|e| format!("cannot create {}: {e}", jobs_dir.display()))?;
    let mut jobs = Vec::new();
    for p in &planned {
        let run_id = format!("{batch}-{}-s{}", p.set, p.seed);
        let out = if test {
            dir.join("runs.jsonl")
        } else {
            out_dir.join(format!("{run_id}.jsonl"))
        };
        let proposals = model
            .as_ref()
            .map(|_| out_dir.join(format!("proposals/{run_id}.json")));
        let header = json!({
            "build": build,
            "arm_name": name,
            "tier": tier.name(),
            "set": p.set,
            "seed": p.seed,
            "reading": tier.is_quality().then(|| reading.name()),
            "sets": {"sets.toml": sets_sha, "synth.toml": gr3_sha, "set_version": sets.set_version},
            "budgets": budgets.as_ref().map(|b| json!({"file": "content/s2b-eval/quality-budgets.toml", "sha256": b.sha256})),
            "objective": objective,
            "model": model.as_ref().map(|m| json!({"file": m, "sha256": runs::sha256_file(m).ok()})),
            "joint": joint,
            "bank_s2a": bank_s2a.as_ref().map(|b| json!({"file": b, "sha256": runs::sha256_file(b).ok()})),
            "create_mode": create_mode,
            "batch": batch,
            "sealed_read": test,
            "command": std::iter::once("cargo xtask gr3-run".to_owned()).chain(args.iter().cloned()).collect::<Vec<_>>().join(" "),
            "note": o.get("--note"),
            "load1_at_start": load1(),
        });
        let job = json!({
            "schema": "enth.gr3-job/1",
            "run_id": run_id,
            "out": out,
            "patches_out": out_dir.join(format!("{run_id}.patches.jsonl")),
            "arm": arm,
            "mode": "renders",
            "budget": (!tier.is_quality()).then_some(s2b::FLASH_CAP as usize),
            "marks": if tier.is_quality() { Vec::new() } else { s2b::FLASH_MARKS.to_vec() },
            "workers": workers,
            "cfg": cfg(p.seed)?,
            "bank": bank,
            "bank_entries": o.get("--bank-entries").map(str::parse::<usize>).transpose().map_err(|_| "--bank-entries: not a number")?,
            "bank_s2a": bank_s2a,
            "create_mode": create_mode,
            "proposals": proposals,
            "templates": templates,
            "objective": objective,
            "split": p.split,
            "header": header,
            "targets": p.targets,
        });
        let path = jobs_dir.join(format!("{run_id}.json"));
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&job).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        println!(
            "gr3-run --s2b: {run_id}: {} targets of {} ({}), seed {}, arm {arm}, objective {objective}",
            p.ids.len(),
            p.set,
            p.split,
            p.seed
        );
        jobs.push((path, out, proposals));
    }
    println!(
        "gr3-run --s2b: batch {batch}: {} runs, {} target runs; jobs in {}",
        jobs.len(),
        planned.iter().map(|p| p.ids.len()).sum::<usize>(),
        jobs_dir.display()
    );
    if o.flag("--dry-run") {
        return Ok(());
    }
    let bin = s2b_tool(&o, &tdir)?;
    let mut failed = Vec::new();
    for (job, out, proposals) in &jobs {
        if let (Some(m), Some(p)) = (&model, proposals) {
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d)
                    .map_err(|e| format!("cannot create {}: {e}", d.display()))?;
            }
            run_proposals(&bin, job, m, p, joint)?;
        }
        if let Err(e) = run_tool(&bin, job, out) {
            eprintln!("gr3-run --s2b: {e}");
            failed.push(job.display().to_string());
        }
    }
    println!(
        "gr3-run --s2b: batch {batch} done; read it with: cargo xtask gr3-report --s2b --a {name}={}",
        if test {
            dir.join("runs.jsonl").display().to_string() + "#" + &name
        } else {
            out_dir.display().to_string()
        }
    );
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} run(s) recorded failed targets: {} (resume with --resume {})",
            failed.len(),
            failed.join(", "),
            out_dir.display()
        ))
    }
}

/// `--resume DIR`: every job under `DIR/jobs` whose run has no `run_end` line yet runs again, skipping the targets it
/// recorded. Only on the build that started it.
fn s2b_resume(o: &Opts, root: &Path, tdir: &Path, dir: &Path) -> Result<(), String> {
    let jobs_dir = if dir.join("jobs").is_dir() {
        dir.join("jobs")
    } else {
        dir.to_path_buf()
    };
    let mut jobs: Vec<PathBuf> = std::fs::read_dir(&jobs_dir)
        .map_err(|e| format!("cannot list {}: {e}", jobs_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    jobs.sort();
    let (build, dirty) = build_info(root);
    let commit = build
        .get("commit")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let mut todo = Vec::new();
    for path in jobs {
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let mut job: Value =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let run_id = job["run_id"].as_str().unwrap_or_default().to_owned();
        let out = PathBuf::from(job["out"].as_str().unwrap_or_default());
        if ended_runs(&out).contains(&run_id) {
            continue;
        }
        let was = job
            .pointer("/header/build/commit")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if was != commit {
            return Err(format!(
                "{run_id} was started at {was}, and HEAD is {commit}: a run resumes only on its own build"
            ));
        }
        if job["header"]["sealed_read"] == json!(true) && dirty {
            return Err("a test run resumes only on a clean tree".to_owned());
        }
        job["resume"] = json!(true);
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&job).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        todo.push((path, out, run_id));
    }
    if todo.is_empty() {
        println!(
            "gr3-run --resume: every run under {} has ended",
            jobs_dir.display()
        );
        return Ok(());
    }
    let bin = s2b_tool(o, tdir)?;
    let mut failed = 0;
    for (job, out, run_id) in &todo {
        println!("gr3-run --resume: {run_id}");
        if let Err(e) = run_tool(&bin, job, out) {
            eprintln!("gr3-run --resume: {e}");
            failed += 1;
        }
    }
    if failed > 0 {
        return Err(format!("{failed} resumed run(s) recorded failed targets"));
    }
    Ok(())
}

/// `--s2b-budgets`: `quality-budgets.toml` from the baseline's seed-1 flash records, once per set version.
fn s2b_budgets(o: &Opts, root: &Path, dir: &Path) -> Result<(), String> {
    let from = o
        .get("--from")
        .ok_or_else(|| format!("--s2b-budgets needs --from PATH[,PATH...]\n{S2B_USAGE}"))?;
    let mut files = Vec::new();
    for p in from.split(',') {
        files.extend(runs::runs_files(Path::new(p))?);
    }
    let (r, _) = runs::read_runs_files(&files)?;
    let mut lines = Vec::new();
    for h in &r.headers {
        for t in r.targets.get(&h.run_id).map_or(&[][..], Vec::as_slice) {
            lines.push((t, h.run_id.as_str()));
        }
    }
    let machines: std::collections::BTreeSet<String> = r
        .headers
        .iter()
        .map(|h| {
            format!(
                "{}, {} workers",
                h.raw
                    .pointer("/machine/cpu")
                    .and_then(Value::as_str)
                    .unwrap_or("?"),
                h.workers
            )
        })
        .collect();
    let machine = o.get("--machine").map_or_else(
        || machines.into_iter().collect::<Vec<_>>().join("; "),
        str::to_owned,
    );
    let source = o.get("--source").map_or_else(
        || {
            format!(
                "the baseline's seed-1 flash runs: {}",
                r.headers
                    .iter()
                    .map(|h| h.run_id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        },
        str::to_owned,
    );
    let sets = s2b::read_sets(&dir.join("sets.toml"))?;
    // The project's dates are local (MSK).
    let date = Command::new("date")
        .args(["+%Y-%m-%d"])
        .output()
        .ok()
        .map(|x| String::from_utf8_lossy(&x.stdout).trim().to_owned())
        .unwrap_or_default();
    let text = s2b::budgets_toml(&lines, &machine, &source, &date, sets.set_version)?;
    let out = o
        .get("--out")
        .map_or_else(|| dir.join("quality-budgets.toml"), PathBuf::from);
    if out.exists() && !o.flag("--force") {
        return Err(format!(
            "{} exists: the table is written once per set version and is an input after that (--force to replace a draft)",
            out.display()
        ));
    }
    std::fs::write(&out, &text).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    let b = s2b::read_budgets(&out)?;
    println!(
        "gr3-run --s2b-budgets: {} targets written to {} (SHA-256 {}); machine: {machine}",
        b.targets.len(),
        out.strip_prefix(root).unwrap_or(&out).display(),
        b.sha256
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    //! `--model` (lane FTL): refused where a proposals file is (a test run), with `--proposals`, for arms without
    //! proposals, and for a missing file; each refusal comes before any file of `content/gr3/` is read.
    use super::gr3_run;

    fn run(args: &[&str]) -> String {
        let v: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        gr3_run(&v).unwrap_err()
    }

    #[test]
    fn model_refusals() {
        assert!(run(&["--arm", "B", "--model", "m.bin"]).contains("never a GR3 result"));
        assert!(
            run(&[
                "--arm",
                "B",
                "--split",
                "dev",
                "--model",
                "m.bin",
                "--proposals",
                "p.json"
            ])
            .contains("drop --proposals")
        );
        assert!(
            run(&["--arm", "A", "--split", "dev", "--model", "m.bin"]).contains("arms B and C")
        );
        assert!(
            run(&[
                "--arm",
                "C",
                "--split",
                "dev",
                "--model",
                "/nonexistent/enth-model.bin"
            ])
            .contains("no model file")
        );
        assert!(run(&["--arm", "B", "--modle", "m.bin"]).contains("unknown option --modle"));
    }

    #[test]
    fn a_test_run_is_refused_on_a_dirty_tree_and_a_sealed_read_needs_its_flag() {
        use super::refuse_dirty;
        assert!(
            refuse_dirty(true, true, false)
                .unwrap_err()
                .contains("clean tree")
        );
        assert!(refuse_dirty(true, false, false).is_ok());
        assert!(refuse_dirty(false, true, false).is_ok());
        assert!(refuse_dirty(true, true, true).is_ok());
        // S2b: the test tiers need --sealed-read; a dev run's output is never content/s2b-eval/runs.jsonl.
        assert!(run(&["--s2b", "test", "--name", "x"]).contains("--sealed-read"));
        assert!(run(&["--s2b", "tq24", "--name", "x"]).contains("--sealed-read"));
        assert!(
            run(&[
                "--s2b",
                "test",
                "--name",
                "x",
                "--sealed-read",
                "--out-dir",
                "/tmp/x"
            ])
            .contains("--out-dir is for dev runs")
        );
        assert!(run(&["--s2b", "flash"]).contains("--name"));
        assert!(run(&["--s2b", "flush", "--name", "x"]).contains("one of flash"));
        assert!(run(&["--s2b", "flash", "--name", "x", "--modle", "m"]).contains("unknown option"));
    }

    /// Lane CRE: the S2a bank must exist when named, and `--joint` decodes a model's proposals (arm B only).
    #[test]
    fn s2b_bank_s2a_and_joint_refusals() {
        let base = [
            "--s2b",
            "flash",
            "--name",
            "x",
            "--bank",
            "none",
            "--dry-run",
        ];
        let with = |extra: &[&str]| -> String {
            let mut a: Vec<&str> = base.to_vec();
            a.extend_from_slice(extra);
            run(&a)
        };
        assert!(
            with(&["--bank-s2a", "/nonexistent/enth-bank-v2.bin"]).contains("no S2a bank"),
            "{}",
            with(&["--bank-s2a", "/nonexistent/enth-bank-v2.bin"])
        );
        assert!(with(&["--joint", "keep-r2-e4"]).contains("--joint is for arm B"));
    }
}
