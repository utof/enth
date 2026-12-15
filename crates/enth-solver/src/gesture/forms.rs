//! The two editable forms of a gesture: **performance moves** (a macro lane per control, what a DAW's automation
//! plays) and an **MSEG** (a one-shot shape each note restarts). A parameter control reaches the performance through a
//! *carrier*: a macro nothing else uses, routed to it over exactly the range the curve sweeps.
//!
//! Nothing here changes an existing route or macro assignment: a carrier is a new route from a macro no route
//! starts at, and an MSEG gets routes of its own; the only existing value an MSEG proposal moves is the knob of the
//! macro it replaces (to 0, so the macro adds nothing while the MSEG plays its curve).

use enth_patch::{
    MacroIndex, ModSource, ModuleInstance, ModuleKind, Op, Patch, Position, Rate, Route, Section,
    apply,
};
use enth_render::Performance;

use super::Control;
use super::curve;

/// A parameter control's way into the performance.
#[derive(Clone, Debug, PartialEq)]
pub enum ParamForm {
    /// A macro routed to the parameter: the macro's 0–1 sweeps the parameter's normalised `lo..hi`.
    Carrier {
        /// The macro.
        index: MacroIndex,
        /// The bottom of the sweep, normalised.
        lo: f64,
        /// The top of the sweep, normalised.
        hi: f64,
        /// The ops: the parameter set to the bottom, the route, the macro's name.
        ops: Vec<Op>,
    },
    /// The curve does not move: set the parameter once.
    Flat {
        /// Its position, normalised.
        at: f64,
        /// The op.
        ops: Vec<Op>,
    },
    /// Every macro is in use.
    NoFreeMacro,
}

impl ParamForm {
    /// The macro position that puts the parameter at `u` (normalised): `(u − lo) / (hi − lo)`, clamped.
    #[must_use]
    pub fn knob(&self, u: f64) -> Option<f64> {
        match self {
            ParamForm::Carrier { lo, hi, .. } => Some(((u - lo) / (hi - lo)).clamp(0.0, 1.0)),
            _ => None,
        }
    }
}

/// The smallest sweep a carrier is made for (normalised); below it the curve is flat.
pub const FLAT: f64 = 1e-6;

/// Whether a macro is free: no route starts at it and it is not in `busy`.
fn is_free(patch: &Patch, i: MacroIndex, busy: &[MacroIndex]) -> bool {
    !busy.contains(&i) && !patch.routes.iter().any(|r| r.src == ModSource::Macro(i))
}

/// The form of each control (`None` for a macro, which plays as it is): a carrier on the lowest free macro, taken in
/// control order, for each moving parameter curve. `busy` are macros that must stay as they are (the performance's
/// moves, the macro controls).
#[must_use]
pub fn param_forms(
    patch: &Patch,
    controls: &[Control],
    curves: &[Vec<f64>],
    busy: &[MacroIndex],
) -> Vec<Option<ParamForm>> {
    let mut taken: Vec<MacroIndex> = busy.to_vec();
    for c in controls {
        if let Control::Macro(i) = c {
            taken.push(*i);
        }
    }
    controls
        .iter()
        .zip(curves)
        .map(|(c, curve)| {
            let Control::Param(addr) = c else {
                return None;
            };
            let lo = curve.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = curve.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let base = |u: f64| Op::SetParam {
                addr: addr.clone(),
                value: c.plain(patch, u).unwrap_or(0.0),
            };
            if !(lo.is_finite() && hi.is_finite()) || hi - lo < FLAT {
                let at = if lo.is_finite() { lo } else { 0.0 };
                return Some(ParamForm::Flat {
                    at,
                    ops: vec![base(at)],
                });
            }
            let Some(index) = (0..enth_patch::model::MACROS)
                .filter_map(MacroIndex::new)
                .find(|i| is_free(patch, *i, &taken))
            else {
                return Some(ParamForm::NoFreeMacro);
            };
            taken.push(index);
            let ops = vec![
                base(lo),
                Op::InsertRoute {
                    index: patch.routes.len(),
                    route: Route {
                        src: ModSource::Macro(index),
                        dst: addr.clone(),
                        depth: ((hi - lo) * 100.0) as f32,
                    },
                },
                Op::SetMacroName {
                    index,
                    name: Some(addr.to_string()),
                },
            ];
            Some(ParamForm::Carrier { index, lo, hi, ops })
        })
        .collect()
}

/// Whether a curve repeats with each note.
#[derive(Clone, Debug, PartialEq)]
pub enum Repeats {
    /// One note: it cannot tell.
    OneNote,
    /// Every note's stretch of the curve, from its note-on, stays within the bound of the first note's.
    Yes {
        /// Notes compared.
        notes: usize,
        /// The largest difference, normalised.
        worst: f64,
    },
    /// Some note's stretch differs by more.
    No {
        /// Notes compared.
        notes: usize,
        /// The largest difference, normalised.
        worst: f64,
        /// The note (index in time order) where it is.
        note: usize,
    },
}

/// The MSEG shape of one control.
#[derive(Clone, Debug, PartialEq)]
pub struct MsegShape {
    /// The control (index).
    pub control: usize,
    /// The MSEG's id.
    pub id: enth_patch::ModuleId,
    /// Its length, seconds from the note-on.
    pub length_s: f64,
    /// Its points: (seconds from the note-on, level 0–1).
    pub points: Vec<(f64, f64)>,
    /// The largest difference between the shape and the note's stretch of the dense curve, normalised.
    pub worst: f64,
}

/// An MSEG proposal: one one-shot MSEG per control, restarted by each note.
#[derive(Clone, Debug, PartialEq)]
pub struct MsegProposal {
    /// Whether the curves repeat per note (all controls together: the worst of them).
    pub repeats: Repeats,
    /// One shape per control that moves.
    pub shapes: Vec<MsegShape>,
    /// The ops that add them (applied in order to the patch).
    pub ops: Vec<Op>,
    /// Controls left out, and why.
    pub skipped: Vec<(usize, String)>,
}

/// The most points an MSEG has.
pub const MSEG_POINTS: usize = enth_patch::catalogue::MSEG_POINTS;
/// The longest MSEG, seconds.
pub const MSEG_MAX_S: f64 = 60.0;
/// The shortest MSEG, seconds.
pub const MSEG_MIN_S: f64 = 0.01;

/// The note-ons of a performance, ascending, distinct.
fn onsets(perf: &Performance) -> Vec<f64> {
    let mut on: Vec<f64> = perf.notes.iter().map(|n| n.on_s).collect();
    on.sort_by(f64::total_cmp);
    on.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    on
}

fn set(m: &mut ModuleInstance, key: &str, value: f32) {
    if let Some(i) = m.kind.param_index(key) {
        m.values[i] = value;
    }
}

fn set_enum(m: &mut ModuleInstance, key: &str, item: &str) {
    if let Some(i) = m.kind.param_index(key)
        && let Some(v) = m.kind.params()[i].enum_index(item)
    {
        m.values[i] = v as f32;
    }
}

/// An MSEG proposal for the dense curves (`times`, one curve per control, normalised), simplified within
/// `tolerance` to at most [`MSEG_POINTS`] points: the curve from each note-on, averaged over the notes; the
/// repetition check compares each note's stretch with the first's over the shortest stretch.
#[must_use]
pub fn mseg(
    patch: &Patch,
    controls: &[Control],
    times: &[f64],
    curves: &[Vec<f64>],
    forms: &[Option<ParamForm>],
    perf: &Performance,
    tolerance: f64,
) -> MsegProposal {
    let on = onsets(perf);
    let end = times.last().copied().unwrap_or(0.0);
    let stretches: Vec<(f64, f64)> = on
        .iter()
        .enumerate()
        .map(|(i, &t)| (t, on.get(i + 1).copied().unwrap_or(end.max(t)) - t))
        .collect();
    let shortest = stretches.iter().map(|s| s.1).fold(f64::INFINITY, f64::min);
    let first_len = stretches.first().map_or(0.0, |s| s.1);
    // Repetition over the shortest stretch, at 64 points.
    let mut repeats = if on.len() < 2 {
        Repeats::OneNote
    } else {
        Repeats::Yes {
            notes: on.len(),
            worst: 0.0,
        }
    };
    if on.len() >= 2 && shortest > 0.0 {
        let mut worst = (0.0f64, 0usize);
        for curve in curves {
            for k in 0..=64 {
                let tau = shortest * f64::from(k) / 64.0;
                let r0 = curve::value_at(times, curve, on[0] + tau);
                for (n, &o) in on.iter().enumerate().skip(1) {
                    let d = (curve::value_at(times, curve, o + tau) - r0).abs();
                    if d > worst.0 {
                        worst = (d, n);
                    }
                }
            }
        }
        repeats = if worst.0 <= 2.0 * tolerance {
            Repeats::Yes {
                notes: on.len(),
                worst: worst.0,
            }
        } else {
            Repeats::No {
                notes: on.len(),
                worst: worst.0,
                note: worst.1,
            }
        };
    }
    let mut scratch = patch.clone();
    let mut ops = Vec::new();
    let mut shapes = Vec::new();
    let mut skipped = Vec::new();
    // The shape spans the first note's stretch (the whole phrase for one note), sampled at the frames inside it.
    let span = if on.len() < 2 { first_len } else { shortest };
    let origin = on.first().copied().unwrap_or(0.0);
    for (c, control) in controls.iter().enumerate() {
        let curve = &curves[c];
        // Relative times of the frames in the first stretch, the curve averaged over the notes there.
        let taus: Vec<f64> = times
            .iter()
            .map(|t| t - origin)
            .filter(|tau| *tau >= 0.0 && *tau <= span + 1e-9)
            .collect();
        if taus.len() < 2 {
            skipped.push((
                c,
                "the curve has fewer than two frames after the first note-on".to_owned(),
            ));
            continue;
        }
        let levels: Vec<f64> = taus
            .iter()
            .map(|tau| {
                on.iter()
                    .map(|o| curve::value_at(times, curve, o + tau))
                    .sum::<f64>()
                    / on.len() as f64
            })
            .collect();
        // A parameter's levels run over its carrier's sweep (the same lo..hi), a macro's are its knob.
        let (lo, hi) = match (control, forms.get(c).and_then(Option::as_ref)) {
            (Control::Param(_), Some(ParamForm::Carrier { lo, hi, .. })) => (*lo, *hi),
            (Control::Param(_), Some(ParamForm::Flat { .. })) => {
                skipped.push((
                    c,
                    "the curve does not move: set the parameter once".to_owned(),
                ));
                continue;
            }
            (Control::Param(_), _) => {
                let lo = curve.iter().copied().fold(f64::INFINITY, f64::min);
                let hi = curve.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                if hi - lo < FLAT {
                    skipped.push((
                        c,
                        "the curve does not move: set the parameter once".to_owned(),
                    ));
                    continue;
                }
                (lo, hi)
            }
            (Control::Macro(_), _) => (0.0, 1.0),
        };
        let unit: Vec<f64> = levels
            .iter()
            .map(|v| ((v - lo) / (hi - lo)).clamp(0.0, 1.0))
            .collect();
        let kept = curve::simplify(&taus, &unit, &[], tolerance / (hi - lo), Some(MSEG_POINTS));
        let worst = curve::errors(&taus, &unit, &kept)
            .iter()
            .fold(0.0f64, |m, e| m.max(e.abs()))
            * (hi - lo);
        let length = taus[kept[kept.len() - 1]].clamp(MSEG_MIN_S, MSEG_MAX_S);
        // The first point at the note-on: the curve holds its first value before its first frame.
        let points: Vec<(f64, f64)> = kept
            .iter()
            .enumerate()
            .map(|(n, &k)| (if n == 0 { 0.0 } else { taus[k] }, unit[k]))
            .collect();
        // The module.
        let id = scratch.free_id(ModuleKind::Mseg);
        let mut m = ModuleInstance::new(id.clone(), ModuleKind::Mseg);
        set_enum(&mut m, "mode", "one_shot");
        set(&mut m, "sync", 0.0);
        set(&mut m, "length", (length * 1000.0) as f32);
        set_enum(&mut m, "polarity", "unipolar");
        set(&mut m, "velocity", 0.0);
        set(&mut m, "points", points.len() as f32);
        for (k, (tau, level)) in points.iter().enumerate() {
            let pct = |x: f64| ((x * 100.0).clamp(0.0, 100.0)) as f32;
            set(&mut m, &format!("time{}", k + 1), pct(tau / length));
            set(&mut m, &format!("level{}", k + 1), pct(*level));
            set(&mut m, &format!("curve{}", k + 1), 0.0);
        }
        // Its routes: a macro's destinations at the macro's depths, or the parameter over its sweep.
        let dsts: Vec<(enth_patch::ParamAddr, f32)> = match control {
            Control::Macro(i) => scratch
                .routes
                .iter()
                .filter(|r| r.src == ModSource::Macro(*i))
                .map(|r| (r.dst.clone(), r.depth))
                .collect(),
            Control::Param(a) => vec![(a.clone(), ((hi - lo) * 100.0) as f32)],
        };
        if dsts.is_empty() {
            skipped.push((c, format!("{control} routes nowhere")));
            continue;
        }
        let global = dsts
            .iter()
            .any(|(d, _)| scratch.target_rate(d.target()) == Some(Rate::Global));
        if global {
            set_enum(&mut m, "scope", "global");
        }
        let mut mine: Vec<Op> = vec![Op::AddModule {
            at: Position {
                section: Section::Modulators,
                index: scratch.modulators.len(),
            },
            module: m,
        }];
        if let Control::Param(a) = control {
            mine.push(Op::SetParam {
                addr: a.clone(),
                value: control.plain(patch, lo).unwrap_or(0.0),
            });
        }
        for (index, (dst, depth)) in (scratch.routes.len()..).zip(dsts) {
            mine.push(Op::InsertRoute {
                index,
                route: Route {
                    src: ModSource::Module(id.clone()),
                    dst,
                    depth,
                },
            });
        }
        if let Control::Macro(i) = control {
            mine.push(Op::SetMacro {
                index: *i,
                value: 0.0,
            });
        }
        // Apply to the scratch patch so the next control's id and indices follow; a failure leaves it out.
        let mut trial = scratch.clone();
        match mine
            .iter()
            .try_for_each(|op| apply(&mut trial, op).map(|_| ()))
        {
            Ok(()) => {
                scratch = trial;
                ops.extend(mine);
                shapes.push(MsegShape {
                    control: c,
                    id,
                    length_s: length,
                    points,
                    worst,
                });
            }
            Err(e) => skipped.push((c, format!("the MSEG does not fit in the patch: {e}"))),
        }
    }
    MsegProposal {
        repeats,
        shapes,
        ops,
        skipped,
    }
}
