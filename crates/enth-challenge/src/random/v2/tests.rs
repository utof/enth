//! Lane PRI's tests (S2b, F1b): template 1 is pinned, valid and template 0 plus modules; the priors v2 table is
//! well-formed (every address, range, prior, gate, cell and gauge checked against template 1 and the catalogue); the
//! table's text and the catalogue fields it reads are pinned. That template 1 renders template 0's bits is
//! `tests/pri_template1.rs` (nothing in `random` renders).

use super::*;
use crate::priors::v1::SLOTS;
use crate::random::{TEMPLATE_STARTER, What, start};
use enth_dsp::util::rng::{derive, fnv1a64};
use enth_params::{Kind as SpecKind, ParamSpec};
use enth_patch::canon::canonical_hash;
use enth_patch::model::{MAX_FX, MAX_GENERATORS, MAX_MODULATORS, MAX_VOICE_FX};
use enth_patch::{ModSource, ModuleId, Op, ParamAddr, Rate, Route, apply};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;

fn addr(a: &str) -> ParamAddr {
    a.parse().unwrap_or_else(|_| panic!("{a} parses"))
}

fn spec(p: &Patch, a: &str) -> &'static ParamSpec {
    p.spec(&addr(a))
        .unwrap_or_else(|| panic!("template 1 has {a}"))
}

fn module_on(p: &Patch, id: &str) -> bool {
    p.find(&ModuleId::new(id).unwrap()).unwrap().1.enabled
}

/// Template 1 is frozen: its bytes are pinned (the file's SHA-256, as template 0's), it loads, it is valid inside
/// today's caps, and its new modules are off, the MSEG excepted.
#[test]
fn template_1_is_pinned_and_valid() {
    let digest: [u8; 32] = Sha256::digest(STARTER_V2.as_bytes()).into();
    let hex = digest.iter().fold(String::new(), |mut h, b| {
        let _ = write!(h, "{b:02x}");
        h
    });
    assert_eq!(
        hex,
        "7a341312b5cc64dd49f49e534040d947bf20734d72317ef6ac82730743115eea"
    );
    let p = template();
    enth_patch::validate::validate(&p).unwrap();
    assert_eq!(
        (
            p.generators.len(),
            p.voice_fx.len(),
            p.fx.len(),
            p.modulators.len()
        ),
        (4, 4, 4, 5)
    );
    assert!(p.generators.len() <= MAX_GENERATORS && p.voice_fx.len() <= MAX_VOICE_FX);
    assert!(p.fx.len() <= MAX_FX && p.modulators.len() <= MAX_MODULATORS);
    let order = |list: &[enth_patch::ModuleInstance]| -> Vec<String> {
        list.iter().map(|m| m.id.to_string()).collect()
    };
    assert_eq!(order(&p.generators), ["osc1", "osc2", "noise1", "wt1"]);
    assert_eq!(
        order(&p.voice_fx),
        ["filter1", "comb1", "formant1", "dist1"]
    );
    assert_eq!(order(&p.fx), ["ott1", "chorus1", "comp1", "reverb1"]);
    assert_eq!(
        order(&p.modulators),
        ["env1", "env2", "lfo1", "lfo2", "mseg1"]
    );
    for id in NEW_MODULES {
        assert_eq!(module_on(&p, id), id == "mseg1", "{id}");
    }
    assert!(p.routes.is_empty() && p.slots.iter().all(Option::is_none));
    // Template 1 is not a challenge template: generator v1 and its codes cannot reach it.
    assert!(start(TEMPLATE).is_err());
}

/// S2b rule 2: template 1 is template 0 plus modules. Taking the seven away leaves template 0, value for value;
/// and since a module that is off is absent from the canonical form, taking away only the MSEG already gives
/// template 0's canonical hash.
#[test]
fn template_1_is_template_0_plus_seven_modules() {
    let t0 = start(TEMPLATE_STARTER).unwrap();
    let mut p = template();
    apply(
        &mut p,
        Op::RemoveModule {
            id: ModuleId::new("mseg1").unwrap(),
        },
    )
    .unwrap();
    assert_eq!(canonical_hash(&p), canonical_hash(&t0));
    for id in NEW_MODULES.iter().filter(|id| **id != "mseg1") {
        apply(
            &mut p,
            Op::RemoveModule {
                id: ModuleId::new(id).unwrap(),
            },
        )
        .unwrap();
    }
    assert_eq!(p.generators, t0.generators);
    assert_eq!(p.voice_fx, t0.voice_fx);
    assert_eq!(p.fx, t0.fx);
    assert_eq!(p.modulators, t0.modulators);
    assert_eq!(p.voice, t0.voice);
    assert_eq!(p.master, t0.master);
    assert_eq!(p.routes, t0.routes);
    assert_eq!(p.macros, t0.macros);
    assert_eq!(p.slots, t0.slots);
    // Every new parameter is at its catalogue default, except the MSEG's sync (off: the data has no tempo).
    let t1 = template();
    for id in NEW_MODULES {
        let (_, m) = t1.find(&ModuleId::new(id).unwrap()).unwrap();
        for (s, v) in m.kind.spec().params.iter().zip(&m.values) {
            let want = if id == "mseg1" && s.key == "sync" {
                0.0
            } else {
                s.default
            };
            assert_eq!(*v, want, "{id}.{}", s.key);
        }
    }
}

fn bounds(range: Range) -> (f32, f32) {
    match range {
        Range::Span(lo, hi) => (lo, hi),
        Range::Whole(lo, hi) => (f32::from(lo), f32::from(hi)),
        Range::Values(v) => span(v.iter().copied()),
    }
}

fn span(values: impl Iterator<Item = f32> + Clone) -> (f32, f32) {
    (
        values.clone().fold(f32::INFINITY, f32::min),
        values.fold(f32::NEG_INFINITY, f32::max),
    )
}

/// The least and greatest value a prior can give (a grid's values are checked apart; `Shape` and `V1` give `None`).
fn prior_bounds(prior: &Prior) -> Option<(f32, f32)> {
    let join = |a: Option<(f32, f32)>, b: Option<(f32, f32)>| match (a, b) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
        (a, b) => a.or(b),
    };
    match prior {
        Prior::Linear(lo, hi) | Prior::Log(lo, hi) => {
            assert!(lo < hi, "{prior}");
            Some((*lo, *hi))
        }
        Prior::Pick(list) => {
            assert_eq!(list.iter().map(|(_, w)| w).sum::<u32>(), 100, "{prior}");
            assert!(list.iter().all(|(_, w)| *w > 0), "{prior}");
            Some(span(list.iter().map(|(v, _)| *v)))
        }
        Prior::Mostly {
            value,
            percent,
            otherwise,
        } => {
            assert!((1..100).contains(percent), "{prior}");
            join(Some((*value, *value)), prior_bounds(otherwise))
        }
        Prior::Signed {
            negative,
            magnitude,
        } => {
            assert!((1..100).contains(negative), "{prior}");
            let (lo, hi) = prior_bounds(magnitude).unwrap();
            assert!(lo >= 0.0, "{prior}");
            Some((-hi, hi))
        }
        Prior::Grid {
            percent, otherwise, ..
        } => {
            assert!((1..100).contains(percent), "{prior}");
            prior_bounds(otherwise)
        }
        Prior::By {
            cases, otherwise, ..
        } => cases
            .iter()
            .map(|(_, p)| prior_bounds(p))
            .fold(prior_bounds(otherwise), join),
        Prior::Vowel(i) => {
            let jitter = libm::powf(2.0, VOWEL_JITTER_ST / 12.0);
            let (lo, hi) = span(VOWELS.iter().map(|(_, f)| f[*i]));
            Some((lo / jitter, hi * jitter))
        }
        Prior::Shape | Prior::V1 => None,
    }
}

fn grid_values(grid: Grid) -> Vec<f64> {
    let (list, hz): (&[(Division, u32)], bool) = match grid {
        Grid::Hz => (&DIVISIONS, true),
        Grid::SlowHz => (&SLOW_DIVISIONS, true),
        Grid::Ms => (&DIVISIONS, false),
    };
    TEMPOS
        .iter()
        .flat_map(|(bpm, _)| {
            list.iter().map(move |(d, _)| {
                if hz {
                    grid_hz(*bpm, *d)
                } else {
                    grid_ms(*bpm, *d)
                }
            })
        })
        .collect()
}

fn grids(prior: &Prior, out: &mut Vec<Grid>) {
    match prior {
        Prior::Grid {
            grid, otherwise, ..
        } => {
            out.push(*grid);
            grids(otherwise, out);
        }
        Prior::Mostly { otherwise, .. } => grids(otherwise, out),
        Prior::Signed { magnitude, .. } => grids(magnitude, out),
        Prior::By {
            cases, otherwise, ..
        } => {
            for (_, p) in *cases {
                grids(p, out);
            }
            grids(otherwise, out);
        }
        _ => {}
    }
}

/// Every row of [`PARAMS`]: the address is in template 1, the range is inside the catalogue's (whole values for a
/// discrete parameter), the prior stays inside the range, the gate names real parameters and items, the reason is
/// written, and no address appears twice. A row is `old` exactly when generator v1's table draws its address.
#[test]
fn every_drawn_parameter_has_a_range_a_prior_and_a_reason() {
    let p = template();
    let v1: BTreeSet<&str> = SLOTS
        .iter()
        .filter_map(|s| match s.what {
            What::Param { addr, .. } => Some(addr),
            _ => None,
        })
        .collect();
    let mut seen = BTreeSet::new();
    for row in PARAMS {
        let a = row.addr;
        assert!(seen.insert(a), "{a} twice");
        let s = spec(&p, a);
        assert_eq!(row.old, v1.contains(a), "{a}: old");
        assert!(row.reason.len() >= 20, "{a}: a reason");
        let (lo, hi) = bounds(row.range);
        assert!(lo < hi, "{a}");
        assert!(s.clamp(lo) == lo && s.clamp(hi) == hi, "{a}: {lo}..{hi}");
        match (row.range, s.kind) {
            (Range::Span(..) | Range::Whole(..), SpecKind::Float { .. })
            | (Range::Whole(..), SpecKind::Int { .. }) => {}
            (Range::Values(v), kind) => {
                assert!(v.iter().all(|x| s.clamp(*x) == *x), "{a}");
                let all = match kind {
                    SpecKind::Enum(items) => items.len(),
                    SpecKind::Toggle => 2,
                    // `lfo.phase`: quarter turns of a float.
                    SpecKind::Float { .. } => 4,
                    SpecKind::Int { .. } => unreachable!("{a}: whole ranges are `Whole`"),
                };
                assert_eq!(v.len(), all, "{a}: the uniform source covers every item");
            }
            (range, kind) => panic!("{a}: {range} on {kind:?}"),
        }
        if let Some((plo, phi)) = prior_bounds(&row.prior) {
            assert!(
                plo >= lo && phi <= hi,
                "{a}: prior {plo}..{phi} in {lo}..{hi}"
            );
        }
        let mut used = Vec::new();
        grids(&row.prior, &mut used);
        for grid in used {
            for v in grid_values(grid) {
                assert!(
                    v >= f64::from(lo) && v <= f64::from(hi),
                    "{a}: grid value {v} outside {lo}..{hi}"
                );
            }
        }
        if let Some(cap) = row.cap {
            assert!(cap.max > lo && cap.max < hi && cap.above == 72, "{a}");
        }
        let module = a.split('.').next().unwrap();
        match row.gate {
            Gate::On | Gate::Routed => {}
            Gate::Item { addr: g, items } => {
                assert!(g.starts_with(module), "{a}: gate {g}");
                let gs = spec(&p, g);
                assert!(gs.is_discrete() && !items.is_empty(), "{a}");
                assert!(items.iter().all(|i| gs.clamp(*i) == *i), "{a}");
            }
            Gate::AtLeast { addr: g, min } => {
                assert!(g.starts_with(module), "{a}: gate {g}");
                let gs = spec(&p, g);
                assert!(gs.is_discrete(), "{a}");
                assert_eq!(gs.clamp(f32::from(min)), f32::from(min), "{a}");
            }
            Gate::AudioInto(dst) => {
                assert!(spec(&p, dst).flags.audio, "{a}");
                assert!(AUDIO_CELLS.iter().any(|c| c.dst == dst), "{a}");
            }
            Gate::Operator { src, dst } => {
                assert!(row.old && a.starts_with(src), "{a}");
                assert!(AUDIO_CELLS.iter().any(|c| c.src == src && c.dst == dst));
            }
        }
        if let Prior::By {
            addr: by, cases, ..
        } = row.prior
        {
            let bs = spec(&p, by);
            assert!(bs.is_discrete() && by.starts_with(module), "{a}: by {by}");
            assert!(cases.iter().all(|(i, _)| bs.clamp(*i) == *i), "{a}");
        }
    }
    let new = PARAMS.iter().filter(|r| !r.old);
    let continuous = new
        .clone()
        .filter(|r| {
            // A whole-semitone range on a float parameter is still a continuous entry.
            let float = matches!(spec(&p, r.addr).kind, SpecKind::Float { .. });
            float && !matches!(r.range, Range::Values(..))
        })
        .count();
    // 59 continuous entries and 11 choices appended: wt1 10 + 3, dist1 7 + 1, comb1 4, formant1 4, ott1 6,
    // chorus1 5 + 1, mseg1 23 + 2, and the LFOs' phase and one-shot.
    assert_eq!((continuous, new.count() - continuous), (59, 11));
    assert_eq!(PARAMS.iter().filter(|r| r.old).count(), 5);
}

/// [`PARAMS`] and [`GAUGES`] together cover every parameter of the seven new modules except MSEG points 9-16, a
/// gauge's value is template 1's, and nothing is both drawn and a gauge.
#[test]
fn the_gauges_and_the_drawn_parameters_cover_the_new_modules() {
    let p = template();
    let drawn: BTreeSet<&str> = PARAMS.iter().map(|r| r.addr).collect();
    let mut gauges = BTreeSet::new();
    for g in GAUGES {
        assert!(
            gauges.insert(g.addr) && !drawn.contains(g.addr),
            "{}",
            g.addr
        );
        assert_eq!(p.value(&addr(g.addr)), Some(g.value), "{}", g.addr);
        assert!(g.reason.len() >= 20, "{}", g.addr);
    }
    let mut left = Vec::new();
    for id in NEW_MODULES {
        let (_, m) = p.find(&ModuleId::new(id).unwrap()).unwrap();
        for s in m.kind.spec().params {
            let a = format!("{id}.{}", s.key);
            if !drawn.contains(a.as_str()) && !gauges.contains(a.as_str()) {
                left.push(a);
            }
        }
    }
    let late: Vec<String> = (9..=16)
        .flat_map(|n| ["time", "level", "curve"].map(|k| format!("mseg1.{k}{n}")))
        .collect();
    assert_eq!(left, late);
}

/// The kinds: one row per new module, the `v2` rate is the formula's (see the module docs), within a point.
#[test]
fn the_kinds_rates_follow_the_formula() {
    let ids: BTreeSet<&str> = KINDS.iter().map(|k| k.id).collect();
    assert_eq!(ids, NEW_MODULES.iter().copied().collect());
    for k in KINDS {
        assert_eq!(k.switch, k.id != "mseg1");
        let ds2 = 2.0 * f64::from(k.wanted);
        // The uniform source: a switch at 50 %; an MSEG routed in about 59 % (`ds1`'s 12 % per cell: four cells
        // always open and six behind a 50 % switch, 1 - 0.88^4 * 0.94^6).
        let uniform = if k.switch { 50.0 } else { 59.0 };
        let want = (ds2 - 0.25 * f64::from(k.anchors) / 15.0 * 100.0 - 0.15 * uniform) / 0.6;
        assert!(
            (f64::from(k.percent) - want).abs() <= 1.0,
            "{}: {} against {want:.1}",
            k.id,
            k.percent
        );
        assert!(k.reason.len() >= 20);
    }
    // How many of the six switches are on in the v2 source: the mean, for the report.
    let mean: f64 = KINDS
        .iter()
        .filter(|k| k.switch)
        .map(|k| f64::from(k.percent) / 100.0)
        .sum();
    assert!((1.7..2.0).contains(&mean), "{mean}");
}

/// The cells: 28, each once, from a module of template 1 into a modulatable parameter at a rate the source can
/// reach, each destination with a depth prior; the four audio cells are valid routes on template 1.
#[test]
fn the_cells_are_routes_template_1_can_hold() {
    let p = template();
    let mut seen = BTreeSet::new();
    for c in CELLS {
        assert!(seen.insert((c.src, c.dst)), "{}->{}", c.src, c.dst);
        let src: ModSource = c.src.parse().unwrap();
        let dst = addr(c.dst);
        assert!(spec(&p, c.dst).flags.modulatable, "{}", c.dst);
        let rates = (
            p.source_rate(&src).unwrap(),
            p.target_rate(dst.target()).unwrap(),
        );
        assert!(rates != (Rate::Voice, Rate::Global), "{}->{}", c.src, c.dst);
        assert!(DEPTHS.iter().any(|d| d.dst == c.dst), "{}", c.dst);
        assert!((1..=100).contains(&c.percent));
        let mut q = p.clone();
        apply(
            &mut q,
            Op::InsertRoute {
                index: 0,
                route: Route {
                    src,
                    dst,
                    depth: 25.0,
                },
            },
        )
        .unwrap();
        enth_patch::validate::validate(&q).unwrap();
    }
    assert_eq!(seen.len(), 28);
    let mseg: u32 = CELLS
        .iter()
        .filter(|c| c.src == "mseg1")
        .map(|c| u32::from(c.percent))
        .sum();
    assert_eq!(mseg, 100, "the MSEG's first-destination weights");
    // The LFOs' cells are the same, so the layout's LFO swap stays a symmetry.
    let of = |src: &str| -> Vec<(&str, u8)> {
        CELLS
            .iter()
            .filter(|c| c.src == src)
            .map(|c| (c.dst, c.percent))
            .collect()
    };
    assert_eq!(of("lfo1"), of("lfo2"));
    let mut dsts = BTreeSet::new();
    for d in DEPTHS {
        assert!(dsts.insert(d.dst) && CELLS.iter().any(|c| c.dst == d.dst));
        assert!(d.lo >= 5.0 && d.lo < d.hi && d.hi <= 100.0 && d.negative <= 50);
        assert!(d.reason.len() >= 20);
    }
    // All four audio cells at once: no loop, and nothing the validator refuses.
    let mut q = p.clone();
    for c in AUDIO_CELLS {
        assert!(spec(&p, c.dst).flags.audio);
        assert!(c.reason.len() >= 20 && (1..=100).contains(&c.percent));
        if let Some((lo, hi)) = c.depth {
            assert!(lo >= 5.0 && lo < hi && hi <= 100.0);
        }
        apply(
            &mut q,
            Op::InsertRoute {
                index: 0,
                route: Route {
                    src: c.src.parse().unwrap(),
                    dst: addr(c.dst),
                    depth: 100.0,
                },
            },
        )
        .unwrap();
    }
    for id in ["osc2", "wt1"] {
        apply(
            &mut q,
            Op::SetEnabled {
                id: ModuleId::new(id).unwrap(),
                enabled: true,
            },
        )
        .unwrap();
    }
    enth_patch::validate::validate(&q).unwrap();
}

/// The grid: weights sum to 100, every division is a `Beats` item of the catalogue, and an eighth at 140 BPM is
/// 4.667 Hz.
#[test]
fn the_tempo_grid() {
    assert_eq!(TEMPOS.iter().map(|(_, w)| w).sum::<u32>(), 100);
    let p = template();
    let SpecKind::Enum(beats) = spec(&p, "lfo1.beats").kind else {
        panic!("lfo.beats is an enum")
    };
    for list in [&DIVISIONS[..], &SLOW_DIVISIONS[..]] {
        assert_eq!(list.iter().map(|(_, w)| w).sum::<u32>(), 100);
        for (d, _) in list {
            assert!(beats.iter().any(|b| b.key == d.key), "{}", d.key);
        }
    }
    let eighth = DIVISIONS[0].0;
    assert_eq!(eighth.key, "eighth");
    assert!((grid_hz(140, eighth) - 4.666_666_7).abs() < 1e-6);
    assert!((grid_ms(140, eighth) - 214.285_714).abs() < 1e-6);
    assert!((grid_ms(120, division("bar", 96)) - 2000.0).abs() < 1e-9);
}

/// Rule `mseg-shape`, for every family over many draws: 2 to 8 points, the first at 0 %, the last at 100 %, times
/// rising by at least 1 %, levels spanning exactly 0 to 100 %, whole percents inside the catalogue's ranges, and the
/// last curve 0.
#[test]
fn every_mseg_shape_has_one_label() {
    assert_eq!(FAMILIES.iter().map(|(_, w)| w).sum::<u32>(), 100);
    let mut counts = BTreeSet::new();
    for (family, _) in FAMILIES {
        for seed in 0..2_000u64 {
            let key = derive(fnv1a64(format!("{family:?}").as_bytes()), seed);
            let u = move |i: usize| (derive(key, i as u64) >> 40) as f32 / 16_777_216.0;
            let points = mseg_shape(family, &u);
            let n = points.len();
            counts.insert(n);
            assert!((2..=8).contains(&n), "{family:?} {seed}");
            assert_eq!((points[0].time, points[n - 1].time), (0.0, 100.0));
            assert_eq!(points[n - 1].curve, 0.0);
            for w in points.windows(2) {
                assert!(
                    w[1].time >= w[0].time + 1.0,
                    "{family:?} {seed}: {points:?}"
                );
            }
            let levels = points.iter().map(|p| p.level);
            assert_eq!(levels.clone().fold(f32::INFINITY, f32::min), 0.0);
            assert_eq!(levels.fold(f32::NEG_INFINITY, f32::max), 100.0);
            for p in &points {
                for v in [p.time, p.level, p.curve] {
                    assert_eq!(v, libm::roundf(v), "{family:?} {seed}");
                }
                assert!((0.0..=100.0).contains(&p.level) && (-100.0..=100.0).contains(&p.curve));
            }
            assert_eq!(mseg_shape(family, &u), points, "pure");
        }
    }
    assert_eq!(counts, (2..=8).collect(), "every point count is drawn");
}

/// The rules are named once each, and every rule a row's reason refers to exists.
#[test]
fn the_rules_the_rows_name_exist() {
    let names: BTreeSet<&str> = RULES.iter().map(|r| r.name).collect();
    assert_eq!(names.len(), RULES.len());
    let reasons = PARAMS
        .iter()
        .map(|r| r.reason)
        .chain(GAUGES.iter().map(|g| g.reason));
    for reason in reasons {
        let mut rest = reason;
        while let Some(at) = rest.find("(rule ") {
            let tail = &rest[at + 6..];
            let name = &tail[..tail.find(')').unwrap()];
            assert!(names.contains(name), "rule {name} in: {reason}");
            rest = tail;
        }
    }
    assert!(
        RULES
            .iter()
            .all(|r| r.rule.len() >= 20 && r.reason.len() >= 20)
    );
}

/// **The priors v2 table is pinned** as text. Until F3m a change here is lane PRI's (through the coordinator after
/// F1b) and updates `priors-v2.txt` on purpose; after F3m it is `ds2` version 2 or layout 3, never an edit.
#[test]
fn the_priors_v2_table_is_pinned() {
    let got = table_text();
    let want = include_str!("../priors-v2.txt");
    assert!(
        got == want,
        "the priors v2 table changed. Now:\n<<<priors\n{got}>>>priors"
    );
}

/// Every address the table reads a catalogue field at: generator v1's own (its table, its route destinations and
/// `master.level`), the rows, the gauges, the cells' destinations and the audio inputs.
fn catalogue_v2() -> String {
    let p = template();
    let mut addrs: Vec<String> = SLOTS
        .iter()
        .filter_map(|s| match s.what {
            What::Param { addr, .. } => Some(addr),
            _ => None,
        })
        .chain(["osc1.fine", "osc1.level", "osc1.pw", "master.level"])
        .chain(PARAMS.iter().map(|r| r.addr))
        .chain(GAUGES.iter().map(|g| g.addr))
        .chain(CELLS.iter().map(|c| c.dst))
        .chain(AUDIO_CELLS.iter().map(|c| c.dst))
        .map(str::to_owned)
        .collect();
    addrs.sort();
    addrs.dedup();
    let mut out = String::new();
    for a in addrs {
        let s = spec(&p, &a);
        let kind = match s.kind {
            SpecKind::Float { min, max, scale } => format!("float {min:?}..{max:?} {scale:?}"),
            SpecKind::Int { min, max } => format!("int {min}..{max}"),
            SpecKind::Enum(items) => format!(
                "enum [{}]",
                items.iter().map(|i| i.key).collect::<Vec<_>>().join(",")
            ),
            SpecKind::Toggle => "toggle".to_owned(),
        };
        let f = s.flags;
        let flag = |on: bool, c: char| if on { c } else { '-' };
        let _ = writeln!(
            out,
            "{a} key={} unit={:?} {kind} default={:?} flags={}{}{}{}{} template={:?}",
            s.key,
            s.unit,
            s.default,
            flag(f.modulatable, 'm'),
            flag(f.automatable, 'a'),
            flag(f.structural, 's'),
            flag(f.periodic, 'p'),
            flag(f.audio, 'u'),
            p.value(&addr(&a)).unwrap(),
        );
    }
    out
}

/// **The catalogue pin for the priors v2 table** (as `the_catalogue_fields_v1_reads_are_pinned` is for generator
/// v1): the key, unit, range, scale, items, default, flags and template-1 value of every address the table, and so
/// layout 2 and `ds2`, read. **If it fails after F3m, do not update it:** a range, scale, unit, item list or
/// template value of these rows changes only with layout 3 (docs/phase-s2b.md, rule 10). Its v1 rows are
/// `catalogue-v1.txt`'s, field for field.
#[test]
fn the_catalogue_fields_v2_reads_are_pinned() {
    let got = catalogue_v2();
    let want = include_str!("../catalogue-v2.txt");
    assert!(
        got == want,
        "a catalogue field the priors v2 table reads changed. Now:\n<<<catalogue\n{got}>>>catalogue"
    );
    // The v1 pin is inside it: each v1 line, with the audio flag column and the template value appended.
    let v1 = include_str!("../catalogue-v1.txt");
    for line in v1.lines() {
        assert!(
            want.lines()
                .any(|l| l.starts_with(&format!("{line}- template="))),
            "{line}"
        );
    }
}
