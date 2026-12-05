//! **Owner: lane SEL** (S2b, toward F-obj). The checkpoint archive and the tie band: what a branch holds at each
//! mark of the job, and when a new candidate replaces a branch's incumbent (`docs/phase-s2b.md`, the SEL row;
//! `docs/r3.md`, "Selection: the archive, the tie band and the two modes").
//!
//! # The archive
//!
//! The marks are the job's renders (the screening round included) at [`CreateCfg::archive_from`]` · 2^i`: 250, 500,
//! 1,000, 2,000 and 4,000 in flash, continued in doublings to 128,000 in quality. They do not depend on the budget,
//! so a flash run's archive is the first five entries of a quality run's. At each mark the job keeps every branch's
//! incumbent ([`Checkpoint`]) **as it stood after the batches that ended at or before the mark**: within the round
//! that crosses a mark, the branches before the crossing batch have been told and the rest have not. That is
//! exactly the state of a run whose budget is the mark (the budget keeps the whole batches that fit, in branch
//! order), so a run capped at any mark archives what a longer run archives there, and nothing in the archive
//! renders or changes the search.
//!
//! # The tie band
//!
//! A search that minimises one objective keeps taking gains far below what a listener, or another measure, can
//! tell apart (docs/s2a-templates.md, finding 1: 0.008 of objective for 37 semitones). The band keeps a branch's
//! incumbent unless a new candidate is better by at least the band's width, **or** better and also closer to the
//! branch's start in normalised parameter distance ([`start_distance`]). With the band off (the default) the
//! incumbent is the branch's best by the objective, as before.
//!
//! The band is **passive**: it decides what a branch reports (its candidate, its checkpoints), never what the
//! search evaluates or which branch successive halving keeps (pruning still ranks each branch's best by the
//! objective). So a job's renders are the same with the band on or off, the prefix property and worker-count
//! independence are untouched, and a flash run with the band on costs no render.
//!
//! [`CreateCfg::archive_from`]: super::CreateCfg::archive_from

use enth_patch::Patch;

use crate::search::{FAILED, FreeSet, Point};

/// The archive's marks from `first`: `first · 2^i` for i = 0, 1, …, while the product fits a `usize` (none when
/// `first` is 0).
pub fn marks(first: usize) -> impl Iterator<Item = usize> {
    core::iter::successors((first > 0).then_some(first), |m| m.checked_mul(2))
}

/// One branch's incumbent at one mark of the archive.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    /// The mark, in the job's renders (the screening round included).
    pub mark: usize,
    /// The job's renders in the state archived: the batches that ended at or before the mark (at most the mark).
    pub renders: usize,
    /// The branch.
    pub branch: usize,
    /// Its start (an index into the job's starts).
    pub start: usize,
    /// The branch's incumbent at the mark: its best by the objective, or under the [`TieBand`] the patch the band
    /// kept.
    pub patch: Patch,
    /// The incumbent's objective distance.
    pub distance: f64,
    /// The branch's own renders at the mark.
    pub branch_renders: usize,
    /// Whether successive halving had pruned the branch by the mark (it keeps its last incumbent). Pruning happens
    /// between rounds and never depends on the budget, so a run capped at the mark reads the same.
    pub pruned: bool,
}

/// The tie band ([module docs](self)): when a new candidate replaces a branch's incumbent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum TieBand {
    /// No band: the incumbent is the branch's best by the objective (create before S2b).
    #[default]
    Off,
    /// A gain smaller than this width (in objective units) does not replace the incumbent, unless the new candidate
    /// is also closer to the branch's start.
    Width(f64),
}

impl TieBand {
    /// The band's width in objective units (0 when off).
    #[must_use]
    pub fn width(self) -> f64 {
        match self {
            TieBand::Off => 0.0,
            TieBand::Width(w) => w,
        }
    }

    /// Whether the band can keep an incumbent a plain minimum would replace.
    #[must_use]
    pub fn is_on(self) -> bool {
        self.width() > 0.0
    }

    pub(crate) fn valid(self) -> bool {
        match self {
            TieBand::Off => true,
            TieBand::Width(w) => w.is_finite() && w >= 0.0,
        }
    }
}

/// The normalised parameter distance from a branch's start (`start`, the start's point on `free`) to `patch`: the
/// Euclidean distance over the continuous axes on their normalised 0–1 scale, with each categorical axis that
/// differs counting 1 (the whole of a normalised axis).
#[must_use]
pub fn start_distance(free: &FreeSet, start: &Point, patch: &Patch) -> f64 {
    let p = free.point_of(patch);
    let mut sum = 0.0f64;
    for (a, b) in p.cont.iter().zip(&start.cont) {
        let d = a - b;
        sum += d * d;
    }
    for (a, b) in p.cat.iter().zip(&start.cat) {
        if a != b {
            sum += 1.0;
        }
    }
    libm::sqrt(sum)
}

/// A branch's incumbent under a tie band: the patch it reports, its distance, and how far it sits from the branch's
/// start. Fed every candidate the branch evaluates, in evaluation order.
#[derive(Clone, Debug, PartialEq)]
pub struct Incumbent {
    /// The incumbent patch.
    pub patch: Patch,
    /// Its objective distance ([`FAILED`] for a candidate that did not score).
    pub distance: f64,
    /// Its normalised parameter distance from the branch's start.
    pub from_start: f64,
    width: f64,
}

impl Incumbent {
    /// The branch's start as its first incumbent, at its screening distance.
    #[must_use]
    pub fn new(start: Patch, distance: f64, band: TieBand) -> Incumbent {
        Incumbent {
            patch: start,
            distance: if distance.is_finite() {
                distance
            } else {
                FAILED
            },
            from_start: 0.0,
            width: band.width(),
        }
    }

    /// Offer a candidate; returns whether it became the incumbent. A candidate replaces the incumbent when it is
    /// better by at least the band's width, or better by less and closer to the start. A distance that is not finite
    /// counts as [`FAILED`]; with the band off this is the search's own rule (strictly better, the first of equals).
    pub fn offer(&mut self, patch: &Patch, distance: f64, from_start: f64) -> bool {
        let d = if distance.is_finite() {
            distance
        } else {
            FAILED
        };
        let gain = self.distance - d;
        let replace = gain > 0.0 && (gain >= self.width || from_start < self.from_start);
        if replace {
            self.patch.clone_from(patch);
            self.distance = d;
            self.from_start = from_start;
        }
        replace
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marks_double_from_the_first_and_never_overflow() {
        let m: Vec<usize> = marks(250).take(10).collect();
        assert_eq!(
            m,
            [
                250, 500, 1_000, 2_000, 4_000, 8_000, 16_000, 32_000, 64_000, 128_000
            ]
        );
        assert_eq!(marks(0).count(), 0);
        assert!(marks(usize::MAX / 2).count() <= 2);
    }

    #[test]
    fn the_band_keeps_the_incumbent_unless_the_gain_is_wide_or_it_moves_toward_the_start() {
        let p = Patch::init();
        let mut inc = Incumbent::new(p.clone(), 1.0, TieBand::Width(0.1));
        // A small gain farther from the start: kept.
        assert!(!inc.offer(&p, 0.95, 0.5));
        assert_eq!(inc.distance, 1.0);
        // A gain at least the width: replaced, whatever the distance from the start.
        assert!(inc.offer(&p, 0.875, 0.8));
        assert_eq!((inc.distance, inc.from_start), (0.875, 0.8));
        // A small gain closer to the start: replaced.
        assert!(inc.offer(&p, 0.86, 0.3));
        // No gain: kept, even closer to the start.
        assert!(!inc.offer(&p, 0.86, 0.0));
        assert!(!inc.offer(&p, 0.95, 0.0));
        // A failure is never a gain over a score.
        assert!(!inc.offer(&p, f64::NAN, 0.0));
    }

    #[test]
    fn with_the_band_off_the_incumbent_is_the_first_strict_minimum() {
        let p = Patch::init();
        let mut inc = Incumbent::new(p.clone(), f64::INFINITY, TieBand::Off);
        assert!(
            inc.distance.to_bits() == FAILED.to_bits(),
            "a failure scores FAILED"
        );
        let ds = [0.5, 0.7, 0.5, 0.4999, f64::INFINITY, 0.2];
        let took: Vec<bool> = ds.iter().map(|&d| inc.offer(&p, d, 9.0)).collect();
        assert_eq!(took, [true, false, false, true, false, true]);
        assert_eq!(inc.distance, 0.2);
        assert!(!TieBand::Width(f64::NAN).valid());
        assert!(!TieBand::Width(-1.0).valid());
        assert!(TieBand::Width(0.0).valid() && !TieBand::Width(0.0).is_on());
    }
}
