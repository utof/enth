//! **Owner: lane TP** (the schedule's first version, freeze point F1s); **MS** adds the model's proposals (R3b:
//! [`Model`], [`ModelProposals`]) and aligns the free set with the job's performance.
//! Pre-declared by lane S0s (R3).
//!
//! [`CreateJob`]: K branches refined by successive halving (docs/r3.md, "K branches and successive halving"), as an
//! ask/tell state machine like [`Search`], so the shell's orchestrator thread drives it, posts candidates between
//! rounds and cancels it.
//!
//! 1. **Screening (round 0).** One batch renders every start once (at most the budget's worth, in portfolio
//!    order), so the first K proposals have distances after a single batch. The heuristic start is always kept and
//!    the best K − 1 others (by distance, ties to the earlier start) become the branches, in start order, with a
//!    model's starts holding at most `⌈K / 2⌉` of the K places while other starts remain ([`CreateCfg::model_cap`],
//!    lane EVM).
//! 2. **Branches.** Each branch is its own [`Search`] from its start, over the parameters the job's one note reveals
//!    (`enth_challenge::random::observable_view` under the phrase [`Hearing::job`] builds, the one a model's
//!    hypotheses decode under), with the envelope times the job hears in part kept and no release when the target's
//!    note-off falls at or after the clip's end (`create::free_set`, lane MS), with the target's heuristic and a seed
//!    derived from the job's seed and its start's index (so a replay from recorded starts draws the same). A
//!    branch's search has no render cap of its own, so what it draws never depends on the budget. Its first batch
//!    begins with its start, already rendered in the screening round: that distance is reused rather than rendered
//!    again.
//! 3. **Rounds.** Each round asks every eligible branch for its next batch, in branch order, concatenates them into
//!    one batch for the caller's objective, and splits the distances back to each branch's `tell` by index: the
//!    result is the same for any worker count, and 8 branches × λ 16 keep a pool busy.
//! 4. **Successive halving, in each branch's renders and independent of the budget.** Rung `r` ends at the
//!    milestone [`CreateCfg::milestone`]`(r)` = `first_rung · eta^r` renders per branch (50, 100, 200, … by
//!    default): a branch asks for batches until it has reached it (a batch boundary, so it can run over by less than
//!    one batch) and then waits; when every live branch has reached it or ended, the branches are ranked by their
//!    best distance (ties to the lower branch) and the best `⌈live / eta⌉` survive, at least
//!    [`CreateCfg::finalists`], with a model's branches holding at most half of them, rounded up, while other
//!    branches are live (the same cap). The finalists then continue through the growing rungs until the cap: from 8
//!    branches, 4 survive their 50th render, 2 their 100th, and those 2 go on.
//! 5. **The budget is only a hard cap.** A round whose batches would pass it keeps the whole batches that fit, in
//!    branch order up to the first that does not, and is the last round. Nothing else depends on the budget, and
//!    nothing here depends on time: the shell's progress callback is the only clock, and stopping there truncates
//!    the run. **A run capped by its budget or its callback is an exact prefix of a longer one**: the evaluated
//!    patches, in order, are the longer run's first ones, so the render-equivalent twin of a timed run is the same
//!    job with `budget` = its renders.
//!
//! # The model's proposals (R3b, lane MS)
//!
//! docs/r3.md, "How the Kₘ hypotheses join a create job". A [`Model`] is a model file's net, built once per file
//! (on the shell's create thread, never per render: building widens the weights once). Per job,
//! [`Model::propose`] turns one inference into starts:
//!
//! 1. **What the model is told comes from the intake, before any override**: `ModelInput::from_intake`'s input and
//!    `Cue::from_intake`'s key (a `--perf` override changes how candidates render, not what the model hears).
//! 2. **One inference** (`Net::run`), on our bit-exact kernels: the same model and input give the same bits on every
//!    platform, so the starts below are a pure function of the file and the clip.
//! 3. **Each hypothesis row decodes under the job's performance** (`OutputLayout::decode` with
//!    [`Hearing::job`]`(&cue, &target.perf)`): canonicalised under the note the job plays, the semis re-keyed from the
//!    told key to the job's key, `osc1.fine` from the pitch offset. A row with a non-finite confidence, or one that
//!    does not decode (a non-finite value, a re-key past ±48 semitones), is **dropped and said**, never guessed.
//! 4. **The starts go in descending confidence (ties to the lower hypothesis)**, each with
//!    [`Provenance::Model`]` { model, hypothesis, confidence }`. The shell passes them as `Inputs::proposals`, so the
//!    portfolio puts them after the k-NN neighbours; round 0 screens every start, the heuristic start is always
//!    kept, and a hypothesis becomes a branch only on its rendered distance: the confidence orders and labels, never
//!    prunes (the F3s judge's ruling 8). **The model's share cap** (lane EVM, [`CreateCfg::model_cap`], on by
//!    default) keeps the hypotheses from crowding out the other sources: at screening and at every rung they hold at
//!    most half of the places, rounded up, while other starts or branches can fill the rest.
//! 5. **The record:** [`ModelProposals::record`] is `enth.create/1`'s `settings.model` (the id, the file's SHA-256,
//!    the input's and the outputs' hashes, the drops), and [`ModelProposals::notes`] go with the job's notes.
//!
//! A refused model file (`ModelPack::parse` or `Net::build`'s `PackError`) is the shell's to report: create then runs
//! on R3a's starts and says why. The solver reads no clock, so **the cap includes inference by the shell's clock**:
//! a shell starts its clock before the intake and runs [`Model::propose`] inside it (as `enth create`'s `--seconds`
//! and the GR3 kit's arm B do), so inference is charged to the job's time and never to its render budget.
//!
//! # The archive and the tie band (lane SEL)
//!
//! At each mark of [`CreateCfg::marks_upto`] the job archives every branch's incumbent **before telling the first
//! batch that ends past the mark**, so the archive holds the state of a run capped at that mark (point 5 above), and
//! at the job's end the marks it reached (with a budget stop, every mark up to the budget) take the final state.
//! With a [`TieBand`] the branch's incumbent is kept by the band ([`Incumbent`]); successive halving still ranks the
//! branches by their best distance, so the band never changes what is evaluated (see [`super::archive`]).
//!
//! **Deterministic given its proposals** (MS's acceptance): the job is a pure function of the target, the starts and
//! the settings for any worker count (the schedule above), and the proposals are a pure function of the model file
//! and the intake; the record keeps every start as a patch, so a replay needs neither the model nor inference.

use enth_analysis::intake::Intake;
use enth_dsp::util::rng::derive;
use enth_patch::Patch;

use super::archive::{Checkpoint, Incumbent, TieBand, start_distance};
use super::candidate::{
    BranchStep, Candidate, CandidateState, CreateResult, CreateStop, Provenance, RoundInfo,
    StartOutcome,
};
use super::portfolio::{Portfolio, Start};
use super::reach;
use super::record::{DroppedRecord, ModelRecord, hex};
use super::{Analysis, CreateCfg, CreateError, Target, TargetPerf, free_set};
use crate::heuristic::Heuristic;
use crate::propose::decode::{Hearing, LAYOUT_V1, OutputLayout};
use crate::propose::features::{Cue, ModelInput};
use crate::propose::joint::{self, JointCfg, JointReport};
use crate::propose::net::Net;
use crate::propose::pack::{ModelPack, PackError};
use crate::search::{FAILED, FreeSet, Point, Search, SearchCfg, SearchError};

/// The stream a branch's search seed derives from (the job's seed, then this, then the start's index).
const BRANCH_STREAM: u64 = 0x4352_4541_5445_4252; // "CREATEBR"

/// A branch's search has no cap of its own: the job's budget is the only one (see the module docs, point 2).
const UNCAPPED: usize = usize::MAX;

/// Whether a start is one of a model's hypotheses (what [`CreateCfg::model_cap`] counts).
fn is_model(p: &Provenance) -> bool {
    matches!(p, Provenance::Model { .. })
}

/// The first `n` of `ranked` (best first) with at most `model_places` of them model starts: a model start past its
/// places is skipped while others remain, and the places the others cannot fill go back to the skipped model starts
/// in rank order, so the result always has `min(n, ranked.len())` entries (in rank order within each kind). A pure
/// function of the ranking, so the cap keeps the job deterministic for any worker count (lane EVM).
fn capped(
    ranked: &[usize],
    n: usize,
    model: impl Fn(usize) -> bool,
    model_places: usize,
) -> Vec<usize> {
    let mut out = Vec::with_capacity(n);
    let mut skipped = Vec::new();
    let mut models = 0usize;
    for &i in ranked {
        if out.len() == n {
            break;
        }
        if !model(i) {
            out.push(i);
        } else if models < model_places {
            models += 1;
            out.push(i);
        } else {
            skipped.push(i);
        }
    }
    let room = n.saturating_sub(out.len());
    out.extend(skipped.into_iter().take(room));
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Screen,
    Rung(usize),
    Done,
}

/// One branch's part of a round's batch.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slice {
    branch: usize,
    /// The patches of the batch this branch renders.
    rendered: usize,
    /// The screening distance of the branch's start, which leads its first batch and is not rendered again.
    reused: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
enum Pending {
    None,
    Screen,
    /// The slices, and with a tie band each slice's patches (the band reads them; empty without one).
    Branches(Vec<Slice>, Vec<Vec<Patch>>),
}

/// A branch's incumbent under the tie band, and what its distance from the start is measured on.
#[derive(Debug)]
struct Banded {
    incumbent: Incumbent,
    free: FreeSet,
    start: Point,
}

#[derive(Debug)]
struct Branch {
    start: usize,
    /// `None` when the start has no parameter the target reveals: the branch keeps its start.
    search: Option<Search>,
    state: CandidateState,
    rung: usize,
    /// Renders the job spent on this branch (its start's screening render is the job's, and is not counted again).
    renders: usize,
    /// The start's screening distance, until the first batch reuses it.
    reuse: Option<f64>,
    trace: Vec<BranchStep>,
    /// The incumbent the tie band keeps (`None` with the band off: the search's best is the incumbent).
    banded: Option<Banded>,
}

impl Branch {
    fn live(&self) -> bool {
        matches!(
            self.state,
            CandidateState::Proposed | CandidateState::Searching
        )
    }
}

/// A branch's state between rounds, for a progress display.
#[derive(Clone, Debug, PartialEq)]
pub struct BranchView {
    /// The branch.
    pub branch: usize,
    /// Its start (an index into the job's starts).
    pub start: usize,
    /// Where the start came from.
    pub provenance: Provenance,
    /// Where it stands.
    pub state: CandidateState,
    /// Its best distance so far (`f64::INFINITY` before its first batch).
    pub distance: f64,
    /// Its renders so far.
    pub renders: usize,
}

/// The job between rounds: renders against the budget, and every branch.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    /// Rounds evaluated so far.
    pub rounds: usize,
    /// Renders used so far.
    pub renders: usize,
    /// The budget.
    pub budget: usize,
    /// The rung the job is in (`None` while screening or once done).
    pub rung: Option<usize>,
    /// Why it ended, once it has.
    pub stop: Option<CreateStop>,
    /// Every branch, in branch order (empty until the screening round is told).
    pub branches: Vec<BranchView>,
}

/// A create job as an ask/tell state machine (see the [module docs](self)). [`create`](super::create) drives one
/// to its end; a shell that posts candidates between rounds drives it itself:
///
/// ```ignore
/// let mut job = CreateJob::new(&target, &analysis, portfolio, &cfg)?;
/// loop {
///     let batch = job.ask();
///     if batch.is_empty() { break; }
///     job.tell(&pool.distances(&batch))?;   // in input order, whatever the worker count
///     post(job.candidates());
///     if cancelled() || past_the_cap() { job.cancel(); }
/// }
/// let result = job.result();
/// ```
#[derive(Debug)]
pub struct CreateJob {
    cfg: CreateCfg,
    perf: TargetPerf,
    starts: Vec<StartOutcome>,
    notes: Vec<String>,
    heuristic: Option<Heuristic>,
    branches: Vec<Branch>,
    phase: Phase,
    used: usize,
    pending: Pending,
    rounds: Vec<RoundInfo>,
    stop: Option<CreateStop>,
    last_round: bool,
    archive: Vec<Checkpoint>,
    /// The next mark to archive, if any.
    next_mark: Option<usize>,
}

impl CreateJob {
    /// A job over `portfolio`'s starts for `target` (measured as `analysis`).
    ///
    /// # Errors
    /// [`CreateError::BadCfg`] for a setting out of range, [`CreateError::NoStarts`] for an empty portfolio.
    pub fn new(
        target: &Target,
        analysis: &Analysis,
        portfolio: Portfolio,
        cfg: &CreateCfg,
    ) -> Result<CreateJob, CreateError> {
        cfg.validate()?;
        if portfolio.starts.is_empty() {
            return Err(CreateError::NoStarts);
        }
        let perf = target.performance();
        let heuristic = analysis
            .descriptors
            .as_ref()
            .map(|d| Heuristic::new(d, &perf));
        let starts: Vec<StartOutcome> = portfolio
            .starts
            .into_iter()
            .map(|s| StartOutcome {
                provenance: s.provenance,
                patch: s.patch,
                screen_distance: None,
                branch: None,
            })
            .collect();
        Ok(CreateJob {
            cfg: cfg.clone(),
            perf: target.perf,
            starts,
            notes: portfolio.notes,
            heuristic,
            branches: Vec::new(),
            phase: Phase::Screen,
            used: 0,
            pending: Pending::None,
            rounds: Vec::new(),
            stop: None,
            last_round: false,
            archive: Vec::new(),
            next_mark: super::archive::marks(cfg.archive_from).next(),
        })
    }

    /// The settings it runs under (fixed for the job's life: the record replays them).
    #[must_use]
    pub fn cfg(&self) -> &CreateCfg {
        &self.cfg
    }

    /// Whether the job is over (`ask` returns nothing).
    #[must_use]
    pub fn finished(&self) -> bool {
        self.phase == Phase::Done
    }

    /// Renders used so far.
    #[must_use]
    pub fn renders(&self) -> usize {
        self.used
    }

    /// The starts the screening round evaluates: all of them, or the budget's worth.
    fn screened(&self) -> usize {
        self.starts.len().min(self.cfg.budget)
    }

    fn make_branches(&mut self, kept: &[usize]) -> Result<(), CreateError> {
        let reach = self.cfg.reach;
        // Step 3's evidence: the target-conditioned starts (the k-NN neighbours and the model's hypotheses).
        let conditioned: Vec<Patch> = if reach.spread {
            self.starts
                .iter()
                .filter(|s| {
                    matches!(
                        s.provenance,
                        Provenance::Knn { .. } | Provenance::Model { .. }
                    )
                })
                .map(|s| s.patch.clone())
                .collect()
        } else {
            Vec::new()
        };
        let conditioned: Vec<&Patch> = conditioned.iter().collect();
        for (b, &si) in kept.iter().enumerate() {
            let patch = &self.starts[si].patch;
            let scfg = SearchCfg {
                seed: derive(derive(self.cfg.seed, BRANCH_STREAM), si as u64),
                budget: UNCAPPED,
                lambda: self.cfg.lambda,
                stop_at: self.cfg.stop_at,
                mixed: reach.mixed,
                ..SearchCfg::default()
            };
            let mut banded = None;
            let search = match free_set(patch, &self.perf) {
                Ok(free) => {
                    let free = if reach.intervals {
                        free.with_intervals(&reach::interval_plans(patch, &free))
                    } else {
                        free
                    };
                    let mut s = Search::new(patch, &free, self.heuristic.as_ref(), &scfg)?;
                    if reach.spread {
                        s.set_step_scales(&reach::spread_scales(&free, &conditioned));
                    }
                    if self.cfg.tie_band.is_on() {
                        let start = free.point_of(patch);
                        banded = Some(Banded {
                            incumbent: Incumbent::new(
                                patch.clone(),
                                self.starts[si].screen_distance.unwrap_or(f64::INFINITY),
                                self.cfg.tie_band,
                            ),
                            free,
                            start,
                        });
                    }
                    Some(s)
                }
                Err(SearchError::NoFreeParameters) => None,
                Err(e) => return Err(e.into()),
            };
            let state = if search.is_some() {
                CandidateState::Proposed
            } else {
                CandidateState::Done
            };
            self.starts[si].branch = Some(b);
            self.branches.push(Branch {
                start: si,
                search,
                state,
                rung: 0,
                renders: 0,
                reuse: self.starts[si].screen_distance,
                trace: Vec::new(),
                banded,
            });
        }
        Ok(())
    }

    /// Branch `b`'s incumbent: the patch it reports and its distance (the band's, else the search's best, else its
    /// start at its screening distance).
    fn incumbent(&self, b: usize) -> (Patch, f64) {
        let br = &self.branches[b];
        if let Some(bd) = &br.banded {
            return (bd.incumbent.patch.clone(), bd.incumbent.distance);
        }
        match &br.search {
            Some(s) if s.renders() > 0 => {
                let r = s.result();
                (r.best, r.distance)
            }
            _ => (self.starts[br.start].patch.clone(), self.best_of(b)),
        }
    }

    /// Archive every branch's incumbent at `mark` (the job's state now).
    fn archive_at(&mut self, mark: usize) {
        for b in 0..self.branches.len() {
            let (patch, distance) = self.incumbent(b);
            let br = &self.branches[b];
            self.archive.push(Checkpoint {
                mark,
                renders: self.used,
                branch: b,
                start: br.start,
                patch,
                distance,
                branch_renders: br.renders,
                pruned: br.state == CandidateState::Pruned,
            });
        }
    }

    /// Archive the marks a batch ending at `end` (job renders) passes: every mark below `end` not archived yet.
    fn archive_before(&mut self, end: usize) {
        while let Some(m) = self.next_mark
            && m < end
        {
            self.archive_at(m);
            self.next_mark = m.checked_mul(2);
        }
    }

    /// Archive, with the final state, the marks up to `upto` not archived yet.
    fn archive_upto(&mut self, upto: usize) {
        while let Some(m) = self.next_mark
            && m <= upto
        {
            self.archive_at(m);
            self.next_mark = m.checked_mul(2);
        }
    }

    fn best_of(&self, b: usize) -> f64 {
        let br = &self.branches[b];
        match &br.search {
            Some(s) if s.renders() > 0 => s.best_distance(),
            _ => self.starts[br.start]
                .screen_distance
                .unwrap_or(f64::INFINITY),
        }
    }

    /// Branch indices ranked by best distance, ties to the lower branch.
    fn ranked(&self, among: &[usize]) -> Vec<usize> {
        let mut out = among.to_vec();
        out.sort_by(|&a, &b| self.best_of(a).total_cmp(&self.best_of(b)).then(a.cmp(&b)));
        out
    }

    fn live(&self) -> Vec<usize> {
        (0..self.branches.len())
            .filter(|&b| self.branches[b].live())
            .collect()
    }

    fn begin_rung(&mut self, r: usize) {
        let live = self.live();
        if live.is_empty() {
            self.finish(CreateStop::Exhausted);
            return;
        }
        for &b in &live {
            self.branches[b].rung = r;
        }
        self.phase = Phase::Rung(r);
    }

    /// Every live branch has reached rung `r`'s milestone: keep the best `⌈live / eta⌉` (at least the finalists).
    fn end_rung(&mut self, r: usize) {
        let live = self.live();
        if live.is_empty() {
            self.finish(CreateStop::Exhausted);
            return;
        }
        let keep = live
            .len()
            .div_ceil(self.cfg.eta)
            .max(self.cfg.finalists)
            .min(live.len());
        // The best `keep` by rank, under the model's share cap (`CreateCfg::model_cap`, lane EVM).
        let survivors = capped(
            &self.ranked(&live),
            keep,
            |b| is_model(&self.starts[self.branches[b].start].provenance),
            self.cfg.model_places(keep),
        );
        for b in live {
            if !survivors.contains(&b) {
                self.branches[b].state = CandidateState::Pruned;
            }
        }
        self.begin_rung(r + 1);
    }

    fn finish(&mut self, cause: CreateStop) {
        if self.phase != Phase::Done {
            // The marks this run reached hold its final state; a budget stop reaches every mark up to the budget,
            // because the batch it could not fit ends past it.
            let upto = if cause == CreateStop::Budget {
                self.cfg.budget.max(self.used)
            } else {
                self.used
            };
            self.archive_upto(upto);
        }
        if self.stop.is_none() {
            self.stop = Some(cause);
        }
        for b in &mut self.branches {
            if b.live() {
                b.state = CandidateState::Done;
            }
        }
        self.phase = Phase::Done;
        self.pending = Pending::None;
    }

    /// Stop now (the caller's cap or cancel): what has been found so far is the result. Between rounds, after a
    /// [`tell`](Self::tell); a shell cancelling while a batch is out drops that batch (it never calls `tell`
    /// with it), so a cancelled run stays a prefix of the full one.
    pub fn cancel(&mut self) {
        if !self.finished() {
            self.finish(CreateStop::Cancelled);
        }
    }

    /// The next batch to evaluate, in order; pass its distances to [`CreateJob::tell`]. Empty once the job is over.
    pub fn ask(&mut self) -> Vec<Patch> {
        loop {
            match self.phase {
                Phase::Done => return Vec::new(),
                Phase::Screen => {
                    self.pending = Pending::Screen;
                    let n = self.screened();
                    return self.starts[..n].iter().map(|s| s.patch.clone()).collect();
                }
                Phase::Rung(r) => {
                    if self.used >= self.cfg.budget {
                        self.finish(CreateStop::Budget);
                        continue;
                    }
                    let milestone = self.cfg.milestone(r);
                    let eligible: Vec<usize> = (0..self.branches.len())
                        .filter(|&b| {
                            self.branches[b].live() && self.branches[b].renders < milestone
                        })
                        .collect();
                    if eligible.is_empty() {
                        self.end_rung(r);
                        continue;
                    }
                    let mut batches: Vec<(Slice, Vec<Patch>)> = Vec::new();
                    for b in eligible {
                        let start = self.branches[b].start;
                        let br = &mut self.branches[b];
                        let mut batch = match br.search.as_mut() {
                            Some(s) => s.ask(),
                            None => Vec::new(),
                        };
                        if batch.is_empty() {
                            br.state = CandidateState::Done;
                            continue;
                        }
                        // The first batch begins with the start itself, which the screening round rendered.
                        let reuse = br.reuse.take();
                        let reused = reuse
                            .filter(|_| batch.len() > 1 && batch[0] == self.starts[start].patch);
                        if reused.is_some() {
                            batch.remove(0);
                        }
                        batches.push((
                            Slice {
                                branch: b,
                                rendered: batch.len(),
                                reused,
                            },
                            batch,
                        ));
                    }
                    if batches.is_empty() {
                        continue;
                    }
                    let room = self.cfg.budget - self.used;
                    let total: usize = batches.iter().map(|(s, _)| s.rendered).sum();
                    if total > room {
                        // The hard cap: the whole batches that fit, in branch order up to the first that does not.
                        let mut sum = 0usize;
                        let fit = batches
                            .iter()
                            .take_while(|(s, _)| {
                                sum += s.rendered;
                                sum <= room
                            })
                            .count();
                        for (s, _) in &batches[fit..] {
                            self.branches[s.branch].state = CandidateState::Done;
                        }
                        batches.truncate(fit);
                        self.last_round = true;
                        if batches.is_empty() {
                            self.finish(CreateStop::Budget);
                            continue;
                        }
                    }
                    for (s, _) in &batches {
                        self.branches[s.branch].state = CandidateState::Searching;
                    }
                    let kept: Vec<Vec<Patch>> = if self.cfg.tie_band.is_on() {
                        batches.iter().map(|(_, p)| p.clone()).collect()
                    } else {
                        Vec::new()
                    };
                    self.pending =
                        Pending::Branches(batches.iter().map(|(s, _)| *s).collect(), kept);
                    return batches.into_iter().flat_map(|(_, p)| p).collect();
                }
            }
        }
    }

    /// The distances of the batch the last [`CreateJob::ask`] returned, in the same order. A non-finite distance
    /// counts as failed. To cancel while a batch is out (a shell's pool checks its flag per job), drop the batch
    /// and call [`cancel`](Self::cancel) without telling it: the result is what the rounds before it found.
    ///
    /// # Errors
    /// [`CreateError::ObjectiveCount`] if `distances` does not match the batch (nothing changes), or
    /// [`CreateError::Search`] if a branch refuses its share (a bug).
    pub fn tell(&mut self, distances: &[f64]) -> Result<(), CreateError> {
        let expected = match &self.pending {
            Pending::None => 0,
            Pending::Screen => self.screened(),
            Pending::Branches(s, _) => s.iter().map(|x| x.rendered).sum(),
        };
        if expected == 0 || distances.len() != expected {
            return Err(CreateError::ObjectiveCount {
                expected,
                got: distances.len(),
            });
        }
        let round = self.rounds.len();
        match std::mem::replace(&mut self.pending, Pending::None) {
            Pending::None => unreachable!("checked above"),
            Pending::Screen => {
                // A mark inside the screening round archives nothing: no branch exists before it is told.
                while let Some(m) = self.next_mark
                    && m < distances.len()
                {
                    self.next_mark = m.checked_mul(2);
                }
                // Starts past the budget are never evaluated, and never kept.
                for (s, &d) in self.starts.iter_mut().zip(distances) {
                    s.screen_distance = Some(if d.is_finite() { d } else { FAILED });
                }
                self.used += distances.len();
                self.rounds.push(RoundInfo {
                    round,
                    renders: self.used,
                    rung: None,
                    live: distances.len(),
                });
                let heuristic = self.starts[..distances.len()]
                    .iter()
                    .position(|s| matches!(s.provenance, Provenance::Heuristic));
                let mut others: Vec<usize> = (0..distances.len())
                    .filter(|&i| Some(i) != heuristic)
                    .collect();
                let d = |i: usize| self.starts[i].screen_distance.unwrap_or(FAILED);
                others.sort_by(|&a, &b| d(a).total_cmp(&d(b)).then(a.cmp(&b)));
                // K places (or every screened start): the heuristic's, then the others by rank under the model's
                // share cap (`CreateCfg::model_cap`, lane EVM).
                let n = self.cfg.k.min(distances.len());
                let rest = n - usize::from(heuristic.is_some());
                let others = capped(
                    &others,
                    rest,
                    |i| is_model(&self.starts[i].provenance),
                    self.cfg.model_places(n),
                );
                let mut kept: Vec<usize> = heuristic.into_iter().chain(others).collect();
                kept.sort_unstable();
                self.make_branches(&kept)?;
                if self.used >= self.cfg.budget {
                    self.finish(CreateStop::Budget);
                } else {
                    self.begin_rung(0);
                }
            }
            Pending::Branches(slices, kept) => {
                let mut at = 0usize;
                let mut goal = false;
                let live = slices.len();
                for (j, slice) in slices.into_iter().enumerate() {
                    // The archive's marks this batch passes hold the state before it (a run capped there).
                    self.archive_before(self.used + slice.rendered);
                    let d = &distances[at..at + slice.rendered];
                    at += slice.rendered;
                    self.used += slice.rendered;
                    if let (Some(bd), Some(patches)) =
                        (self.branches[slice.branch].banded.as_mut(), kept.get(j))
                    {
                        for (p, &dist) in patches.iter().zip(d) {
                            let x = start_distance(&bd.free, &bd.start, p);
                            bd.incumbent.offer(p, dist, x);
                        }
                    }
                    let br = &mut self.branches[slice.branch];
                    br.renders += slice.rendered;
                    if let Some(s) = br.search.as_mut() {
                        match slice.reused {
                            Some(first) => {
                                let mut all = Vec::with_capacity(d.len() + 1);
                                all.push(first);
                                all.extend_from_slice(d);
                                s.tell(&all)?;
                            }
                            None => s.tell(d)?,
                        }
                        br.trace.push(BranchStep {
                            round,
                            renders: br.renders,
                            job_renders: 0,
                            best: s.best_distance(),
                        });
                        if s.finished() {
                            br.state = CandidateState::Done;
                        }
                        if self.cfg.stop_at.is_some_and(|g| s.best_distance() <= g) {
                            goal = true;
                        }
                    }
                }
                let used = self.used;
                for br in &mut self.branches {
                    if let Some(step) = br.trace.last_mut()
                        && step.round == round
                    {
                        step.job_renders = used;
                    }
                }
                let rung = match self.phase {
                    Phase::Rung(r) => Some(r),
                    _ => None,
                };
                self.rounds.push(RoundInfo {
                    round,
                    renders: used,
                    rung,
                    live,
                });
                if goal {
                    self.finish(CreateStop::Goal);
                } else if self.last_round || self.used >= self.cfg.budget {
                    self.finish(CreateStop::Budget);
                }
            }
        }
        Ok(())
    }

    /// The job between rounds.
    #[must_use]
    pub fn progress(&self) -> Progress {
        Progress {
            rounds: self.rounds.len(),
            renders: self.used,
            budget: self.cfg.budget,
            rung: match self.phase {
                Phase::Rung(r) => Some(r),
                _ => None,
            },
            stop: self.stop,
            branches: (0..self.branches.len())
                .map(|b| {
                    let br = &self.branches[b];
                    BranchView {
                        branch: b,
                        start: br.start,
                        provenance: self.starts[br.start].provenance.clone(),
                        state: br.state,
                        distance: self.best_of(b),
                        renders: br.renders,
                    }
                })
                .collect(),
        }
    }

    /// Every branch as a [`Candidate`] (its best patch so far): what a shell posts between rounds.
    #[must_use]
    pub fn candidates(&self) -> Vec<Candidate> {
        (0..self.branches.len())
            .map(|b| {
                let br = &self.branches[b];
                let start = &self.starts[br.start];
                let (mut patch, mut distance, runs, start_distance) = match &br.search {
                    Some(s) if s.renders() > 0 => {
                        let r = s.result();
                        let sd = r.start_distance;
                        (r.best, r.distance, r.runs, sd.is_finite().then_some(sd))
                    }
                    _ => (start.patch.clone(), self.best_of(b), 0, None),
                };
                if let Some(bd) = &br.banded {
                    patch.clone_from(&bd.incumbent.patch);
                    distance = bd.incumbent.distance;
                }
                Candidate {
                    branch: b,
                    start: br.start,
                    provenance: start.provenance.clone(),
                    proposal: start.patch.clone(),
                    proposal_distance: start.screen_distance.or(start_distance),
                    patch,
                    distance,
                    state: br.state,
                    rung: br.rung,
                    renders: br.renders,
                    runs,
                    trace: br.trace.clone(),
                }
            })
            .collect()
    }

    /// What has been found: every start, the K candidates, the renders and rounds, the settings, why it ended.
    /// Called before the job is over it is a snapshot, reported as [`CreateStop::Cancelled`].
    #[must_use]
    pub fn result(&self) -> CreateResult {
        CreateResult {
            starts: self.starts.clone(),
            candidates: self.candidates(),
            renders: self.used,
            cfg: self.cfg.clone(),
            rounds: self.rounds.clone(),
            stop: self.stop.unwrap_or(CreateStop::Cancelled),
            notes: self.notes.clone(),
            archive: self.archive.clone(),
            pick: None,
        }
    }

    /// The archive so far ([`CreateResult::archive`]).
    #[must_use]
    pub fn archive(&self) -> &[Checkpoint] {
        &self.archive
    }

    /// Which branch each patch of the batch [`ask`](Self::ask) returned last belongs to, in order (`None` for the
    /// screening round's starts); empty when no batch is out. For a shell's progress display or an experiment that
    /// follows each branch.
    #[must_use]
    pub fn batch_branches(&self) -> Vec<Option<usize>> {
        match &self.pending {
            Pending::None => Vec::new(),
            Pending::Screen => vec![None; self.screened()],
            Pending::Branches(slices, _) => slices
                .iter()
                .flat_map(|s| core::iter::repeat_n(Some(s.branch), s.rendered))
                .collect(),
        }
    }

    /// The tie band the job runs under.
    #[must_use]
    pub fn tie_band(&self) -> TieBand {
        self.cfg.tie_band
    }
}

/// The decode's name (lane CRE, S2b; `settings.model.decode` in `enth.create/1`): every entry of a hypothesis row read
/// from its scalar (`OutputLayout::decode`, `Reading::Scalar`), layout 1's only decode and layout 2's until a model
/// card says its model trained the interval classes (lane JNT's note: then the decode and the record change together).
pub const DECODE_SCALAR: &str = "scalar";

/// Why a model's hypothesis did not become a start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dropped {
    /// Which of the Kₘ hypotheses.
    pub hypothesis: usize,
    /// A stable code: `confidence_non_finite`, or the decode error's (`hypothesis_non_finite`, `hypothesis_rekey`,
    /// `hypothesis_width`, `hypothesis_op`).
    pub code: &'static str,
    /// What happened, in words.
    pub message: String,
}

/// A model file, ready to propose starts for create jobs (see the [module docs](self)): its net, built once, and
/// what a result records about it.
#[derive(Clone, Debug)]
pub struct Model {
    net: Net,
    layout: OutputLayout,
    id: String,
    sha256: [u8; 32],
    hypotheses: usize,
}

impl Model {
    /// The model in a parsed file: its net built (every shape inferred, the FLOPs recounted, the memory bounded).
    ///
    /// # Errors
    /// `Net::build`'s refusals (`model_malformed`, `model_too_large`): create runs without the model and says why.
    pub fn new(pack: &ModelPack) -> Result<Model, PackError> {
        Ok(Model {
            net: Net::build(pack)?,
            layout: pack.layout().clone(),
            id: pack.header().model_id.clone(),
            sha256: pack.sha256(),
            hypotheses: usize::from(pack.header().hypotheses),
        })
    }

    /// The model in a file's bytes: `ModelPack::parse`, then [`Model::new`].
    ///
    /// # Errors
    /// Every `PackError` (`not_a_model`, `model_too_new`, `model_truncated`, `model_hash`, `model_malformed`,
    /// `model_too_large`, `model_mismatch`): create runs without the model and says why (the error's `hint`).
    pub fn parse(bytes: &[u8]) -> Result<Model, PackError> {
        Model::new(&ModelPack::parse(bytes)?)
    }

    /// The model's id: what each start's [`Provenance::Model`] names.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The model file's SHA-256 as its header defines it (`ModelPack::sha256`: its own 32 bytes read as zeros; not
    /// `sha256sum`'s).
    #[must_use]
    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    /// Kₘ: the hypotheses per inference.
    #[must_use]
    pub fn hypotheses(&self) -> usize {
        self.hypotheses
    }

    /// The built net (its FLOPs and peak memory, for a shell that reports them).
    #[must_use]
    pub fn net(&self) -> &Net {
        &self.net
    }

    /// The output layout its hypotheses decode under (lane CRE, S2b): layout 1 for v0-b, layout 2 for an S2b model.
    #[must_use]
    pub fn layout(&self) -> &OutputLayout {
        &self.layout
    }

    /// The decode's name (lane CRE, S2b): how each hypothesis row becomes a patch, [`DECODE_SCALAR`] (every entry from
    /// its scalar, `OutputLayout::decode`). The joint decode ([`CreateCfg::joint`]) is recorded beside it.
    #[must_use]
    pub fn decode(&self) -> &'static str {
        DECODE_SCALAR
    }

    /// The starts this model proposes for a job: the input and the cue from `intake` (before any override), decoded
    /// under `target.perf` (the performance the job plays, the override included). See the [module docs](self).
    #[must_use]
    pub fn propose(&self, intake: &Intake, target: &Target) -> ModelProposals {
        self.propose_with(intake, target, JointCfg::OFF)
    }

    /// [`propose`](Self::propose) through the joint decode `joint` (lane JNT, [`CreateCfg::joint`]: the shell passes
    /// the job's setting): today's starts with the weakest repeats replaced by, and `extra` more, new starts, the most
    /// probable joint discrete choices no hypothesis chose ([`joint`](crate::propose::joint)). [`JointCfg::OFF`] is
    /// `propose`, bit for bit.
    #[must_use]
    pub fn propose_with(
        &self,
        intake: &Intake,
        target: &Target,
        joint: JointCfg,
    ) -> ModelProposals {
        self.clip_with(
            &intake.audio,
            intake.report.sample_rate,
            &Cue::from_intake(intake),
            &target.perf,
            joint,
        )
    }

    /// [`propose`](Self::propose) from a clip and a cue (what `ModelInput::compute` reads: the intake's clip, rate
    /// and cue), decoded under `perf`. A clip whose window is silent or not finite, or a rate the analysis refuses,
    /// proposes nothing and says why.
    #[must_use]
    pub fn propose_clip(
        &self,
        clip: &[f32],
        sample_rate: u32,
        cue: &Cue,
        perf: &TargetPerf,
    ) -> ModelProposals {
        self.clip_with(clip, sample_rate, cue, perf, JointCfg::OFF)
    }

    fn clip_with(
        &self,
        clip: &[f32],
        sample_rate: u32,
        cue: &Cue,
        perf: &TargetPerf,
        joint: JointCfg,
    ) -> ModelProposals {
        match ModelInput::compute(clip, sample_rate, cue) {
            Ok(input) => self.propose_input_with(&input, cue, perf, joint),
            Err(e) => self.nothing(
                None,
                None,
                format!(
                    "model {}: no proposals, the model's input could not be computed ({}: {e})",
                    self.id,
                    e.code()
                ),
            ),
        }
    }

    /// [`propose`](Self::propose) from a computed input and the cue it was computed with, decoded under `perf`.
    #[must_use]
    pub fn propose_input(
        &self,
        input: &ModelInput,
        cue: &Cue,
        perf: &TargetPerf,
    ) -> ModelProposals {
        self.propose_input_with(input, cue, perf, JointCfg::OFF)
    }

    /// [`propose_input`](Self::propose_input) through the joint decode `joint` (see [`propose_with`](Self::propose_with)).
    #[must_use]
    pub fn propose_input_with(
        &self,
        input: &ModelInput,
        cue: &Cue,
        perf: &TargetPerf,
        joint: JointCfg,
    ) -> ModelProposals {
        let input_sha256 = Some(input.sha256());
        let outputs = match self.net.run(input) {
            Ok(o) => o,
            Err(e) => {
                return self.nothing(
                    input_sha256,
                    None,
                    format!(
                        "model {}: no proposals, inference refused its input ({}: {e})",
                        self.id,
                        e.code()
                    ),
                );
            }
        };
        let outputs_sha256 = Some(outputs.sha256());
        let hearing = match Hearing::job(cue, perf) {
            Ok(h) => h,
            Err(e) => {
                return self.nothing(
                    input_sha256,
                    outputs_sha256,
                    format!(
                        "model {}: no proposals, the job's performance cannot be heard ({}: {e})",
                        self.id,
                        e.code()
                    ),
                );
            }
        };
        let confidence = outputs.confidence();
        let k = self.hypotheses.min(confidence.len());
        let mut dropped = Vec::new();
        let mut decoded: Vec<(usize, f32, Patch)> = Vec::with_capacity(k);
        for (h, &c) in confidence.iter().enumerate().take(k) {
            if !c.is_finite() {
                dropped.push(Dropped {
                    hypothesis: h,
                    code: "confidence_non_finite",
                    message: format!("its confidence is not finite ({c})"),
                });
                continue;
            }
            match self.layout.decode(outputs.hypothesis(h), &hearing) {
                Ok(patch) => decoded.push((h, c, patch)),
                Err(e) => dropped.push(Dropped {
                    hypothesis: h,
                    code: e.code(),
                    message: e.to_string(),
                }),
            }
        }
        // Descending confidence, ties to the lower hypothesis (a stable sort over hypothesis order; `-0` and `+0`
        // tie, as every finite pair compares).
        decoded.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(core::cmp::Ordering::Equal));
        // Lane JNT: the joint decode keeps today's starts but the weakest repeats and appends new choices after them
        // (no hypothesis's confidence: the record's notes name each one's probability and row). Off, nothing moves.
        let joint::Starts {
            kept,
            added,
            report: joint,
        } = joint::starts(
            &self.layout,
            decoded,
            |h| outputs.hypothesis(h),
            &hearing,
            joint,
        );
        let starts = kept
            .into_iter()
            .map(|(hypothesis, c, patch)| Start {
                patch,
                provenance: Provenance::Model {
                    model: self.id.clone(),
                    hypothesis,
                    confidence: Some(f64::from(c)),
                },
            })
            .chain(added.into_iter().map(|a| Start {
                patch: a.patch,
                provenance: Provenance::Model {
                    model: self.id.clone(),
                    hypothesis: a.hypothesis,
                    confidence: None,
                },
            }))
            .collect();
        let notes = dropped
            .iter()
            .map(|d| {
                format!(
                    "model {}: hypothesis {} dropped ({}): {}",
                    self.id, d.hypothesis, d.code, d.message
                )
            })
            .chain(joint.iter().flat_map(|j| j.notes(&self.id)))
            .collect();
        ModelProposals {
            starts,
            dropped,
            notes,
            model_id: self.id.clone(),
            sha256: self.sha256,
            hypotheses: self.hypotheses,
            layout: self.layout.id(),
            input_sha256,
            outputs_sha256,
            joint,
        }
    }

    fn nothing(
        &self,
        input_sha256: Option<[u8; 32]>,
        outputs_sha256: Option<[u8; 32]>,
        note: String,
    ) -> ModelProposals {
        ModelProposals {
            starts: Vec::new(),
            dropped: Vec::new(),
            notes: vec![note],
            model_id: self.id.clone(),
            sha256: self.sha256,
            hypotheses: self.hypotheses,
            layout: self.layout.id(),
            input_sha256,
            outputs_sha256,
            joint: None,
        }
    }
}

/// What a model proposed for one job (see the [module docs](self)).
#[derive(Clone, Debug, PartialEq)]
pub struct ModelProposals {
    /// The starts, in descending confidence (ties to the lower hypothesis), each with [`Provenance::Model`]: pass
    /// them as `Inputs::proposals`.
    pub starts: Vec<Start>,
    /// The hypotheses dropped, in hypothesis order.
    pub dropped: Vec<Dropped>,
    /// What the user should know (each drop, or why the model proposed nothing): add them to the job's notes.
    pub notes: Vec<String>,
    model_id: String,
    sha256: [u8; 32],
    hypotheses: usize,
    /// The model's output layout (lane CRE).
    layout: u16,
    input_sha256: Option<[u8; 32]>,
    outputs_sha256: Option<[u8; 32]>,
    joint: Option<JointReport>,
}

impl ModelProposals {
    /// What the joint decode did (lane JNT): `None` when it was off or the model proposed nothing.
    #[must_use]
    pub fn joint(&self) -> Option<&JointReport> {
        self.joint.as_ref()
    }

    /// The model input's hash (`ModelInput::sha256`), when the input was computed.
    #[must_use]
    pub fn input_sha256(&self) -> Option<[u8; 32]> {
        self.input_sha256
    }

    /// The hash of the net's outputs (`Outputs::sha256`), when it ran.
    #[must_use]
    pub fn outputs_sha256(&self) -> Option<[u8; 32]> {
        self.outputs_sha256
    }

    /// The output layout of the model that proposed them (lane CRE, S2b).
    #[must_use]
    pub fn layout(&self) -> u16 {
        self.layout
    }

    /// `enth.create/1`'s `settings.model` for the job these starts joined. A layout-2 model's record names its layout
    /// and its decode ([`ModelRecord::layout`], lane CRE); a layout-1 model's reads as before S2b.
    #[must_use]
    pub fn record(&self) -> ModelRecord {
        let wide = self.layout != LAYOUT_V1;
        ModelRecord {
            layout: wide.then_some(self.layout),
            decode: wide.then(|| DECODE_SCALAR.to_owned()),
            id: self.model_id.clone(),
            sha256: hex(&self.sha256),
            input_sha256: self.input_sha256.map(|h| hex(&h)),
            outputs_sha256: self.outputs_sha256.map(|h| hex(&h)),
            hypotheses: self.hypotheses,
            dropped: self
                .dropped
                .iter()
                .map(|d| DroppedRecord {
                    hypothesis: d.hypothesis,
                    code: d.code.to_owned(),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use enth_challenge::phrases::{self, HELD};
    use enth_challenge::random::{Dead, Visibility, observable};
    use enth_patch::{ModuleKind, Op, ParamAddr, Patch, apply};

    use super::super::{TargetPerf, free_set};

    fn template(text: &str) -> Patch {
        enth_patch::file::load(text).unwrap().patch
    }

    fn with(mut p: Patch, addr: &str, v: f32) -> Patch {
        apply(
            &mut p,
            Op::SetParam {
                addr: addr.parse().unwrap(),
                value: v,
            },
        )
        .unwrap();
        p
    }

    fn perf(hold_s: f64, duration_s: f64) -> TargetPerf {
        TargetPerf {
            key: 57,
            velocity: 100.0 / 127.0,
            on_s: 256.0 / 48_000.0,
            hold_s,
            duration_s,
            f0_hz: Some(220.0),
        }
    }

    fn free(p: &Patch, perf: &TargetPerf) -> Vec<ParamAddr> {
        free_set(p, perf).unwrap().addrs().cloned().collect()
    }

    /// TP's first rule (F1s), kept here to show what changed: the held phrase, less the releases when unheard.
    fn held_rule(p: &Patch, perf: &TargetPerf) -> Vec<ParamAddr> {
        let mask = observable(p, phrases::phrase(HELD).unwrap());
        let releases: Vec<ParamAddr> = p
            .modulators
            .iter()
            .filter(|m| m.kind == ModuleKind::Adsr)
            .map(|m| ParamAddr::module(m.id.clone(), "release").unwrap())
            .collect();
        mask.observable_params()
            .filter(|a| perf.release_heard() || !releases.contains(a))
            .cloned()
            .collect()
    }

    fn init() -> Patch {
        template(include_str!(
            "../../../../content/templates/init.patch.json"
        ))
    }

    #[test]
    fn a_long_attack_under_a_long_hold_is_searched() {
        // The F3s judge's case: a decoded pad's 2 s attack, heard under a 2.8 s hold. The held phrase (1.5 s) calls it
        // dead, so TP's rule never searched it.
        let attack: ParamAddr = "env1.attack".parse().unwrap();
        let p = with(init(), "env1.attack", 2000.0);
        let job = perf(2.8, 4.0);
        assert_eq!(
            observable(&p, phrases::phrase(HELD).unwrap()).param(&attack),
            Some(Visibility::Dead(Dead::BeyondHold))
        );
        assert!(!held_rule(&p, &job).contains(&attack));
        assert!(free(&p, &job).contains(&attack));
    }

    #[test]
    fn envelope_times_heard_in_part_are_searched() {
        let attack: ParamAddr = "env2.attack".parse().unwrap();
        let release: ParamAddr = "env1.release".parse().unwrap();
        // The pad template's 600 ms attack on a pluck's 0.3 s hold: the rise to the note-off is heard.
        let pad = template(include_str!(
            "../../../../content/templates/pad_2osc.patch.json"
        ));
        let pad_attack: ParamAddr = "env1.attack".parse().unwrap();
        assert_eq!(pad.value(&pad_attack), Some(600.0));
        assert!(free(&pad, &perf(0.3, 3.0)).contains(&pad_attack));
        // A 1 s release after a note-off 0.5 s before the clip's end: its slope to the end is heard.
        let p = with(init(), "env1.release", 1000.0);
        assert!(free(&p, &perf(2.5, 3.0)).contains(&release));
        // No release at all once the note-off falls at or after the end, whatever its length.
        for r in [0.0, 50.0, 1000.0] {
            let p = with(init(), "env1.release", r);
            assert!(!free(&p, &perf(3.0, 3.0)).contains(&release), "release {r}");
            assert!(!free(&p, &perf(5.0, 3.0)).contains(&release), "release {r}");
        }
        // An envelope that drives nothing stays out (the mask's own rule): init has no env2.
        assert!(!free(&init(), &perf(0.3, 3.0)).contains(&attack));
    }

    #[test]
    fn starts_within_the_held_phrase_are_searched_as_before() {
        // Templates, generator-v1 neighbours and the heuristic start keep their envelope times within 1.5 s: for them
        // the job's one note reveals what the held phrase did, so R3a's branches (and EVK's arm A) do not move.
        let starts = [
            init(),
            template(include_str!(
                "../../../../content/templates/pluck_1osc.patch.json"
            )),
            template(include_str!(
                "../../../../content/templates/pad_2osc.patch.json"
            )),
            template(include_str!(
                "../../../../content/templates/bass_sub.patch.json"
            )),
        ];
        for job in [
            perf(1.5, 3.0),
            perf(2.0, 3.0),
            perf(1.2, 2.5),
            perf(0.3, 3.0),
            perf(4.0, 3.0),
        ] {
            for p in &starts {
                assert_eq!(
                    free(p, &job),
                    held_rule(p, &job),
                    "{:?}, {job:?}",
                    p.meta.name
                );
            }
        }
    }

    // ---- the model's share cap (lane EVM) ----

    use super::capped;

    /// `ranked` best first; the model starts are the ones in `models`.
    fn pick(ranked: &[usize], n: usize, models: &[usize], places: usize) -> Vec<usize> {
        capped(ranked, n, |i| models.contains(&i), places)
    }

    #[test]
    fn the_cap_skips_model_starts_past_their_places_while_others_remain() {
        // 8 ranked, the best five from the model: four places leave room for the three best others.
        let ranked = [10, 11, 12, 13, 14, 1, 2, 3];
        let models = [10, 11, 12, 13, 14];
        assert_eq!(pick(&ranked, 7, &models, 4), [10, 11, 12, 13, 1, 2, 3]);
        // Without the cap (every place open to the model): the plain best 7.
        assert_eq!(pick(&ranked, 7, &models, 7), [10, 11, 12, 13, 14, 1, 2]);
        // A rung keeping 2 of 4 live with one place for the model: the best model branch and the best other.
        assert_eq!(pick(&[10, 11, 1, 2], 2, &[10, 11], 1), [10, 1]);
    }

    #[test]
    fn the_cap_never_shrinks_a_selection() {
        // Too few others: the skipped model starts take the places left, in rank order.
        let ranked = [10, 11, 12, 13, 14, 15, 1];
        let models = [10, 11, 12, 13, 14, 15];
        assert_eq!(pick(&ranked, 4, &models, 2), [10, 11, 1, 12]);
        assert_eq!(pick(&ranked, 7, &models, 4).len(), 7);
        // Only model starts: the plain best n.
        assert_eq!(pick(&[10, 11, 12], 2, &[10, 11, 12], 1), [10, 11]);
        // Fewer than n to choose from: all of them.
        assert_eq!(pick(&[1, 10], 5, &[10], 1), [1, 10]);
        // No model starts: the plain best n, whatever the places.
        assert_eq!(pick(&[3, 1, 2], 2, &[], 0), [3, 1]);
    }

    #[test]
    fn the_cap_places_are_half_rounded_up_and_off_means_all() {
        let on = super::super::CreateCfg::default();
        assert!(on.model_cap, "on by default");
        assert_eq!(
            (1..=8).map(|n| on.model_places(n)).collect::<Vec<_>>(),
            [1, 1, 2, 2, 3, 3, 4, 4]
        );
        let off = super::super::CreateCfg {
            model_cap: false,
            ..on
        };
        assert_eq!(off.model_places(8), 8);
    }
}
