//! **Owner: lane ECK; the ladders are lane G4's since 2026-11-29.** Ear check's staircases, measured.
//!
//! Ear check is the one shipped game whose difficulty is a number the code can set: the odd interval is the base with
//! one control moved, and the staircase walks the rungs of that control's ladder
//! (`enth_challenge::ear::ladder::CHECK_LADDERS`: per control, rungs about one JND apart, all in one direction;
//! `params::ear_check_rung` draws a trial). This measures, for each ladder, how far apart the base and the odd interval
//! are under `sound/1` at each rung, and runs the staircase simulations over it (`ear.md`: "items placed by measured
//! JND distance"). Until G4's ladders landed this measured 8 down to 1 whole parameter steps of level 1's pool.
//!
//! The distance of a draw is the smaller of the two directions (the base as the target and the odd interval as the
//! target), as `choice_audibility` measures lesson options; a row is the median over the draws.

use enth_challenge::ear::ladder;
use enth_challenge::ear::params;
use enth_patch::ParamAddr;

use super::check::{Plan, par_map};
use super::game::check_rung;
use super::metric::{self, Calibrations, Playable};
use super::staircase::{self, Evaluation, Ladder, Row};

/// Draws per (control, rung) point.
pub const DRAWS: u32 = 4;

/// One control's measured ladder.
#[derive(Clone, Debug)]
pub struct StepLadder {
    /// The control.
    pub control: String,
    /// Each rung's distance in the control's unit, with the unit (`16 st`).
    pub sizes: Vec<String>,
    /// The ladder: level 1 is the first rung.
    pub ladder: Ladder,
    /// The simulations (`None` when the ladder has fewer than four rungs).
    pub eval: Option<Evaluation>,
}

/// The controls Ear check has a staircase for, with their ladders.
///
/// # Errors
/// A ladder's control does not parse.
pub fn controls() -> Result<Vec<(ParamAddr, &'static ladder::CheckLadder)>, String> {
    ladder::CHECK_LADDERS
        .iter()
        .map(|l| {
            l.control
                .parse()
                .map(|a| (a, l))
                .map_err(|e| format!("{}: {e}", l.control))
        })
        .collect()
}

/// The distance, in JND, of one draw: the base against the odd interval.
fn draw_jnd(
    control: &ParamAddr,
    rung: u8,
    seed: u64,
    index: u32,
    cache: &Calibrations,
) -> Result<f64, String> {
    let (base, odd) = check_rung(control, rung, seed, index)?;
    let (pb, po) = (Playable::of(&base)?, Playable::of(&odd)?);
    let (hb, ho) = (metric::hear(&pb)?, metric::hear(&po)?);
    let (cb, co) = (cache.get(&base, &pb)?, cache.get(&odd, &po)?);
    Ok(metric::jnd_between(&cb, &hb, &ho).min(metric::jnd_between(&co, &hb, &ho)))
}

/// Measure every control's ladder and simulate the staircase over it.
///
/// # Errors
/// A trial cannot be drawn or rendered.
pub fn reference(plan: &Plan, cache: &Calibrations) -> Result<Vec<StepLadder>, String> {
    let controls = controls()?;
    let points: Vec<(usize, u8)> = controls
        .iter()
        .enumerate()
        .flat_map(|(c, (_, l))| (1..=l.rungs()).map(move |r| (c, r)))
        .collect();
    let measured = par_map(&points, plan.jobs, |&(c, rung)| -> Result<f64, String> {
        let mut ds = Vec::new();
        for k in 0..DRAWS {
            let seed = plan.seed ^ (u64::from(rung) << 8) ^ u64::from(k);
            ds.push(draw_jnd(&controls[c].0, rung, seed, k, cache)?);
        }
        ds.sort_by(f64::total_cmp);
        Ok(ds[ds.len() / 2].midpoint(ds[(ds.len() - 1) / 2]))
    });
    let mut out = Vec::new();
    for (c, (control, l)) in controls.iter().enumerate() {
        let mut rows = Vec::new();
        for rung in 1..=l.rungs() {
            let i = points
                .iter()
                .position(|p| *p == (c, rung))
                .ok_or("a point is missing")?;
            let jnd = measured[i]
                .clone()
                .map_err(|e| format!("{control} at rung {rung}: {e}"))?;
            rows.push(Row {
                jnd,
                options: usize::from(params::EAR_CHECK_INTERVALS),
            });
        }
        let ladder = Ladder {
            name: format!("Ear check steps, {control}"),
            rows,
        };
        let eval = staircase::evaluate(&ladder, plan.runs, plan.seed ^ (c as u64 + 1));
        out.push(StepLadder {
            control: control.to_string(),
            sizes: l.sizes.iter().map(|v| format!("{v} {}", l.unit)).collect(),
            ladder,
            eval,
        });
    }
    Ok(out)
}
