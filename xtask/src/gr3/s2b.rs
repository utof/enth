//! **Owner: lane EVB** (S2b). Lane EVD's evaluation sets (`content/s2b-eval/`, docs/s2b-eval.md) as selections of
//! the GR3 kit: the sets file read leniently, its freeze checked, the tiers of the design turned into runs (one run
//! per set and seed, every run in render mode), the quality budgets written once and read back, and each target's
//! strata for the report.
//!
//! | Tier | Targets | Seeds | Budget and marks |
//! | --- | --- | --- | --- |
//! | `flash` | every tune and dev target: `pairs`, GR3 dev, `bass` dev, `synth-gen` dev, `synth-ds2` dev once filled | `[seeds]` (`ab`, or `gate` with `--seeds gate`) | 4,000; 250, 500, 1,000, 2,000, 4,000 |
//! | `look` | the quick look: `pairs`, `bass` dev, and `[flash] look` (`look_interim` until the ds2 half exists) | as `flash` | as `flash` |
//! | `q24`, `q48` | the quality cores (`q24_interim`, `q48_interim` until the ds2 half exists) | 1 | each target's `Q_t` from `quality-budgets.toml` at the reading (`ab`, 10 minutes, or `gate`, 15); flash's marks, then 8,000 … 128,000 and both `Q_t` |
//! | `test` | the sealed test half in flash (`bass` test, `synth-gen` test, `synth-ds2` test) | `gate` | as `flash` |
//! | `tq24` | the test core at the gate reading | 1 | as `q24` |
//!
//! The test tiers are refused until the ds2 half is filled (a test run never includes an unfilled item), and without
//! `--sealed-read` and a clean tree; they append to `content/s2b-eval/runs.jsonl`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde_json::{Value, json};

use super::runs::{self, Manifest, ManifestTarget, PerfToml, TargetLine, sha256_file};

/// The sets file's schema.
pub const SETS_SCHEMA: &str = "enth.s2b-eval-sets/1";
/// The budgets file's schema.
pub const BUDGETS_SCHEMA: &str = "enth.s2b-quality-budgets/1";
/// Flash's marks (renders); the last is the cap.
pub const FLASH_MARKS: [f64; 5] = [250.0, 500.0, 1000.0, 2000.0, 4000.0];
/// Flash's cap.
pub const FLASH_CAP: f64 = 4000.0;
/// Quality's marks after flash's (renders); the last is the cap.
pub const QUALITY_MARKS: [f64; 5] = [8000.0, 16000.0, 32000.0, 64000.0, 128_000.0];
/// Quality's cap (renders).
pub const QUALITY_CAP: u64 = 128_000;
/// The CPU budget of the 10-minute reading (an A/B), CPU-seconds.
pub const B_AB: f64 = 4000.0;
/// The CPU budget of the 15-minute reading (a gate), CPU-seconds.
pub const B_GATE: f64 = 6000.0;
/// The objective `enth create` and the plugin minimise today (lane CRO's guard): what an S2b run searches with unless
/// told otherwise, since both arms of an A/B run create's product configuration. Checked by the tool, which knows the
/// ids; xtask stays light.
pub const PRODUCT_OBJECTIVE: &str = "logmel-pool85-robust-guard/1";

/// The repository's `content/s2b-eval`.
pub fn s2b_dir(root: &Path) -> PathBuf {
    root.join("content/s2b-eval")
}

/// A target of `sets.toml`, as far as the kit reads it.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct S2bTarget {
    /// The id.
    pub id: String,
    /// `pairs`, `bass`, `synth-gen`, `synth-ds2`.
    pub set: String,
    /// `tune`, `dev` or `test`.
    pub split: String,
    /// `generator` or `preset`.
    pub kind: String,
    /// Generator level.
    #[serde(default)]
    pub level: Option<u8>,
    /// Generator code.
    #[serde(default)]
    pub code: Option<String>,
    /// Generator fingerprint.
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// Generator phrase.
    #[serde(default)]
    pub phrase: Option<u16>,
    /// A patch file, relative to the repository.
    #[serde(default)]
    pub file: Option<String>,
    /// Its SHA-256.
    #[serde(default)]
    pub sha256: Option<String>,
    /// A preset's performance.
    #[serde(default)]
    pub perf: Option<PerfToml>,
    /// `pairs`: `sketch`, `anchor` or `hold-out`.
    #[serde(default)]
    pub group: Option<String>,
    /// `bass`: the family.
    #[serde(default)]
    pub family: Option<String>,
    /// `bass`: the base recipe (a wet and a dry render share it).
    #[serde(default)]
    pub base: Option<String>,
    /// `bass`: `dry`, `dist`, `ott` or `dist+ott`.
    #[serde(default)]
    pub treatment: Option<String>,
    /// `synth-ds2`: the register class.
    #[serde(default)]
    pub register: Option<String>,
}

/// `[seeds]`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Seeds {
    /// Every A/B.
    #[serde(default)]
    pub ab: BTreeMap<String, Vec<u64>>,
    /// F-obj and T3.
    #[serde(default)]
    pub gate: BTreeMap<String, Vec<u64>>,
}

/// `[pairs]`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PairsSection {
    /// The pairs that are also GR3 dev targets (`hand-d-<id>` there): counted once.
    #[serde(default)]
    pub overlap_with_gr3_dev: Vec<String>,
}

/// `[ds2]`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Ds2Section {
    /// `pending` until the amendment fills the half.
    #[serde(default)]
    pub status: String,
}

/// `[quality]`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct QualitySection {
    /// Q24.
    #[serde(default)]
    pub q24: Vec<String>,
    /// Q48.
    #[serde(default)]
    pub q48: Vec<String>,
    /// Q24 until the ds2 half exists.
    #[serde(default)]
    pub q24_interim: Vec<String>,
    /// Q48 until the ds2 half exists.
    #[serde(default)]
    pub q48_interim: Vec<String>,
    /// The test core.
    #[serde(default)]
    pub tq24: Vec<String>,
}

/// `[flash]`.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct FlashSection {
    /// The quick look's synthetic ids.
    #[serde(default)]
    pub look: Vec<String>,
    /// The same until the ds2 half exists.
    #[serde(default)]
    pub look_interim: Vec<String>,
}

/// `sets.toml`, as far as the kit reads it.
#[derive(Clone, Debug, Deserialize)]
pub struct S2bSets {
    /// [`SETS_SCHEMA`].
    pub schema: String,
    /// The set version.
    pub set_version: u32,
    /// The seeds.
    #[serde(default)]
    pub seeds: Seeds,
    /// `[pairs]`.
    #[serde(default)]
    pub pairs: PairsSection,
    /// `[ds2]`.
    #[serde(default)]
    pub ds2: Ds2Section,
    /// `[quality]`.
    #[serde(default)]
    pub quality: QualitySection,
    /// `[flash]`.
    #[serde(default)]
    pub flash: FlashSection,
    /// The targets.
    #[serde(rename = "target")]
    pub targets: Vec<S2bTarget>,
}

impl S2bSets {
    /// Whether the ds2 half is filled (the amendment).
    pub fn ds2_filled(&self) -> bool {
        self.ds2.status != "pending" && self.targets.iter().any(|t| t.set == "synth-ds2")
    }

    /// The target `id`.
    pub fn get(&self, id: &str) -> Option<&S2bTarget> {
        self.targets.iter().find(|t| t.id == id)
    }
}

/// Read `sets.toml`.
pub fn read_sets(path: &Path) -> Result<S2bSets, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let s: S2bSets = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if s.schema != SETS_SCHEMA {
        return Err(format!(
            "{}: schema {}, not {SETS_SCHEMA} (this kit is older than the sets)",
            path.display(),
            s.schema
        ));
    }
    Ok(s)
}

/// Check every line of a `hashes.txt` (`sha256sum -c` format, paths relative to `dir`); returns how many files it
/// pins. The freeze of both GR3's and the S2b sets.
pub fn check_hashes(dir: &Path) -> Result<usize, String> {
    let path = dir.join("hashes.txt");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut bad = Vec::new();
    let mut n = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let (want, name) = line
            .split_once("  ")
            .ok_or_else(|| format!("{}: a line is not `HASH  FILE`: {line}", path.display()))?;
        n += 1;
        match sha256_file(&dir.join(name.trim())) {
            Ok(got) if got == want.trim() => {}
            Ok(_) => bad.push(format!("{} changed", name.trim())),
            Err(_) => bad.push(format!("{} is missing", name.trim())),
        }
    }
    if bad.is_empty() {
        Ok(n)
    } else {
        Err(format!(
            "{}: the freeze is broken: {} (restore the files; a moved target needs a new set version)",
            path.display(),
            bad.join(", ")
        ))
    }
}

/// The S2b sets' freeze: every file `hashes.txt` pins holds, and the sets file reads. Returns `sets.toml`'s SHA-256.
pub fn check_freeze(dir: &Path) -> Result<String, String> {
    check_hashes(dir)?;
    sha256_file(&dir.join("sets.toml"))
}

/// The bytes a GR3 **dev** preset target was frozen with: its file when it still has the listed SHA-256, otherwise its
/// byte copy in `content/gr3/dev-presets/` (same file name, checked against the listed SHA-256; lane VAL, 2026-12-15),
/// and only for a target with neither, `git show <frozen_at_commit>:<file>` written once under `<tdir>/gr3/frozen/`
/// (content/gr3/check.py's rule: "dev runs use the frozen bytes"). The copies make the frozen bytes independent of
/// the history: a shallow clone (CI's checkout) has no `frozen_at_commit`. A test target never comes here: its bytes
/// are copies in `content/gr3/presets/`.
pub fn frozen_dev_file(
    root: &Path,
    tdir: &Path,
    file: &str,
    sha: &str,
    commit: Option<&str>,
) -> Result<PathBuf, String> {
    let here = root.join(file);
    if sha256_file(&here).is_ok_and(|h| h == sha) {
        return Ok(here);
    }
    if let Some(name) = Path::new(file).file_name() {
        let copy = runs::gr3_dir(root).join("dev-presets").join(name);
        if sha256_file(&copy).is_ok_and(|h| h == sha) {
            return Ok(copy);
        }
    }
    let out = tdir.join(format!("gr3/frozen/{sha}.patch.json"));
    if sha256_file(&out).is_ok_and(|h| h == sha) {
        return Ok(out);
    }
    let commit = commit.ok_or_else(|| {
        format!("{file} moved since the freeze and synth.toml names no frozen_at_commit")
    })?;
    let o = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["show", &format!("{commit}:{file}")])
        .output()
        .map_err(|e| format!("cannot run git show: {e}"))?;
    if !o.status.success() {
        return Err(format!(
            "{file} moved since the freeze and `git show {commit}:{file}` failed: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ));
    }
    let got = runs::sha256_bytes(&o.stdout);
    if got != sha {
        return Err(format!(
            "{file} at {commit} has SHA-256 {got}, not the listed {sha}: refusing a moved target"
        ));
    }
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("cannot create {}: {e}", d.display()))?;
    }
    std::fs::write(&out, &o.stdout).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    Ok(out)
}

/// A GR3 manifest target as a job target (`enth.gr3-job/1`'s `targets[]`). `file` is the path the tool reads.
pub fn gr3_job_target(t: &ManifestTarget, file: Option<&Path>, split: &str) -> Value {
    let mut v = json!({
        "id": t.id,
        "split": split,
        "kind": if t.kind == "generator" { "generator" } else { "preset" },
        "core": t.core.unwrap_or(false),
    });
    if let Some(l) = t.level {
        v["level"] = json!(l);
    }
    if let Some(p) = t.phrase {
        v["phrase"] = json!(p);
    }
    if let Some(c) = &t.code {
        v["code"] = json!(c);
    }
    if let Some(f) = &t.fingerprint {
        v["fingerprint"] = json!(f);
    }
    if let Some(f) = file {
        v["file"] = json!(f);
    }
    if let Some(s) = &t.sha256 {
        v["sha256"] = json!(s);
    }
    if let Some(p) = &t.perf {
        v["perf"] = json!(p);
    }
    v
}

/// An S2b target as a job target.
fn s2b_job_target(root: &Path, t: &S2bTarget) -> Result<Value, String> {
    let mut v = json!({
        "id": t.id,
        "split": t.split,
        "kind": if t.kind == "generator" { "generator" } else { "preset" },
        "core": false,
    });
    match t.kind.as_str() {
        "generator" => {
            v["code"] = json!(
                t.code
                    .as_ref()
                    .ok_or_else(|| format!("{} has no code", t.id))?
            );
            if let Some(l) = t.level {
                v["level"] = json!(l);
            }
            if let Some(p) = t.phrase {
                v["phrase"] = json!(p);
            }
            if let Some(f) = &t.fingerprint {
                v["fingerprint"] = json!(f);
            }
        }
        "preset" => {
            let f = t
                .file
                .as_ref()
                .ok_or_else(|| format!("{} has no file", t.id))?;
            v["file"] = json!(root.join(f));
            v["sha256"] = json!(
                t.sha256
                    .as_ref()
                    .ok_or_else(|| format!("{} has no sha256", t.id))?
            );
            v["perf"] = json!(t.perf.ok_or_else(|| format!("{} has no perf", t.id))?);
        }
        k => return Err(format!("{}: kind {k} cannot run", t.id)),
    }
    Ok(v)
}

/// A tier of the design.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Every tune and dev target, in flash.
    Flash,
    /// The quick look, in flash.
    Look,
    /// The 24-target quality core.
    Q24,
    /// The 48-target quality core.
    Q48,
    /// The sealed test half, in flash.
    Test,
    /// The test core, in quality at the gate reading.
    Tq24,
}

impl Tier {
    /// Parse a tier's name.
    pub fn parse(s: &str) -> Result<Tier, String> {
        Ok(match s {
            "flash" => Tier::Flash,
            "look" => Tier::Look,
            "q24" => Tier::Q24,
            "q48" => Tier::Q48,
            "test" => Tier::Test,
            "tq24" => Tier::Tq24,
            _ => {
                return Err(format!(
                    "--s2b {s}: one of flash, look, q24, q48, test, tq24"
                ));
            }
        })
    }

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Tier::Flash => "flash",
            Tier::Look => "look",
            Tier::Q24 => "q24",
            Tier::Q48 => "q48",
            Tier::Test => "test",
            Tier::Tq24 => "tq24",
        }
    }

    /// A sealed read.
    pub fn is_test(self) -> bool {
        matches!(self, Tier::Test | Tier::Tq24)
    }

    /// A quality tier (per-target budgets).
    pub fn is_quality(self) -> bool {
        matches!(self, Tier::Q24 | Tier::Q48 | Tier::Tq24)
    }
}

/// Which seeds a run takes (`[seeds]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeedRule {
    /// Every A/B.
    Ab,
    /// F-obj and T3.
    Gate,
}

/// Which reading of the quality budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// 10 minutes: B = 4,000 CPU-seconds (an A/B).
    Ab,
    /// 15 minutes: B = 6,000 (a gate).
    Gate,
}

impl Reading {
    /// Parse `ab` or `gate`.
    pub fn parse(s: &str) -> Result<Reading, String> {
        match s {
            "ab" => Ok(Reading::Ab),
            "gate" => Ok(Reading::Gate),
            _ => Err(format!("--reading {s}: ab (10 minutes) or gate (15)")),
        }
    }

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Reading::Ab => "ab",
            Reading::Gate => "gate",
        }
    }
}

/// One target's quality budget.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, serde::Serialize)]
pub struct Budget {
    /// CPU seconds per render in the baseline's seed-1 flash run.
    pub c_t: f64,
    /// The 10-minute budget (renders).
    pub q_ab: u64,
    /// The 15-minute budget (renders).
    pub q_gate: u64,
}

impl Budget {
    /// `Q_t = min(128,000, floor(B / c_t))` for both readings.
    pub fn from_cost(c_t: f64) -> Budget {
        let q = |b: f64| {
            if c_t > 0.0 {
                ((b / c_t).floor() as u64).min(QUALITY_CAP)
            } else {
                QUALITY_CAP
            }
        };
        Budget {
            c_t,
            q_ab: q(B_AB),
            q_gate: q(B_GATE),
        }
    }

    /// The budget at `reading`.
    pub fn at(self, reading: Reading) -> u64 {
        match reading {
            Reading::Ab => self.q_ab,
            Reading::Gate => self.q_gate,
        }
    }
}

/// `quality-budgets.toml`, read back.
#[derive(Clone, Debug, Default)]
pub struct Budgets {
    /// Per target id.
    pub targets: BTreeMap<String, Budget>,
    /// The file's SHA-256.
    pub sha256: String,
}

#[derive(Deserialize)]
struct BudgetsFile {
    schema: String,
    #[serde(rename = "target", default)]
    targets: Vec<BudgetRow>,
}

#[derive(Deserialize)]
struct BudgetRow {
    id: String,
    c_t: f64,
    q_ab: u64,
    q_gate: u64,
}

/// Read `quality-budgets.toml`.
pub fn read_budgets(path: &Path) -> Result<Budgets, String> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        format!(
            "cannot read {}: {e} (write it once from the baseline's flash tier: cargo xtask gr3-run --s2b-budgets --from DIR)",
            path.display()
        )
    })?;
    let f: BudgetsFile = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    if f.schema != BUDGETS_SCHEMA {
        return Err(format!(
            "{}: schema {}, not {BUDGETS_SCHEMA}",
            path.display(),
            f.schema
        ));
    }
    Ok(Budgets {
        targets: f
            .targets
            .into_iter()
            .map(|r| {
                (
                    r.id,
                    Budget {
                        c_t: r.c_t,
                        q_ab: r.q_ab,
                        q_gate: r.q_gate,
                    },
                )
            })
            .collect(),
        sha256: sha256_file(path)?,
    })
}

/// The budgets of the baseline's seed-1 flash records (`lines`, each with its run's seed): `c_t` = the target's CPU
/// seconds over its renders. Returns the TOML text. A target recorded twice at seed 1 (the overlap of `pairs` and GR3
/// dev) keeps its first line.
pub fn budgets_toml(
    lines: &[(&TargetLine, &str)],
    machine: &str,
    source: &str,
    date: &str,
    set_version: u32,
) -> Result<String, String> {
    use std::fmt::Write as _;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "# content/s2b-eval/quality-budgets.toml: each target's quality budget (docs/s2b-eval.md, \"Quality: marks, budgets and cost\").\n\
         # Written once per set version by `cargo xtask gr3-run --s2b-budgets` (lane EVB) from the baseline's flash records;\n\
         # after that an input, the same for both arms of every A/B. Never edit a row: a new set version writes a new table."
    );
    let _ = writeln!(s, "schema = \"{BUDGETS_SCHEMA}\"");
    let _ = writeln!(s, "set_version = {set_version}");
    let _ = writeln!(s, "written = \"{date}\"");
    let _ = writeln!(
        s,
        "rule = \"Q_t = min({QUALITY_CAP}, floor(B / c_t)) renders; c_t = the target's CPU seconds over its renders in the baseline's 4,000-render run with seed 1; B = {B_AB} CPU-seconds for an A/B (q_ab, the 10-minute reading) and {B_GATE} for a gate (q_gate, 15 minutes)\""
    );
    let _ = writeln!(s, "source = {}", toml_str(source));
    let _ = writeln!(s, "machine = {}", toml_str(machine));
    let mut seen = BTreeSet::new();
    let mut n = 0;
    for (t, run) in lines {
        if t.seed != Some(1) || (t.cap - FLASH_CAP).abs() > 0.5 || !seen.insert(t.target.id.clone())
        {
            continue;
        }
        let cpu = t
            .machine
            .cpu_s
            .ok_or_else(|| format!("{run}/{}: no CPU reading", t.target.id))?;
        if t.fin.renders == 0 {
            return Err(format!("{run}/{}: no renders", t.target.id));
        }
        let b = Budget::from_cost(cpu / t.fin.renders as f64);
        let _ = writeln!(
            s,
            "\n[[target]]\nid = \"{}\"\nc_t = {}\nrenders = {}\ncpu_s = {}\nq_ab = {}\nq_gate = {}\nrun = \"{run}\"",
            t.target.id, b.c_t, t.fin.renders, cpu, b.q_ab, b.q_gate
        );
        n += 1;
    }
    if n == 0 {
        return Err("no seed-1 flash record (cap 4,000) among the runs".to_owned());
    }
    Ok(s)
}

fn toml_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_owned())
}

/// One run the tier asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    /// `pairs`, `gr3-dev`, `bass`, `synth-gen`, `synth-ds2`.
    pub set: String,
    /// The seed.
    pub seed: u64,
    /// `tune`, `dev` or `test`.
    pub split: String,
    /// The job's targets.
    pub targets: Vec<Value>,
    /// The ids, in run order.
    pub ids: Vec<String>,
}

/// The `[seeds]` key of a set.
fn seed_key(set: &str) -> &'static str {
    match set {
        "pairs" => "pairs",
        "bass" => "bass",
        "gr3-dev" => "gr3_dev",
        _ => "synth",
    }
}

/// What a plan needs besides the sets.
pub struct PlanIn<'a> {
    /// The repository.
    pub root: &'a Path,
    /// The target dir (frozen GR3 dev bytes go under it).
    pub tdir: &'a Path,
    /// GR3's manifest (its dev targets are the second tuning set).
    pub gr3: &'a Manifest,
    /// GR3's freeze commit (`synth.toml`'s `frozen_at_commit`).
    pub gr3_commit: Option<&'a str>,
    /// The budgets (quality tiers).
    pub budgets: Option<&'a Budgets>,
    /// Which reading (quality tiers).
    pub reading: Reading,
    /// Which seeds (flash tiers).
    pub seeds: SeedRule,
    /// Only these sets, when given.
    pub only_sets: Option<&'a [String]>,
    /// Only these ids, when given (within the tier).
    pub only_ids: Option<&'a [String]>,
}

/// The runs of `tier`: one per set and seed, targets in the sets file's order.
pub fn plan(sets: &S2bSets, tier: Tier, p: &PlanIn<'_>) -> Result<Vec<Planned>, String> {
    let filled = sets.ds2_filled();
    if tier.is_test() && !filled {
        return Err(format!(
            "refusing the sealed read ({}): the ds2 half is not filled yet, and a test run never includes an unfilled \
             item (content/s2b-eval/README.md, \"The freeze\")",
            tier.name()
        ));
    }
    // Which ids, per set.
    let in_split = |set: &str, split: &str| -> Vec<&S2bTarget> {
        sets.targets
            .iter()
            .filter(|t| t.set == set && t.split == split)
            .collect()
    };
    let gr3_dev: Vec<&ManifestTarget> = p.gr3.targets.iter().filter(|t| t.split == "dev").collect();
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    let named = |list: &[String]| -> Vec<(String, Vec<String>)> {
        let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut order: Vec<String> = Vec::new();
        for id in list {
            if let Some(t) = sets.get(id) {
                if !order.contains(&t.set) {
                    order.push(t.set.clone());
                }
                by.entry(t.set.clone()).or_default().push(id.clone());
            }
        }
        order
            .into_iter()
            .map(|s| {
                let v = by.remove(&s).unwrap_or_default();
                (s, v)
            })
            .collect()
    };
    match tier {
        Tier::Flash | Tier::Look => {
            let ids = |set: &str, split: &str| -> Vec<String> {
                in_split(set, split).iter().map(|t| t.id.clone()).collect()
            };
            groups.push(("pairs".into(), ids("pairs", "tune")));
            if tier == Tier::Flash {
                groups.push((
                    "gr3-dev".into(),
                    gr3_dev.iter().map(|t| t.id.clone()).collect(),
                ));
            }
            groups.push(("bass".into(), ids("bass", "dev")));
            if tier == Tier::Flash {
                groups.push(("synth-gen".into(), ids("synth-gen", "dev")));
                if filled {
                    groups.push(("synth-ds2".into(), ids("synth-ds2", "dev")));
                }
            } else {
                let look = if filled {
                    &sets.flash.look
                } else {
                    &sets.flash.look_interim
                };
                groups.extend(named(look));
            }
        }
        Tier::Q24 | Tier::Q48 => {
            let list = match (tier, filled) {
                (Tier::Q24, true) => &sets.quality.q24,
                (Tier::Q24, false) => &sets.quality.q24_interim,
                (_, true) => &sets.quality.q48,
                (_, false) => &sets.quality.q48_interim,
            };
            groups.extend(named(list));
        }
        Tier::Test => {
            for set in ["bass", "synth-gen", "synth-ds2"] {
                groups.push((
                    set.into(),
                    in_split(set, "test").iter().map(|t| t.id.clone()).collect(),
                ));
            }
        }
        Tier::Tq24 => groups.extend(named(&sets.quality.tq24)),
    }
    if let Some(only) = p.only_sets {
        for s in only {
            if !groups.iter().any(|(g, _)| g == s) {
                return Err(format!(
                    "--sets {s}: not a set of tier {} (it has {})",
                    tier.name(),
                    groups
                        .iter()
                        .map(|(g, _)| g.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        groups.retain(|(g, _)| only.contains(g));
    }
    if let Some(only) = p.only_ids {
        for id in only {
            if !groups.iter().any(|(_, v)| v.contains(id)) {
                return Err(format!("--ids {id}: not a target of tier {}", tier.name()));
            }
        }
        for (_, v) in &mut groups {
            v.retain(|id| only.contains(id));
        }
    }
    groups.retain(|(_, v)| !v.is_empty());
    if groups.is_empty() {
        return Err("the selection is empty".to_owned());
    }
    let seeds_of = |set: &str| -> Vec<u64> {
        if tier.is_quality() {
            return vec![1];
        }
        let rule = match (tier, p.seeds) {
            (Tier::Test, _) | (_, SeedRule::Gate) => &sets.seeds.gate,
            _ => &sets.seeds.ab,
        };
        rule.get(seed_key(set)).cloned().unwrap_or_else(|| vec![1])
    };
    let mut out = Vec::new();
    for (set, ids) in groups {
        let mut targets = Vec::new();
        let mut split = String::new();
        for id in &ids {
            let mut v = if set == "gr3-dev" {
                let t = gr3_dev
                    .iter()
                    .find(|t| &t.id == id)
                    .ok_or_else(|| format!("{id} is not a GR3 dev target"))?;
                let file = match (&t.file, &t.sha256) {
                    (Some(f), Some(sha)) => {
                        Some(frozen_dev_file(p.root, p.tdir, f, sha, p.gr3_commit)?)
                    }
                    _ => None,
                };
                gr3_job_target(t, file.as_deref(), "dev")
            } else {
                let t = sets
                    .get(id)
                    .ok_or_else(|| format!("{id} is not in sets.toml"))?;
                s2b_job_target(p.root, t)?
            };
            v["split"].as_str().unwrap_or("dev").clone_into(&mut split);
            if tier.is_quality() {
                let budgets = p.budgets.ok_or(
                    "a quality tier needs content/s2b-eval/quality-budgets.toml (cargo xtask gr3-run --s2b-budgets)",
                )?;
                let b = budgets.targets.get(id).ok_or_else(|| {
                    format!(
                        "{id} has no row in quality-budgets.toml: its budget was never measured"
                    )
                })?;
                let cap = b.at(p.reading);
                let mut marks: Vec<f64> = FLASH_MARKS
                    .iter()
                    .chain(QUALITY_MARKS.iter())
                    .copied()
                    .chain([b.q_ab as f64, b.q_gate as f64])
                    .filter(|m| *m <= cap as f64)
                    .collect();
                marks.sort_by(f64::total_cmp);
                marks.dedup();
                v["budget"] = json!(cap);
                v["marks"] = json!(marks);
            }
            targets.push(v);
        }
        for seed in seeds_of(&set) {
            out.push(Planned {
                set: set.clone(),
                seed,
                split: split.clone(),
                targets: targets.clone(),
                ids: ids.clone(),
            });
        }
    }
    Ok(out)
}

/// A target's place in the design, for the report's strata: its set, split, cluster (the unit the bootstrap
/// resamples: a bass base, otherwise the target) and the strata of docs/s2b-eval.md ("What every A/B prints").
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    /// `pairs`, `gr3-dev`, `bass`, `synth-gen`, `synth-ds2`, or `other` for an id neither file knows.
    pub set: String,
    /// `tune`, `dev` or `test`.
    pub split: String,
    /// The bootstrap's unit.
    pub cluster: String,
    /// The strata it belongs to below its set (`bass family reese`, `treatment dry`, `level 4`, `group sketch`, …).
    pub strata: Vec<String>,
    /// A GR3 dev copy of a pair (`hand-d-wobble-machine-a`): left out of the pooled rows, where its pair counts.
    pub duplicate: bool,
}

/// Every target's [`Meta`], from both files.
pub fn metas(sets: &S2bSets, gr3: &Manifest) -> BTreeMap<String, Meta> {
    let mut out = BTreeMap::new();
    for t in &sets.targets {
        let mut strata = Vec::new();
        match t.set.as_str() {
            "bass" => {
                if let Some(f) = &t.family {
                    strata.push(format!("bass family {f}"));
                }
                if let Some(x) = &t.treatment {
                    strata.push(format!("treatment {x}"));
                }
            }
            "synth-gen" => {
                if let Some(l) = t.level {
                    strata.push(format!("synth-gen level {l}"));
                }
            }
            "synth-ds2" => {
                if let Some(r) = &t.register {
                    strata.push(format!("ds2 register {r}"));
                }
            }
            "pairs" => {
                if let Some(g) = &t.group {
                    strata.push(format!("pairs group {g}"));
                }
            }
            _ => {}
        }
        let cluster = match (&t.set[..], &t.base) {
            ("bass", Some(b)) => format!("bass:{b}"),
            _ => t.id.clone(),
        };
        out.insert(
            t.id.clone(),
            Meta {
                set: t.set.clone(),
                split: t.split.clone(),
                cluster,
                strata,
                duplicate: false,
            },
        );
    }
    let dup: BTreeSet<String> = sets
        .pairs
        .overlap_with_gr3_dev
        .iter()
        .map(|id| format!("hand-d-{id}"))
        .collect();
    for t in gr3.targets.iter().filter(|t| t.split == "dev") {
        let strata = match (t.kind.as_str(), t.level) {
            ("generator", Some(l)) => vec![format!("gr3-dev level {l}")],
            _ => vec!["gr3-dev preset".to_owned()],
        };
        out.insert(
            t.id.clone(),
            Meta {
                set: "gr3-dev".into(),
                split: "dev".into(),
                cluster: if dup.contains(&t.id) {
                    t.id.trim_start_matches("hand-d-").to_owned()
                } else {
                    t.id.clone()
                },
                strata,
                duplicate: dup.contains(&t.id),
            },
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn real() -> (S2bSets, Manifest) {
        let r = root();
        (
            read_sets(&s2b_dir(&r).join("sets.toml")).unwrap(),
            runs::read_manifest(&runs::gr3_dir(&r).join("synth.toml")).unwrap(),
        )
    }

    fn plan_in<'a>(gr3: &'a Manifest, tdir: &'a Path, root: &'a Path) -> PlanIn<'a> {
        PlanIn {
            root,
            tdir,
            gr3,
            gr3_commit: Some("eb2fb6d"),
            budgets: None,
            reading: Reading::Ab,
            seeds: SeedRule::Ab,
            only_sets: None,
            only_ids: None,
        }
    }

    /// **The freezes hold** (lane FUP's finding: nothing guarded against a bulk regeneration of stored patches):
    /// every file GR3's and the S2b sets' `hashes.txt` pin has its pinned bytes, and every GR3 test preset the
    /// manifest lists has its listed SHA-256 (the copies under `content/gr3/presets/`).
    #[test]
    fn the_freezes_hold() {
        let r = root();
        assert!(check_hashes(&runs::gr3_dir(&r)).unwrap() >= 1);
        assert!(check_hashes(&s2b_dir(&r)).unwrap() >= 80);
        let (_, gr3) = real();
        let mut n = 0;
        for t in gr3.targets.iter().filter(|t| t.split == "test") {
            if let (Some(f), Some(sha)) = (&t.file, &t.sha256)
                && sha != "pending"
            {
                assert_eq!(&sha256_file(&r.join(f)).unwrap(), sha, "{} ({f})", t.id);
                n += 1;
            }
        }
        assert!(n >= 20, "{n} test presets checked");
    }

    /// Lane VAL: every GR3 dev preset target resolves to its frozen bytes **without the history** (no
    /// `frozen_at_commit`, as in CI's shallow checkout), from its file when it has not moved and from its copy in
    /// `content/gr3/dev-presets/` when it has (all five had by 2026-12-15), never from `git show`.
    #[test]
    fn every_gr3_dev_preset_resolves_without_the_history() {
        let r = root();
        let tdir = std::env::temp_dir().join(format!("enth-s2b-nogit-{}", std::process::id()));
        let (_, gr3) = real();
        let mut n = 0;
        for t in gr3.targets.iter().filter(|t| t.split == "dev") {
            if let (Some(f), Some(sha)) = (&t.file, &t.sha256) {
                let got = frozen_dev_file(&r, &tdir, f, sha, None)
                    .unwrap_or_else(|e| panic!("{}: {e}", t.id));
                assert_eq!(&sha256_file(&got).unwrap(), sha, "{}", t.id);
                assert!(!got.starts_with(&tdir), "{}: came from git", t.id);
                n += 1;
            }
        }
        assert_eq!(n, 10, "5 dev presets x 2 notes");
        assert!(!tdir.exists(), "nothing was written under the tool dir");
    }

    #[test]
    fn a_moved_file_breaks_the_freeze() {
        let dir = std::env::temp_dir().join(format!("enth-s2b-hash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), b"a").unwrap();
        std::fs::write(
            dir.join("hashes.txt"),
            format!("{}  a.txt\n", runs::sha256_bytes(b"a")),
        )
        .unwrap();
        assert_eq!(check_hashes(&dir).unwrap(), 1);
        std::fs::write(dir.join("a.txt"), b"b").unwrap();
        assert!(check_hashes(&dir).unwrap_err().contains("a.txt changed"));
        std::fs::remove_file(dir.join("a.txt")).unwrap();
        assert!(check_hashes(&dir).unwrap_err().contains("a.txt is missing"));
    }

    #[test]
    fn the_tiers_select_what_the_design_says() {
        let r = root();
        let tdir = std::env::temp_dir().join(format!("enth-s2b-tdir-{}", std::process::id()));
        let (sets, gr3) = real();
        // Amendment 1 (lane EVS) filled the ds2 half: the tiers are the design's, no longer the interim ones.
        assert!(sets.ds2_filled());
        let p = plan_in(&gr3, &tdir, &r);
        // The flash tier: pairs 23, GR3 dev 30, bass dev 30, synth-gen dev 60, synth-ds2 dev 60, one seed each:
        // 203 runs (143 before the amendment).
        let flash = plan(&sets, Tier::Flash, &p).unwrap();
        let sizes: Vec<(String, u64, usize)> = flash
            .iter()
            .map(|r| (r.set.clone(), r.seed, r.ids.len()))
            .collect();
        assert_eq!(
            sizes,
            [
                ("pairs".to_owned(), 1, 23),
                ("gr3-dev".to_owned(), 1, 30),
                ("bass".to_owned(), 1, 30),
                ("synth-gen".to_owned(), 1, 60),
                ("synth-ds2".to_owned(), 1, 60)
            ]
        );
        assert_eq!(flash.iter().map(|r| r.ids.len()).sum::<usize>(), 203);
        // The gate's seeds: pairs 1-3, bass 1-2: 279 runs (lane BAS ran base0's 219 before the ds2 half).
        let gate = plan(
            &sets,
            Tier::Flash,
            &PlanIn {
                seeds: SeedRule::Gate,
                ..plan_in(&gr3, &tdir, &r)
            },
        )
        .unwrap();
        assert_eq!(gate.iter().map(|r| r.ids.len()).sum::<usize>(), 279);
        // GR3 dev presets read their frozen bytes, with the listed hash.
        let dev = &flash[1];
        for t in &dev.targets {
            if let (Some(f), Some(sha)) = (t["file"].as_str(), t["sha256"].as_str()) {
                assert_eq!(sha256_file(Path::new(f)).unwrap(), sha);
            }
        }
        // The quick look: pairs, bass dev, 20 generator ids and 20 ds2 ids (`[flash] look`): 93 runs.
        let look = plan(&sets, Tier::Look, &p).unwrap();
        assert_eq!(look.iter().map(|r| r.ids.len()).sum::<usize>(), 93);
        let look_ds2 = look.iter().find(|r| r.set == "synth-ds2").unwrap();
        assert_eq!(look_ds2.ids.len(), 20);
        assert!(look_ds2.ids.iter().all(|i| sets.flash.look.contains(i)));
        // A quality tier needs the budgets; with them, each target's own budget and grid.
        assert!(
            plan(&sets, Tier::Q24, &p)
                .unwrap_err()
                .contains("quality-budgets")
        );
        let mut b = Budgets::default();
        for id in &sets.quality.q48 {
            b.targets.insert(id.clone(), Budget::from_cost(0.05));
        }
        let q = plan(
            &sets,
            Tier::Q24,
            &PlanIn {
                budgets: Some(&b),
                ..plan_in(&gr3, &tdir, &r)
            },
        )
        .unwrap();
        assert_eq!(q.iter().map(|r| r.ids.len()).sum::<usize>(), 24);
        assert!(q.iter().all(|r| r.seed == 1));
        // Q24 and Q48 are the design's cores now: 8 and 16 ds2 ids among them, none from an interim list alone.
        let q_ids: Vec<&String> = q.iter().flat_map(|r| &r.ids).collect();
        assert!(q_ids.iter().all(|i| sets.quality.q24.contains(i)));
        assert_eq!(q_ids.iter().filter(|i| i.starts_with("sd-d-")).count(), 8);
        let q48 = plan(
            &sets,
            Tier::Q48,
            &PlanIn {
                budgets: Some(&b),
                ..plan_in(&gr3, &tdir, &r)
            },
        )
        .unwrap();
        let q48_ids: Vec<&String> = q48.iter().flat_map(|r| &r.ids).collect();
        assert_eq!(q48_ids.len(), 48);
        assert_eq!(
            q48_ids.iter().filter(|i| i.starts_with("sd-d-")).count(),
            16
        );
        // A ds2 core target whose budget was never measured is refused by name, not run on a guess.
        let mut short = Budgets::default();
        for id in &sets.quality.q24_interim {
            short.targets.insert(id.clone(), Budget::from_cost(0.05));
        }
        assert!(
            plan(
                &sets,
                Tier::Q24,
                &PlanIn {
                    budgets: Some(&short),
                    ..plan_in(&gr3, &tdir, &r)
                },
            )
            .unwrap_err()
            .contains("has no row in quality-budgets.toml")
        );
        // 4,000 / 0.05 = 80,000 renders; the grid stops there and holds the gate's 120,000 only in a gate run.
        let t = &q[0].targets[0];
        assert_eq!(t["budget"], json!(80_000));
        assert_eq!(
            t["marks"],
            json!([
                250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0, 32000.0, 64000.0, 80000.0
            ])
        );
        // The sealed read is refused while the ds2 half is pending.
        let mut pending = sets.clone();
        pending.ds2.status = "pending".to_owned();
        assert!(
            plan(&pending, Tier::Test, &p)
                .unwrap_err()
                .contains("ds2 half")
        );
        assert!(
            plan(&pending, Tier::Tq24, &p)
                .unwrap_err()
                .contains("ds2 half")
        );
        // The seal: no dev tier plans a test target (a ds2 one included), and only the test tiers do. The test
        // tier is the whole test half: bass 30 (two seeds), synth-gen 40, synth-ds2 40.
        let test_ids: Vec<&str> = sets
            .targets
            .iter()
            .filter(|t| t.split == "test")
            .map(|t| t.id.as_str())
            .collect();
        assert_eq!(test_ids.len(), 110);
        for dev_plan in [&flash, &gate, &look, &q, &q48] {
            for run in dev_plan {
                assert_ne!(run.split, "test", "{}", run.set);
                assert!(run.ids.iter().all(|i| !test_ids.contains(&i.as_str())));
                assert!(run.targets.iter().all(|t| t["split"] != "test"));
            }
        }
        let test = plan(&sets, Tier::Test, &p).unwrap();
        let sizes: Vec<(String, u64, usize)> = test
            .iter()
            .map(|r| (r.set.clone(), r.seed, r.ids.len()))
            .collect();
        assert_eq!(
            sizes,
            [
                ("bass".to_owned(), 1, 30),
                ("bass".to_owned(), 2, 30),
                ("synth-gen".to_owned(), 1, 40),
                ("synth-ds2".to_owned(), 1, 40)
            ]
        );
        assert!(test.iter().all(|r| r.split == "test"));
        // Narrowing.
        let only = ["bass".to_owned()];
        let ids = ["bass-sub-tri-soft-dry".to_owned()];
        let one = plan(
            &sets,
            Tier::Flash,
            &PlanIn {
                only_sets: Some(&only),
                only_ids: Some(&ids),
                ..plan_in(&gr3, &tdir, &r)
            },
        )
        .unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].ids, ids);
        let _ = std::fs::remove_dir_all(&tdir);
    }

    #[test]
    fn budgets_by_hand() {
        // 40 ms a render: 4,000 / 0.04 = 100,000 and 6,000 / 0.04 = 150,000, capped at 128,000.
        let b = Budget::from_cost(0.04);
        assert_eq!((b.q_ab, b.q_gate), (100_000, 128_000));
        // 150 ms: 26,666 and 40,000 (docs/s2b-eval.md's s09-foghorn row).
        let b = Budget::from_cost(0.15);
        assert_eq!((b.q_ab, b.q_gate), (26_666, 40_000));
        assert_eq!(b.at(Reading::Gate), 40_000);
    }

    #[test]
    fn strata_and_clusters() {
        let (sets, gr3) = real();
        let m = metas(&sets, &gr3);
        let wet = &m["bass-reese-pulse-notch-wet"];
        let dry = &m["bass-reese-pulse-notch-dry"];
        assert_eq!(wet.cluster, dry.cluster);
        assert!(dry.strata.contains(&"treatment dry".to_owned()));
        assert!(dry.strata.contains(&"bass family reese".to_owned()));
        assert_eq!(m["sg-d-l4-01"].strata, ["synth-gen level 4"]);
        assert!(m["hand-d-wobble-machine-a"].duplicate);
        assert_eq!(m["hand-d-wobble-machine-a"].cluster, "wobble-machine-a");
        assert!(!m["gen-d-l1-01"].duplicate);
        assert_eq!(m["s09-foghorn"].strata, ["pairs group sketch"]);
        // The ds2 half's stratum is its register class: 30 bass and 30 above in dev, 20 and 20 in test.
        for (prefix, half) in [("sd-d-", 30), ("sd-t-", 20)] {
            for reg in ["bass", "above"] {
                let n = m
                    .iter()
                    .filter(|(id, x)| {
                        id.starts_with(prefix) && x.strata.contains(&format!("ds2 register {reg}"))
                    })
                    .count();
                assert_eq!(n, half, "{prefix} {reg}");
            }
        }
    }
}
