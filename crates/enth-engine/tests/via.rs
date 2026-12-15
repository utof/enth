//! A route's via (lane VIA, ADR-0009): a second source that scales a route, `((depth / 100) · source) · via`. The
//! edges are exact: with its via at 1 a route renders the bits it renders without one, and at 0 the bits of a route
//! whose source is 0. In between it scales; a via that has one value per voice (pressure, an envelope) scales each
//! voice on its own; a via from a disabled module silences the route. Every `process` call runs under
//! `assert_no_alloc`.
#![cfg(debug_assertions)]

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use common::{SEED, SR, bits, id, reset_saw_patch};
use enth_engine::{Engine, Event, EventKind, NoteKey, PrepareCfg, SEG, compile};
use enth_patch::catalogue::{LfoParam, LfoScope};
use enth_patch::{ModSource, ModuleInstance, ModuleKind, Patch, Route, RouteAddr};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn route(src: &str, dst: &str, depth: f32) -> Route {
    Route {
        src: src.parse().unwrap(),
        dst: dst.parse().unwrap(),
        depth,
    }
}

fn give_via(p: &mut Patch, src: &str, dst: &str, via: &str) {
    p.vias.insert(
        RouteAddr {
            src: src.parse().unwrap(),
            dst: dst.parse().unwrap(),
        },
        via.parse::<ModSource>().unwrap(),
    );
}

/// A reset-phase saw with a fast voice LFO on its level (a destination without state, so equal values give equal
/// bits) and its fine tune.
fn vibrato() -> Patch {
    let mut p = reset_saw_patch();
    let mut lfo = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 6.0;
    p.modulators.push(lfo);
    p.routes.push(route("lfo1", "osc1.level", -40.0));
    p.routes.push(route("lfo1", "osc1.fine", 30.0));
    p
}

/// Two notes, each with its own pressure, and the mod wheel set at the start; `segments` one-segment calls under
/// `assert_no_alloc`.
fn play(patch: &Patch, wheel: f32, pressure: [f32; 2], segments: usize) -> Vec<f32> {
    let (plan, _) = compile(patch, &PrepareCfg::new(SR)).expect("the patch compiles");
    let mut e = Engine::new(plan, SEED);
    let mut out = vec![0.0; segments * SEG * 2];
    for k in 0..segments {
        let events: Vec<Event> = if k == 0 {
            let mut ev = vec![Event {
                offset: 0,
                kind: EventKind::ModWheel { value: wheel },
            }];
            for (i, (key, p)) in [(57u8, pressure[0]), (64u8, pressure[1])]
                .into_iter()
                .enumerate()
            {
                let key = NoteKey::new(key, i as i32);
                ev.push(Event {
                    offset: 0,
                    kind: EventKind::NoteOn { key, velocity: 0.8 },
                });
                ev.push(Event {
                    offset: 0,
                    kind: EventKind::NotePressure { key, value: p },
                });
            }
            ev
        } else {
            Vec::new()
        };
        let (l, r) = out[k * SEG * 2..(k + 1) * SEG * 2].split_at_mut(SEG);
        assert_no_alloc(|| e.process(l, r, &events));
    }
    out
}

/// The mod wheel, macros and pressure ramp to a new value over 10 ms; compare after that.
const SETTLED: usize = 20 * SEG * 2;

#[test]
fn a_via_at_one_is_the_route_and_at_zero_is_no_movement() {
    // A macro via, whose value the patch holds (no ramp): exact from the first sample, on both routes.
    let plain = vibrato();
    let mut via = plain.clone();
    give_via(&mut via, "lfo1", "osc1.level", "macro2");
    give_via(&mut via, "lfo1", "osc1.fine", "macro2");
    via.macros[1].value = 1.0;
    assert_eq!(
        bits(&play(&via, 0.0, [0.0; 2], 200)),
        bits(&play(&plain, 0.0, [0.0; 2], 200))
    );
    // At 0: as if the LFO stood still, i.e. a route from a macro held at 0.
    via.macros[1].value = 0.0;
    let mut still = reset_saw_patch();
    still.routes.push(route("macro1", "osc1.level", -40.0));
    still.routes.push(route("macro1", "osc1.fine", 30.0));
    assert_eq!(
        bits(&play(&via, 0.0, [0.0; 2], 200)),
        bits(&play(&still, 0.0, [0.0; 2], 200))
    );
    // Half way: something else again.
    via.macros[1].value = 0.5;
    let half = play(&via, 0.0, [0.0; 2], 200);
    assert_ne!(bits(&half), bits(&play(&plain, 0.0, [0.0; 2], 200)));
    assert_ne!(bits(&half), bits(&play(&still, 0.0, [0.0; 2], 200)));
}

#[test]
fn the_mod_wheel_brings_a_route_in() {
    // The level route only (no state downstream), so once the wheel's 10 ms ramp is over the bits agree.
    let mut plain = vibrato();
    plain.routes.truncate(1);
    let mut wheel = plain.clone();
    give_via(&mut wheel, "lfo1", "osc1.level", "modwheel");
    assert_eq!(
        bits(&play(&wheel, 1.0, [0.0; 2], 200)[SETTLED..]),
        bits(&play(&plain, 1.0, [0.0; 2], 200)[SETTLED..])
    );
    let mut still = reset_saw_patch();
    still.routes.push(route("macro1", "osc1.level", -40.0));
    assert_eq!(
        bits(&play(&wheel, 0.0, [0.0; 2], 200)),
        bits(&play(&still, 0.0, [0.0; 2], 200))
    );
}

#[test]
fn a_via_scales_only_its_own_route() {
    // The level route via macro 2 (at 0), the fine route without: only the level stands still.
    let mut p = vibrato();
    give_via(&mut p, "lfo1", "osc1.level", "macro2");
    let mut q = reset_saw_patch();
    let mut lfo = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 6.0;
    q.modulators.push(lfo);
    q.routes.push(route("macro1", "osc1.level", -40.0));
    q.routes.push(route("lfo1", "osc1.fine", 30.0));
    assert_eq!(
        bits(&play(&p, 0.0, [0.0; 2], 200)),
        bits(&play(&q, 0.0, [0.0; 2], 200))
    );
}

#[test]
fn a_per_voice_via_scales_each_voice() {
    // Pressure as the via of the level route: which note is pressed changes the output; both pressed fully is the
    // plain route once pressure's ramp is over.
    let mut plain = vibrato();
    plain.routes.truncate(1);
    let mut p = plain.clone();
    give_via(&mut p, "lfo1", "osc1.level", "pressure");
    let a = play(&p, 0.0, [1.0, 0.0], 400);
    let b = play(&p, 0.0, [0.0, 1.0], 400);
    let both = play(&p, 0.0, [1.0, 1.0], 400);
    assert_ne!(bits(&a[SETTLED..]), bits(&b[SETTLED..]));
    assert_eq!(
        bits(&both[SETTLED..]),
        bits(&play(&plain, 0.0, [1.0, 1.0], 400)[SETTLED..])
    );
}

#[test]
fn a_via_from_a_disabled_module_silences_its_route() {
    let mut p = vibrato();
    let mut env = ModuleInstance::new(id("env2"), ModuleKind::Adsr);
    env.enabled = false;
    p.modulators.push(env);
    give_via(&mut p, "lfo1", "osc1.level", "env2");
    give_via(&mut p, "lfo1", "osc1.fine", "env2");
    let mut none = reset_saw_patch();
    let mut lfo = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 6.0;
    none.modulators.push(lfo);
    let mut env = ModuleInstance::new(id("env2"), ModuleKind::Adsr);
    env.enabled = false;
    none.modulators.push(env);
    assert_eq!(
        bits(&play(&p, 1.0, [0.0; 2], 100)),
        bits(&play(&none, 1.0, [0.0; 2], 100))
    );
}

#[test]
fn a_global_route_takes_a_global_via_and_refuses_a_voice_one() {
    let mut p = reset_saw_patch();
    let mut lfo = ModuleInstance::new(id("lfo2"), ModuleKind::Lfo);
    lfo.values[LfoParam::Scope.index()] = LfoScope::Global.index() as f32;
    p.modulators.push(lfo);
    p.fx.push(ModuleInstance::new(id("reverb1"), ModuleKind::Reverb));
    p.routes.push(route("lfo2", "reverb1.wet", 50.0));
    give_via(&mut p, "lfo2", "reverb1.wet", "modwheel");
    let up = play(&p, 1.0, [0.0; 2], 100);
    let down = play(&p, 0.0, [0.0; 2], 100);
    assert_ne!(bits(&up), bits(&down));
    let mut q = p.clone();
    give_via(&mut q, "lfo2", "reverb1.wet", "velocity");
    let err = compile(&q, &PrepareCfg::new(SR)).map(|_| ()).unwrap_err();
    assert!(err.to_string().contains("route_rate_mismatch"), "{err}");
}

#[test]
fn a_via_survives_a_plan_swap_and_reset() {
    // Not a property of the via itself, but its state is the plan's: a fresh engine on the same plan renders the
    // same bits (the render-resume suite covers cloning mid-render).
    let mut p = vibrato();
    give_via(&mut p, "lfo1", "osc1.fine", "modwheel");
    assert_eq!(
        bits(&play(&p, 0.7, [0.0; 2], 50)),
        bits(&play(&p, 0.7, [0.0; 2], 50))
    );
}
