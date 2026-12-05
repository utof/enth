//! The job file `cargo xtask gr3-run` writes (`enth.gr3-job/1`): the run's settings and its targets, already picked
//! from `content/gr3/synth.toml` and checked against the freeze by xtask. Strict on input: an unknown field is an
//! error, so a newer xtask's job is never half-read.

use std::path::PathBuf;

use enth_analysis::distance::METRIC_V1;
use enth_analysis::robust::METRIC_ROBUST;
use enth_solver::create::guard::METRIC_ROBUST_GUARD;
use enth_solver::create::{CreateCfg, CreateMode, SCORE_S};
use serde::{Deserialize, Serialize};

/// The job's schema id.
pub const SCHEMA: &str = "enth.gr3-job/1";

/// What a run's search minimises ([`Job::objective`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectiveKind {
    /// Metric v1 on the scored window: the kit's own.
    MetricV1,
    /// Lane OBJ's robust distance.
    Robust,
    /// The robust distance with the create guard: the product's.
    RobustGuard,
}

/// Which arm (docs/r3.md, "GR3 and its hygiene").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arm {
    /// Search alone: `create`'s own portfolio.
    A,
    /// Model + search: A's portfolio plus the model's proposals.
    B,
    /// The model's proposals, unrefined.
    C,
    /// A given the true template.
    D,
}

impl Arm {
    /// "A" to "D".
    pub fn name(self) -> &'static str {
        match self {
            Arm::A => "A",
            Arm::B => "B",
            Arm::C => "C",
            Arm::D => "D",
        }
    }
}

/// How a run is capped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// By wall-clock time (`seconds`), under the quiet lock: the timed run.
    Wall,
    /// By renders (`budget`, or each target's own budget for a twin): reproducible on any machine.
    Renders,
}

/// The create settings a run uses (`CreateCfg` less the budget, plus the scored window).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CfgJob {
    /// K.
    pub k: usize,
    /// m0: each branch's first milestone, in its renders.
    pub first_rung: usize,
    /// The halving factor.
    pub eta: usize,
    /// The branches pruning keeps at least.
    pub finalists: usize,
    /// k-NN neighbours proposed.
    pub neighbours: usize,
    /// The spread between neighbours (nepers).
    pub min_spread: f64,
    /// The first CMA-ES population (0: Hansen's default).
    pub lambda: usize,
    /// The job's seed.
    pub seed: u64,
    /// The scored window (s), from the clip's first sample.
    pub score_s: f64,
}

impl Default for CfgJob {
    fn default() -> Self {
        let c = CreateCfg::default();
        CfgJob {
            k: c.k,
            first_rung: c.first_rung,
            eta: c.eta,
            finalists: c.finalists,
            neighbours: c.neighbours,
            min_spread: c.min_spread,
            lambda: c.lambda,
            seed: c.seed,
            score_s: SCORE_S,
        }
    }
}

impl CfgJob {
    /// The `CreateCfg` for a job with this budget.
    pub fn create_cfg(&self, budget: usize) -> CreateCfg {
        CreateCfg {
            k: self.k,
            budget,
            seed: self.seed,
            neighbours: self.neighbours,
            min_spread: self.min_spread,
            lambda: self.lambda,
            stop_at: None,
            first_rung: self.first_rung,
            eta: self.eta,
            finalists: self.finalists,
            // The model's share cap (lane EVM): create's default; a run's build says which behaviour it had.
            model_cap: CreateCfg::default().model_cap,
            // Lane SEL's archive, tie band and pick: create's defaults (flash).
            ..CreateCfg::default()
        }
    }
}

/// A target's kind in `synth.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A generator-v1 code.
    Generator,
    /// A frozen preset file and a performance.
    Preset,
}

/// A preset target's performance (`synth.toml`'s `perf`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerfJob {
    /// MIDI key.
    pub key: u8,
    /// MIDI velocity, 1–127.
    pub velocity: u8,
    /// How long the note is held (ms).
    pub hold_ms: u32,
    /// The render's length (ms).
    pub length_ms: u32,
}

/// One target, as xtask picked it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetJob {
    /// Its id in `synth.toml`.
    pub id: String,
    /// `test` or `dev`.
    pub split: String,
    /// Generator or preset.
    pub kind: Kind,
    /// The generator level (generator targets).
    #[serde(default)]
    pub level: Option<u8>,
    /// The generator's phrase, as the manifest lists it (generator targets; checked against the regenerated one).
    #[serde(default)]
    pub phrase: Option<u16>,
    /// In the pre-declared 40-target core.
    #[serde(default)]
    pub core: bool,
    /// The code (generator targets).
    #[serde(default)]
    pub code: Option<String>,
    /// The target fingerprint the manifest lists (generator targets).
    #[serde(default)]
    pub fingerprint: Option<String>,
    /// The patch file (preset targets), absolute.
    #[serde(default)]
    pub file: Option<PathBuf>,
    /// The patch file's SHA-256 the manifest lists (preset targets).
    #[serde(default)]
    pub sha256: Option<String>,
    /// The performance (preset targets).
    #[serde(default)]
    pub perf: Option<PerfJob>,
    /// This target's own budget (a render-equivalent twin's renders); overrides the job's in render mode.
    #[serde(default)]
    pub budget: Option<usize>,
    /// This target's own checkpoint marks (lane EVB: a quality run's grid holds the target's own budgets); replace
    /// the job's.
    #[serde(default)]
    pub marks: Option<Vec<f64>>,
}

/// A run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    /// [`SCHEMA`].
    pub schema: String,
    /// A unique id: every record of the run carries it.
    pub run_id: String,
    /// The runs file the records are appended to (`content/gr3/runs.jsonl` for test runs).
    pub out: PathBuf,
    /// Where each target's checkpoint patches go (a JSON line per target), if anywhere: not committed.
    #[serde(default)]
    pub patches_out: Option<PathBuf>,
    /// The arm.
    pub arm: Arm,
    /// Wall-clock or render-capped.
    pub mode: Mode,
    /// The wall-clock cap (s), wall mode.
    #[serde(default)]
    pub seconds: Option<f64>,
    /// The render budget, render mode (a target's own `budget` overrides it).
    #[serde(default)]
    pub budget: Option<usize>,
    /// The checkpoint marks: seconds (wall mode) or renders (render mode); the cap is always added.
    #[serde(default)]
    pub marks: Vec<f64>,
    /// The pool's threads.
    pub workers: usize,
    /// The quiet lock, taken exclusively per target in wall mode (`/tmp/enth-quiet.lock`).
    #[serde(default)]
    pub lock: Option<PathBuf>,
    /// The create settings.
    pub cfg: CfgJob,
    /// The k-NN bank file, if any (R3a runs without one).
    #[serde(default)]
    pub bank: Option<PathBuf>,
    /// Use only the bank's first N entries.
    #[serde(default)]
    pub bank_entries: Option<usize>,
    /// The S2a bank file (`ENTHBANK` format 2, lane BNK; lane CRE, S2b): its neighbours join after the first bank's
    /// (`Portfolio::build_with`). Absent: none, as every run before S2b.
    #[serde(default)]
    pub bank_s2a: Option<PathBuf>,
    /// Create's mode the run reads (lane CRE, S2b): `flash` or `quality` (`CreateMode`); absent: flash. It labels the
    /// job's `CreateCfg` (`CreateCfg::mode`) and the run's first line; the render cap stays the job's `budget`.
    #[serde(default)]
    pub create_mode: Option<String>,
    /// A proposals file for arms B and C (a dry run until R3b's model exists).
    #[serde(default)]
    pub proposals: Option<PathBuf>,
    /// Which templates create gets besides `init` (S2a lane TPL). Absent: create's own, `pluck_1osc`, `pad_2osc` and
    /// `bass_sub` plus any S2a template that is enabled (none while the S2a kinds are hidden). Present: exactly
    /// these, each a name (`pluck_1osc`, `pad_2osc`, `bass_sub`, `growl`, `reese`, `wobble`, `fm_bass`: the S2a
    /// ones load whether their kinds are hidden or not, which is how the kit measures them before INT-S2a) or a path
    /// to a patch file (a name containing `/` or ending in `.json`; the template is named after the file's stem). An
    /// empty list is `init` alone.
    #[serde(default)]
    pub templates: Option<Vec<String>>,
    /// The objective the search minimises, by its metric id (S2 lane CRO). Absent: metric v1 (`logmel-l1/1`), the
    /// kit's own since F1s, so every earlier job runs as it did. `logmel-pool85-robust/1`: lane OBJ's robust
    /// distance. `logmel-pool85-robust-guard/1`: the robust distance with the pitch guard, what
    /// `enth create` and the plugin minimise (`enth_solver::create::guard`). Checkpoints still record the objective's
    /// own distance, so compare `objective` columns only between runs of one objective.
    #[serde(default)]
    pub objective: Option<String>,
    /// Resume the run (lane EVB, S2b): skip every target the `out` file already holds a `target` line of this
    /// run id for, and append a `run_resume` line instead of a `run` line. Render mode only (a run is then the same
    /// whether it ran in one go or in slices).
    #[serde(default)]
    pub resume: bool,
    /// `test` or `dev`.
    pub split: String,
    /// What xtask knows and the tool copies into the run's first line: the build, the set's hashes, the command,
    /// the machine's idle check, a note.
    #[serde(default)]
    pub header: serde_json::Value,
    /// The targets, in run order.
    pub targets: Vec<TargetJob>,
}

/// The default checkpoint grid in wall mode (s): enough for anytime curves at 10, 30, 60 and 300 s and for time to
/// pass, at the resolution of the grid.
pub const WALL_MARKS: [f64; 14] = [
    2.0, 5.0, 10.0, 15.0, 20.0, 30.0, 45.0, 60.0, 90.0, 120.0, 180.0, 240.0, 300.0, 600.0,
];

/// The default checkpoint grid in render mode (renders).
pub const RENDER_MARKS: [f64; 10] = [
    100.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0, 32000.0, 64000.0,
];

/// A wall-mode job's render budget: a cap it never reaches, so only the clock stops it.
pub const UNREACHED: usize = 100_000_000;

impl Job {
    /// Refuse a job that cannot run.
    pub fn check(&self) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err(format!("the job's schema is {}, not {SCHEMA}", self.schema));
        }
        if self.workers == 0 {
            return Err("workers must be at least 1".to_owned());
        }
        match self.mode {
            Mode::Wall => {
                if !self.seconds.is_some_and(|s| s.is_finite() && s > 0.0) {
                    return Err("a wall-clock run needs seconds > 0".to_owned());
                }
            }
            Mode::Renders => {
                if self.budget.is_none() && self.targets.iter().any(|t| t.budget.is_none()) {
                    return Err("a render-capped run needs a budget (or one per target)".to_owned());
                }
            }
        }
        if !(self.cfg.score_s.is_finite() && self.cfg.score_s > 0.0) {
            return Err("score_s must be positive".to_owned());
        }
        if self.targets.is_empty() {
            return Err("the job has no targets".to_owned());
        }
        self.objective_kind()?;
        self.create_mode()?;
        if self.resume && self.mode != Mode::Renders {
            return Err(
                "only a render-capped run resumes (a timed run is not the same in slices)"
                    .to_owned(),
            );
        }
        Ok(())
    }

    /// The create mode the job names ([`Job::create_mode`], lane CRE): flash when absent.
    pub fn create_mode(&self) -> Result<CreateMode, String> {
        match self.create_mode.as_deref() {
            None => Ok(CreateMode::Flash),
            Some(id) => CreateMode::from_id(id)
                .ok_or_else(|| format!("unknown create_mode {id}: use flash or quality")),
        }
    }

    /// Which objective the job names ([`Job::objective`]).
    pub fn objective_kind(&self) -> Result<ObjectiveKind, String> {
        match self.objective.as_deref() {
            None | Some(METRIC_V1) => Ok(ObjectiveKind::MetricV1),
            Some(METRIC_ROBUST) => Ok(ObjectiveKind::Robust),
            Some(METRIC_ROBUST_GUARD) => Ok(ObjectiveKind::RobustGuard),
            Some(other) => Err(format!(
                "unknown objective {other}: use {METRIC_V1}, {METRIC_ROBUST} or {METRIC_ROBUST_GUARD}"
            )),
        }
    }

    /// The metric id the job's search minimises.
    pub fn objective_id(&self) -> &str {
        match self.objective.as_deref() {
            None => METRIC_V1,
            Some(id) => id,
        }
    }

    /// A target's render budget (wall mode: one it never reaches).
    pub fn budget_of(&self, t: &TargetJob) -> usize {
        match self.mode {
            Mode::Wall => UNREACHED,
            Mode::Renders => t.budget.or(self.budget).unwrap_or(UNREACHED).max(1),
        }
    }

    /// The checkpoint marks for a target: the job's (or the default grid) up to the cap, and the cap.
    pub fn marks_of(&self, t: &TargetJob) -> Vec<f64> {
        let cap = match self.mode {
            Mode::Wall => self.seconds.unwrap_or(f64::INFINITY),
            Mode::Renders => self.budget_of(t) as f64,
        };
        let grid: Vec<f64> = if let Some(m) = &t.marks {
            m.clone()
        } else if self.marks.is_empty() {
            match self.mode {
                Mode::Wall => WALL_MARKS.to_vec(),
                Mode::Renders => RENDER_MARKS.to_vec(),
            }
        } else {
            self.marks.clone()
        };
        let mut out: Vec<f64> = grid.into_iter().filter(|m| *m > 0.0 && *m < cap).collect();
        out.push(cap);
        out.sort_by(f64::total_cmp);
        out.dedup();
        out
    }
}
