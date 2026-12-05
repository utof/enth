//! **Owner: lane TP** (freeze point F1s, together with FE's intake types). Pre-declared by lane S0s (R3).
//!
//! What a create job answers: K [`Candidate`]s, each a patch with its distance, its **provenance** (heuristic,
//! template, k-NN or model), the start it grew from (Synplant-style branches: you hear what the start gave and what
//! the search added) and its trace of renders. This is the API the CLI (`enth.create/1`, [`record`](super::record)),
//! the plugin, the session's create state, the GR3 kit and R3b build on, so a judge reviews it at F1s; after F2s it
//! changes only additively (docs/phase-3.md, "Freezes"). The trace holds renders and rounds, never time: the shell
//! stamps each round with its clock ([`RoundInfo`], `seconds` in the record), because the solver reads none.

use enth_patch::Patch;
use serde::{Deserialize, Serialize};

use super::CreateCfg;
use super::archive::Checkpoint;
use super::pick::{self, Judge, Pick, Select};

/// Where a start came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Provenance {
    /// The heuristic start: the init template with the target's descriptors applied (pitch → tuning, envelope →
    /// ADSR, centroid → cutoff), by the search's probe. Always kept.
    Heuristic,
    /// A template (`content/templates/<name>`), its structure kept and its parameters searched.
    Template {
        /// The template's name.
        name: String,
    },
    /// A neighbour retrieved from the k-NN bank ([`nearest`](crate::nearest)): a generator-v1 patch regenerated from
    /// its spec and transposed to the query's note.
    Knn {
        /// Its rank among the neighbours proposed (0 is the nearest).
        rank: usize,
        /// Its index in the bank.
        bank_index: usize,
        /// Its generator spec: the seed...
        seed: u64,
        /// ...the difficulty...
        difficulty: u8,
        /// ...and `musical` (the generator and template are the bank's).
        musical: u8,
        /// Its embedding distance to the query, in nepers.
        embedding_distance: f64,
    },
    /// A neighbour from the S2a bank (lane CRE, S2b): an `ENTHBANK` format-2 entry (lane BNK's `ds2` patch on
    /// template 1), rebuilt from its difference and transposed to the query's note, picked to cover several
    /// structures (`nearest::v2::Bank::stratified`).
    KnnS2a {
        /// Its rank among the S2a bank's neighbours proposed (0 is the nearest).
        rank: usize,
        /// Its index in the bank.
        bank_index: usize,
        /// Its `ds2` key: the candidate's index in the bank header's stream and run seed.
        key: u64,
        /// Its `ds2` stratum (`2 · source + register`).
        stratum: u8,
        /// Its structure signature as the bank reads it (`osc1+wt1+dist1 pm lfo`: the modules on, then the routes).
        structure: String,
        /// Its embedding distance to the query, in nepers.
        embedding_distance: f64,
    },
    /// One of a model's hypotheses (R3b, lane MS; reserved so the type does not change at F3s).
    Model {
        /// The model file's id.
        model: String,
        /// Which of its K hypotheses.
        hypothesis: usize,
        /// The model's confidence in it, when it has a confidence head.
        confidence: Option<f64>,
    },
    /// A kind a newer build wrote, read back leniently (its fields are dropped); never produced here.
    #[serde(other)]
    Unknown,
}

impl Provenance {
    /// The kind as a short word: `heuristic`, `template`, `knn`, `knn_s2a` or `model` (the serde tag).
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            Provenance::Heuristic => "heuristic",
            Provenance::Template { .. } => "template",
            Provenance::Knn { .. } => "knn",
            Provenance::KnnS2a { .. } => "knn_s2a",
            Provenance::Model { .. } => "model",
            Provenance::Unknown => "unknown",
        }
    }
}

/// Where a branch stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CandidateState {
    /// Kept as a branch, not evaluated yet.
    Proposed,
    /// Its search is running.
    Searching,
    /// Its search ended (the job's end, its own exhaustion, or the budget's final cut).
    Done,
    /// Successive halving dropped it after [`Candidate::rung`].
    Pruned,
    /// A state a newer build wrote, read back leniently; never produced here.
    #[serde(other)]
    Unknown,
}

/// Why a create job ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CreateStop {
    /// The render budget, a hard cap, was reached (the normal end of a render-capped run).
    Budget,
    /// The caller's progress callback said stop (a wall-clock cap or a cancel).
    Cancelled,
    /// Every branch's search ended on its own before the budget.
    Exhausted,
    /// A branch reached [`CreateCfg::stop_at`](super::CreateCfg::stop_at).
    Goal,
    /// A cause a newer build wrote, read back leniently; never produced here.
    #[serde(other)]
    Unknown,
}

/// One round a branch took part in.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BranchStep {
    /// The job's round (0 is the screening round when there is one).
    pub round: usize,
    /// The branch's renders so far, this round included (its start's screening render is the job's).
    pub renders: usize,
    /// The job's renders so far, this round included (the x axis of an anytime curve).
    pub job_renders: usize,
    /// The branch's best distance so far.
    pub best: f64,
}

/// One round of the job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundInfo {
    /// Its number, from 0.
    pub round: usize,
    /// The job's renders after it.
    pub renders: usize,
    /// The rung it belonged to (0, 1, 2, …), or `None` for the screening round.
    pub rung: Option<usize>,
    /// The branches that evaluated a batch in it (the starts, for the screening round).
    pub live: usize,
}

/// One start of the portfolio, kept as a branch or screened out.
#[derive(Clone, Debug, PartialEq)]
pub struct StartOutcome {
    /// Where it came from.
    pub provenance: Provenance,
    /// The start patch (the proposal).
    pub patch: Patch,
    /// Its distance in the screening round, when there was one (more starts than K).
    pub screen_distance: Option<f64>,
    /// The branch it became, or `None` if screening dropped it.
    pub branch: Option<usize>,
}

/// One branch's answer: a refined patch and where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// The branch's index (0..K, in start order: stable tiles in a UI).
    pub branch: usize,
    /// The start it grew from (an index into [`CreateResult::starts`]).
    pub start: usize,
    /// Where that start came from.
    pub provenance: Provenance,
    /// The start patch, as proposed.
    pub proposal: Patch,
    /// The proposal's own distance, once evaluated (the screening round's, else the search's probe).
    pub proposal_distance: Option<f64>,
    /// The best patch the branch found (the proposal until its search improves on it).
    pub patch: Patch,
    /// Its distance (the caller's objective; lower is better).
    pub distance: f64,
    /// Where the branch stands.
    pub state: CandidateState,
    /// The last rung of successive halving it took part in (0, 1, 2, …; milestone
    /// [`CreateCfg::milestone`](super::CreateCfg::milestone)).
    pub rung: usize,
    /// Renders the job spent on its search (its start's screening render is the job's, and its distance is reused
    /// rather than rendered again).
    pub renders: usize,
    /// CMA-ES runs its search began.
    pub runs: usize,
    /// One step per round it took part in.
    pub trace: Vec<BranchStep>,
}

/// What a create job found.
#[derive(Clone, Debug, PartialEq)]
pub struct CreateResult {
    /// Every start of the portfolio, in portfolio order (the heuristic first), each recorded as a patch.
    pub starts: Vec<StartOutcome>,
    /// The K branches, in branch order.
    pub candidates: Vec<Candidate>,
    /// Renders used, the screening round included (at most the budget).
    pub renders: usize,
    /// The settings it ran under, the budget included: what the record stores and a replay uses.
    pub cfg: CreateCfg,
    /// Every round, in order.
    pub rounds: Vec<RoundInfo>,
    /// Why it ended.
    pub stop: CreateStop,
    /// What the user should know (a bank entry that no longer regenerates, a clip too short to describe).
    pub notes: Vec<String>,
    /// **The checkpoint archive** (lane SEL): every branch's incumbent at each of
    /// [`CreateCfg::archive_from`]'s marks the job reached, mark by mark, in branch order.
    pub archive: Vec<Checkpoint>,
    /// **The held-out pick** (lane SEL), once a shell judged the result ([`judge`](Self::judge)).
    pub pick: Option<Pick>,
}

/// What create returns: the patch a shell writes or loads, and how it was chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Returned<'a> {
    /// The patch.
    pub patch: &'a Patch,
    /// Its objective distance.
    pub distance: f64,
    /// The branch it is an incumbent of.
    pub branch: usize,
    /// How it was chosen: [`Select::Objective`], or [`Select::HeldOut`] when the pick chose it.
    pub by: Select,
    /// Whether it is an earlier checkpoint rather than a final candidate (only the pick returns one).
    pub earlier: bool,
}

impl CreateResult {
    /// Judge the result: score the pick's pool ([`pick::pool`], [`CreateCfg::pick`]) with `judge` through a window of
    /// `window_s` seconds, and keep the held-out pick and its disagreement with the objective
    /// ([`CreateResult::pick`]). Costs one render per pool entry, beside the budget. Nothing is judged when the job
    /// has no candidate, or when `judge` returns the wrong number of scores.
    pub fn judge(&mut self, judge: &mut dyn Judge, window_s: f64) {
        let pool = pick::pool(self, self.cfg.pick.pool);
        if pool.is_empty() {
            self.pick = None;
            return;
        }
        let patches: Vec<Patch> = pool.iter().map(|e| e.patch.clone()).collect();
        let scores = judge.scores(&patches);
        self.pick = pick::choose(
            pool,
            scores,
            &self.cfg.pick,
            self.cfg.tie_band.width(),
            window_s,
        );
    }

    /// The held-out pick **a run capped at `mark` makes**, from this run's archive ([`pick::pool_at`]): one long run
    /// gives the pick at every mark it reached, as the same job capped there would (the prefix property). `None` when
    /// the archive does not hold `mark`, or `judge` returns the wrong number of scores.
    pub fn judge_at(&self, mark: usize, judge: &mut dyn Judge, window_s: f64) -> Option<Pick> {
        let pool = pick::pool_at(&self.archive, mark, self.cfg.pick.pool);
        if pool.is_empty() {
            return None;
        }
        let patches: Vec<Patch> = pool.iter().map(|e| e.patch.clone()).collect();
        let scores = judge.scores(&patches);
        pick::choose(
            pool,
            scores,
            &self.cfg.pick,
            self.cfg.tie_band.width(),
            window_s,
        )
    }

    /// What create returns under [`CreateCfg::select`]: the held-out pick once the result is judged and the rule
    /// asks for it, else the objective's best ([`best`](Self::best)). `None` when the job has no candidate.
    #[must_use]
    pub fn returned(&self) -> Option<Returned<'_>> {
        if self.cfg.select == Select::HeldOut
            && let Some(p) = &self.pick
        {
            let e = p.chosen();
            return Some(Returned {
                patch: &e.patch,
                distance: e.distance,
                branch: e.branch,
                by: Select::HeldOut,
                earlier: p.earlier,
            });
        }
        self.best().map(|c| Returned {
            patch: &c.patch,
            distance: c.distance,
            branch: c.branch,
            by: Select::Objective,
            earlier: false,
        })
    }

    /// The candidate with the lowest distance (ties to the lower branch).
    #[must_use]
    pub fn best(&self) -> Option<&Candidate> {
        self.candidates.iter().min_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then(a.branch.cmp(&b.branch))
        })
    }

    /// The candidates from best to worst (ties to the lower branch): the order a "Use this" list shows.
    #[must_use]
    pub fn ranked(&self) -> Vec<&Candidate> {
        let mut out: Vec<&Candidate> = self.candidates.iter().collect();
        out.sort_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then(a.branch.cmp(&b.branch))
        });
        out
    }
}
