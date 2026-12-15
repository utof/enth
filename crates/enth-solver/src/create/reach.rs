//! **Owner: lane RCH** (S2b, part 1: search reach on the axes). Three switches of [`CreateCfg::reach`](super::CreateCfg::reach), each off
//! by default, each with its own A/B (`docs/r3.md`, "Search reach on the axes"):
//!
//! 1. **Interval axes** ([`Reach::intervals`]): every pitch-class axis (the `semi` of an `osc`, a `wt` or a `comb`)
//!    leaves CMA-ES's continuous vector and becomes a categorical axis over whole semitones from −24 to +24 (and
//!    its start's value). The search's probe branches over the intervals a generator in that role is usually set to
//!    ([`interval_plans`]); its expansions later try every value; `fine` stays continuous. The FM-ratio result
//!    behind it: one constrained search per interval between low-order ratios found the ratio on 96.7 % of targets
//!    against 68.1 % from random starts (`DAFx26` paper 37, the S2b research note on search).
//! 2. **The mixed-variable optimiser** ([`Reach::mixed`]): each branch's runs are lane MIX's `CatCMA` with Margin
//!    over the continuous, categorical, interval and integer axes at once ([`SearchCfg::mixed`]) instead of CMA-ES
//!    with the categorical choice held fixed.
//! 3. **Steps from the spread** ([`Reach::spread`]): a branch's first step on each continuous axis is scaled by how
//!    far the job's target-conditioned starts (the k-NN neighbours and the model's hypotheses) disagree on it
//!    ([`spread_scales`]): where they agree the step is small, where they disagree it is up to twice the default.
//!    The cheap form of warm-started CMA-ES (arXiv 2012.06932).
//!
//! Each switch changes only how a branch's [`Search`](crate::search::Search) is built, so the schedule, the budget's
//! cap, the archive and the record's replay are as before: a job is still a pure function of its target, starts and
//! settings for any worker count, and a capped run is still a prefix of a longer one (`tests/create_reach.rs`).
//!
//! [`SearchCfg::mixed`]: crate::search::SearchCfg::mixed

use enth_patch::{ModuleKind, Patch};

use crate::heuristic;
use crate::search::{FreeSet, IntervalPlan};

/// The search-reach switches of a create job (lane RCH, S2b part 1). [`Reach::OFF`] (the default) is create as
/// F-obj left it, bit for bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "three independent switches, each with its own A/B and verdict"
)]
pub struct Reach {
    /// Step 1: pitch-class axes as interval axes ([module docs](self)).
    pub intervals: bool,
    /// Step 2: the mixed-variable optimiser under the categorical, interval and integer axes.
    pub mixed: bool,
    /// Step 3: each branch's first steps from the spread of the neighbours and hypotheses.
    pub spread: bool,
}

impl Reach {
    /// Every step off: create as before.
    pub const OFF: Reach = Reach {
        intervals: false,
        mixed: false,
        spread: false,
    };

    /// Whether every step is off.
    #[must_use]
    pub fn is_off(self) -> bool {
        self == Reach::OFF
    }
}

/// The whole semitones an interval axis may take, relative to the played note (the S2b sampler's range for
/// `wt1.semi`, `comb1.semi` and an operator's `osc2.semi`).
pub const INTERVAL_RANGE: (i32, i32) = (-24, 24);

/// The intervals the probe tries on the generator the heuristic tunes (the first `osc` heard in the voice): in
/// create the job plays the clip's own key, so its pitch is at 0 and only an octave can be another reading of it.
pub const PITCH_PROBE: [f32; 3] = [-12.0, 0.0, 12.0];

/// The intervals the probe tries on any other generator heard in the voice: the S2b sampler's pitch items, the
/// octaves and fifths a stack is built from.
pub const VOICE_PROBE: [f32; 7] = [-24.0, -12.0, 0.0, 7.0, 12.0, 19.0, 24.0];

/// The intervals the probe tries on an FM operator (a generator at level 0 feeding an audio route): the low-order
/// ratios 1:2, 1:1, 3:2, 2:1, 3:1 and 4:1, in whole semitones as the S2b sampler draws them.
pub const OPERATOR_PROBE: [f32; 6] = [-12.0, 0.0, 7.0, 12.0, 19.0, 24.0];

/// The intervals the probe tries on a comb: its teeth on the harmonics the S2b sampler draws.
pub const COMB_PROBE: [f32; 7] = [-12.0, 0.0, 5.0, 7.0, 12.0, 19.0, 24.0];

/// The interval axes of a branch over `free` from `patch` (step 1): every continuous `semi` of an `osc`, `wt` or
/// `comb`, with the values of [`INTERVAL_RANGE`] and the probe list of its role.
#[must_use]
pub fn interval_plans(patch: &Patch, free: &FreeSet) -> Vec<IntervalPlan> {
    let values: Vec<f32> = (INTERVAL_RANGE.0..=INTERVAL_RANGE.1)
        .map(|v| v as f32)
        .collect();
    let pitch = heuristic::pitch_oscillator(patch);
    let mut out = Vec::new();
    for &i in free.continuous() {
        let addr = &free.axes()[i].addr;
        if addr.param() != "semi" {
            continue;
        }
        let Some(id) = addr.module_id() else {
            continue;
        };
        let Some((_, m)) = patch.find(id) else {
            continue;
        };
        let probe: &[f32] = match m.kind {
            ModuleKind::Comb => &COMB_PROBE,
            ModuleKind::Osc | ModuleKind::Wt => {
                if pitch.as_ref() == Some(id) {
                    &PITCH_PROBE
                } else if heuristic::in_the_voice(patch, m) {
                    &VOICE_PROBE
                } else {
                    &OPERATOR_PROBE
                }
            }
            _ => continue,
        };
        out.push(IntervalPlan {
            addr: addr.clone(),
            values: values.clone(),
            probe: probe.to_vec(),
        });
    }
    out
}

/// The fewest target-conditioned starts that must carry a parameter before their spread sets its step.
pub const MIN_SPREAD_STARTS: usize = 4;

/// The default first step of a branch's search on the normalised axis ([`SearchCfg`]'s `sigma_start`): a spread
/// equal to it keeps the default step.
///
/// [`SearchCfg`]: crate::search::SearchCfg
const SIGMA_START: f64 = 0.15;

/// The first-step scale of each continuous axis of `free` from the spread of `starts` (step 3): the standard
/// deviation of the axis's normalised value over the starts whose module is there and enabled, over the default
/// step. An axis fewer than [`MIN_SPREAD_STARTS`] carry, or on which they all agree exactly (a parameter the
/// neighbours' generator never draws), keeps the default (1). [`Search::set_step_scales`] bounds the rest.
///
/// [`Search::set_step_scales`]: crate::search::Search::set_step_scales
#[must_use]
pub fn spread_scales(free: &FreeSet, starts: &[&Patch]) -> Vec<f64> {
    free.continuous()
        .iter()
        .map(|&i| {
            let axis = &free.axes()[i];
            let us: Vec<f64> = starts
                .iter()
                .filter(|p| {
                    axis.addr
                        .module_id()
                        .is_none_or(|id| p.find(id).is_some_and(|(_, m)| m.enabled))
                })
                .filter_map(|p| p.value(&axis.addr))
                .map(|v| f64::from(axis.spec.to_norm(v)))
                .collect();
            if us.len() < MIN_SPREAD_STARTS {
                return 1.0;
            }
            let n = us.len() as f64;
            let mean = us.iter().sum::<f64>() / n;
            let var = us.iter().map(|u| (u - mean) * (u - mean)).sum::<f64>() / n;
            let sd = libm::sqrt(var);
            if sd < 1e-6 { 1.0 } else { sd / SIGMA_START }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use enth_patch::file;

    use super::super::s2a::s2a_templates;
    use super::super::{TargetPerf, free_set};
    use super::*;
    use crate::search::AxisKind;

    /// The dev targets' performance (C3, held 1.5 s of 3 s), as `s2a.rs` counts the templates' axes.
    fn perf() -> TargetPerf {
        TargetPerf {
            key: 48,
            velocity: 100.0 / 127.0,
            on_s: 0.0,
            hold_s: 1.5,
            duration_s: 3.0,
            f0_hz: None,
        }
    }

    fn load(text: &str) -> Patch {
        file::load(text).unwrap().patch
    }

    /// Every template create proposes, by name.
    fn every_template() -> Vec<(String, Patch)> {
        let mut out = vec![
            (
                "init".to_owned(),
                load(include_str!(
                    "../../../../content/templates/init.patch.json"
                )),
            ),
            (
                "pluck_1osc".to_owned(),
                load(include_str!(
                    "../../../../content/templates/pluck_1osc.patch.json"
                )),
            ),
            (
                "pad_2osc".to_owned(),
                load(include_str!(
                    "../../../../content/templates/pad_2osc.patch.json"
                )),
            ),
            (
                "bass_sub".to_owned(),
                load(include_str!(
                    "../../../../content/templates/bass_sub.patch.json"
                )),
            ),
        ];
        out.extend(s2a_templates().into_iter().map(|t| (t.name, t.patch)));
        out
    }

    fn probe_of(free: &FreeSet, addr: &str) -> Option<Vec<f32>> {
        let i = free
            .axes()
            .iter()
            .position(|a| a.addr.to_string() == addr)?;
        let k = free.categorical().iter().position(|&j| j == i)?;
        let AxisKind::Categorical { values } = &free.axes()[i].kind else {
            return None;
        };
        let mut cat = vec![0; free.categorical().len()];
        cat[k] = values.iter().position(|v| *v == free.axes()[i].start)?;
        let mut out: Vec<f32> = free
            .probe_neighbours(&cat)
            .into_iter()
            .filter(|n| n[k] != cat[k])
            .map(|n| values[n[k]])
            .collect();
        out.push(free.axes()[i].start);
        out.sort_by(f32::total_cmp);
        Some(out)
    }

    /// Step 1 on every template: the `semi` axes leave the continuous vector for interval axes, nothing else moves,
    /// and each probes the intervals of its role. Prints the free-set sizes before and after (lane RCH's report).
    #[test]
    fn interval_axes_take_every_semi_off_the_continuous_vector() {
        for (name, patch) in every_template() {
            let before = free_set(&patch, &perf()).unwrap();
            let plans = interval_plans(&patch, &before);
            let after = before.with_intervals(&plans);
            let semis = before
                .continuous()
                .iter()
                .filter(|&&i| before.axes()[i].addr.param() == "semi")
                .count();
            assert_eq!(plans.len(), semis, "{name}");
            assert_eq!(after.len(), before.len(), "{name}: the same parameters");
            assert_eq!(after.continuous().len(), before.continuous().len() - semis);
            assert_eq!(
                after.categorical().len(),
                before.categorical().len() + semis
            );
            let start = after.point_of(&patch);
            assert_eq!(after.apply(&patch, &start).unwrap(), patch, "{name}");
            let probes = |f: &FreeSet| f.probe_neighbours(&f.point_of(&patch).cat).len();
            println!(
                "{name}: before {} continuous + {} categorical (probe {}), after {} + {} with {semis} interval axes (probe {})",
                before.continuous().len(),
                before.categorical().len(),
                probes(&before),
                after.continuous().len(),
                after.categorical().len(),
                probes(&after),
            );
            for p in &plans {
                let k = after
                    .categorical()
                    .iter()
                    .position(|&i| after.axes()[i].addr == p.addr)
                    .unwrap();
                assert!(after.is_interval(k));
                println!(
                    "  {}: probe {:?}",
                    p.addr,
                    probe_of(&after, &p.addr.to_string())
                );
            }
        }
    }

    #[test]
    fn each_generator_probes_the_intervals_of_its_role() {
        let fm = s2a_templates()
            .into_iter()
            .find(|t| t.name == "fm_bass")
            .unwrap();
        let free = free_set(&fm.patch, &perf()).unwrap();
        let plans = interval_plans(&fm.patch, &free);
        let probe = |a: &str| {
            plans
                .iter()
                .find(|p| p.addr.to_string() == a)
                .map(|p| p.probe.clone())
        };
        // osc2 is the FM operator (level 0 into wt1.pm), osc3 the sub the heuristic tunes, wt1 the carrier.
        assert_eq!(probe("osc2.semi"), Some(OPERATOR_PROBE.to_vec()));
        assert_eq!(probe("osc3.semi"), Some(PITCH_PROBE.to_vec()));
        assert_eq!(probe("wt1.semi"), Some(VOICE_PROBE.to_vec()));
        let plan = plans
            .iter()
            .find(|p| p.addr.to_string() == "osc2.semi")
            .unwrap();
        assert_eq!(plan.values.len(), 49);
        assert!(plan.values.iter().all(|v| v.fract() == 0.0));
        let after = free.with_intervals(&plans);
        // fm_bass's +24 st ratio is a value of its axis, so the start is itself.
        assert_eq!(
            after.apply(&fm.patch, &after.point_of(&fm.patch)).unwrap(),
            fm.patch
        );
    }

    #[test]
    fn the_spread_of_the_starts_sets_each_first_step() {
        let base = load(include_str!(
            "../../../../content/templates/bass_sub.patch.json"
        ));
        let free = free_set(&base, &perf()).unwrap();
        let k_of = |a: &str| {
            free.continuous()
                .iter()
                .position(|&i| free.axes()[i].addr.to_string() == a)
                .unwrap_or_else(|| {
                    panic!(
                        "{a} in {:?}",
                        free.addrs().map(ToString::to_string).collect::<Vec<_>>()
                    )
                })
        };
        let with = |cut: f32, lvl: f32| {
            let mut p = base.clone();
            for (a, v) in [("filter1.cutoff", cut), ("osc2.level", lvl)] {
                enth_patch::apply(
                    &mut p,
                    enth_patch::Op::SetParam {
                        addr: a.parse().unwrap(),
                        value: v,
                    },
                )
                .unwrap();
            }
            p
        };
        // Four starts that agree on the level and disagree on the cutoff by octaves.
        let starts = [
            with(100.0, 80.0),
            with(800.0, 81.0),
            with(3_000.0, 79.0),
            with(10_000.0, 80.0),
        ];
        let refs: Vec<&Patch> = starts.iter().collect();
        let scales = spread_scales(&free, &refs);
        assert!(scales[k_of("filter1.cutoff")] > 1.0, "{scales:?}");
        assert!(scales[k_of("osc2.level")] < 0.2, "{scales:?}");
        // An axis every start leaves alone keeps the default; too few starts say nothing.
        assert!((scales[k_of("env1.attack")] - 1.0).abs() < 1e-12);
        assert!(
            spread_scales(&free, &refs[..3])
                .iter()
                .all(|s| (s - 1.0).abs() < 1e-12)
        );
    }
}
