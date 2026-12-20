//! Where routes take their destinations, on the patch as it is (lane CLQ, 2026-12-14; request 3 of the December 14
//! listening review in `docs/agent-feedback-backlog.md`). A route op's `means` describes the patch at that point in
//! the op list, so a later `set` of the destination left it stale; these figures are computed once, after every op,
//! so the order of the ops no longer changes what is reported.
//!
//! The engine's modulation (`enth_engine::modulation`): a destination with routes takes
//! `from_norm(clamp(to_norm(base) + Σ (depth / 100) · source, 0, 1))`, summed in `f32` in patch route order, clamped
//! once after the sum. Depths in octaves, semitones or plain units are all distances along the destination's own
//! normalised range (a Log parameter's octaves add, a linear one's units add). The sources run as the engine runs
//! them: envelopes, velocity, macros and the mod wheel 0..1; an LFO or an MSEG -1..1 when bipolar, else 0..1; `key`
//! `(pitch - 60) / 120` (notes 0 to 127; the engine's `key` follows the sounding pitch, so a pitch bend takes it
//! further, up to 96 semitones either way, which the figures leave out). A route from a bypassed modulator adds nothing, a bypassed destination
//! module is not played, and an audio route is no move along a range at all: the compiler's own rules.
//!
//! A route with a **via** (lane VIA, ADR-0009) adds `((depth / 100) · source) · via`: its swing is the product of the
//! two sources' swings (the lowest and highest of the four products of their ends), and a bypassed via silences it.
//! A via that is the route's own source (allowed) adds `depth · s · s`, never below 0: its swing runs from 0 (or the
//! nearer end's square, when the swing does not cross 0) to the larger end's square, and the combined range takes such
//! a source at its ends and where the sum turns inside its swing (E1 of the fourth review, lane FXE: the corners alone
//! gave a bipolar source a -1..1 swing the engine never plays, and missed the sum's lowest point).

use std::collections::BTreeSet;

use enth_params::ParamSpec;
use enth_patch::addr::{ModSource, Target};
use enth_patch::catalogue::ModuleKind;
use enth_patch::{ModuleId, Op, ParamAddr, Patch, Route};

use super::common::show;
use crate::out::round4;
use crate::schema::{CombinedOut, RouteOut};

/// Whether module `id` is an LFO, an MSEG or a lag set to `bipolar`; `None` for any other module.
pub fn bipolar(p: &Patch, id: &ModuleId) -> Option<bool> {
    let (_, m) = p.find(id)?;
    if !matches!(m.kind, ModuleKind::Lfo | ModuleKind::Mseg | ModuleKind::Lag) {
        return None;
    }
    let spec = m.kind.params().iter().find(|s| s.key == "polarity")?;
    Some(
        m.get("polarity")
            .and_then(|v| spec.enum_item(v))
            .is_some_and(|item| item.key == "bipolar"),
    )
}

/// The ends of a source's swing as the engine's sources run, and the swing in words.
fn ends(p: &Patch, src: &ModSource) -> (f32, f32, String) {
    match src {
        ModSource::Key => {
            let (lo, hi) = ((0.0f32 - 60.0) / 120.0, (127.0f32 - 60.0) / 120.0);
            (
                lo,
                hi,
                format!(
                    "{}..{} (key, notes 0..127 unbent)",
                    round4(f64::from(lo)),
                    round4(f64::from(hi))
                ),
            )
        }
        ModSource::Module(id) if bipolar(p, id) == Some(true) => (-1.0, 1.0, "-1..1".to_owned()),
        ModSource::Timbre => (-1.0, 1.0, "-1..1 (timbre, CC 74 64 = 0)".to_owned()),
        _ => (0.0, 1.0, "0..1".to_owned()),
    }
}

/// Whether the source plays: a bypassed (or missing) modulator is not in the engine's plan.
fn source_on(p: &Patch, src: &ModSource) -> bool {
    match src {
        ModSource::Module(id) => p.find(id).is_some_and(|(_, m)| m.enabled),
        _ => true,
    }
}

/// Whether route `r` plays: its source and its via (lane VIA), if it has one.
fn route_on(p: &Patch, r: &Route) -> bool {
    source_on(p, &r.src) && p.via_of(r).is_none_or(|v| source_on(p, v))
}

/// The lowest and highest of `s · s` for `s` from `lo` to `hi`: 0 when the swing crosses 0, else the nearer end's.
fn squared(lo: f32, hi: f32) -> (f32, f32) {
    let (a, b) = (lo * lo, hi * hi);
    let bottom = if lo < 0.0 && hi > 0.0 { 0.0 } else { a.min(b) };
    (bottom, a.max(b))
}

/// The ends of route `r`'s factor (its source, times its via when it has one) and the swing in words.
fn route_ends(p: &Patch, r: &Route) -> (f32, f32, String) {
    let (lo, hi, swing) = ends(p, &r.src);
    let Some(via) = p.via_of(r) else {
        return (lo, hi, swing);
    };
    if *via == r.src {
        // E1: `s · s`, not a product of two independent swings.
        let (a, b) = squared(lo, hi);
        return (
            a,
            b,
            format!(
                "{} ({} {swing} times itself, the via: never below 0)",
                range_text(a, b),
                r.src
            ),
        );
    }
    let (c, d, via_swing) = ends(p, via);
    let corners = [lo * c, lo * d, hi * c, hi * d];
    let (a, b) = (
        corners.into_iter().fold(f32::INFINITY, f32::min),
        corners.into_iter().fold(f32::NEG_INFINITY, f32::max),
    );
    (
        a,
        b,
        format!(
            "{} ({} {swing} times the via {via} {via_swing})",
            range_text(a, b),
            r.src
        ),
    )
}

fn range_text(a: f32, b: f32) -> String {
    format!("{}..{}", round4(f64::from(a)), round4(f64::from(b)))
}

/// The bypassed module that owns `dst`, if it is: its parameters are not played.
fn destination_off(p: &Patch, dst: &ParamAddr) -> Option<String> {
    match dst.target() {
        Target::Module(id) => p
            .find(id)
            .filter(|(_, m)| !m.enabled)
            .map(|_| id.to_string()),
        _ => None,
    }
}

/// A control destination's spec and normalised base, or why there is none.
fn control<'p>(p: &'p Patch, dst: &ParamAddr) -> Result<(&'p ParamSpec, f32, f32), String> {
    let Some(spec) = p.spec(dst) else {
        return Err(format!("{dst} names no parameter"));
    };
    if spec.flags.audio {
        return Err(
            "an audio route: its depth is a share of the source's output, not a move along the input's range"
                .to_owned(),
        );
    }
    if let Some(off) = destination_off(p, dst) {
        return Err(format!("{off} is bypassed: its parameters are not played"));
    }
    let base = p.value(dst).unwrap_or(spec.default);
    Ok((spec, base, spec.to_norm(base)))
}

/// The value the engine gives a destination at normalised position `n` (before its clamp).
fn value_at(spec: &ParamSpec, n: f32) -> f32 {
    spec.from_norm(n.clamp(0.0, 1.0))
}

/// Where one route alone takes its destination: the values at the low and high ends of its source's swing, as the
/// engine's `f32` gives them.
struct Alone<'p> {
    spec: &'p ParamSpec,
    from: f32,
    to: f32,
    clamped: bool,
    swing: String,
    /// Set for a bypassed source (`from` and `to` are then the base).
    note: Option<String>,
}

fn alone<'p>(p: &'p Patch, r: &Route) -> Result<Alone<'p>, String> {
    let (spec, base, n0) = control(p, &r.dst)?;
    let (lo, hi, swing) = route_ends(p, r);
    let off = if source_on(p, &r.src) {
        p.via_of(r).filter(|v| !source_on(p, v))
    } else {
        Some(&r.src)
    };
    if let Some(off) = off {
        return Ok(Alone {
            spec,
            from: base,
            to: base,
            clamped: false,
            swing,
            note: Some(format!("{off} is bypassed: the route adds nothing")),
        });
    }
    let depth = r.depth / 100.0;
    let (a, b) = (n0 + depth * lo, n0 + depth * hi);
    Ok(Alone {
        spec,
        from: value_at(spec, a),
        to: value_at(spec, b),
        clamped: !(0.0..=1.0).contains(&a) || !(0.0..=1.0).contains(&b),
        swing,
        note: None,
    })
}

/// Route `r` with its range on `p`.
pub fn route(p: &Patch, r: &Route) -> RouteOut {
    let mut out = RouteOut {
        route: format!("{} -> {}", r.src, r.dst),
        depth: f64::from(r.depth),
        via: p.via_of(r).map(ToString::to_string),
        swing: None,
        from: None,
        to: None,
        clamped: None,
        note: None,
    };
    match alone(p, r) {
        Ok(a) => {
            out.swing = Some(a.swing);
            out.from = Some(show(Some(a.spec), a.from));
            out.to = Some(show(Some(a.spec), a.to));
            out.clamped = Some(a.clamped);
            out.note = a.note;
        }
        Err(note) => out.note = Some(note),
    }
    out
}

/// Every route of `p`, in summation order, with its range.
pub fn routes(p: &Patch) -> Vec<RouteOut> {
    p.routes.iter().map(|r| route(p, r)).collect()
}

/// Sources taken at both ends at most this many at once; past it, each route at its own extremes (an outer bound).
const MAX_CORNERS: usize = 12;

/// How far every route that moves a destination reaches at once, when more than one does.
struct Reach<'p, 'r> {
    spec: &'p ParamSpec,
    base: f32,
    terms: Vec<&'r Route>,
    /// The lowest and highest normalised positions, before the clamp.
    low: f32,
    high: f32,
}

fn reach<'p>(p: &'p Patch, dst: &ParamAddr) -> Option<Reach<'p, 'p>> {
    let (spec, base, n0) = control(p, dst).ok()?;
    // The terms the compiler keeps: a non-zero depth from a playing source (and a playing via, lane VIA).
    let terms: Vec<&Route> = p
        .routes
        .iter()
        .filter(|r| &r.dst == dst && r.depth != 0.0 && route_on(p, r))
        .collect();
    if terms.len() < 2 {
        return None;
    }
    // Each distinct source (a via is one too) is taken at either end; a term reads its source and its via.
    let mut sources: Vec<&ModSource> = Vec::new();
    let mut place = |s: &'p ModSource| -> usize {
        sources.iter().position(|x| *x == s).unwrap_or_else(|| {
            sources.push(s);
            sources.len() - 1
        })
    };
    let mut index = Vec::with_capacity(terms.len());
    for r in &terms {
        let i = place(&r.src);
        let v = p.via_of(r).map(&mut place);
        index.push((i, v));
    }
    let swings: Vec<(f32, f32)> = sources
        .iter()
        .map(|s| {
            let (lo, hi, _) = ends(p, s);
            (lo, hi)
        })
        .collect();
    // E1: a source that is its own via in some term (`s · s`) is taken at its ends, at 0 when its swing crosses 0, and
    // where the sum turns along it (the vertex of the quadratic it makes with the others held); every other source
    // is linear in each term, so its ends are where the sum is lowest and highest.
    let squared: Vec<bool> = (0..sources.len())
        .map(|j| index.iter().any(|&(i, v)| i == j && v == Some(j)))
        .collect();
    let sum = |x: &[f32]| {
        let mut n = n0;
        for (r, &(i, v)) in terms.iter().zip(&index) {
            let t = r.depth / 100.0 * x[i];
            n += match v {
                Some(v) => t * x[v],
                None => t,
            };
        }
        n
    };
    // Where the sum turns along source `j`, the others at `x`: `a s² + b s` with `a` the depth of its `s · s` terms.
    let vertex = |x: &[f32], j: usize| -> Option<f32> {
        let (mut a, mut b) = (0.0f32, 0.0f32);
        for (r, &(i, v)) in terms.iter().zip(&index) {
            let d = r.depth / 100.0;
            match v {
                Some(v) if i == j && v == j => a += d,
                Some(v) if i == j => b += d * x[v],
                Some(v) if v == j => b += d * x[i],
                None if i == j => b += d,
                _ => {}
            }
        }
        (a != 0.0).then(|| -b / (2.0 * a))
    };
    let picks: Vec<Vec<f32>> = swings
        .iter()
        .zip(&squared)
        .map(|(&(lo, hi), &sq)| {
            if sq && lo < 0.0 && hi > 0.0 {
                vec![lo, hi, 0.0]
            } else {
                vec![lo, hi]
            }
        })
        .collect();
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    if sources.len() <= MAX_CORNERS {
        // Every pick of every source, the sum made as the engine makes it.
        let mut at = vec![0usize; sources.len()];
        let mut x: Vec<f32> = vec![0.0; sources.len()];
        loop {
            for (k, &i) in at.iter().enumerate() {
                x[k] = picks[k][i];
            }
            let n = sum(&x);
            low = low.min(n);
            high = high.max(n);
            for j in (0..sources.len()).filter(|&j| squared[j]) {
                let (lo, hi) = swings[j];
                if let Some(s) = vertex(&x, j).filter(|s| *s > lo && *s < hi) {
                    let mut y = x.clone();
                    y[j] = s;
                    let n = sum(&y);
                    low = low.min(n);
                    high = high.max(n);
                }
            }
            // The next pick, the first source fastest.
            let mut k = 0;
            loop {
                if k == at.len() {
                    break;
                }
                at[k] += 1;
                if at[k] < picks[k].len() {
                    break;
                }
                at[k] = 0;
                k += 1;
            }
            if k == at.len() {
                break;
            }
        }
    } else {
        let (mut l, mut h) = (n0, n0);
        for r in &terms {
            let (lo, hi, _) = route_ends(p, r);
            let (a, b) = (r.depth / 100.0 * lo, r.depth / 100.0 * hi);
            l += a.min(b);
            h += a.max(b);
        }
        (low, high) = (l, h);
    }
    Some(Reach {
        spec,
        base,
        terms,
        low,
        high,
    })
}

/// Destination `dst` with every route that moves it at its source's extremes, when more than one does.
fn combined(p: &Patch, dst: &ParamAddr) -> Option<CombinedOut> {
    let r = reach(p, dst)?;
    Some(CombinedOut {
        dst: dst.to_string(),
        base: show(Some(r.spec), r.base),
        routes: r
            .terms
            .iter()
            .map(|t| format!("{} -> {}", t.src, t.dst))
            .collect(),
        low: show(Some(r.spec), value_at(r.spec, r.low)),
        high: show(Some(r.spec), value_at(r.spec, r.high)),
        clamped: r.low < 0.0 || r.high > 1.0,
    })
}

/// The destinations of `routes` that more than one route moves, each once, in the order they first appear.
pub fn combined_of<'r>(p: &Patch, routes: impl IntoIterator<Item = &'r Route>) -> Vec<CombinedOut> {
    let mut seen = BTreeSet::new();
    routes
        .into_iter()
        .filter(|r| seen.insert(r.dst.to_string()))
        .filter_map(|r| combined(p, &r.dst))
        .collect()
}

/// The routes of `after` (the patch after every op) that `ops` touched: a route, depth, via or unroute op names their
/// destination; a `set` sets their destination or their source's `polarity`; an `enable` switches their source, via
/// or destination module. With the combined range of each such destination that more than one route moves.
pub fn touched(after: &Patch, ops: &[Op]) -> (Vec<RouteOut>, Vec<CombinedOut>) {
    let mut dsts: BTreeSet<String> = BTreeSet::new();
    let mut modules: BTreeSet<String> = BTreeSet::new();
    for op in ops {
        match op {
            Op::InsertRoute { route, .. } => {
                dsts.insert(route.dst.to_string());
            }
            Op::SetDepth { route, .. } | Op::RemoveRoute { route } | Op::SetVia { route, .. } => {
                dsts.insert(route.dst.to_string());
            }
            Op::SetParam { addr, .. } => {
                dsts.insert(addr.to_string());
                if addr.param() == "polarity"
                    && let Some(id) = addr.module_id()
                {
                    modules.insert(id.to_string());
                }
            }
            Op::SetEnabled { id, .. } => {
                modules.insert(id.to_string());
            }
            _ => {}
        }
    }
    let hit: Vec<&Route> = after
        .routes
        .iter()
        .filter(|r| {
            dsts.contains(&r.dst.to_string())
                || matches!(&r.src, ModSource::Module(id) if modules.contains(id.as_str()))
                || matches!(after.via_of(r), Some(ModSource::Module(id)) if modules.contains(id.as_str()))
                || r.dst
                    .module_id()
                    .is_some_and(|id| modules.contains(id.as_str()))
        })
        .collect();
    let ranges = hit.iter().map(|r| route(after, r)).collect();
    (ranges, combined_of(after, hit))
}

#[cfg(test)]
mod tests {
    //! The figures against the engine itself: a patch is compiled and played, and the values the engine gave the
    //! destination (`Engine::value`, as the modules saw them) are read every 32-frame segment.

    use enth_engine::{Engine, Event, EventKind, NoteKey, PrepareCfg, compile};
    use enth_patch::{apply_all, wire};

    use super::*;

    const RATE: f32 = 48_000.0;

    /// The `init` template with `ops` applied.
    fn patch(ops: &str) -> Patch {
        let mut p = crate::templates::find("init").unwrap().patch();
        let parsed = wire::resolve_str(&p, ops).unwrap();
        apply_all(&mut p, &parsed).unwrap();
        p
    }

    /// What the engine gave `dst` in every segment of `seconds` of one held note.
    fn played(p: &Patch, dst: &str, key: u8, velocity: f32, seconds: f32) -> Vec<f32> {
        let (plan, map) = compile(p, &PrepareCfg::new(RATE)).unwrap();
        let id = map.get(&dst.parse().unwrap()).unwrap();
        let mut engine = Engine::new(plan, 7);
        let (mut l, mut r) = (vec![0.0; 32], vec![0.0; 32]);
        let on = [Event {
            offset: 0,
            kind: EventKind::NoteOn {
                key: NoteKey::new(key, 1),
                velocity,
            },
        }];
        let mut out = Vec::new();
        for segment in 0..(seconds * RATE / 32.0) as usize {
            engine.process(&mut l, &mut r, if segment == 0 { &on } else { &[] });
            let voice = engine.active_voices()[0];
            out.push(engine.value(id, voice).unwrap());
        }
        out
    }

    fn the_route<'p>(p: &'p Patch, name: &str) -> &'p Route {
        p.routes
            .iter()
            .find(|r| format!("{} -> {}", r.src, r.dst) == name)
            .unwrap()
    }

    fn lowest(x: &[f32]) -> f32 {
        x.iter().copied().fold(f32::INFINITY, f32::min)
    }

    fn highest(x: &[f32]) -> f32 {
        x.iter().copied().fold(f32::NEG_INFINITY, f32::max)
    }

    const FORMANT: &str = r#"{"add": "formant", "id": "formant1", "params": {"f1": "300Hz", "f2": "2200Hz"}},
        {"add": "adsr", "id": "env2", "params": {"attack": "5ms", "sustain": "100%"}}"#;

    #[test]
    fn an_envelope_reaches_exactly_the_reported_end() {
        // The listening review's case: the bases set after the routes. Envelope at its sustain of 100 %.
        let p = patch(&format!(
            r#"[{FORMANT}, {{"route": "env2 -> formant1.f1", "depth": "+1.45oct"}},
                {{"route": "env2 -> formant1.f2", "depth": "-1.6oct"}}]"#
        ));
        for (name, dst) in [
            ("env2 -> formant1.f1", "formant1.f1"),
            ("env2 -> formant1.f2", "formant1.f2"),
        ] {
            let a = alone(&p, the_route(&p, name)).unwrap();
            let got = played(&p, dst, 60, 1.0, 0.5);
            let last = *got.last().unwrap();
            assert_eq!(last.to_bits(), a.to.to_bits(), "{name}: {last} vs {}", a.to);
            assert!(!a.clamped);
            let out = route(&p, the_route(&p, name));
            assert_eq!(out.swing.as_deref(), Some("0..1"));
            assert_eq!(out.to, Some(show(Some(a.spec), last)));
        }
        let f1 = route(&p, the_route(&p, "env2 -> formant1.f1"));
        let f2 = route(&p, the_route(&p, "env2 -> formant1.f2"));
        assert_eq!(
            (f1.from.as_deref(), f1.to.as_deref()),
            (Some("300Hz"), Some("819.6Hz"))
        );
        assert_eq!(
            (f2.from.as_deref(), f2.to.as_deref()),
            (Some("2.2kHz"), Some("725.7Hz"))
        );
    }

    #[test]
    fn a_via_scales_the_swing_and_reaches_the_reported_ends() {
        // Lane VIA: a square LFO into f1 via macro 2 held at 1, and a velocity route via the same macro.
        let mut p = patch(&format!(
            r#"[{FORMANT}, {{"add": "lfo", "id": "lfo1", "params": {{"shape": "square", "rate": "20Hz"}}}},
                {{"route": "lfo1 -> formant1.f1", "depth": "-30%", "via": "macro2"}},
                {{"route": "env2 -> formant1.f1", "depth": "10%"}},
                {{"macro": 2, "to": 1}}]"#
        ));
        let lfo = route(&p, the_route(&p, "lfo1 -> formant1.f1"));
        assert_eq!(lfo.via.as_deref(), Some("macro2"));
        assert_eq!(
            lfo.swing.as_deref(),
            Some("-1..1 (lfo1 -1..1 times the via macro2 0..1)")
        );
        let a = alone(&p, the_route(&p, "lfo1 -> formant1.f1")).unwrap();
        let got = played(&p, "formant1.f1", 60, 1.0, 0.3);
        // The envelope adds its 10 % at sustain; the LFO alone at its ends would be `a`. Together, as reported:
        let both = combined(&p, &"formant1.f1".parse().unwrap()).unwrap();
        let spec = a.spec;
        assert_eq!(show(Some(spec), highest(&got)), both.high);
        // With the macro at 0 the route adds nothing: only the envelope moves f1.
        p.macros[1].value = 0.0;
        let got = played(&p, "formant1.f1", 60, 1.0, 0.3);
        let env = alone(&p, the_route(&p, "env2 -> formant1.f1")).unwrap();
        assert_eq!(got.last().unwrap().to_bits(), env.to.to_bits());
        // A bypassed via: the route adds nothing, and says why.
        let mut q = patch(&format!(
            r#"[{FORMANT}, {{"add": "lfo", "id": "lfo1"}}, {{"add": "adsr", "id": "env3"}},
                {{"route": "lfo1 -> formant1.f1", "depth": "30%", "via": "env3"}},
                {{"enable": "env3", "to": false}}]"#
        ));
        let out = route(&q, the_route(&q, "lfo1 -> formant1.f1"));
        assert_eq!(out.from, out.to);
        assert_eq!(
            out.note.as_deref(),
            Some("env3 is bypassed: the route adds nothing")
        );
        q.vias.clear();
        assert!(
            route(&q, the_route(&q, "lfo1 -> formant1.f1"))
                .note
                .is_none()
        );
    }

    #[test]
    fn a_bipolar_lfo_reaches_both_ends_and_a_clamp_stops_at_the_limit() {
        let p = patch(&format!(
            r#"[{FORMANT}, {{"add": "lfo", "id": "lfo1", "params": {{"shape": "square", "rate": "20Hz"}}}},
                {{"route": "lfo1 -> formant1.f1", "depth": "-30%"}},
                {{"route": "velocity -> formant1.f2", "depth": "40%"}}]"#
        ));
        let lfo = alone(&p, the_route(&p, "lfo1 -> formant1.f1")).unwrap();
        let got = played(&p, "formant1.f1", 60, 1.0, 0.3);
        // A negative depth: the low end of the swing is the high value.
        assert_eq!(highest(&got).to_bits(), lfo.from.to_bits());
        assert_eq!(lowest(&got).to_bits(), lfo.to.to_bits());
        assert_eq!(lfo.swing, "-1..1");
        // 2.2 kHz plus 40 % of the 400 Hz..4 kHz range passes 4 kHz: the engine stops at the limit.
        let vel = alone(&p, the_route(&p, "velocity -> formant1.f2")).unwrap();
        let got = played(&p, "formant1.f2", 60, 1.0, 0.05);
        assert!(vel.clamped);
        assert_eq!(show(Some(vel.spec), vel.to), "4kHz");
        assert_eq!(highest(&got).to_bits(), vel.to.to_bits());
    }

    #[test]
    fn key_runs_from_note_0_to_note_127() {
        let p = patch(&format!(
            r#"[{FORMANT}, {{"route": "key -> formant1.f1", "depth": "60%"}}]"#
        ));
        let a = alone(&p, the_route(&p, "key -> formant1.f1")).unwrap();
        assert_eq!(a.swing, "-0.5..0.5583 (key, notes 0..127 unbent)");
        let top = played(&p, "formant1.f1", 127, 1.0, 0.02);
        let bottom = played(&p, "formant1.f1", 0, 1.0, 0.02);
        assert_eq!(top.last().unwrap().to_bits(), a.to.to_bits());
        assert_eq!(bottom.last().unwrap().to_bits(), a.from.to_bits());
    }

    #[test]
    fn the_combined_range_holds_every_value_and_its_top_is_reached() {
        let p = patch(&format!(
            r#"[{FORMANT}, {{"add": "lfo", "id": "lfo1", "params": {{"shape": "square", "rate": "20Hz"}}}},
                {{"route": "env2 -> formant1.f1", "depth": "+1oct"}},
                {{"route": "lfo1 -> formant1.f1", "depth": "15%"}}]"#
        ));
        let dst: ParamAddr = "formant1.f1".parse().unwrap();
        let r = reach(&p, &dst).unwrap();
        let (low, high) = (value_at(r.spec, r.low), value_at(r.spec, r.high));
        let got = played(&p, "formant1.f1", 60, 1.0, 0.4);
        assert!(
            got.iter().all(|v| (low..=high).contains(v)),
            "{low}..{high}"
        );
        // The envelope held at 1 while the square LFO is at +1: the corner the range's top is.
        assert_eq!(highest(&got).to_bits(), high.to_bits());
        let c = combined(&p, &dst).unwrap();
        assert_eq!(c.routes, ["env2 -> formant1.f1", "lfo1 -> formant1.f1"]);
        assert_eq!(c.high, show(Some(r.spec), high));
        // A single route's figures are not the combined ones.
        let env = route(&p, the_route(&p, "env2 -> formant1.f1"));
        assert_ne!(env.to.as_deref(), Some(c.high.as_str()));
    }

    #[test]
    fn a_bypassed_source_adds_nothing_and_a_bypassed_destination_is_not_played() {
        let p = patch(&format!(
            r#"[{FORMANT}, {{"add": "lfo", "id": "lfo1", "enabled": false}},
                {{"route": "lfo1 -> formant1.f1", "depth": "50%"}}]"#
        ));
        let a = alone(&p, the_route(&p, "lfo1 -> formant1.f1")).unwrap();
        let got = played(&p, "formant1.f1", 60, 1.0, 0.05);
        assert!(
            got.iter()
                .all(|v| v.to_bits() == a.from.to_bits() && a.from == a.to)
        );
        assert!(a.note.unwrap().contains("bypassed"));
        let off = patch(&format!(
            r#"[{FORMANT}, {{"route": "env2 -> formant1.f1", "depth": "50%"}},
                {{"enable": "formant1", "to": false}}]"#
        ));
        let out = route(&off, the_route(&off, "env2 -> formant1.f1"));
        assert_eq!((out.from, out.to), (None, None));
        assert!(out.note.unwrap().contains("formant1 is bypassed"));
    }

    /// E1 (fourth review, 2026-12-15): a route whose via is its own source adds `depth · s · s`, never negative: its
    /// swing and its ends are the engine's (a bipolar square LFO at ±1 gives 1 at both ends), and with a second route
    /// on the destination the combined range holds what the engine plays, its interior minimum included.
    #[test]
    fn a_via_that_is_its_own_source_squares_it() {
        let p = patch(&format!(
            r#"[{FORMANT}, {{"add": "lfo", "id": "lfo1", "params": {{"shape": "square", "rate": "20Hz"}}}},
                {{"route": "lfo1 -> formant1.f1", "depth": "-30%", "via": "lfo1"}}]"#
        ));
        let r = the_route(&p, "lfo1 -> formant1.f1");
        let a = alone(&p, r).unwrap();
        let got = played(&p, "formant1.f1", 60, 1.0, 0.3);
        // A square LFO at -1 or 1: the engine plays the base less 30 % of the range, never more than the base.
        assert!(
            lowest(&got) >= a.from.min(a.to) && highest(&got) <= a.from.max(a.to),
            "{}..{} outside {}..{}",
            lowest(&got),
            highest(&got),
            a.from,
            a.to
        );
        assert_eq!(lowest(&got).to_bits(), a.to.to_bits(), "the far end");
        let out = route(&p, r);
        assert_eq!(
            out.from.as_deref(),
            Some("300Hz"),
            "at lfo1 = 0 it adds nothing"
        );
        assert_eq!(
            out.swing.as_deref(),
            Some("0..1 (lfo1 -1..1 times itself, the via: never below 0)")
        );
        // What the op says it does: never "the other way".
        let via =
            wire::resolve_str(&p, r#"[{"via": "lfo1 -> formant1.f1", "to": "lfo1"}]"#).unwrap();
        let means = super::super::common::changes(&p, &via)[0]
            .means
            .clone()
            .unwrap();
        assert!(means.starts_with("scaled by lfo1 itself"), "{means}");
        assert!(!means.contains("the other way"), "{means}");
        // Review 8, F4: the tail is the squared swing, one way (300 Hz down to 150.4 Hz at s² = 1), never the
        // source's own two-way swing (it said "swings 598.6Hz..150.4Hz … as lfo1 swings -1 to 1").
        assert!(!means.contains("swings"), "{means}");
        assert!(!means.contains("598.6Hz"), "{means}");
        assert!(
            means.contains("formant1.f1 goes 300Hz -> 150.4Hz"),
            "{means}"
        );
        assert!(
            means.contains("at either end of lfo1's swing (lfo1 squared is 1)"),
            "{means}"
        );
        // With a second route on f1 (the envelope): 0.2 s² + 0.1 e is lowest inside the LFO's swing (s = 0), which
        // no corner (s at -1 or 1) reaches.
        let q = patch(&format!(
            r#"[{FORMANT}, {{"add": "lfo", "id": "lfo1", "params": {{"rate": "3Hz"}}}},
                {{"route": "lfo1 -> formant1.f1", "depth": "20%", "via": "lfo1"}},
                {{"route": "env2 -> formant1.f1", "depth": "10%"}}]"#
        ));
        let dst: ParamAddr = "formant1.f1".parse().unwrap();
        let reach = reach(&q, &dst).unwrap();
        let got = played(&q, "formant1.f1", 60, 1.0, 1.0);
        let (low, high) = (
            value_at(reach.spec, reach.low),
            value_at(reach.spec, reach.high),
        );
        assert!(
            got.iter().all(|v| (low..=high).contains(v)),
            "{low}..{high} misses {}..{}",
            lowest(&got),
            highest(&got)
        );
        assert_eq!(
            reach.low.to_bits(),
            reach.spec.to_norm(reach.base).to_bits(),
            "the base: the LFO at 0 and the envelope at 0"
        );
    }

    #[test]
    fn an_mseg_swings_by_its_own_polarity() {
        let p = patch(&format!(
            r#"[{FORMANT}, {{"add": "mseg", "id": "mseg1", "params": {{"polarity": "bipolar"}}}},
                {{"route": "mseg1 -> formant1.f1", "depth": "10%"}}]"#
        ));
        assert_eq!(bipolar(&p, &ModuleId::new("mseg1").unwrap()), Some(true));
        let out = route(&p, the_route(&p, "mseg1 -> formant1.f1"));
        assert_eq!(out.swing.as_deref(), Some("-1..1"));
        let means = super::super::common::route_means(
            &p,
            &the_route(&p, "mseg1 -> formant1.f1").src,
            &"formant1.f1".parse().unwrap(),
            10.0,
        )
        .unwrap();
        assert!(means.contains("swings -1 to 1 (bipolar)"), "{means}");
    }
}
