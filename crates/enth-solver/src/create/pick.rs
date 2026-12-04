//! **Owner: lane SEL** (S2b, toward F-obj). The held-out pick: which of a job's candidates and checkpoints create
//! returns, judged by measures the search never optimised (`docs/phase-s2b.md`, rule 12 and the SEL row;
//! `docs/r3.md`, "Selection: the archive, the tie band and the two modes").
//!
//! 1. **The pool** ([`pool`]): the final candidates (each branch's incumbent at the end), then the archive's
//!    checkpoints from the latest mark back ([`PoolKind`] says which), identical patches merged. The objective's
//!    best is always entry 0, so every tie goes to what create returned before S2b.
//! 2. **The judge** ([`Judge`], [`JudgeTarget`]): each pool entry rendered **through the scorer's window and
//!    performance** (the intake's whole clip, up to 5 s, with the inferred note held as the job plays it), not the
//!    objective's 3 s window, and measured against the clip by lane HOM's four held-out measures
//!    ([`enth_analysis::heldout`]). One render per entry, reported beside the budget ([`Pick::renders`]); the
//!    search's renders and their order do not change.
//! 3. **The pick** ([`choose`]): the lowest rank sum of [`PickCfg::members`] over the pool (HOM's `rank-sum/1`,
//!    ties to the lower entry). If the latest checkpoint ranks worse than an earlier one, the earlier one wins.
//!    Whether create *returns* it is [`Select`]; the pick and its disagreement with the objective are recorded
//!    either way, as the overshoot alarm.
//!
//! Like the rest of the solver this module spawns no threads: the caller's [`Judge`] scores a batch however it
//! likes (one [`JudgeWorker`] per thread), each score a pure function of its candidate, so the pick is the same for
//! any worker count, and a pure function of the run so far, so a run capped at a mark picks what a longer run picks
//! from the same marks.

use enth_analysis::heldout::{
    Clip, HeldOut, HeldOutCfg, Measure, RANK_AGGREGATE, aggregate_scores,
};
use enth_analysis::intake::Intake;
use enth_patch::Patch;
use enth_render::{Performance, RenderSpec, render};

use super::Target;
use super::archive::Checkpoint;
use super::candidate::CreateResult;

/// The held-out scores of one candidate, in [`Measure::ALL`] order (`mfcc-dtw/1`, `sot/1`, `rms-env/1`,
/// `modspec/1`); NaN for a candidate that does not render (ranked last).
pub type Scores = [f64; 4];

/// The pick's default members: every held-out measure but `mfcc-dtw/1`, which stays out of both the objective and the
/// pick as the reserve judge on a clip with no target patch (`docs/s2b-eval.md`, decision E5).
pub const DEFAULT_MEMBERS: [Measure; 3] = [Measure::Sot, Measure::RmsEnv, Measure::ModSpec];

/// Which candidates the pick ranks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PoolKind {
    /// The objective's best at every mark reached, and at the end: the incumbent's trajectory.
    #[default]
    Trajectory,
    /// Every branch's incumbent at every mark reached, and every final candidate.
    All,
}

impl PoolKind {
    /// The id a record carries.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            PoolKind::Trajectory => "trajectory",
            PoolKind::All => "all",
        }
    }

    /// The kind with this id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<PoolKind> {
        [PoolKind::Trajectory, PoolKind::All]
            .into_iter()
            .find(|k| k.id() == id)
    }
}

/// What the held-out pick ranks and by what.
#[derive(Clone, Debug, PartialEq)]
pub struct PickCfg {
    /// The measures whose ranks are summed.
    pub members: Vec<Measure>,
    /// Which candidates are ranked.
    pub pool: PoolKind,
}

impl Default for PickCfg {
    fn default() -> Self {
        PickCfg {
            members: DEFAULT_MEMBERS.to_vec(),
            pool: PoolKind::default(),
        }
    }
}

/// Which candidate create returns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Select {
    /// The final candidate with the lowest objective distance (create before S2b).
    #[default]
    Objective,
    /// The held-out pick ([`choose`]) once the job is judged; the objective's best until then.
    HeldOut,
}

impl Select {
    /// The id a record carries.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Select::Objective => "objective",
            Select::HeldOut => "held-out",
        }
    }

    /// The rule with this id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Select> {
        [Select::Objective, Select::HeldOut]
            .into_iter()
            .find(|k| k.id() == id)
    }
}

/// One candidate of the pick's pool.
#[derive(Clone, Debug, PartialEq)]
pub struct PoolEntry {
    /// The patch.
    pub patch: Patch,
    /// Its objective distance.
    pub distance: f64,
    /// The branch it is an incumbent of.
    pub branch: usize,
    /// The marks it was the branch's incumbent at (ascending; empty when only the final state holds it).
    pub marks: Vec<usize>,
    /// Whether it is a final candidate (the branch's incumbent when the job ended).
    pub last: bool,
}

/// The pool of a result ([module docs](self)): the final candidates from the objective's best down (ties to the
/// lower branch), then the archive's checkpoints from the latest mark back, each mark's from the objective's best
/// down. A patch met again is merged into its first entry. Entry 0 is the objective's best.
#[must_use]
pub fn pool(result: &CreateResult, kind: PoolKind) -> Vec<PoolEntry> {
    let finals: Vec<(&Patch, f64, usize)> = result
        .candidates
        .iter()
        .map(|c| (&c.patch, c.distance, c.branch))
        .collect();
    let archive: Vec<&Checkpoint> = result.archive.iter().collect();
    pool_of(finals, &archive, kind)
}

/// The pool **a run capped at `mark` judges**, read from a longer run's archive: its final candidates are the
/// archive's checkpoints at `mark` (the state a run capped there ends in) and its archive the marks up to `mark`.
/// Equal to [`pool`] of the capped run itself, so one long run gives the pick at every mark (an evaluation's
/// checkpoint curve). Empty when the archive does not hold `mark`.
#[must_use]
pub fn pool_at(archive: &[Checkpoint], mark: usize, kind: PoolKind) -> Vec<PoolEntry> {
    let finals: Vec<(&Patch, f64, usize)> = archive
        .iter()
        .filter(|c| c.mark == mark)
        .map(|c| (&c.patch, c.distance, c.branch))
        .collect();
    let upto: Vec<&Checkpoint> = archive.iter().filter(|c| c.mark <= mark).collect();
    pool_of(finals, &upto, kind)
}

fn pool_of(
    mut finals: Vec<(&Patch, f64, usize)>,
    archive: &[&Checkpoint],
    kind: PoolKind,
) -> Vec<PoolEntry> {
    let mut out: Vec<PoolEntry> = Vec::new();
    let mut add = |patch: &Patch, distance: f64, branch: usize, mark: Option<usize>| {
        if let Some(e) = out.iter_mut().find(|e| e.patch == *patch) {
            if let Some(m) = mark {
                e.marks.push(m);
            } else {
                e.last = true;
            }
            return;
        }
        out.push(PoolEntry {
            patch: patch.clone(),
            distance,
            branch,
            marks: mark.into_iter().collect(),
            last: mark.is_none(),
        });
    };
    finals.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)));
    let take = match kind {
        PoolKind::Trajectory => finals.len().min(1),
        PoolKind::All => finals.len(),
    };
    for &(p, d, b) in &finals[..take] {
        add(p, d, b, None);
    }
    let mut marks: Vec<usize> = archive.iter().map(|c| c.mark).collect();
    marks.sort_unstable();
    marks.dedup();
    for &m in marks.iter().rev() {
        let mut at: Vec<&&Checkpoint> = archive.iter().filter(|c| c.mark == m).collect();
        at.sort_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then(a.branch.cmp(&b.branch))
        });
        let take = match kind {
            PoolKind::Trajectory => at.len().min(1),
            PoolKind::All => at.len(),
        };
        for c in &at[..take] {
            add(&c.patch, c.distance, c.branch, Some(m));
        }
    }
    for e in &mut out {
        e.marks.sort_unstable();
        e.marks.dedup();
    }
    out
}

/// The held-out scores of candidates: what a shell implements over its pool of [`JudgeWorker`]s, as it does the
/// [`Objective`](crate::search::Objective).
///
/// Contract: `scores(c)` returns exactly `c.len()` entries, `out[i]` for `c[i]`, and `out[i]` depends only on `c[i]`.
pub trait Judge {
    /// The held-out scores of every candidate, in input order.
    fn scores(&mut self, candidates: &[Patch]) -> Vec<Scores>;
}

/// The clip the judge compares with and how a candidate is played for it: immutable and shareable between workers
/// (one [`JudgeWorker`] per thread).
#[derive(Clone, Debug)]
pub struct JudgeTarget {
    clip: Clip,
    perf: Performance,
    spec: RenderSpec,
    cfg: HeldOutCfg,
}

impl JudgeTarget {
    /// **The scorer's window** (piece 2 of lane SEL): the intake's whole conditioned clip (up to the intake's 5 s,
    /// where `target` holds the objective's first 3 s), with `target`'s performance (the shell's override included)
    /// lengthened to the clip. A clip no longer than the scored window gives exactly
    /// [`from_target`](Self::from_target)'s window.
    #[must_use]
    pub fn from_intake(intake: &Intake, target: &Target) -> JudgeTarget {
        let sr = f64::from(target.sample_rate);
        let mut perf = target.performance();
        perf.duration_s = perf.duration_s.max(intake.audio.len() as f64 / sr);
        let audio = if intake.audio.len() >= target.audio.len() {
            &intake.audio[..]
        } else {
            &target.audio[..]
        };
        JudgeTarget::new(audio, perf, target.render_spec())
    }

    /// The objective's own window: the target's clip and performance.
    #[must_use]
    pub fn from_target(target: &Target) -> JudgeTarget {
        JudgeTarget::new(&target.audio, target.performance(), target.render_spec())
    }

    /// The judge of `audio` (mono, at `spec`'s rate), a candidate rendered with `perf` at `spec`.
    #[must_use]
    pub fn new(audio: &[f32], perf: Performance, spec: RenderSpec) -> JudgeTarget {
        let cfg = HeldOutCfg {
            sample_rate: f64::from(spec.sample_rate),
            ..HeldOutCfg::default()
        };
        let clip = HeldOut::new(cfg).prepare(audio);
        JudgeTarget {
            clip,
            perf,
            spec,
            cfg,
        }
    }

    /// The window the judge hears (s): the clip's length.
    #[must_use]
    pub fn window_s(&self) -> f64 {
        self.perf.duration_s
    }

    /// A worker: its own analysis plans, so one per thread.
    #[must_use]
    pub fn worker(&self) -> JudgeWorker<'_> {
        JudgeWorker {
            target: self,
            heldout: HeldOut::new(self.cfg),
        }
    }
}

/// Scores candidates against a [`JudgeTarget`], one after the other; give each thread its own.
pub struct JudgeWorker<'a> {
    target: &'a JudgeTarget,
    heldout: HeldOut,
}

impl JudgeWorker<'_> {
    /// The held-out scores of `patch` rendered through the judge's window; NaN everywhere if it does not render.
    pub fn score(&mut self, patch: &Patch) -> Scores {
        let Ok(out) = render(patch, &self.target.perf, &self.target.spec) else {
            return [f64::NAN; 4];
        };
        let clip = self.heldout.prepare(&out.mid());
        Measure::ALL.map(|m| m.distance(&self.target.clip, &clip))
    }
}

impl core::fmt::Debug for JudgeWorker<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("JudgeWorker").finish_non_exhaustive()
    }
}

impl Judge for JudgeWorker<'_> {
    fn scores(&mut self, candidates: &[Patch]) -> Vec<Scores> {
        candidates.iter().map(|p| self.score(p)).collect()
    }
}

/// A closure that scores one patch is a judge.
impl<F: FnMut(&Patch) -> Scores> Judge for F {
    fn scores(&mut self, candidates: &[Patch]) -> Vec<Scores> {
        candidates.iter().map(&mut *self).collect()
    }
}

/// The held-out pick of a judged pool, and how far it disagrees with the objective.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    /// The aggregate's rule (`rank-sum/1`).
    pub rule: &'static str,
    /// The measures whose ranks were summed.
    pub members: Vec<Measure>,
    /// Which candidates were ranked.
    pub kind: PoolKind,
    /// The judge's window (s).
    pub window_s: f64,
    /// The pool, entry 0 the objective's best.
    pub pool: Vec<PoolEntry>,
    /// Every entry's held-out scores (all four measures, members or not).
    pub scores: Vec<Scores>,
    /// Every entry's rank sum over the members.
    pub rank_sum: Vec<usize>,
    /// The entries from the lowest rank sum up (ties to the lower entry).
    pub order: Vec<usize>,
    /// The entry the held-out pick chose.
    pub chosen: usize,
    /// The pick is not the objective's best (the **pick** disagreement).
    pub disagrees: bool,
    /// The pick is an earlier checkpoint, none of the final candidates: the objective overshot.
    pub earlier: bool,
    /// Neighbouring marks (and the last mark against the end) where the objective's best fell by more than `band`.
    pub steps: usize,
    /// Those of [`steps`](Self::steps) where the held-out rank got worse (the **step** disagreement).
    pub steps_worse: usize,
    /// The tie band's width the steps were counted above (objective units).
    pub band: f64,
    /// Renders the judge spent: one per pool entry, beside the job's budget.
    pub renders: usize,
}

impl Pick {
    /// The chosen entry.
    #[must_use]
    pub fn chosen(&self) -> &PoolEntry {
        &self.pool[self.chosen]
    }
}

/// The pick of `pool` from its `scores` (one per entry): the lowest rank sum of `cfg.members`, ties to the lower
/// entry; the disagreements counted with steps above `band` (objective units). `None` for an empty pool or a score
/// count that does not match.
#[must_use]
pub fn choose(
    pool: Vec<PoolEntry>,
    scores: Vec<Scores>,
    cfg: &PickCfg,
    band: f64,
    window_s: f64,
) -> Option<Pick> {
    if pool.is_empty() || scores.len() != pool.len() {
        return None;
    }
    let rows: Vec<Vec<f64>> = cfg
        .members
        .iter()
        .map(|m| {
            let k = Measure::ALL.iter().position(|x| x == m).unwrap_or(0);
            scores.iter().map(|s| s[k]).collect()
        })
        .collect();
    let agg = aggregate_scores(&cfg.members, rows);
    let chosen = agg.best().unwrap_or(0);
    let mut rank_of = vec![0usize; pool.len()];
    for (pos, &e) in agg.order.iter().enumerate() {
        rank_of[e] = pos;
    }
    // The objective's best at each mark reached, then at the end: the trajectory the step rate reads.
    let mut marks: Vec<usize> = pool.iter().flat_map(|e| e.marks.iter().copied()).collect();
    marks.sort_unstable();
    marks.dedup();
    let best_at = |m: usize| {
        pool.iter()
            .enumerate()
            .filter(|(_, e)| e.marks.contains(&m))
            .min_by(|(i, a), (j, b)| a.distance.total_cmp(&b.distance).then(i.cmp(j)))
            .map(|(i, _)| i)
    };
    let mut path: Vec<usize> = marks.iter().filter_map(|&m| best_at(m)).collect();
    path.push(0);
    let (mut steps, mut steps_worse) = (0, 0);
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        if pool[a].distance - pool[b].distance > band {
            steps += 1;
            if rank_of[b] > rank_of[a] {
                steps_worse += 1;
            }
        }
    }
    let earlier = !pool[chosen].last;
    let renders = pool.len();
    Some(Pick {
        rule: RANK_AGGREGATE,
        members: cfg.members.clone(),
        kind: cfg.pool,
        window_s,
        pool,
        scores,
        rank_sum: agg.rank_sum,
        order: agg.order,
        chosen,
        disagrees: chosen != 0,
        earlier,
        steps,
        steps_worse,
        band,
        renders,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(d: f64, branch: usize, marks: &[usize], last: bool, wave: f32) -> PoolEntry {
        let mut p = Patch::init();
        enth_patch::apply(
            &mut p,
            enth_patch::Op::SetParam {
                addr: "osc1.fine".parse().unwrap(),
                value: wave,
            },
        )
        .unwrap();
        PoolEntry {
            patch: p,
            distance: d,
            branch,
            marks: marks.to_vec(),
            last,
        }
    }

    #[test]
    fn the_pick_prefers_an_earlier_checkpoint_the_held_out_measures_rank_higher() {
        // The objective's best (entry 0, at the end and at 4,000) against two earlier checkpoints.
        let pool = vec![
            entry(0.40, 1, &[4_000], true, 0.0),
            entry(0.45, 1, &[2_000], false, 1.0),
            entry(0.50, 0, &[250, 500, 1_000], false, 2.0),
        ];
        let scores = vec![
            [9.0, 3.0, 3.0, 3.0],
            [9.0, 1.0, 1.0, 1.0],
            [0.0, 2.0, 2.0, 2.0],
        ];
        let p = choose(pool, scores, &PickCfg::default(), 0.0, 3.0).unwrap();
        assert_eq!(p.chosen, 1);
        assert!(p.disagrees && p.earlier);
        assert_eq!(p.rank_sum, [6, 0, 3]);
        // The path 1,000 → 2,000 → 4,000 → the end: two falls; the measures rank the first better and the second
        // worse. The end is 4,000's entry and does not fall.
        assert_eq!((p.steps, p.steps_worse), (2, 1));
        assert_eq!(p.renders, 3);
        // A band wider than the falls counts none.
        let p = choose(
            p.pool.clone(),
            p.scores.clone(),
            &PickCfg::default(),
            0.06,
            3.0,
        )
        .unwrap();
        assert_eq!((p.steps, p.steps_worse), (0, 0));
        // With mfcc-dtw/1 in the members (it favours the oldest checkpoint) the 2,000 checkpoint still wins.
        let all = PickCfg {
            members: Measure::ALL.to_vec(),
            pool: PoolKind::All,
        };
        let p = choose(p.pool.clone(), p.scores.clone(), &all, 0.0, 3.0).unwrap();
        assert_eq!(p.rank_sum, [7, 2, 3]);
        assert_eq!(p.chosen, 1);
    }

    #[test]
    fn ties_go_to_the_objectives_best_and_a_failed_render_ranks_last() {
        let pool = vec![
            entry(0.40, 1, &[], true, 0.0),
            entry(0.45, 0, &[250], false, 1.0),
        ];
        let p = choose(
            pool.clone(),
            vec![[1.0; 4], [1.0; 4]],
            &PickCfg::default(),
            0.0,
            3.0,
        )
        .unwrap();
        assert_eq!(p.chosen, 0);
        assert!(!p.disagrees && !p.earlier);
        let p = choose(
            pool.clone(),
            vec![[f64::NAN; 4], [5.0; 4]],
            &PickCfg::default(),
            0.0,
            3.0,
        )
        .unwrap();
        assert_eq!(p.chosen, 1);
        assert!(choose(pool, vec![[1.0; 4]], &PickCfg::default(), 0.0, 3.0).is_none());
        assert!(choose(Vec::new(), Vec::new(), &PickCfg::default(), 0.0, 3.0).is_none());
    }

    #[test]
    fn ids_round_trip() {
        for k in [PoolKind::Trajectory, PoolKind::All] {
            assert_eq!(PoolKind::from_id(k.id()), Some(k));
        }
        for s in [Select::Objective, Select::HeldOut] {
            assert_eq!(Select::from_id(s.id()), Some(s));
        }
        assert_eq!(Select::from_id("best"), None);
    }
}
