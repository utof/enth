//! **Owner: lane EVB** (S2b). `cargo xtask gr3-report --s2b`: the report of an S2b A/B on lane EVD's sets
//! (docs/s2b-eval.md, "What every A/B prints"), fixed in advance by that page's decision rule.
//!
//! ```text
//! cargo xtask gr3-report --s2b --a NAME=PATH[,PATH...] [--b NAME=PATH[,PATH...]] [--reading ab|gate]
//!                        [--tie-band 0] [--pick sot/1,rms-env/1,modspec/1] [--json]
//! ```
//!
//! An **arm** is every `enth.gr3-run/1` record in the files given (a directory means its `*.jsonl` files, sidecars
//! left out; `FILE#NAME` keeps the runs whose header names arm `NAME`), with any `families` lines that
//! `enth-datagen gr3 rescore` wrote merged in. A record capped at 4,000 renders is a **flash** run; a longer one is a
//! **quality** run, which also holds flash's marks (a capped run is a prefix of a longer one). A target with several
//! seeds is one **unit**: its `sound/1` JND and its raw distances are averaged over the seeds, and it passes when
//! more than half of its seeds pass. In a paired reading only the seeds both arms ran count.
//!
//! What it prints, per arm and mode: the header (builds, metric ids, selection rule, settings, the sets' and
//! budgets' hashes, seeds, bank, proposer, CPU per render and the machines); **the checkpoint curve** at every mark
//! (passes with Wilson's interval; the medians of `sound/1` JND and of families A, B and C with percentile-bootstrap
//! intervals over targets, a bass base resampled whole); the same per set and stratum at the verdict marks; **the
//! disagreement rates** (pick, step, lapse, each with Wilson's interval); quality against flash inside one run. With
//! two arms: the paired table per mode and stratum, the verdicts and the **gain table's row**.
//!
//! The pick rate needs a held-out pick. Before lane SEL the kit emulates it over its own checkpoints (they are the
//! archive's marks): lane HOM's rank-sum over `--pick` (default `sot/1`, `rms-env/1`, `modspec/1`; `mfcc-dtw/1` is the
//! reserve, decision E5), against the target's render. The reading at a mark stays the objective's best; the report
//! prints the pick's reading beside it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::runs::{self, CheckpointRec, Runs, TargetLine};
use super::s2b::{self, Budgets, FLASH_CAP, FLASH_MARKS, Meta, QUALITY_MARKS, Reading};
use super::stats::{self, BOOTSTRAP_RESAMPLES, BOOTSTRAP_SEED};

/// The one-sided level of every verdict.
pub const ALPHA: f64 = 0.05;
/// A lapse: `sound/1` at the verdict mark this many points or more below the run's best mark (lane CRO's measure).
pub const LAPSE_POINTS: f64 = 10.0;
/// CPU per render within this ratio of the baseline's counts as the same time (decision E11).
pub const CPU_BAND: (f64, f64) = (0.95, 1.05);
/// Family A.
pub const A: &str = "logmel-jnd";
/// Family B.
pub const B: &str = "mfcc-dtw/1";
/// Family C.
pub const C: &str = "sot/1";
/// Beside C on moving sounds (printed, never gated).
pub const C2: &str = "rms-env/1";
/// Experimental (printed, never gated).
pub const MODSPEC: &str = "modspec/1";
/// The guards of the decision rule: families B and C.
pub const GUARDS: [&str; 2] = [B, C];
/// The held-out pick's members by default (decision E5: `mfcc-dtw/1` stays out as the reserve).
pub const PICK: [&str; 3] = [C, C2, MODSPEC];

/// Flash or quality.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Under 5 minutes: 4,000 renders.
    Flash,
    /// Up to 10–15 minutes: each target's `Q_t`.
    Quality,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Flash => "flash",
            Mode::Quality => "quality",
        }
    }
}

/// Where a reading is taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// At this many renders.
    R(f64),
    /// At the target's own quality budget `Q_t` (its cap when no budget table is given).
    Qt,
}

impl At {
    fn label(self, reading: Reading) -> String {
        match self {
            At::R(m) => format!("{m}"),
            At::Qt => format!("Q_t ({})", reading.name()),
        }
    }
}

/// The report's settings.
#[derive(Clone, Debug)]
pub struct Opts {
    /// Which quality reading is the verdict mark.
    pub reading: Reading,
    /// The tie band of the step rate (objective units).
    pub tie_band: f64,
    /// The held-out pick's members.
    pub pick: Vec<String>,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            reading: Reading::Ab,
            tie_band: 0.0,
            pick: PICK.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

/// An arm's records.
pub struct ArmData {
    /// Its name.
    pub name: String,
    /// The records.
    pub runs: Runs,
    /// Reading notes.
    pub notes: Vec<String>,
}

/// The files of an arm spec: `NAME=PATH[,PATH...]`; a directory is its `*.jsonl` files (sidecars left out); a
/// `FILE#ARM` keeps only the runs whose header names that arm.
pub fn load_arm(spec: &str) -> Result<ArmData, String> {
    let (name, paths) = match spec.split_once('=') {
        Some((n, p)) => (Some(n.to_owned()), p),
        None => (None, spec),
    };
    let mut files = Vec::new();
    let mut filter: Option<String> = None;
    for p in paths.split(',').filter(|p| !p.is_empty()) {
        let (p, f) = match p.split_once('#') {
            Some((a, b)) => (a, Some(b.to_owned())),
            None => (p, None),
        };
        if f.is_some() {
            filter = f;
        }
        files.extend(runs::runs_files(Path::new(p))?);
    }
    if files.is_empty() {
        return Err(format!("the arm {spec} names no runs file"));
    }
    let (mut runs, notes) = runs::read_runs_files(&files)?;
    if let Some(f) = &filter {
        let keep: BTreeSet<String> = runs
            .headers
            .iter()
            .filter(|h| arm_name_of(h).as_deref() == Some(f.as_str()))
            .map(|h| h.run_id.clone())
            .collect();
        runs.headers.retain(|h| keep.contains(&h.run_id));
        runs.targets.retain(|k, _| keep.contains(k));
    }
    let name = name
        .or_else(|| {
            let names: BTreeSet<String> = runs.headers.iter().filter_map(arm_name_of).collect();
            (names.len() == 1).then(|| names.into_iter().next().unwrap_or_default())
        })
        .unwrap_or_else(|| "arm".to_owned());
    Ok(ArmData { name, runs, notes })
}

fn arm_name_of(h: &runs::RunLine) -> Option<String> {
    h.raw
        .pointer("/header/arm_name")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// One unit's records: per seed, its flash and its quality line.
#[derive(Default)]
struct Unit<'a> {
    flash: BTreeMap<u64, &'a TargetLine>,
    quality: BTreeMap<u64, &'a TargetLine>,
}

/// An arm, indexed.
pub struct Arm<'a> {
    name: String,
    data: &'a ArmData,
    units: BTreeMap<String, Unit<'a>>,
    metas: &'a BTreeMap<String, Meta>,
    budgets: Option<&'a Budgets>,
    reading: Reading,
}

/// What one unit reads at one mark (seeds averaged).
#[derive(Clone, Debug, PartialEq)]
pub struct Val {
    /// More than half its seeds passed.
    pub passed: bool,
    /// `sound/1` %, mean.
    pub percent: Option<f64>,
    /// `sound/1` JND, mean over the seeds that have one.
    pub jnd: Option<f64>,
    /// Families, mean per id.
    pub fam: BTreeMap<String, f64>,
    /// MFCC MSE, mean.
    pub mfcc: Option<f64>,
    /// `structure/1` %, mean.
    pub structure: Option<f64>,
    /// Renders, mean.
    pub renders: f64,
    /// Seeds read.
    pub seeds: usize,
}

/// What a curve column reads from a [`Val`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Col {
    /// `sound/1` JND.
    Jnd,
    /// A family, by id.
    Fam(&'static str),
    /// MFCC MSE (kept from October).
    Mfcc,
    /// `structure/1` %.
    Structure,
}

impl Col {
    fn of(self, v: &Val) -> Option<f64> {
        match self {
            Col::Jnd => v.jnd,
            Col::Fam(id) => v.fam.get(id).copied(),
            Col::Mfcc => v.mfcc,
            Col::Structure => v.structure,
        }
    }

    fn label(self) -> String {
        match self {
            Col::Jnd => "sound/1 JND".to_owned(),
            Col::Fam(A) => format!("A {A}"),
            Col::Fam(B) => format!("B {B}"),
            Col::Fam(id) if id == C || id == C2 => format!("C {id}"),
            Col::Fam(id) => id.to_owned(),
            Col::Mfcc => "mfcc-mse".to_owned(),
            Col::Structure => "structure/1 %".to_owned(),
        }
    }
}

/// The curve's columns with intervals: `sound/1` and families A, B and C.
pub const CI_COLS: [Col; 5] = [
    Col::Jnd,
    Col::Fam(A),
    Col::Fam(B),
    Col::Fam(C),
    Col::Fam(C2),
];
/// The curve's columns printed as medians only.
pub const INFO_COLS: [Col; 3] = [Col::Fam(MODSPEC), Col::Mfcc, Col::Structure];

impl<'a> Arm<'a> {
    /// Index `data`.
    pub fn new(
        data: &'a ArmData,
        metas: &'a BTreeMap<String, Meta>,
        budgets: Option<&'a Budgets>,
        reading: Reading,
    ) -> Arm<'a> {
        let mut units: BTreeMap<String, Unit<'a>> = BTreeMap::new();
        for lines in data.runs.targets.values() {
            for t in lines {
                let seed = t.seed.unwrap_or(1);
                let u = units.entry(t.target.id.clone()).or_default();
                if t.cap <= FLASH_CAP {
                    u.flash.entry(seed).or_insert(t);
                } else {
                    u.quality.entry(seed).or_insert(t);
                }
            }
        }
        Arm {
            name: data.name.clone(),
            data,
            units,
            metas,
            budgets,
            reading,
        }
    }

    fn meta(&self, id: &str) -> Meta {
        self.metas.get(id).cloned().unwrap_or_else(|| Meta {
            set: "other".into(),
            split: String::new(),
            cluster: id.to_owned(),
            strata: Vec::new(),
            duplicate: false,
        })
    }

    /// The units with records of `mode`.
    fn ids(&self, mode: Mode) -> Vec<&str> {
        self.units
            .iter()
            .filter(|(_, u)| match mode {
                Mode::Flash => !u.flash.is_empty() || !u.quality.is_empty(),
                Mode::Quality => !u.quality.is_empty(),
            })
            .map(|(k, _)| k.as_str())
            .collect()
    }

    /// The seeds a unit has in `mode`.
    fn seeds(&self, id: &str, mode: Mode) -> BTreeSet<u64> {
        let Some(u) = self.units.get(id) else {
            return BTreeSet::new();
        };
        match mode {
            Mode::Flash => u.flash.keys().chain(u.quality.keys()).copied().collect(),
            Mode::Quality => u.quality.keys().copied().collect(),
        }
    }

    /// The line a unit's seed is read from in `mode` (flash prefers its flash run; a quality run holds flash's marks).
    fn line(&self, id: &str, seed: u64, mode: Mode) -> Option<&'a TargetLine> {
        let u = self.units.get(id)?;
        match mode {
            Mode::Flash => u.flash.get(&seed).or_else(|| u.quality.get(&seed)).copied(),
            Mode::Quality => u.quality.get(&seed).copied(),
        }
    }

    /// The renders `Q_t` stands for on a unit's line.
    fn qt(&self, id: &str, line: &TargetLine) -> f64 {
        self.budgets
            .and_then(|b| b.targets.get(id))
            .map_or(line.cap, |b| b.at(self.reading) as f64)
    }

    /// The checkpoint a unit's seed reports at `at` in `mode`.
    fn checkpoint(&self, id: &str, seed: u64, mode: Mode, at: At) -> Option<&'a CheckpointRec> {
        let line = self.line(id, seed, mode)?;
        match at {
            At::R(m) => match mode {
                Mode::Flash => {
                    let u = self.units.get(id)?;
                    u.flash
                        .get(&seed)
                        .and_then(|l| l.at(m))
                        .or_else(|| u.quality.get(&seed).and_then(|l| l.at(m)))
                }
                Mode::Quality => line.at(m),
            },
            At::Qt => line.at(self.qt(id, line)),
        }
    }

    /// What a unit reads at `at`, over `seeds` (all of its seeds when `None`).
    pub fn val(&self, id: &str, mode: Mode, at: At, seeds: Option<&BTreeSet<u64>>) -> Option<Val> {
        let own = self.seeds(id, mode);
        let use_seeds: Vec<u64> = own
            .iter()
            .copied()
            .filter(|s| seeds.is_none_or(|w| w.contains(s)))
            .collect();
        let cps: Vec<&CheckpointRec> = use_seeds
            .iter()
            .filter_map(|s| self.checkpoint(id, *s, mode, at))
            .collect();
        if cps.is_empty() {
            return None;
        }
        let mean = |v: Vec<f64>| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
        let finite = |x: f64| x.is_finite().then_some(x);
        let passed = cps
            .iter()
            .filter(|c| c.score.is_some_and(|s| s.passed))
            .count();
        let mut fam: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for c in &cps {
            if let Some(f) = &c.families {
                for (k, v) in f {
                    if let Some(v) = v.and_then(finite) {
                        fam.entry(k.clone()).or_default().push(v);
                    }
                }
            }
        }
        Some(Val {
            passed: 2 * passed > cps.len(),
            percent: mean(
                cps.iter()
                    .filter_map(|c| c.score.map(|s| s.percent))
                    .collect(),
            ),
            jnd: mean(
                cps.iter()
                    .filter_map(|c| c.score.and_then(|s| finite(s.jnd)))
                    .collect(),
            ),
            fam: fam
                .into_iter()
                .filter_map(|(k, v)| mean(v).map(|m| (k, m)))
                .collect(),
            mfcc: mean(
                cps.iter()
                    .filter_map(|c| c.score.and_then(|s| s.mfcc).and_then(finite))
                    .collect(),
            ),
            structure: mean(
                cps.iter()
                    .filter_map(|c| c.score.and_then(|s| s.structure))
                    .collect(),
            ),
            renders: cps.iter().map(|c| c.renders as f64).sum::<f64>() / cps.len() as f64,
            seeds: cps.len(),
        })
    }
}

/// A population: a name and its unit ids.
type Pop<'a> = (String, Vec<&'a str>);

/// The populations of `ids`: all (a GR3 dev copy of a pair left out), each set, and with `fine` each stratum.
fn populations<'a>(ids: &[&'a str], meta: &dyn Fn(&str) -> Meta, fine: bool) -> Vec<Pop<'a>> {
    let mut out: Vec<Pop<'a>> = vec![(
        "all".to_owned(),
        ids.iter()
            .copied()
            .filter(|id| !meta(id).duplicate)
            .collect(),
    )];
    let mut sets: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut strata: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for id in ids {
        let m = meta(id);
        sets.entry(format!("set {}", m.set)).or_default().push(id);
        for s in m.strata {
            strata.entry(s).or_default().push(id);
        }
    }
    let order = [
        "pairs",
        "gr3-dev",
        "bass",
        "synth-gen",
        "synth-ds2",
        "other",
    ];
    for s in order {
        if let Some(v) = sets.remove(&format!("set {s}")) {
            out.push((format!("set {s}"), v));
        }
    }
    out.extend(sets);
    if fine {
        out.extend(strata);
    }
    out
}

fn f(x: f64, d: usize) -> String {
    if x.is_nan() {
        "–".to_owned()
    } else if x.is_infinite() {
        if x > 0.0 { "∞" } else { "−∞" }.to_owned()
    } else {
        let s = format!("{x:.d$}");
        // A value that rounds to zero prints without a sign.
        match s.strip_prefix('-') {
            Some(rest) if rest.chars().all(|c| c == '0' || c == '.') => rest.to_owned(),
            _ => s,
        }
    }
}

fn ci(c: Option<(f64, f64)>, d: usize) -> String {
    c.map_or_else(
        || "–".to_owned(),
        |(lo, hi)| format!("{}–{}", f(lo, d), f(hi, d)),
    )
}

/// The median of a column over `vals` and its cluster-bootstrap interval.
fn median_ci(
    vals: &[(&str, Val)],
    col: Col,
    meta: &dyn Fn(&str) -> Meta,
) -> (f64, Option<(f64, f64)>) {
    let mut clusters: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut all = Vec::new();
    for (id, v) in vals {
        if let Some(x) = col.of(v) {
            clusters.entry(meta(id).cluster).or_default().push(x);
            all.push(x);
        }
    }
    let c: Vec<Vec<f64>> = clusters.into_values().collect();
    (
        stats::median(&all),
        stats::bootstrap_median(&c, BOOTSTRAP_RESAMPLES, BOOTSTRAP_SEED),
    )
}

/// One curve row's numbers.
fn curve_row(vals: &[(&str, Val)], meta: &dyn Fn(&str) -> Meta) -> (String, Value) {
    let n = vals.len();
    let passed = vals.iter().filter(|(_, v)| v.passed).count();
    let w = stats::wilson(passed, n);
    let mut s = format!(
        " {n} | {passed} ({} %, {}–{}) |",
        f(100.0 * passed as f64 / n.max(1) as f64, 1),
        f(100.0 * w.0, 1),
        f(100.0 * w.1, 1)
    );
    let mut j = json!({"n": n, "passed": passed, "wilson": [w.0, w.1]});
    for col in CI_COLS {
        let (m, c) = median_ci(vals, col, meta);
        let d = if matches!(col, Col::Jnd | Col::Fam(A)) {
            2
        } else {
            3
        };
        let _ = write!(s, " {} ({}) |", f(m, d), ci(c, d));
        j[col.label()] = json!({"median": m, "ci": c.map(|(a, b)| [a, b])});
    }
    for col in INFO_COLS {
        let all: Vec<f64> = vals.iter().filter_map(|(_, v)| col.of(v)).collect();
        let m = stats::median(&all);
        let _ = write!(s, " {} |", f(m, if col == Col::Structure { 1 } else { 3 }));
        j[col.label()] = json!({"median": m});
    }
    (s, j)
}

fn curve_header(first: &str) -> String {
    let mut s = format!("| {first} | n | Pass (95 % CI) |");
    for col in CI_COLS {
        let _ = write!(s, " {}, median (95 % CI) |", col.label());
    }
    for col in INFO_COLS {
        let _ = write!(s, " {}, median |", col.label());
    }
    let cols = 3 + CI_COLS.len() + INFO_COLS.len();
    let _ = write!(s, "\n|{}", " --- |".repeat(cols));
    s
}

/// The marks of `mode` an arm reads in its curve.
fn marks(mode: Mode) -> Vec<At> {
    match mode {
        Mode::Flash => FLASH_MARKS.iter().map(|m| At::R(*m)).collect(),
        Mode::Quality => FLASH_MARKS
            .iter()
            .chain(QUALITY_MARKS.iter())
            .map(|m| At::R(*m))
            .chain([At::Qt])
            .collect(),
    }
}

/// The verdict mark of `mode`.
fn verdict_at(mode: Mode) -> At {
    match mode {
        Mode::Flash => At::R(FLASH_CAP),
        Mode::Quality => At::Qt,
    }
}

/// The rank-sum of `members` over `cands` (lane HOM's `rank-sum/1`, `enth_analysis::heldout::aggregate_scores`,
/// reproduced here because xtask stays light): per member, ranks by distance (equal distances in index order, a
/// missing one last), summed; the candidate with the lowest sum wins, the lower index on a tie.
pub fn rank_sum_best(cands: &[&CheckpointRec], members: &[String]) -> Option<usize> {
    if cands.is_empty() {
        return None;
    }
    let mut sums = vec![0usize; cands.len()];
    for m in members {
        let scores: Vec<f64> = cands
            .iter()
            .map(|c| c.family(m).unwrap_or(f64::NAN))
            .collect();
        let mut idx: Vec<usize> = (0..cands.len()).collect();
        idx.sort_by(|&i, &j| {
            (scores[i].is_nan(), scores[i])
                .partial_cmp(&(scores[j].is_nan(), scores[j]))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for (rank, i) in idx.into_iter().enumerate() {
            sums[i] += rank;
        }
    }
    (0..cands.len()).min_by_key(|&i| (sums[i], i))
}

/// The disagreement rates of one arm and mode (over runs: a target and a seed).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rates {
    /// Runs whose emulated held-out pick is another (earlier) checkpoint than the objective's latest best.
    pub pick: (usize, usize),
    /// Steps where the objective fell by more than the tie band and the held-out rank got worse.
    pub step: (usize, usize),
    /// Runs whose `sound/1` at the verdict mark is 10 points or more below their best mark.
    pub lapse: (usize, usize),
    /// Read by the emulated pick instead: (passes, scored runs, median JND).
    pub pick_reading: (usize, usize, f64),
    /// Read by the objective's latest best, over the same runs.
    pub latest_reading: (usize, usize, f64),
}

/// The rates of `arm` in `mode`.
pub fn rates(arm: &Arm<'_>, mode: Mode, opts: &Opts) -> Rates {
    let mut r = Rates::default();
    let (mut pick_j, mut latest_j) = (Vec::new(), Vec::new());
    for id in arm.ids(mode) {
        for seed in arm.seeds(id, mode) {
            let Some(line) = arm.line(id, seed, mode) else {
                continue;
            };
            let until = match mode {
                Mode::Flash => FLASH_CAP,
                Mode::Quality => arm.qt(id, line),
            };
            let Some(last) = arm.checkpoint(id, seed, mode, verdict_at(mode)) else {
                continue;
            };
            let arc: Vec<&CheckpointRec> = line
                .checkpoints
                .iter()
                .filter(|c| c.mark <= until && !c.patch_sha256.is_empty())
                .collect();
            // Lapse.
            if let Some(at_cap) = last.score.map(|s| s.percent) {
                let best = arc
                    .iter()
                    .filter_map(|c| c.score.map(|s| s.percent))
                    .fold(f64::NEG_INFINITY, f64::max);
                r.lapse.1 += 1;
                r.lapse.0 += usize::from(best - at_cap >= LAPSE_POINTS);
            }
            // Pick: the archive's distinct candidates (each at its last mark), with families.
            let mut distinct: Vec<&CheckpointRec> = Vec::new();
            for c in arc.iter().filter(|c| c.families.is_some()) {
                distinct.retain(|d| d.patch_sha256 != c.patch_sha256);
                distinct.push(c);
            }
            distinct.sort_by(|a, b| a.mark.total_cmp(&b.mark));
            if let Some(p) = rank_sum_best(&distinct, &opts.pick) {
                r.pick.1 += 1;
                let picked = distinct[p];
                r.pick.0 += usize::from(picked.patch_sha256 != last.patch_sha256);
                if let (Some(a), Some(b)) = (picked.score, last.score) {
                    r.pick_reading.0 += usize::from(a.passed);
                    r.latest_reading.0 += usize::from(b.passed);
                    r.pick_reading.1 += 1;
                    r.latest_reading.1 += 1;
                    pick_j.push(a.jnd);
                    latest_j.push(b.jnd);
                }
            }
            // Step: neighbouring marks.
            for w in arc.windows(2) {
                let (e, l) = (w[0], w[1]);
                let (Some(oe), Some(ol)) = (e.objective, l.objective) else {
                    continue;
                };
                if !(oe.is_finite() && ol.is_finite())
                    || ol >= oe - opts.tie_band
                    || e.families.is_none()
                    || l.families.is_none()
                {
                    continue;
                }
                r.step.1 += 1;
                r.step.0 += usize::from(rank_sum_best(&[e, l], &opts.pick) == Some(0));
            }
        }
    }
    r.pick_reading.2 = stats::median(&pick_j);
    r.latest_reading.2 = stats::median(&latest_j);
    r
}

fn rate_text(name: &str, (k, n): (usize, usize), what: &str) -> String {
    let w = stats::wilson(k, n);
    format!(
        "| {name} | {k} of {n} | {} % ({}–{}) | {what} |",
        f(100.0 * k as f64 / n.max(1) as f64, 1),
        f(100.0 * w.0, 1),
        f(100.0 * w.1, 1)
    )
}

/// CPU seconds per render over an arm's records of `mode`, and the machines they ran on.
fn cpu_per_render(arm: &Arm<'_>, mode: Mode) -> (Option<f64>, BTreeSet<String>) {
    let (mut cpu, mut renders) = (0.0, 0.0);
    let mut runs_seen = BTreeSet::new();
    for id in arm.ids(mode) {
        for seed in arm.seeds(id, mode) {
            if let Some(l) = arm.line(id, seed, mode)
                && let Some(c) = l.machine.cpu_s
                && (mode == Mode::Quality || l.cap <= FLASH_CAP)
            {
                cpu += c;
                renders += l.fin.renders as f64;
                runs_seen.insert(l.run_id.clone());
            }
        }
    }
    let machines = arm
        .data
        .runs
        .headers
        .iter()
        .filter(|h| runs_seen.contains(&h.run_id))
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
    ((renders > 0.0).then(|| cpu / renders), machines)
}

/// The run lines' header facts of an arm.
fn header_text(arm: &Arm<'_>, s: &mut String) -> Value {
    let hs = &arm.data.runs.headers;
    let set = |f: &dyn Fn(&runs::RunLine) -> Option<String>| -> Vec<String> {
        hs.iter()
            .filter_map(f)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    let builds = set(&|h| {
        h.raw
            .pointer("/header/build/commit")
            .and_then(Value::as_str)
            .map(|c| {
                let dirty = h
                    .raw
                    .pointer("/header/build/dirty")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                format!(
                    "{}{}",
                    &c[..c.len().min(12)],
                    if dirty { "+dirty" } else { "" }
                )
            })
    });
    let objectives = set(&|h| {
        h.raw
            .get("objective")
            .or_else(|| h.raw.pointer("/header/objective"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    });
    let notes = set(&|h| {
        h.raw
            .pointer("/header/note")
            .and_then(Value::as_str)
            .map(str::to_owned)
    });
    let selection = set(&|h| {
        h.raw
            .get("selection")
            .and_then(Value::as_str)
            .map(str::to_owned)
    });
    let cfgs = set(&|h| {
        h.raw.get("cfg").map(|c| {
            let mut c = c.clone();
            if let Some(o) = c.as_object_mut() {
                o.remove("seed");
            }
            c.to_string()
        })
    });
    let seeds = set(&|h| h.seed().map(|x| x.to_string()));
    let sets_sha = set(&|h| {
        h.raw
            .pointer("/header/sets/sets.toml")
            .or_else(|| h.raw.pointer("/header/set/sha256"))
            .and_then(Value::as_str)
            .map(|x| x[..x.len().min(12)].to_owned())
    });
    let budgets_sha = set(&|h| {
        h.raw
            .pointer("/header/budgets/sha256")
            .and_then(Value::as_str)
            .map(|x| x[..x.len().min(12)].to_owned())
    });
    let banks = set(&|h| {
        h.raw
            .pointer("/bank/sha256")
            .and_then(Value::as_str)
            .map(|x| x[..x.len().min(12)].to_owned())
    });
    let proposers = set(&|h| {
        h.raw
            .get("proposer")
            .and_then(Value::as_str)
            .map(str::to_owned)
    });
    let arms = set(&|h| Some(h.arm.clone()));
    let or_none = |v: &[String]| {
        if v.is_empty() {
            "not recorded".to_owned()
        } else {
            v.join(", ")
        }
    };
    let (merged, replaced, moved) = arm.data.runs.rescored;
    if merged > 0 {
        let _ = writeln!(
            s,
            "- **Rescored:** families merged into {merged} checkpoints by `enth-datagen gr3 rescore`; its `sound/1` replaced \
             the recorded one on {replaced} (largest change {} points): the scorer moved since the run's build, and \
             every arm is read with one scorer",
            f(moved, 2)
        );
    }
    let _ = writeln!(
        s,
        "- **Runs:** {} ({})",
        hs.len(),
        hs.iter()
            .map(|h| h.run_id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        s,
        "- **Kit arm:** {}; **builds:** {}",
        arms.join(", "),
        or_none(&builds)
    );
    let _ = writeln!(
        s,
        "- **Objective (metric id):** {}{}",
        or_none(&objectives),
        if objectives.is_empty() && !notes.is_empty() {
            format!(" (the run notes say: {})", notes.join(" | "))
        } else {
            String::new()
        }
    );
    let _ = writeln!(
        s,
        "- **Selection:** {} (the reading at a mark is the objective's best; lane SEL's held-out pick is emulated below)",
        if selection.is_empty() {
            "objective-best".to_owned()
        } else {
            selection.join(", ")
        }
    );
    let _ = writeln!(s, "- **Settings (cfg less the seed):** {}", or_none(&cfgs));
    let _ = writeln!(
        s,
        "- **Seeds:** {}; **sets.toml:** {}; **budgets:** {}",
        or_none(&seeds),
        or_none(&sets_sha),
        or_none(&budgets_sha)
    );
    let _ = writeln!(
        s,
        "- **Bank:** {}; **proposer (model):** {}",
        or_none(&banks),
        or_none(&proposers)
    );
    let mut cpu = json!({});
    for mode in [Mode::Flash, Mode::Quality] {
        let (c, m) = cpu_per_render(arm, mode);
        if let Some(c) = c {
            let _ = writeln!(
                s,
                "- **CPU per render, {}:** {} ms on {}",
                mode.name(),
                f(1000.0 * c, 2),
                m.into_iter().collect::<Vec<_>>().join("; ")
            );
            cpu[mode.name()] = json!(c);
        }
    }
    json!({"runs": hs.iter().map(|h| h.run_id.clone()).collect::<Vec<_>>(), "builds": builds, "objective": objectives,
           "selection": selection, "seeds": seeds, "sets_sha256": sets_sha, "bank": banks, "proposer": proposers,
           "cpu_per_render_s": cpu})
}

/// One arm's part of the report: the header, the curves, the strata, the rates, quality against flash.
pub fn arm_report(arm: &Arm<'_>, opts: &Opts, s: &mut String) -> Value {
    let meta = |id: &str| arm.meta(id);
    let _ = writeln!(s, "## Arm {}\n", arm.name);
    let header = header_text(arm, s);
    let mut j = json!({"name": arm.name, "header": header});
    for mode in [Mode::Flash, Mode::Quality] {
        let ids = arm.ids(mode);
        if ids.is_empty() {
            let _ = writeln!(s, "\n### {} {}: no records\n", arm.name, mode.name());
            continue;
        }
        let pops = populations(&ids, &meta, true);
        let _ = writeln!(
            s,
            "\n### {} {}: the checkpoint curve ({} targets; a bass base resampled whole)\n",
            arm.name,
            mode.name(),
            pops[0].1.len()
        );
        let _ = writeln!(s, "{}", curve_header("Mark (renders)"));
        let mut curve = Vec::new();
        for at in marks(mode) {
            let vals: Vec<(&str, Val)> = pops[0]
                .1
                .iter()
                .filter_map(|id| arm.val(id, mode, at, None).map(|v| (*id, v)))
                .collect();
            if vals.is_empty() {
                continue;
            }
            let (row, rj) = curve_row(&vals, &meta);
            let _ = writeln!(s, "| {} |{row}", at.label(arm.reading));
            curve.push(json!({"at": at.label(arm.reading), "row": rj}));
        }
        // Per set and stratum at the verdict mark (and flash's early mark).
        let ats: Vec<At> = match mode {
            Mode::Flash => vec![At::R(250.0), At::R(FLASH_CAP)],
            Mode::Quality => vec![At::Qt],
        };
        let mut strata_j = Vec::new();
        for at in ats {
            let _ = writeln!(
                s,
                "\n{} {} at {}, per set and stratum:\n",
                arm.name,
                mode.name(),
                at.label(arm.reading)
            );
            let _ = writeln!(s, "{}", curve_header("Stratum"));
            for (name, pop) in &pops {
                let vals: Vec<(&str, Val)> = pop
                    .iter()
                    .filter_map(|id| arm.val(id, mode, at, None).map(|v| (*id, v)))
                    .collect();
                if vals.is_empty() {
                    continue;
                }
                let (row, rj) = curve_row(&vals, &meta);
                let _ = writeln!(s, "| {name} |{row}");
                strata_j.push(json!({"at": at.label(arm.reading), "stratum": name, "row": rj}));
            }
        }
        // Rates.
        let r = rates(arm, mode, opts);
        let _ = writeln!(
            s,
            "\n{} {}: disagreement rates (over runs, a target and a seed; pick by rank-sum over {}; tie band {}):\n",
            arm.name,
            mode.name(),
            opts.pick.join(", "),
            opts.tie_band
        );
        let _ = writeln!(
            s,
            "| Rate | Count | Share (95 % CI) | Definition |\n| --- | --- | --- | --- |"
        );
        let _ = writeln!(
            s,
            "{}",
            rate_text(
                "Pick",
                r.pick,
                "the held-out pick returns an earlier checkpoint than the objective's latest best"
            )
        );
        let _ = writeln!(
            s,
            "{}",
            rate_text(
                "Step",
                r.step,
                "the objective fell by more than the tie band between neighbouring marks and the held-out rank got worse"
            )
        );
        let _ = writeln!(
            s,
            "{}",
            rate_text(
                "Lapse",
                r.lapse,
                "sound/1 at the verdict mark 10 points or more below the run's best mark"
            )
        );
        let _ = writeln!(
            s,
            "\nRead by the emulated pick instead of the objective's best at the verdict mark: {} of {} pass, median JND {} \
             (the objective's best: {} of {}, {}).",
            r.pick_reading.0,
            r.pick_reading.1,
            f(r.pick_reading.2, 2),
            r.latest_reading.0,
            r.latest_reading.1,
            f(r.latest_reading.2, 2)
        );
        let mut mj = json!({"curve": curve, "strata": strata_j, "rates": {
            "pick": [r.pick.0, r.pick.1], "step": [r.step.0, r.step.1], "lapse": [r.lapse.0, r.lapse.1],
            "pick_reading": [r.pick_reading.0, r.pick_reading.1, r.pick_reading.2],
            "latest_reading": [r.latest_reading.0, r.latest_reading.1, r.latest_reading.2]}});
        if mode == Mode::Quality {
            mj["quality_vs_flash"] = quality_vs_flash(arm, s);
        }
        j[mode.name()] = mj;
    }
    j
}

/// Quality against flash inside one run (`GS2b`, "quality is worth its minutes"): per unit, its candidate at `Q_t`
/// against the same run's at 4,000 renders, by `sound/1` and by B and C.
fn quality_vs_flash(arm: &Arm<'_>, s: &mut String) -> Value {
    let _ = writeln!(
        s,
        "\n{} quality against flash inside one run (the candidate at Q_t against the same run's at 4,000):\n",
        arm.name
    );
    let _ = writeln!(
        s,
        "| Measure | Targets | Closer at Q_t (95 % CI) | Farther (95 % CI) | Same |\n| --- | --- | --- | --- | --- |"
    );
    let mut out = json!({});
    for col in [Col::Jnd, Col::Fam(B), Col::Fam(C), Col::Fam(C2)] {
        let (mut closer, mut farther, mut same) = (0, 0, 0);
        for id in arm.ids(Mode::Quality) {
            if arm.meta(id).duplicate {
                continue;
            }
            let (Some(q), Some(fl)) = (
                arm.val(id, Mode::Quality, At::Qt, None),
                arm.val(id, Mode::Quality, At::R(FLASH_CAP), None),
            ) else {
                continue;
            };
            match (col.of(&q), col.of(&fl)) {
                (Some(a), Some(b)) if a < b => closer += 1,
                (Some(a), Some(b)) if a > b => farther += 1,
                (Some(_), Some(_)) => same += 1,
                _ => {}
            }
        }
        let n = closer + farther + same;
        let (wc, wf) = (stats::wilson(closer, n), stats::wilson(farther, n));
        let _ = writeln!(
            s,
            "| {} | {n} | {closer} ({} %, {}–{}) | {farther} ({} %, {}–{}) | {same} |",
            col.label(),
            f(100.0 * closer as f64 / n.max(1) as f64, 1),
            f(100.0 * wc.0, 1),
            f(100.0 * wc.1, 1),
            f(100.0 * farther as f64 / n.max(1) as f64, 1),
            f(100.0 * wf.0, 1),
            f(100.0 * wf.1, 1),
        );
        out[col.label()] = json!({"n": n, "closer": closer, "farther": farther, "same": same});
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Two arms
// ---------------------------------------------------------------------------------------------------------------

/// A raw family read as a paired ratio: per unit `r = ln(d_B / d_A)`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ratio {
    /// Units with both distances.
    pub n: usize,
    /// The median of `r`.
    pub median: f64,
    /// Its bootstrap interval.
    pub ci: Option<(f64, f64)>,
    /// Wilcoxon on `−r` (positive: B is closer).
    pub wilcoxon: stats::SignedRank,
    /// Units where B is closer, farther.
    pub closer: usize,
    /// Farther.
    pub farther: usize,
}

impl Ratio {
    /// "Percent closer" of a log-ratio: `(1 − e^r) × 100`.
    pub fn pct(r: f64) -> f64 {
        100.0 * (1.0 - r.exp())
    }

    fn text(&self) -> String {
        let w = stats::wilson(self.closer, self.n);
        format!(
            "{} % ({}), p {}, closer on {} of {} ({}–{} %)",
            f(Ratio::pct(self.median), 1),
            self.ci.map_or_else(
                || "–".to_owned(),
                |(lo, hi)| format!("{}–{}", f(Ratio::pct(hi), 1), f(Ratio::pct(lo), 1))
            ),
            f(self.wilcoxon.p_greater, 4),
            self.closer,
            self.n,
            f(100.0 * w.0, 0),
            f(100.0 * w.1, 0)
        )
    }
}

/// `ln(b / a)` with zeros read as limits: both zero is 0, one zero is ±∞.
pub fn log_ratio(a: f64, b: f64) -> f64 {
    match (a == 0.0, b == 0.0) {
        (true, true) => 0.0,
        (true, false) => f64::INFINITY,
        (false, true) => f64::NEG_INFINITY,
        _ => (b / a).ln(),
    }
}

/// The signed-rank test of `x` with infinities kept as the largest magnitudes (ranks are all the test reads).
fn signed_rank_inf(x: &[f64]) -> stats::SignedRank {
    let top = x
        .iter()
        .filter(|v| v.is_finite())
        .fold(0.0f64, |m, v| m.max(v.abs()))
        + 1.0;
    let y: Vec<f64> = x
        .iter()
        .map(|v| {
            if v.is_infinite() {
                top.copysign(*v)
            } else {
                *v
            }
        })
        .collect();
    stats::signed_rank(&y)
}

/// Per family: every unit's log-ratio, and the same per bootstrap cluster.
type RatioAcc = (Vec<f64>, BTreeMap<String, Vec<f64>>);

/// One paired row.
#[derive(Clone, Debug, PartialEq)]
pub struct Paired {
    /// Units in both arms with a reading in each.
    pub pairs: usize,
    /// Passes in A, in B.
    pub passed: (usize, usize),
    /// `McNemar`.
    pub mcnemar: stats::McNemar,
    /// Wilcoxon on `JND_A − JND_B` (positive: B is closer).
    pub wilcoxon: stats::SignedRank,
    /// Hodges–Lehmann on the same.
    pub hl: Option<stats::HodgesLehmann>,
    /// B, C and beside them, by id.
    pub ratios: BTreeMap<&'static str, Ratio>,
}

/// B (the change) against A (the baseline) over `ids`, at `at` in `mode` (each side at its own mark for `At::Qt`), on
/// the seeds both ran. `b_at` reads B elsewhere (the equal-CPU reading).
pub fn paired(
    a: &Arm<'_>,
    b: &Arm<'_>,
    ids: &[&str],
    mode: Mode,
    at: At,
    b_at: Option<&BTreeMap<String, At>>,
) -> Paired {
    let (mut pa, mut pb, mut a_only, mut b_only, mut pairs) = (0, 0, 0, 0, 0);
    let mut d = Vec::new();
    let mut r: BTreeMap<&'static str, RatioAcc> = BTreeMap::new();
    for id in ids {
        let common: BTreeSet<u64> = a
            .seeds(id, mode)
            .intersection(&b.seeds(id, mode))
            .copied()
            .collect();
        if common.is_empty() {
            continue;
        }
        let bat = b_at.and_then(|m| m.get(*id)).copied().unwrap_or(at);
        let (Some(x), Some(y)) = (
            a.val(id, mode, at, Some(&common)),
            b.val(id, mode, bat, Some(&common)),
        ) else {
            continue;
        };
        pairs += 1;
        pa += usize::from(x.passed);
        pb += usize::from(y.passed);
        match (x.passed, y.passed) {
            (true, false) => a_only += 1,
            (false, true) => b_only += 1,
            _ => {}
        }
        if let (Some(ja), Some(jb)) = (x.jnd, y.jnd) {
            d.push(ja - jb);
        }
        for fam in [B, C, C2, MODSPEC] {
            if let (Some(da), Some(db)) = (x.fam.get(fam), y.fam.get(fam)) {
                let lr = log_ratio(*da, *db);
                let e = r.entry(fam).or_default();
                e.0.push(lr);
                e.1.entry(a.meta(id).cluster).or_default().push(lr);
            }
        }
    }
    let ratios = r
        .into_iter()
        .map(|(k, (v, cl))| {
            let neg: Vec<f64> = v.iter().map(|x| -x).collect();
            let clusters: Vec<Vec<f64>> = cl.into_values().collect();
            (
                k,
                Ratio {
                    n: v.len(),
                    median: stats::median(&v),
                    ci: stats::bootstrap_median(&clusters, BOOTSTRAP_RESAMPLES, BOOTSTRAP_SEED),
                    wilcoxon: signed_rank_inf(&neg),
                    closer: v.iter().filter(|x| **x < 0.0).count(),
                    farther: v.iter().filter(|x| **x > 0.0).count(),
                },
            )
        })
        .collect();
    Paired {
        pairs,
        passed: (pa, pb),
        mcnemar: stats::mcnemar(a_only, b_only),
        wilcoxon: stats::signed_rank(&d),
        hl: stats::hodges_lehmann(&d),
        ratios,
    }
}

/// Which way a test points at `ALPHA`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Favours {
    /// The change (B).
    Change,
    /// The baseline (A).
    Baseline,
    /// Neither.
    Neither,
}

impl Paired {
    /// The primary: Wilcoxon on `sound/1` JND.
    pub fn primary(&self) -> Favours {
        if self.wilcoxon.n > 0 && self.wilcoxon.p_greater < ALPHA {
            Favours::Change
        } else if self.wilcoxon.n > 0 && self.wilcoxon.p_less < ALPHA {
            Favours::Baseline
        } else {
            Favours::Neither
        }
    }

    /// The secondary: `McNemar` on passes.
    pub fn secondary(&self) -> Favours {
        if self.mcnemar.p_b_better < ALPHA {
            Favours::Change
        } else if self.mcnemar.p_a_better < ALPHA {
            Favours::Baseline
        } else {
            Favours::Neither
        }
    }

    /// A guard (B or C) that favours the baseline: Wilcoxon on its log-ratio.
    pub fn guard_against(&self) -> Vec<&'static str> {
        GUARDS
            .iter()
            .filter(|g| {
                self.ratios
                    .get(*g)
                    .is_some_and(|r| r.wilcoxon.n > 0 && r.wilcoxon.p_less < ALPHA)
            })
            .copied()
            .collect()
    }
}

/// The verdict of one mode (docs/s2b-eval.md, "The decision rule").
#[allow(
    clippy::struct_excessive_bools,
    reason = "the rule's own four answers, printed as they are"
)]
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    /// Measured in this mode (both arms have its records).
    pub measured: bool,
    /// Wins in the mode.
    pub wins: bool,
    /// Loses in the mode.
    pub loses: bool,
    /// The Hodges–Lehmann estimate at the verdict mark favours the change (> 0).
    pub leans: bool,
}

/// The verdict of `mode` from its readings at the verdict mark and, in flash, at 250 renders.
pub fn verdict(at_verdict: &Paired, early: Option<&Paired>) -> Verdict {
    let measured = at_verdict.pairs > 0;
    let wins = measured
        && at_verdict.primary() == Favours::Change
        && at_verdict.secondary() != Favours::Baseline
        && at_verdict.guard_against().is_empty();
    let lose = |p: &Paired| {
        p.pairs > 0 && (p.primary() == Favours::Baseline || p.secondary() == Favours::Baseline)
    };
    Verdict {
        measured,
        wins,
        loses: lose(at_verdict) || early.is_some_and(lose),
        leans: at_verdict.hl.is_some_and(|h| h.estimate > 0.0),
    }
}

fn paired_header() -> String {
    format!(
        "| Stratum | Pairs | Pass A | Pass B | A only | B only | McNemar p (B better / A better) | Wilcoxon n, W+ | p (B closer / A closer) | HL Δ JND (95 % CI) | B {B}: % closer (CI), p, share | C {C} | C {C2} |\n|{}",
        " --- |".repeat(13)
    )
}

fn paired_row(name: &str, p: &Paired) -> String {
    let hl = p.hl.map_or_else(
        || "–".to_owned(),
        |h| format!("{} ({} to {})", f(h.estimate, 2), f(h.lo, 2), f(h.hi, 2)),
    );
    let ratio = |k: &str| p.ratios.get(k).map_or_else(|| "–".to_owned(), Ratio::text);
    format!(
        "| {name} | {} | {} | {} | {} | {} | {} / {} | {}, {} | {} / {} | {hl} | {} | {} | {} |",
        p.pairs,
        p.passed.0,
        p.passed.1,
        p.mcnemar.a_only,
        p.mcnemar.b_only,
        f(p.mcnemar.p_b_better, 4),
        f(p.mcnemar.p_a_better, 4),
        p.wilcoxon.n,
        f(p.wilcoxon.w_plus, 1),
        f(p.wilcoxon.p_greater, 4),
        f(p.wilcoxon.p_less, 4),
        ratio(B),
        ratio(C),
        ratio(C2),
    )
}

fn paired_json(p: &Paired) -> Value {
    json!({
        "pairs": p.pairs, "passed": [p.passed.0, p.passed.1],
        "mcnemar": {"a_only": p.mcnemar.a_only, "b_only": p.mcnemar.b_only, "p_b_better": p.mcnemar.p_b_better, "p_a_better": p.mcnemar.p_a_better},
        "wilcoxon": {"n": p.wilcoxon.n, "w_plus": p.wilcoxon.w_plus, "p_greater": p.wilcoxon.p_greater, "p_less": p.wilcoxon.p_less},
        "hl": p.hl.map(|h| json!({"estimate": h.estimate, "lo": h.lo, "hi": h.hi})),
        "ratios": p.ratios.iter().map(|(k, r)| (k.to_string(), json!({"n": r.n, "median_log_ratio": r.median,
            "percent_closer": Ratio::pct(r.median), "ci_log_ratio": r.ci.map(|(a, b)| [a, b]),
            "p_b_closer": r.wilcoxon.p_greater, "p_a_closer": r.wilcoxon.p_less, "closer": r.closer, "farther": r.farther})))
            .collect::<serde_json::Map<_, _>>(),
    })
}

/// The units both arms read in `mode`, a GR3 dev copy of a pair kept apart.
fn common_ids<'a>(a: &'a Arm<'_>, b: &Arm<'_>, mode: Mode) -> Vec<&'a str> {
    let bset: BTreeSet<&str> = b.ids(mode).into_iter().collect();
    a.ids(mode)
        .into_iter()
        .filter(|id| bset.contains(id))
        .collect()
}

/// Per unit, where B reads at equal CPU: the mark at or below A's CPU budget at `at`, converted by each arm's CPU per
/// render on that unit (the seed-1 line of `mode`).
fn equal_cpu(a: &Arm<'_>, b: &Arm<'_>, ids: &[&str], mode: Mode, at: At) -> BTreeMap<String, At> {
    let mut out = BTreeMap::new();
    for id in ids {
        let (Some(la), Some(lb)) = (a.line(id, 1, mode), b.line(id, 1, mode)) else {
            continue;
        };
        let (Some(ca), Some(cb), Some(cp)) = (
            la.cpu_per_render(),
            lb.cpu_per_render(),
            a.checkpoint(id, 1, mode, at),
        ) else {
            continue;
        };
        let want = cp.renders as f64 * ca / cb;
        if let Some(c) = lb.at_most(want) {
            out.insert((*id).to_owned(), At::R(c.mark));
        }
    }
    out
}

/// The two-arm part: the paired tables, the verdicts and the gain table's row.
pub fn ab_report(a: &Arm<'_>, b: &Arm<'_>, s: &mut String) -> Value {
    let meta = |id: &str| a.meta(id);
    let _ = writeln!(
        s,
        "\n## {} (B, the change) against {} (A, the baseline)\n\nd = JND_A − JND_B and ratios ln(d_B / d_A): positive \
         JND differences and \"% closer\" favour B. A target with several seeds is one unit on the seeds both arms ran.",
        b.name, a.name
    );
    let mut j = json!({"a": a.name, "b": b.name});
    let mut verdicts: BTreeMap<&str, Verdict> = BTreeMap::new();
    let mut at_verdict: BTreeMap<&str, Paired> = BTreeMap::new();
    let mut flash_marks: Vec<(f64, Paired)> = Vec::new();
    for mode in [Mode::Flash, Mode::Quality] {
        let ids = common_ids(a, b, mode);
        if ids.is_empty() {
            let _ = writeln!(s, "\n### {}: no common targets\n", mode.name());
            verdicts.insert(
                mode.name(),
                Verdict {
                    measured: false,
                    wins: false,
                    loses: false,
                    leans: false,
                },
            );
            continue;
        }
        let pops = populations(&ids, &meta, true);
        let all = &pops[0].1;
        let mut mj = json!({});
        let ats: Vec<At> = match mode {
            Mode::Flash => FLASH_MARKS.iter().map(|m| At::R(*m)).collect(),
            Mode::Quality => QUALITY_MARKS
                .iter()
                .map(|m| At::R(*m))
                .chain([At::Qt])
                .collect(),
        };
        let _ = writeln!(s, "\n### {}: every mark, all targets\n", mode.name());
        let _ = writeln!(s, "{}", paired_header().replacen("Stratum", "Mark", 1));
        let mut rows = Vec::new();
        for at in &ats {
            let p = paired(a, b, all, mode, *at, None);
            if p.pairs == 0 {
                continue;
            }
            let _ = writeln!(s, "{}", paired_row(&at.label(a.reading), &p));
            rows.push(json!({"at": at.label(a.reading), "paired": paired_json(&p)}));
            if let (Mode::Flash, At::R(m)) = (mode, at) {
                flash_marks.push((*m, p));
            }
        }
        mj["marks"] = json!(rows);
        let vat = verdict_at(mode);
        let _ = writeln!(
            s,
            "\n### {} at {}, per set and stratum\n",
            mode.name(),
            vat.label(a.reading)
        );
        let _ = writeln!(s, "{}", paired_header());
        let mut strata = Vec::new();
        for (name, pop) in &pops {
            let p = paired(a, b, pop, mode, vat, None);
            if p.pairs == 0 {
                continue;
            }
            let _ = writeln!(s, "{}", paired_row(name, &p));
            strata.push(json!({"stratum": name, "paired": paired_json(&p)}));
        }
        mj["strata"] = json!(strata);
        let pv = paired(a, b, all, mode, vat, None);
        let early = (mode == Mode::Flash).then(|| paired(a, b, all, mode, At::R(250.0), None));
        let v = verdict(&pv, early.as_ref());
        // Equal CPU.
        let (ca, ma) = cpu_per_render(a, mode);
        let (cb, mb) = cpu_per_render(b, mode);
        let ratio = match (ca, cb) {
            (Some(x), Some(y)) if x > 0.0 => Some(y / x),
            _ => None,
        };
        let same_machine = ma == mb;
        let _ = writeln!(
            s,
            "\nCPU per render, {}: B/A = {}{}.",
            mode.name(),
            ratio.map_or_else(|| "–".to_owned(), |r| f(r, 3)),
            if same_machine {
                String::new()
            } else {
                format!(
                    " — **not comparable: the arms ran on different machines** (A: {}; B: {})",
                    ma.into_iter().collect::<Vec<_>>().join("; "),
                    mb.into_iter().collect::<Vec<_>>().join("; ")
                )
            }
        );
        if let Some(r) = ratio
            && same_machine
            && !(CPU_BAND.0..=CPU_BAND.1).contains(&r)
        {
            let eq = equal_cpu(a, b, all, mode, vat);
            let pe = paired(a, b, all, mode, vat, Some(&eq));
            let _ = writeln!(
                s,
                "The ratio leaves {}–{}: read again at equal CPU (B at the mark at or below A's CPU budget, per target):\n\n{}\n{}",
                CPU_BAND.0,
                CPU_BAND.1,
                paired_header(),
                paired_row("all, equal CPU", &pe)
            );
            mj["equal_cpu"] = paired_json(&pe);
        }
        mj["cpu_ratio"] = json!(ratio);
        mj["cpu_comparable"] = json!(same_machine);
        let _ = writeln!(
            s,
            "\n**Verdict, {}** (at {}{}): primary {:?}, secondary {:?}, guards against the change: {}. **{}**.",
            mode.name(),
            vat.label(a.reading),
            if mode == Mode::Flash {
                ", and 250 for a loss"
            } else {
                ""
            },
            pv.primary(),
            pv.secondary(),
            {
                let g = pv.guard_against();
                if g.is_empty() {
                    "none".to_owned()
                } else {
                    g.join(", ")
                }
            },
            if v.wins {
                "Wins"
            } else if v.loses {
                "Loses"
            } else {
                "Neither wins nor loses"
            }
        );
        mj["verdict"] = json!({"wins": v.wins, "loses": v.loses, "leans": v.leans});
        j[mode.name()] = mj;
        verdicts.insert(mode.name(), v);
        at_verdict.insert(mode.name(), pv);
    }
    // The adoption lines and the gain row.
    let vf = verdicts.get("flash").cloned();
    let vq = verdicts.get("quality").cloned();
    let measured_q = vq.as_ref().is_some_and(|v| v.measured);
    let wins_f = vf.as_ref().is_some_and(|v| v.wins);
    let loses_f = vf.as_ref().is_some_and(|v| v.loses);
    let adopted_q = if measured_q {
        let q = vq.as_ref().is_some_and(|v| v.wins);
        let not_lose_q = vq.as_ref().is_some_and(|v| !v.loses);
        Some(q || (wins_f && not_lose_q))
    } else {
        None
    };
    let (ca, _) = cpu_per_render(a, Mode::Flash);
    let (cb, _) = cpu_per_render(b, Mode::Flash);
    let cpu_ratio = match (ca, cb) {
        (Some(x), Some(y)) if x > 0.0 => Some(y / x),
        _ => None,
    };
    let comparable = cpu_per_render(a, Mode::Flash).1 == cpu_per_render(b, Mode::Flash).1;
    // "A flash run uses no more renders than base0's": the most renders any of B's flash runs used, against A's
    // flash cap (rounds end where they end below the cap, so comparing totals would flip on noise).
    let a_cap = a
        .units
        .values()
        .flat_map(|u| u.flash.values())
        .map(|t| t.cap)
        .fold(0.0f64, f64::max);
    let b_most = b
        .units
        .values()
        .flat_map(|u| u.flash.values())
        .map(|t| t.fin.renders as f64)
        .fold(0.0f64, f64::max);
    let no_more_renders = b_most <= a_cap;
    let cpu_ok = cpu_ratio.map(|r| r <= CPU_BAND.1).filter(|_| comparable);
    let on_in_flash = vf.as_ref().is_some_and(|v| v.measured)
        && !loses_f
        && no_more_renders
        && cpu_ok != Some(false);
    let carried = if !on_in_flash {
        "off"
    } else if wins_f {
        "yes"
    } else if vf.as_ref().is_some_and(|v| v.leans) {
        "partly"
    } else {
        "no"
    };
    let _ = writeln!(
        s,
        "\n**Adopted for quality** (rule 14; wins in quality, or the carry rule: wins in flash at 4,000 and does not lose in quality): {}.\n\
         **On in flash** (does not lose in flash, no more renders, CPU per render within 5 %): {}{}.\n\
         **Flash still works** (rule 15) holds when the change with every switch at its flash setting does not lose in flash: {}.",
        match adopted_q {
            Some(true) => "yes",
            Some(false) => "no",
            None => "not measured (no quality records in both arms)",
        },
        if on_in_flash { "yes" } else { "no" },
        match cpu_ok {
            None => " (CPU not compared: different machines or no reading)",
            _ => "",
        },
        if loses_f { "NO" } else { "yes" },
    );
    // The gain table's row.
    let jnd = |p: Option<&Paired>| -> String {
        p.map_or_else(
            || "–".to_owned(),
            |p| {
                format!(
                    "{:+} passes, {} ({}), {}",
                    p.passed.1 as i64 - p.passed.0 as i64,
                    p.hl.map_or_else(|| "–".to_owned(), |h| f(h.estimate, 2)),
                    p.hl.map_or_else(
                        || "–".to_owned(),
                        |h| format!("{} to {}", f(h.lo, 2), f(h.hi, 2))
                    ),
                    p.pairs
                )
            },
        )
    };
    let fm = |m: f64| flash_marks.iter().find(|(x, _)| *x == m).map(|(_, p)| p);
    let flash_cell = [250.0, 500.0, 4000.0]
        .iter()
        .map(|m| format!("{m}: {}", jnd(fm(*m))))
        .collect::<Vec<_>>()
        .join("; ");
    let bc = |p: Option<&Paired>| -> String {
        p.map_or_else(
            || "–".to_owned(),
            |p| {
                [B, C]
                    .iter()
                    .map(|k| {
                        p.ratios.get(k).map_or_else(
                            || format!("{k} –"),
                            |r| {
                                format!(
                                    "{k} {} % ({})",
                                    f(Ratio::pct(r.median), 1),
                                    r.ci.map_or_else(
                                        || "–".to_owned(),
                                        |(lo, hi)| format!(
                                            "{}–{}",
                                            f(Ratio::pct(hi), 1),
                                            f(Ratio::pct(lo), 1)
                                        )
                                    )
                                )
                            },
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            },
        )
    };
    let metric = b
        .data
        .runs
        .headers
        .iter()
        .filter_map(|h| h.raw.get("objective").and_then(Value::as_str))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join(", ");
    let row = format!(
        "| # | {} (lane, build) | {} | {} | {} | quality {}; flash 4,000 {} | {} | {} | {} |",
        b.name,
        if metric.is_empty() {
            "not recorded"
        } else {
            &metric
        },
        jnd(at_verdict.get("quality")),
        flash_cell,
        bc(at_verdict.get("quality")),
        bc(fm(4000.0)),
        cpu_ratio.map_or_else(
            || "–".to_owned(),
            |r| format!(
                "{}{}",
                f(r, 2),
                if comparable { "" } else { " (machines differ)" }
            )
        ),
        if on_in_flash { "yes" } else { "no" },
        carried
    );
    let _ = writeln!(
        s,
        "\nThe gain table's row (docs/s2b-eval.md, \"The gain table\"; Δ JND is Hodges–Lehmann of JND_A − JND_B, positive \
         favours the change):\n\n| # | Change, lane, build | Metric id | Quality at `Q_t`: Δ passes, Δ JND (95 % interval), targets | \
         Flash at 250, 500, 4,000: Δ passes, Δ JND (interval), targets | B, C: percent closer (interval) | CPU ratio | On in flash? | \
         Carried over? |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- |\n{row}"
    );
    j["adopted_for_quality"] = json!(adopted_q);
    j["on_in_flash"] = json!(on_in_flash);
    j["carried_over"] = json!(carried);
    j["gain_row"] = json!(row);
    j
}

/// `cargo xtask gr3-report --s2b`.
pub fn report(args: &[String]) -> Result<(), String> {
    let mut kv: BTreeMap<&str, String> = BTreeMap::new();
    let mut json_out = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--s2b" => i += 1,
            "--json" => {
                json_out = true;
                i += 1;
            }
            k @ ("--a" | "--b" | "--reading" | "--tie-band" | "--pick" | "--budgets") => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| format!("{k} needs a value"))?;
                kv.insert(k, v.clone());
                i += 2;
            }
            other => {
                return Err(format!(
                    "gr3-report --s2b: unknown argument {other}\n{USAGE}"
                ));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let sets = s2b::read_sets(&s2b::s2b_dir(&root).join("sets.toml"))?;
    let gr3 = runs::read_manifest(&runs::gr3_dir(&root).join("synth.toml"))?;
    let metas = s2b::metas(&sets, &gr3);
    let budgets_path = kv.get("--budgets").map_or_else(
        || s2b::s2b_dir(&root).join("quality-budgets.toml"),
        PathBuf::from,
    );
    let budgets = budgets_path
        .is_file()
        .then(|| s2b::read_budgets(&budgets_path))
        .transpose()?;
    let mut opts = Opts::default();
    if let Some(r) = kv.get("--reading") {
        opts.reading = Reading::parse(r)?;
    }
    if let Some(t) = kv.get("--tie-band") {
        opts.tie_band = t
            .parse()
            .map_err(|_| format!("--tie-band: not a number: {t}"))?;
    }
    if let Some(p) = kv.get("--pick") {
        opts.pick = p.split(',').map(str::to_owned).collect();
    }
    let da = load_arm(kv.get("--a").ok_or(USAGE)?)?;
    let db = kv.get("--b").map(|s| load_arm(s)).transpose()?;
    let mut s = String::new();
    let _ = writeln!(
        s,
        "# S2b evaluation report (docs/s2b-eval.md; lane EVB's kit)\n\nsets.toml version {}, the ds2 half {}; budgets {}; \
         quality verdict at Q_t ({}); intervals: Wilson for shares, a {}-resample percentile bootstrap over targets (seed \
         {BOOTSTRAP_SEED:#x}) for medians.\n",
        sets.set_version,
        if sets.ds2_filled() {
            "filled"
        } else {
            "pending (the interim cores)"
        },
        budgets.as_ref().map_or_else(
            || "absent (Q_t read as each run's cap)".to_owned(),
            |b| format!("{} ({} targets)", &b.sha256[..12], b.targets.len())
        ),
        opts.reading.name(),
        BOOTSTRAP_RESAMPLES
    );
    for n in da
        .notes
        .iter()
        .chain(db.iter().flat_map(|d| d.notes.iter()))
    {
        eprintln!("gr3-report: {n}");
    }
    let arm_a = Arm::new(&da, &metas, budgets.as_ref(), opts.reading);
    let mut j = json!({"a": arm_report(&arm_a, &opts, &mut s)});
    if let Some(db) = &db {
        let arm_b = Arm::new(db, &metas, budgets.as_ref(), opts.reading);
        j["b"] = arm_report(&arm_b, &opts, &mut s);
        j["ab"] = ab_report(&arm_a, &arm_b, &mut s);
    }
    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&j).map_err(|e| e.to_string())?
        );
    } else {
        print!("{s}");
    }
    Ok(())
}

const USAGE: &str = "usage: cargo xtask gr3-report --s2b --a NAME=PATH[,PATH...] [--b NAME=PATH[,PATH...]] [--reading ab|gate]
       [--tie-band 0] [--pick sot/1,rms-env/1,modspec/1] [--budgets content/s2b-eval/quality-budgets.toml] [--json]
A PATH is a runs file or a directory of them (sidecars left out); FILE#NAME keeps the runs whose header names arm NAME.";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gr3::runs::parse_runs;

    /// A run line and its targets: `t(id, cap, marks)` with each mark's (passed, jnd, objective, sha, sot).
    type Mk = (f64, bool, f64, f64, &'static str, f64);

    fn run_text(run: &str, seed: u64, arm_name: &str, lines: &[(&str, f64, Vec<Mk>)]) -> String {
        let mut s = format!(
            "{{\"schema\":\"enth.gr3-run/1\",\"record\":\"run\",\"run_id\":\"{run}\",\"arm\":\"A\",\"mode\":\"renders\",\
             \"budget\":4000,\"workers\":8,\"split\":\"dev\",\"cfg\":{{\"seed\":{seed}}},\"objective\":\"x/1\",\
             \"machine\":{{\"cpu\":\"cpu\"}},\"header\":{{\"arm_name\":\"{arm_name}\"}}}}\n"
        );
        for (id, cap, marks) in lines {
            let cps: Vec<String> = marks
                .iter()
                .map(|(m, p, j, o, sha, sot)| {
                    format!(
                        "{{\"mark\":{m},\"renders\":{},\"objective\":{o},\"patch_sha256\":\"{sha}\",\
                         \"score\":{{\"percent\":{},\"jnd\":{j},\"passed\":{p}}},\
                         \"families\":{{\"logmel-jnd\":{j},\"mfcc-dtw/1\":{sot},\"sot/1\":{sot},\"rms-env/1\":{sot},\"modspec/1\":{sot}}}}}",
                        *m as usize,
                        if *p { 95.0 } else { 100.0 - 10.0 * j }
                    )
                })
                .collect();
            let _ = writeln!(
                s,
                "{{\"schema\":\"enth.gr3-run/1\",\"record\":\"target\",\"run_id\":\"{run}\",\"arm\":\"A\",\"mode\":\"renders\",\
                 \"cap\":{cap},\"target\":{{\"id\":\"{id}\"}},\"machine\":{{\"cpu_s\":{}}},\"final\":{{\"renders\":{}}},\"checkpoints\":[{}]}}",
                *cap / 100.0,
                *cap as usize,
                cps.join(",")
            );
        }
        s
    }

    fn arm_data(name: &str, text: &str) -> ArmData {
        let (runs, notes) = parse_runs(text).unwrap();
        ArmData {
            name: name.to_owned(),
            runs,
            notes,
        }
    }

    #[test]
    fn seeds_make_one_unit_and_the_rates_count_by_hand() {
        // One target, three seeds; at 4,000: seeds 1 and 2 pass (JND 0.5, 0.7), seed 3 fails (JND 2.0).
        let mk = |p: bool, j: f64| -> Vec<Mk> {
            vec![
                (250.0, false, 3.0, 0.5, "a", 0.30),
                (500.0, true, 0.4, 0.4, "b", 0.10),
                (4000.0, p, j, 0.3, "c", 0.20),
            ]
        };
        let text = format!(
            "{}{}{}",
            run_text("r1", 1, "x", &[("t", 4000.0, mk(true, 0.5))]),
            run_text("r2", 2, "x", &[("t", 4000.0, mk(true, 0.7))]),
            run_text("r3", 3, "x", &[("t", 4000.0, mk(false, 2.0))])
        );
        let data = arm_data("x", &text);
        let metas = BTreeMap::new();
        let arm = Arm::new(&data, &metas, None, Reading::Ab);
        let v = arm.val("t", Mode::Flash, At::R(4000.0), None).unwrap();
        assert!(v.passed, "two of three seeds pass");
        assert!((v.jnd.unwrap() - (0.5 + 0.7 + 2.0) / 3.0).abs() < 1e-12);
        assert_eq!(v.seeds, 3);
        // Over seeds 2 and 3 only: one of two passes, which is not more than half.
        let only: BTreeSet<u64> = [2, 3].into_iter().collect();
        assert!(
            !arm.val("t", Mode::Flash, At::R(4000.0), Some(&only))
                .unwrap()
                .passed
        );
        // The rates over the three runs. Pick: the held-out distance is lowest at 500 ("b", 0.10), an earlier patch
        // than the latest ("c"): 3 of 3. Step: the objective falls at both steps of each run; held-out 0.30 -> 0.10
        // got better, 0.10 -> 0.20 got worse: 3 of 6. Lapse: seed 3's best is 95 % at 500, 80 % at 4,000 (15 points):
        // 1 of 3.
        let r = rates(&arm, Mode::Flash, &Opts::default());
        assert_eq!(r.pick, (3, 3));
        assert_eq!(r.step, (3, 6));
        assert_eq!(r.lapse, (1, 3));
        // Read by the pick, every run passes (95 % at 500).
        assert_eq!((r.pick_reading.0, r.pick_reading.1), (3, 3));
        // A tie band wider than the falls removes every step.
        let wide = Opts {
            tie_band: 0.2,
            ..Opts::default()
        };
        assert_eq!(rates(&arm, Mode::Flash, &wide).step, (0, 0));
        // The report prints the curve and the rates.
        let mut s = String::new();
        let j = arm_report(&arm, &Opts::default(), &mut s);
        assert!(s.contains("| 4000 | 1 | 1 (100.0 %"), "{s}");
        assert!(s.contains("| Pick | 3 of 3 |"), "{s}");
        assert_eq!(j["flash"]["rates"]["lapse"], json!([1, 3]));
    }

    #[test]
    fn rank_sum_and_ratios_by_hand() {
        let c = |sha: &str, a: f64, b: f64, m: f64| CheckpointRec {
            mark: 1.0,
            t_s: 0.0,
            renders: 0,
            objective: None,
            patch_sha256: sha.to_owned(),
            provenance: String::new(),
            score: None,
            recorded_score: None,
            families: Some(
                [("sot/1", a), ("rms-env/1", b), ("modspec/1", m)]
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), Some(v)))
                    .collect(),
            ),
        };
        // Ranks: sot 1,0,2; rms 0,2,1; modspec 2,1,0 -> sums 3, 3, 3: a three-way tie goes to index 0.
        let x = [
            c("x", 0.2, 0.1, 0.9),
            c("y", 0.1, 0.9, 0.5),
            c("z", 0.3, 0.5, 0.1),
        ];
        let refs: Vec<&CheckpointRec> = x.iter().collect();
        let members: Vec<String> = PICK.iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(rank_sum_best(&refs, &members), Some(0));
        // "y" is closest by sot and rms-env and ties on modspec (ranks in index order): sums x 1+1+0, y 0+0+1,
        // z 2+2+2, so y wins.
        let y = [
            c("x", 0.2, 0.2, 0.5),
            c("y", 0.1, 0.1, 0.5),
            c("z", 0.3, 0.5, 0.5),
        ];
        let refs: Vec<&CheckpointRec> = y.iter().collect();
        assert_eq!(rank_sum_best(&refs, &members), Some(1));
        // Log-ratios and percent closer: half the distance is 50 % closer.
        assert!((Ratio::pct(log_ratio(2.0, 1.0)) - 50.0).abs() < 1e-12);
        assert_eq!(f(-1e-9, 1), "0.0");
        assert_eq!(f(-0.25, 1), "-0.2");
        assert_eq!(log_ratio(0.0, 0.0), 0.0);
        assert_eq!(log_ratio(1.0, 0.0), f64::NEG_INFINITY);
        // Infinities rank above everything: all five positive, one infinite, p = 1/32.
        let w = signed_rank_inf(&[1.0, 2.0, 3.0, 4.0, f64::INFINITY]);
        assert!((w.p_greater - 1.0 / 32.0).abs() < 1e-12);
    }

    #[test]
    fn a_paired_reading_and_its_verdict_by_hand() {
        // Ten targets. A: JND i + 1, every one fails; B: JND i + 0.5 and targets 0..=5 pass. B is closer on all ten
        // (Wilcoxon p = 1/1024), passes 6 more (McNemar p = 1/64), and its held-out distances are half of A's.
        let lines = |jnd: &dyn Fn(usize) -> f64,
                     pass: &dyn Fn(usize) -> bool,
                     sot: &dyn Fn(usize) -> f64| {
            (0..10)
                .map(|i| {
                    let id: &'static str = Box::leak(format!("t{i}").into_boxed_str());
                    (
                        id,
                        4000.0,
                        vec![
                            (250.0, pass(i), jnd(i) + 1.0, 1.0, "a", sot(i)),
                            (4000.0, pass(i), jnd(i), 0.5, "b", sot(i)),
                        ],
                    )
                })
                .collect::<Vec<_>>()
        };
        let la = lines(&|i| i as f64 + 1.0, &|_| false, &|i| 0.2 + i as f64);
        let lb = lines(&|i| i as f64 + 0.5, &|i| i <= 5, &|i| {
            f64::midpoint(0.2, i as f64)
        });
        let da = arm_data("base", &run_text("a", 1, "base", &la));
        let db = arm_data("new", &run_text("b", 1, "new", &lb));
        let metas = BTreeMap::new();
        let (a, b) = (
            Arm::new(&da, &metas, None, Reading::Ab),
            Arm::new(&db, &metas, None, Reading::Ab),
        );
        let ids: Vec<&str> = a.ids(Mode::Flash);
        let p = paired(&a, &b, &ids, Mode::Flash, At::R(4000.0), None);
        assert_eq!(p.pairs, 10);
        assert_eq!((p.mcnemar.a_only, p.mcnemar.b_only), (0, 6));
        assert!((p.mcnemar.p_b_better - 1.0 / 64.0).abs() < 1e-12);
        assert!((p.wilcoxon.p_greater - 1.0 / 1024.0).abs() < 1e-12);
        let r = &p.ratios[C];
        assert!((Ratio::pct(r.median) - 50.0).abs() < 1e-9, "{r:?}");
        assert_eq!((r.closer, r.farther), (10, 0));
        assert_eq!(p.primary(), Favours::Change);
        assert_eq!(p.guard_against(), Vec::<&str>::new());
        let early = paired(&a, &b, &ids, Mode::Flash, At::R(250.0), None);
        let v = verdict(&p, Some(&early));
        assert!(v.wins && !v.loses);
        // The other way round, the baseline is favoured: a loss.
        let q = paired(&b, &a, &ids, Mode::Flash, At::R(4000.0), None);
        assert_eq!(q.primary(), Favours::Baseline);
        assert_eq!(q.guard_against(), vec![B, C]);
        assert!(verdict(&q, None).loses);
        // The two-arm report: the change wins in flash, quality is not measured, and the gain row says so.
        let mut s = String::new();
        let j = ab_report(&a, &b, &mut s);
        assert_eq!(j["flash"]["verdict"]["wins"], json!(true), "{s}");
        assert_eq!(j["adopted_for_quality"], Value::Null);
        assert_eq!(j["carried_over"], json!("yes"), "{s}");
        assert!(
            s.contains("**Verdict, flash** (at 4000, and 250 for a loss): primary Change"),
            "{s}"
        );
    }

    #[test]
    fn a_quality_run_reads_q_t_and_holds_flash() {
        // A quality line to 16,000 with marks at 4,000, 8,000 and its budget 12,000: Q_t reads 12,000, flash reads 4,000
        // from the same line, and the quality-against-flash table counts it closer.
        let marks = vec![
            (4000.0, false, 1.5, 0.5, "a", 0.4),
            (8000.0, false, 1.2, 0.4, "b", 0.3),
            (12000.0, true, 0.4, 0.3, "c", 0.2),
            (16000.0, true, 0.3, 0.2, "d", 0.1),
        ];
        let d = arm_data("q", &run_text("q", 1, "q", &[("t", 16000.0, marks)]));
        let metas = BTreeMap::new();
        let mut b = Budgets::default();
        b.targets.insert(
            "t".into(),
            s2b::Budget {
                c_t: 0.0,
                q_ab: 12000,
                q_gate: 16000,
            },
        );
        let arm = Arm::new(&d, &metas, Some(&b), Reading::Ab);
        assert_eq!(
            arm.val("t", Mode::Quality, At::Qt, None).unwrap().jnd,
            Some(0.4)
        );
        assert_eq!(
            arm.val("t", Mode::Flash, At::R(4000.0), None).unwrap().jnd,
            Some(1.5)
        );
        let gate = Arm::new(&d, &metas, Some(&b), Reading::Gate);
        assert_eq!(
            gate.val("t", Mode::Quality, At::Qt, None).unwrap().jnd,
            Some(0.3)
        );
        let mut s = String::new();
        let j = quality_vs_flash(&arm, &mut s);
        assert_eq!(j["sound/1 JND"]["closer"], json!(1), "{s}");
    }
}
