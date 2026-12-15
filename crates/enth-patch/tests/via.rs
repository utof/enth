//! A route's via (lane VIA, ADR-0009): a second source that scales a route. A patch without one writes and hashes
//! exactly as before (the goldens, template hashes and fixtures pin that); a via round-trips through the file, the
//! ops and their inverses, the wire form and the diff; it is part of both hashes; the canonical form keeps it under
//! the new ids and drops a route whose via is a disabled module.

mod common;

use common::base_patch;
use enth_patch::addr::{ModSource, ModuleId, Position, RouteAddr};
use enth_patch::canon::{canonical_hash, canonicalise, exact_hash, identical};
use enth_patch::catalogue::ModuleKind;
use enth_patch::diff::ops_between;
use enth_patch::file::load;
use enth_patch::model::{ModuleInstance, Patch, Route, Section};
use enth_patch::ops::{Effect, Op, apply, effect};
use enth_patch::validate::validate;
use enth_patch::wire;

fn add(p: &mut Patch, id: &str, kind: ModuleKind) {
    let section = kind.section();
    let at = Position {
        section,
        index: p.section(section).len(),
    };
    let module = ModuleInstance::new(ModuleId::new(id).unwrap(), kind);
    apply(p, &Op::AddModule { at, module }).unwrap();
}

fn route(p: &mut Patch, text: &str, depth: f32) {
    let a: RouteAddr = text.parse().unwrap();
    let index = p.routes.len();
    apply(
        p,
        &Op::InsertRoute {
            index,
            route: Route {
                src: a.src,
                dst: a.dst,
                depth,
            },
        },
    )
    .unwrap();
}

fn set_via(route: &str, via: Option<&str>) -> Op {
    Op::SetVia {
        route: route.parse().unwrap(),
        via: via.map(|v| v.parse().unwrap()),
    }
}

/// Vibrato on the mod wheel: an LFO into the pitch of an oscillator, scaled by the wheel.
fn vibrato() -> Patch {
    let mut p = base_patch();
    add(&mut p, "lfo1", ModuleKind::Lfo);
    add(&mut p, "lfo2", ModuleKind::Lfo);
    route(&mut p, "lfo1 -> osc1.fine", 20.0);
    route(&mut p, "lfo2 -> osc1.level", -10.0);
    p
}

#[test]
fn a_via_is_written_on_its_route_and_read_back() {
    let plain = vibrato();
    let text = plain.to_json();
    assert!(
        !text.contains("via"),
        "a patch without a via has no via key: {text}"
    );
    let mut p = plain.clone();
    apply(&mut p, set_via("lfo1 -> osc1.fine", Some("modwheel"))).unwrap();
    let text = p.to_json();
    assert!(
        text.contains(r#""src":"lfo1","dst":"osc1.fine","depth":20.0,"via":"modwheel""#),
        "{text}"
    );
    let back = load(&text).unwrap().patch;
    assert!(identical(&back, &p));
    assert_eq!(
        back.via(&"lfo1".parse().unwrap(), &"osc1.fine".parse().unwrap()),
        Some(&ModSource::ModWheel)
    );
    // Taking it away gives back the text there was before, byte for byte.
    apply(&mut p, set_via("lfo1 -> osc1.fine", None)).unwrap();
    assert_eq!(p.to_json(), plain.to_json());
    assert!(identical(&p, &plain));
}

#[test]
fn a_via_is_part_of_both_hashes() {
    let plain = vibrato();
    let mut wheel = plain.clone();
    apply(&mut wheel, set_via("lfo1 -> osc1.fine", Some("modwheel"))).unwrap();
    let mut press = plain.clone();
    apply(&mut press, set_via("lfo1 -> osc1.fine", Some("pressure"))).unwrap();
    let mut other = plain.clone();
    apply(&mut other, set_via("lfo2 -> osc1.level", Some("modwheel"))).unwrap();
    let exact = [&plain, &wheel, &press, &other].map(exact_hash);
    let canon = [&plain, &wheel, &press, &other].map(canonical_hash);
    for i in 0..4 {
        for j in i + 1..4 {
            assert_ne!(exact[i], exact[j], "{i} {j}");
            assert_ne!(canon[i], canon[j], "{i} {j}");
        }
    }
    // The canonical form keeps the via, under the canonical ids.
    let c = canonicalise(&wheel);
    assert_eq!(c.vias.len(), 1);
    assert!(validate(&c).is_ok());
    assert_eq!(canonical_hash(&c), canonical_hash(&wheel));
}

#[test]
fn a_via_module_is_told_apart_from_its_twin() {
    // Two identical LFOs into two identical destinations; one route is scaled by a third LFO. Swapping which twin is
    // the scaled one is the same patch; scaling by one LFO or by the other, when they differ, is not.
    let mut p = base_patch();
    add(&mut p, "lfo1", ModuleKind::Lfo);
    add(&mut p, "lfo2", ModuleKind::Lfo);
    add(&mut p, "lfo3", ModuleKind::Lfo);
    add(&mut p, "osc2", ModuleKind::Osc);
    route(&mut p, "lfo1 -> osc1.fine", 20.0);
    route(&mut p, "lfo2 -> osc2.fine", 20.0);
    let mut a = p.clone();
    apply(&mut a, set_via("lfo1 -> osc1.fine", Some("lfo3"))).unwrap();
    let mut b = p.clone();
    apply(&mut b, set_via("lfo2 -> osc2.fine", Some("lfo3"))).unwrap();
    assert_eq!(canonical_hash(&a), canonical_hash(&b));
    let mut c = p.clone();
    apply(&mut c, set_via("lfo1 -> osc1.fine", Some("lfo2"))).unwrap();
    apply(
        &mut c,
        &Op::SetParam {
            addr: "lfo3.rate".parse().unwrap(),
            value: 7.0,
        },
    )
    .unwrap();
    let mut d = c.clone();
    apply(&mut d, set_via("lfo1 -> osc1.fine", Some("lfo3"))).unwrap();
    assert_ne!(canonical_hash(&c), canonical_hash(&d));
}

#[test]
fn a_via_from_a_disabled_module_is_silent() {
    let mut p = vibrato();
    add(&mut p, "env2", ModuleKind::Adsr);
    let before = canonical_hash(&p);
    apply(&mut p, set_via("lfo1 -> osc1.fine", Some("env2"))).unwrap();
    assert_ne!(canonical_hash(&p), before);
    apply(
        &mut p,
        &Op::SetEnabled {
            id: ModuleId::new("env2").unwrap(),
            enabled: false,
        },
    )
    .unwrap();
    // As if the route were not there (env2 itself is disabled, so it is not heard either).
    let mut without = vibrato();
    add(&mut without, "env2", ModuleKind::Adsr);
    apply(
        &mut without,
        &Op::SetEnabled {
            id: ModuleId::new("env2").unwrap(),
            enabled: false,
        },
    )
    .unwrap();
    apply(
        &mut without,
        &Op::RemoveRoute {
            route: "lfo1 -> osc1.fine".parse().unwrap(),
        },
    )
    .unwrap();
    assert_eq!(canonical_hash(&p), canonical_hash(&without));
}

#[test]
fn ops_keep_every_via_on_a_route_and_their_inverses_restore_it() {
    let mut p = vibrato();
    add(&mut p, "env2", ModuleKind::Adsr);
    apply(&mut p, set_via("lfo1 -> osc1.fine", Some("env2"))).unwrap();
    apply(&mut p, set_via("lfo2 -> osc1.level", Some("macro3"))).unwrap();
    let start = p.clone();
    // SetVia is structural (the matrix is rebuilt) and inverts to the old via.
    let op = set_via("lfo1 -> osc1.fine", Some("pressure"));
    assert_eq!(effect(&p, &op), Effect::Structural);
    let inv = apply(&mut p, &op).unwrap();
    assert_eq!(inv, vec![set_via("lfo1 -> osc1.fine", Some("env2"))]);
    apply(&mut p, &inv[0]).unwrap();
    assert!(identical(&p, &start));
    // Removing a route takes its via with it; the inverse puts both back.
    let inv = apply(
        &mut p,
        &Op::RemoveRoute {
            route: "lfo2 -> osc1.level".parse().unwrap(),
        },
    )
    .unwrap();
    assert_eq!(p.vias.len(), 1);
    assert!(validate(&p).is_ok());
    for o in &inv {
        apply(&mut p, o).unwrap();
    }
    assert!(identical(&p, &start));
    // Removing the via module takes the route it scales with it (a route touches its via); the inverse restores
    // the module, the route at its index and the via.
    let inv = apply(
        &mut p,
        &Op::RemoveModule {
            id: ModuleId::new("env2").unwrap(),
        },
    )
    .unwrap();
    assert_eq!(p.routes.len(), 1);
    assert_eq!(p.vias.len(), 1);
    assert!(validate(&p).is_ok());
    for o in &inv {
        apply(&mut p, o).unwrap();
    }
    assert!(identical(&p, &start));
    // Removing the route's source module removes the route and its via too.
    let inv = apply(
        &mut p,
        &Op::RemoveModule {
            id: ModuleId::new("lfo1").unwrap(),
        },
    )
    .unwrap();
    assert!(p.vias.keys().all(|k| k.src != "lfo1".parse().unwrap()));
    assert!(validate(&p).is_ok());
    for o in &inv {
        apply(&mut p, o).unwrap();
    }
    assert!(identical(&p, &start));
}

#[test]
fn the_wire_form_sets_and_clears_a_via() {
    let p = vibrato();
    let ops = wire::resolve_str(
        &p,
        r#"[{"route": "velocity -> osc1.level", "depth": 30, "via": "macro2"},
            {"via": "lfo1 -> osc1.fine", "to": "modwheel"},
            {"route": "lfo2 -> osc1.level", "depth": -5, "via": "pressure"}]"#,
    )
    .unwrap();
    assert!(matches!(ops[0], Op::InsertRoute { .. }));
    assert_eq!(ops[1], set_via("velocity -> osc1.level", Some("macro2")));
    assert_eq!(ops[2], set_via("lfo1 -> osc1.fine", Some("modwheel")));
    assert!(matches!(ops[3], Op::SetDepth { .. }));
    assert_eq!(ops[4], set_via("lfo2 -> osc1.level", Some("pressure")));
    // Written back as JSON, the ops resolve to themselves.
    let json = wire::to_json(&p, &ops);
    assert_eq!(wire::resolve(&p, &json).unwrap(), ops);
    let mut q = p.clone();
    for o in &ops {
        apply(&mut q, o).unwrap();
    }
    assert_eq!(q.vias.len(), 3);
    // `null` takes it off; a route op without `via` leaves it alone.
    let ops = wire::resolve_str(
        &q,
        r#"[{"via": "lfo1 -> osc1.fine", "to": null}, {"route": "lfo2 -> osc1.level", "depth": 7}]"#,
    )
    .unwrap();
    assert_eq!(ops.len(), 2);
    for o in &ops {
        apply(&mut q, o).unwrap();
    }
    assert_eq!(q.vias.len(), 2);
    assert_eq!(
        q.via(&"lfo2".parse().unwrap(), &"osc1.level".parse().unwrap()),
        Some(&ModSource::Pressure)
    );
}

#[test]
fn the_diff_carries_a_via() {
    let a = vibrato();
    let mut b = a.clone();
    apply(&mut b, set_via("lfo1 -> osc1.fine", Some("modwheel"))).unwrap();
    assert_eq!(
        ops_between(&a, &b).unwrap(),
        vec![set_via("lfo1 -> osc1.fine", Some("modwheel"))]
    );
    assert_eq!(
        ops_between(&b, &a).unwrap(),
        vec![set_via("lfo1 -> osc1.fine", None)]
    );
    // A new route with a via: inserted, then given its via.
    let mut c = b.clone();
    route(&mut c, "env1 -> osc1.level", 15.0);
    apply(&mut c, set_via("env1 -> osc1.level", Some("velocity"))).unwrap();
    let ops = ops_between(&a, &c).unwrap();
    let mut q = a.clone();
    for o in &ops {
        apply(&mut q, o).unwrap();
    }
    assert!(identical(&q, &c), "{ops:?}");
}

#[test]
fn a_via_is_a_modulator_or_a_built_in_and_keeps_the_rate_rule() {
    let mut p = vibrato();
    add(&mut p, "reverb1", ModuleKind::Reverb);
    add(&mut p, "lfo3", ModuleKind::Lfo);
    apply(
        &mut p,
        &Op::SetParam {
            addr: "lfo3.scope".parse().unwrap(),
            value: 1.0,
        },
    )
    .unwrap();
    route(&mut p, "lfo3 -> reverb1.wet", 20.0);
    // A global route takes a global via (a macro, the wheel, a global LFO) ...
    for v in ["macro1", "modwheel", "lfo3"] {
        let mut q = p.clone();
        apply(&mut q, set_via("lfo3 -> reverb1.wet", Some(v))).unwrap();
        assert!(validate(&q).is_ok(), "{v}");
    }
    // ... and refuses a per-voice one.
    for v in ["velocity", "key", "pressure", "timbre", "env1", "lfo1"] {
        let mut q = p.clone();
        let e = apply(&mut q, set_via("lfo3 -> reverb1.wet", Some(v))).unwrap_err();
        assert_eq!(e.code(), "route_rate_mismatch", "{v}");
    }
    // A generator or an effect is no via.
    for v in ["osc1", "reverb1"] {
        let mut q = p.clone();
        let e = apply(&mut q, set_via("lfo1 -> osc1.fine", Some(v))).unwrap_err();
        assert_eq!(e.code(), "not_a_source", "{v}");
    }
    // A route's via may be its own source (depth · src²) and may name any section's module only as a modulator.
    let mut q = p.clone();
    apply(&mut q, set_via("lfo1 -> osc1.fine", Some("lfo1"))).unwrap();
    assert!(validate(&q).is_ok());
    assert_eq!(
        q.modulators
            .iter()
            .filter(|m| m.id.as_str() == "lfo1")
            .count(),
        1
    );
    assert!(q.section(Section::Modulators).len() >= 3);
}
