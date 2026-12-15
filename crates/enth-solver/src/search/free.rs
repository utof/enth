//! The search space of a match: the free parameters, which axis each is searched on, and how a point of that space
//! becomes a patch.
//!
//! - A **continuous** axis is a `Float` parameter (or an `Int` with more than [`MAX_CATEGORIES`] values, rounded when
//!   it is applied). It is searched on its normalised axis `u ∈ [0, 1]` (`ParamSpec::to_norm` / `from_norm`), the
//!   domain the scale defines: an octave of cutoff is the same step everywhere and a time knob is as fine at 5 ms as
//!   at 5 s.
//! - A **categorical** axis is an `Enum`, a `Toggle` or a small `Int`: a waveform, a filter mode. CMA-ES cannot
//!   move on it, so the search fixes it per run and switches it between runs
//!   ([`neighbours`](FreeSet::neighbours)).
//!
//! - A **macro axis** (lane HOK, [`FreeSet::new_with_macros`]) is a macro knob's position, 0–1 ([`MACRO_VALUE`],
//!   linear), searched like a continuous parameter. Macro axes come after the continuous parameters in a point's
//!   continuous vector, in the order given; a set without them is exactly the set it always was.
//!
//! A point becomes a patch only through ops (`Op::SetParam`, and `Op::SetMacro` for a macro, applied as one
//! transaction), as AGENTS.md requires, so a candidate is always a valid patch.

use enth_params::{Kind, ParamSpec};
use enth_patch::catalogue::MACRO_VALUE;
use enth_patch::{MacroIndex, Op, ParamAddr, Patch, apply_all};

use super::SearchError;

/// An `Int` parameter with more values than this is searched as a continuous axis (and rounded); an `Enum` or a
/// `Toggle` is always categorical.
pub const MAX_CATEGORIES: usize = 8;

/// How one free parameter is searched.
#[derive(Clone, Debug, PartialEq)]
pub enum AxisKind {
    /// On the normalised axis, 0–1.
    Continuous,
    /// One of these plain values (an enum's item indices, a toggle's 0 and 1, a small integer range).
    Categorical {
        /// The values, in ascending order.
        values: Vec<f32>,
    },
}

/// One free parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    /// Where it lives.
    pub addr: ParamAddr,
    /// Its range, scale and kind (the bounds of the search come from here).
    pub spec: &'static ParamSpec,
    /// How it is searched.
    pub kind: AxisKind,
    /// Its plain value in the start patch.
    pub start: f32,
}

/// One free macro knob (lane HOK): searched on its position, 0–1, like a continuous parameter, and set with
/// `Op::SetMacro`.
#[derive(Clone, Debug, PartialEq)]
pub struct MacroAxis {
    /// Which macro.
    pub index: MacroIndex,
    /// Its position in the start patch.
    pub start: f32,
}

impl MacroAxis {
    /// The range and scale it is searched on: the macro value's own ([`MACRO_VALUE`]: 0–1, linear).
    #[must_use]
    pub fn spec(&self) -> &'static ParamSpec {
        &MACRO_VALUE
    }
}

/// A point of the search space: the normalised position on every continuous axis and the chosen value index on
/// every categorical axis, each in [`FreeSet`] order.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    /// Normalised positions, one per continuous axis: the continuous parameters, then the macro axes.
    pub cont: Vec<f64>,
    /// Indices into [`AxisKind::Categorical::values`], one per categorical axis.
    pub cat: Vec<usize>,
}

/// The parameters a match may move, in the order they were given (duplicates dropped), and the macro knobs.
#[derive(Clone, Debug, PartialEq)]
pub struct FreeSet {
    axes: Vec<Axis>,
    cont: Vec<usize>,
    cat: Vec<usize>,
    /// The macro axes, after the continuous parameters in a point's continuous vector.
    macros: Vec<MacroAxis>,
    /// Per categorical axis (in [`categorical`](Self::categorical) order): for an **interval axis** ([`FreeSet::with_intervals`]),
    /// the value indices the probe tries first; `None` for an ordinary categorical axis, whose every value is probed.
    probe: Vec<Option<Vec<usize>>>,
}

/// A pitch-class parameter taken off the continuous vector (lane RCH, S2b): its whole-semitone values, and the
/// intervals the probe tries first ([`FreeSet::with_intervals`]).
#[derive(Clone, Debug, PartialEq)]
pub struct IntervalPlan {
    /// The parameter (an `osc`, `wt` or `comb` module's `semi`).
    pub addr: ParamAddr,
    /// Every value the axis may take (plain units, any order; the start's value is added).
    pub values: Vec<f32>,
    /// The values the probe tries as interval branches (each must be in `values`; the start's value is added).
    pub probe: Vec<f32>,
}

fn categorical_values(spec: &ParamSpec) -> Option<Vec<f32>> {
    match spec.kind {
        Kind::Float { .. } => None,
        Kind::Enum(items) => Some((0..items.len()).map(|i| i as f32).collect()),
        Kind::Toggle => Some(vec![0.0, 1.0]),
        Kind::Int { min, max } => {
            let n = (i64::from(max) - i64::from(min) + 1) as usize;
            (n <= MAX_CATEGORIES).then(|| (min..=max).map(|v| v as f32).collect())
        }
    }
}

impl FreeSet {
    /// The free set of `addrs` in `start`: each address must name a parameter of a module `start` has.
    ///
    /// # Errors
    /// [`SearchError::UnknownParam`] for an address `start` lacks, [`SearchError::NoFreeParameters`] for an empty
    /// list.
    pub fn new(start: &Patch, addrs: &[ParamAddr]) -> Result<FreeSet, SearchError> {
        FreeSet::new_with_macros(start, addrs, &[])
    }

    /// The free set of `addrs` and the macro knobs `macros` in `start` (lane HOK): as [`FreeSet::new`], plus a
    /// macro axis per macro (duplicates dropped), each searched on its position like a continuous parameter, after
    /// the continuous parameters in a point. Either list may be empty, not both. With no macros, `FreeSet::new`.
    ///
    /// # Errors
    /// As [`FreeSet::new`]; [`SearchError::NoFreeParameters`] when both lists are empty.
    pub fn new_with_macros(
        start: &Patch,
        addrs: &[ParamAddr],
        macros: &[MacroIndex],
    ) -> Result<FreeSet, SearchError> {
        let mut axes: Vec<Axis> = Vec::new();
        for addr in addrs {
            if axes.iter().any(|a| &a.addr == addr) {
                continue;
            }
            let (Some(spec), Some(value)) = (start.spec(addr), start.value(addr)) else {
                return Err(SearchError::UnknownParam {
                    addr: addr.to_string(),
                });
            };
            let kind = match categorical_values(spec) {
                Some(values) => AxisKind::Categorical { values },
                None => AxisKind::Continuous,
            };
            axes.push(Axis {
                addr: addr.clone(),
                spec,
                kind,
                start: value,
            });
        }
        let mut knobs: Vec<MacroAxis> = Vec::new();
        for &index in macros {
            if knobs.iter().any(|m| m.index == index) {
                continue;
            }
            knobs.push(MacroAxis {
                index,
                start: start.macros[index.get()].value,
            });
        }
        if axes.is_empty() && knobs.is_empty() {
            return Err(SearchError::NoFreeParameters);
        }
        let cont = (0..axes.len())
            .filter(|&i| axes[i].kind == AxisKind::Continuous)
            .collect();
        let cat: Vec<usize> = (0..axes.len())
            .filter(|&i| axes[i].kind != AxisKind::Continuous)
            .collect();
        let probe = vec![None; cat.len()];
        Ok(FreeSet {
            axes,
            cont,
            cat,
            macros: knobs,
            probe,
        })
    }

    /// This set with the planned axes turned into **interval axes** (lane RCH, S2b, step 1): each named continuous
    /// axis becomes a categorical one over its plan's values plus the start's own value (ascending, duplicates
    /// dropped), so CMA-ES no longer moves it and the search's choices (its probe, its runs per choice, its
    /// expansions) branch over it instead. The probe tries the plan's `probe` values (and the start's) one flip
    /// away from the start; the expansion after the runs tries every value ([`FreeSet::neighbours`]). A plan that
    /// names no continuous axis of the set is ignored, and the axes keep their order.
    #[must_use]
    pub fn with_intervals(&self, plans: &[IntervalPlan]) -> FreeSet {
        let mut axes = self.axes.clone();
        let mut probes: Vec<(usize, Vec<f32>)> = Vec::new();
        for plan in plans {
            let Some(i) = axes
                .iter()
                .position(|a| a.addr == plan.addr && a.kind == AxisKind::Continuous)
            else {
                continue;
            };
            let start = axes[i].start;
            let mut values: Vec<f32> = plan
                .values
                .iter()
                .copied()
                .chain(core::iter::once(start))
                .filter(|v| v.is_finite())
                .collect();
            values.sort_by(f32::total_cmp);
            values.dedup();
            if values.len() < 2 {
                continue;
            }
            let mut probe = plan.probe.clone();
            probe.push(start);
            axes[i].kind = AxisKind::Categorical { values };
            probes.push((i, probe));
        }
        let cont: Vec<usize> = (0..axes.len())
            .filter(|&i| axes[i].kind == AxisKind::Continuous)
            .collect();
        let cat: Vec<usize> = (0..axes.len())
            .filter(|&i| axes[i].kind != AxisKind::Continuous)
            .collect();
        let probe = cat
            .iter()
            .map(|&i| {
                if let Some((_, want)) = probes.iter().find(|(j, _)| *j == i) {
                    let AxisKind::Categorical { values } = &axes[i].kind else {
                        return None;
                    };
                    let mut idx: Vec<usize> = values
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| want.contains(v))
                        .map(|(n, _)| n)
                        .collect();
                    idx.dedup();
                    Some(idx)
                } else {
                    self.probe_of_axis(i)
                }
            })
            .collect();
        FreeSet {
            axes,
            cont,
            cat,
            macros: self.macros.clone(),
            probe,
        }
    }

    /// The probe list of axis `i` in this set, if it is an interval axis.
    fn probe_of_axis(&self, i: usize) -> Option<Vec<usize>> {
        let k = self.cat.iter().position(|&j| j == i)?;
        self.probe.get(k).cloned().flatten()
    }

    /// Whether categorical axis `k` (an index into [`categorical`](Self::categorical)) is an interval axis: its
    /// values are ordered semitones, not unordered items.
    #[must_use]
    pub fn is_interval(&self, k: usize) -> bool {
        self.probe.get(k).is_some_and(Option::is_some)
    }

    /// The observable parameters of `start` under a phrase's mask (`enth_challenge::random::observable`): gauges,
    /// nuisances, dead and disabled parameters stay out, as in the generator and the structure score.
    ///
    /// # Errors
    /// [`SearchError::NoFreeParameters`] when nothing is observable.
    pub fn from_mask(
        start: &Patch,
        mask: &enth_challenge::random::Mask,
    ) -> Result<FreeSet, SearchError> {
        let addrs: Vec<ParamAddr> = mask.observable_params().cloned().collect();
        FreeSet::new(start, &addrs)
    }

    /// Every parameter axis, in order (the macro axes are [`macros`](Self::macros)).
    #[must_use]
    pub fn axes(&self) -> &[Axis] {
        &self.axes
    }

    /// The macro axes, in order: continuous axes `continuous().len()..n_continuous()` of a point.
    #[must_use]
    pub fn macros(&self) -> &[MacroAxis] {
        &self.macros
    }

    /// The length of a point's continuous vector: the continuous parameters, then the macro axes.
    #[must_use]
    pub fn n_continuous(&self) -> usize {
        self.cont.len() + self.macros.len()
    }

    /// The range and scale of continuous axis `k` of a point (`k < n_continuous()`), and its parameter's address
    /// (`None` for a macro axis).
    #[must_use]
    pub fn continuous_axis(&self, k: usize) -> Option<(&'static ParamSpec, Option<&ParamAddr>)> {
        match self.cont.get(k) {
            Some(&i) => Some((self.axes[i].spec, Some(&self.axes[i].addr))),
            None => self
                .macros
                .get(k - self.cont.len())
                .map(|m| (m.spec(), None)),
        }
    }

    /// The addresses, in order.
    pub fn addrs(&self) -> impl Iterator<Item = &ParamAddr> {
        self.axes.iter().map(|a| &a.addr)
    }

    /// Whether `addr` is free.
    #[must_use]
    pub fn contains(&self, addr: &ParamAddr) -> bool {
        self.axes.iter().any(|a| &a.addr == addr)
    }

    /// How many axes: parameters and macros.
    #[must_use]
    pub fn len(&self) -> usize {
        self.axes.len() + self.macros.len()
    }

    /// Always false: a free set has at least one axis.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The continuous parameter axes (indices into [`axes`](Self::axes)), in order; the macro axes follow them in a
    /// point ([`n_continuous`](Self::n_continuous)).
    #[must_use]
    pub fn continuous(&self) -> &[usize] {
        &self.cont
    }

    /// The categorical axes (indices into [`axes`](Self::axes)), in order.
    #[must_use]
    pub fn categorical(&self) -> &[usize] {
        &self.cat
    }

    /// The point of a patch: where its values sit on every axis (a categorical value not in the axis's list reads as
    /// the first one).
    #[must_use]
    pub fn point_of(&self, patch: &Patch) -> Point {
        let value = |a: &Axis| patch.value(&a.addr).unwrap_or(a.start);
        Point {
            cont: self
                .cont
                .iter()
                .map(|&i| f64::from(self.axes[i].spec.to_norm(value(&self.axes[i]))))
                .chain(
                    self.macros
                        .iter()
                        .map(|m| f64::from(m.spec().to_norm(patch.macros[m.index.get()].value))),
                )
                .collect(),
            cat: self
                .cat
                .iter()
                .map(|&i| {
                    let a = &self.axes[i];
                    match &a.kind {
                        AxisKind::Categorical { values } => {
                            let v = value(a);
                            values.iter().position(|x| *x == v).unwrap_or(0)
                        }
                        AxisKind::Continuous => 0,
                    }
                })
                .collect(),
        }
    }

    /// The point of the start patch (what [`FreeSet::new`] read).
    #[must_use]
    pub fn start_point(&self) -> Point {
        let value = |i: usize| self.axes[i].start;
        Point {
            cont: self
                .cont
                .iter()
                .map(|&i| f64::from(self.axes[i].spec.to_norm(value(i))))
                .chain(
                    self.macros
                        .iter()
                        .map(|m| f64::from(m.spec().to_norm(m.start))),
                )
                .collect(),
            cat: self
                .cat
                .iter()
                .map(|&i| match &self.axes[i].kind {
                    AxisKind::Categorical { values } => {
                        values.iter().position(|x| *x == value(i)).unwrap_or(0)
                    }
                    AxisKind::Continuous => 0,
                })
                .collect(),
        }
    }

    /// The patch for a point: `base` with every free parameter set through one transaction of `SetParam` ops (and
    /// `SetMacro` for the macro axes, after them). `None` if the transaction fails (the point names a value the
    /// patch refuses; cannot happen for points made by this set from the patch it was built on).
    #[must_use]
    pub fn apply(&self, base: &Patch, point: &Point) -> Option<Patch> {
        let mut ops = Vec::with_capacity(self.len());
        for (k, &i) in self.cont.iter().enumerate() {
            let a = &self.axes[i];
            let u = point.cont.get(k).copied().unwrap_or(0.5).clamp(0.0, 1.0) as f32;
            // A parameter still at its base position keeps its exact value: plain → normalised → plain is not an
            // exact round trip (AGENTS.md), and the start patch must stay itself.
            if base
                .value(&a.addr)
                .is_some_and(|cur| a.spec.to_norm(cur) == u)
            {
                continue;
            }
            ops.push(Op::SetParam {
                addr: a.addr.clone(),
                value: a.spec.from_norm(u),
            });
        }
        for (k, &i) in self.cat.iter().enumerate() {
            let a = &self.axes[i];
            if let AxisKind::Categorical { values } = &a.kind {
                let v = values.get(point.cat.get(k).copied().unwrap_or(0))?;
                ops.push(Op::SetParam {
                    addr: a.addr.clone(),
                    value: *v,
                });
            }
        }
        for (m, knob) in self.macros.iter().enumerate() {
            let u = point
                .cont
                .get(self.cont.len() + m)
                .copied()
                .unwrap_or(0.5)
                .clamp(0.0, 1.0) as f32;
            // As a parameter: a macro at its base position keeps its exact value.
            if knob.spec().to_norm(base.macros[knob.index.get()].value) == u {
                continue;
            }
            ops.push(Op::SetMacro {
                index: knob.index,
                value: knob.spec().from_norm(u),
            });
        }
        let mut patch = base.clone();
        apply_all(&mut patch, &ops).ok()?;
        Some(patch)
    }

    /// The assignments the probe tries one flip away from `cat`: as [`neighbours`](Self::neighbours), but an
    /// interval axis flips only to its probe values (the interval branches). Without interval axes, the same list.
    #[must_use]
    pub fn probe_neighbours(&self, cat: &[usize]) -> Vec<Vec<usize>> {
        let mut out = Vec::new();
        for (k, &i) in self.cat.iter().enumerate() {
            if let AxisKind::Categorical { values } = &self.axes[i].kind {
                let probe = self.probe.get(k).cloned().flatten();
                for v in 0..values.len() {
                    if probe.as_ref().is_some_and(|p| !p.contains(&v)) {
                        continue;
                    }
                    if cat.get(k) != Some(&v) {
                        let mut n = cat.to_vec();
                        n[k] = v;
                        out.push(n);
                    }
                }
            }
        }
        out
    }

    /// The assignments one flip away from `cat`: for each categorical axis in order, each other value in order.
    #[must_use]
    pub fn neighbours(&self, cat: &[usize]) -> Vec<Vec<usize>> {
        let mut out = Vec::new();
        for (k, &i) in self.cat.iter().enumerate() {
            if let AxisKind::Categorical { values } = &self.axes[i].kind {
                for v in 0..values.len() {
                    if cat.get(k) != Some(&v) {
                        let mut n = cat.to_vec();
                        n[k] = v;
                        out.push(n);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(s: &str) -> ParamAddr {
        s.parse().unwrap()
    }

    #[test]
    fn axes_follow_the_param_spec() {
        let p = Patch::init();
        let free = FreeSet::new(
            &p,
            &[
                addr("osc1.wave"),
                addr("osc1.semi"),
                addr("osc1.sync"),
                addr("osc1.seed"),
                addr("voice.polyphony"),
                addr("osc1.semi"),
            ],
        )
        .unwrap();
        // The duplicate is dropped; wave and sync are categorical; semi, seed (65,536 values) and polyphony (16) are
        // continuous.
        assert_eq!(free.len(), 5);
        assert_eq!(free.categorical(), &[0, 2]);
        assert_eq!(free.continuous(), &[1, 3, 4]);
        match &free.axes()[0].kind {
            AxisKind::Categorical { values } => assert_eq!(values.len(), 5),
            AxisKind::Continuous => panic!("wave is categorical"),
        }
        let pt = free.start_point();
        assert_eq!(pt, free.point_of(&p));
        assert_eq!(pt.cat, vec![2, 0], "saw is item 2, sync off");
        assert!((pt.cont[0] - 0.5).abs() < 1e-6, "semi 0 sits mid-range");
    }

    #[test]
    fn unknown_and_empty_sets_are_errors() {
        let p = Patch::init();
        assert!(matches!(
            FreeSet::new(&p, &[addr("osc9.semi")]),
            Err(SearchError::UnknownParam { .. })
        ));
        assert!(matches!(
            FreeSet::new(&p, &[addr("osc1.cutoff")]),
            Err(SearchError::UnknownParam { .. })
        ));
        assert_eq!(
            FreeSet::new(&p, &[]).unwrap_err(),
            SearchError::NoFreeParameters
        );
    }

    #[test]
    fn apply_goes_through_ops_and_round_trips_the_start() {
        let p = Patch::init();
        let free = FreeSet::new(
            &p,
            &[addr("osc1.wave"), addr("osc1.semi"), addr("env1.attack")],
        )
        .unwrap();
        // The point of a patch applied to it gives the patch back exactly, though plain → normalised → plain is not
        // an exact round trip in general (AGENTS.md).
        let same = free.apply(&p, &free.point_of(&p)).unwrap();
        assert_eq!(same, p);
        let moved = free
            .apply(
                &p,
                &Point {
                    cont: vec![1.0, 0.25],
                    cat: vec![3],
                },
            )
            .unwrap();
        assert_eq!(moved.value(&addr("osc1.wave")), Some(3.0));
        assert_eq!(moved.value(&addr("osc1.semi")), Some(48.0));
        let attack = moved.value(&addr("env1.attack")).unwrap();
        // Power(4): 0.25 of the knob is 10,000 · 0.25⁴ = 39.06 ms.
        assert!((attack - 39.0625).abs() < 0.01, "{attack}");
        // Out-of-range normalised positions clamp instead of failing.
        let clamped = free
            .apply(
                &p,
                &Point {
                    cont: vec![7.0, -3.0],
                    cat: vec![0],
                },
            )
            .unwrap();
        assert_eq!(clamped.value(&addr("osc1.semi")), Some(48.0));
        assert_eq!(clamped.value(&addr("env1.attack")), Some(0.0));
    }

    #[test]
    fn a_macro_axis_is_continuous_and_comes_after_the_parameters() {
        let mut p = Patch::init();
        p.macros[2].value = 0.25;
        let m = |i: usize| MacroIndex::new(i).unwrap();
        let addrs = [addr("osc1.wave"), addr("osc1.semi"), addr("env1.attack")];
        // Without macros, the set `new` gives.
        assert_eq!(
            FreeSet::new_with_macros(&p, &addrs, &[]).unwrap(),
            FreeSet::new(&p, &addrs).unwrap()
        );
        let free = FreeSet::new_with_macros(&p, &addrs, &[m(2), m(0), m(2)]).unwrap();
        // The duplicate is dropped; the parameters keep their places; the macros follow the continuous ones.
        assert_eq!(free.len(), 5);
        assert_eq!(free.continuous(), &[1, 2]);
        assert_eq!(free.categorical(), &[0]);
        assert_eq!(free.n_continuous(), 4);
        assert_eq!(
            free.macros(),
            &[
                MacroAxis {
                    index: m(2),
                    start: 0.25
                },
                MacroAxis {
                    index: m(0),
                    start: 0.0
                }
            ]
        );
        // Its range: the macro value's, 0–1 linear.
        let (spec, at) = free.continuous_axis(2).unwrap();
        assert_eq!((spec.key, at), ("value", None));
        assert_eq!((spec.to_norm(0.25), spec.from_norm(0.75)), (0.25, 0.75));
        assert_eq!(
            free.continuous_axis(1).unwrap().1,
            Some(&addr("env1.attack"))
        );
        assert!(free.continuous_axis(4).is_none());
        let pt = free.start_point();
        assert_eq!(pt, free.point_of(&p));
        assert_eq!(&pt.cont[2..], &[0.25, 0.0]);
        // The start round-trips with no op for a macro left in place; a moved one is `SetMacro`, clamped to 0–1.
        assert_eq!(free.apply(&p, &pt).unwrap(), p);
        let mut moved_pt = pt.clone();
        moved_pt.cont[2] = 0.6;
        moved_pt.cont[3] = 1.7;
        let moved = free.apply(&p, &moved_pt).unwrap();
        assert_eq!((moved.macros[2].value, moved.macros[0].value), (0.6, 1.0));
        assert_eq!(moved.macros[1], p.macros[1]);
        assert_eq!(free.point_of(&moved).cont[2], f64::from(0.6f32));
        let mut same = p.clone();
        same.macros[2].value = 0.6;
        same.macros[0].value = 1.0;
        assert_eq!(moved, same, "the parameters stay where they were");
        // Macros alone are a set; nothing at all is not.
        let only = FreeSet::new_with_macros(&p, &[], &[m(7)]).unwrap();
        assert_eq!((only.len(), only.n_continuous()), (1, 1));
        assert!(only.axes().is_empty() && !only.is_empty());
        assert_eq!(
            FreeSet::new_with_macros(&p, &[], &[]).unwrap_err(),
            SearchError::NoFreeParameters
        );
        // Interval axes keep the macros.
        assert_eq!(free.with_intervals(&[]).macros(), free.macros());
    }

    #[test]
    fn neighbours_flip_one_axis_at_a_time() {
        let p = Patch::init();
        let free = FreeSet::new(
            &p,
            &[addr("osc1.wave"), addr("osc1.sync"), addr("osc1.level")],
        )
        .unwrap();
        let n = free.neighbours(&[2, 0]);
        // wave: 4 others; sync: 1 other.
        assert_eq!(n.len(), 5);
        assert_eq!(n[0], vec![0, 0]);
        assert_eq!(n[3], vec![4, 0]);
        assert_eq!(n[4], vec![2, 1]);
    }
}
