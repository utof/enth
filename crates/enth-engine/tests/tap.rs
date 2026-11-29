//! The telemetry tap (P1b lane E+): read-only, lock-free and allocation-free; it never changes the output; overflow
//! drops and never blocks. Every `process` call runs under `assert_no_alloc`.
#![cfg(debug_assertions)]

mod common;

use std::sync::Arc;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use common::{SEED, SR, bits, every_kind_patch, id};
use enth_engine::{
    Engine, Event, EventKind, Link, LinkCapacity, NoteKey, ParamId, Plan, PlanMap, PrepareCfg, SEG,
    Tap, TapCapacity, compile,
};
use enth_patch::catalogue::VoiceParam;
use enth_patch::{ModuleInstance, ModuleKind, Patch, Route};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn plan(patch: &Patch) -> (Plan, PlanMap) {
    compile(patch, &PrepareCfg::new(SR)).expect("the patch compiles")
}

fn route(p: &mut Patch, src: &str, dst: &str, depth: f32) {
    p.routes.push(Route {
        src: src.parse().unwrap(),
        dst: dst.parse().unwrap(),
        depth,
    });
}

/// Every kind, 16 voices, routes from voice and global sources into voice and global destinations.
fn routed_patch() -> Patch {
    let mut p = every_kind_patch(300.0);
    p.voice.values[VoiceParam::Polyphony.index()] = 16.0;
    route(&mut p, "lfo1", "filter1.cutoff", 20.0);
    route(&mut p, "env1", "osc2.level", -30.0);
    route(&mut p, "velocity", "noise1.level", 40.0);
    route(&mut p, "key", "voice.pan", 50.0);
    route(&mut p, "lfo2", "comp1.mix", -40.0);
    route(&mut p, "macro1", "reverb1.wet", 30.0);
    route(&mut p, "modwheel", "osc1.fine", 25.0);
    p
}

fn on(key: u8, note_id: i32) -> EventKind {
    EventKind::NoteOn {
        key: NoteKey::new(key, note_id),
        velocity: 0.7,
    }
}

fn off(key: u8, note_id: i32) -> EventKind {
    EventKind::NoteOff {
        key: NoteKey::new(key, note_id),
        velocity: 0.0,
    }
}

/// The performance: 16 notes, released at segment 200.
fn events(k: usize) -> Vec<EventKind> {
    match k {
        0 => (0..16).map(|i| on(40 + 3 * i as u8, i)).collect(),
        200 => (0..16).map(|i| off(40 + 3 * i as u8, i)).collect(),
        _ => Vec::new(),
    }
}

/// Render `blocks` blocks of `block` frames under `assert_no_alloc`, calling `after(engine, left, right)` after each.
fn render(
    engine: &mut Engine,
    link: &mut Link,
    blocks: usize,
    block: usize,
    mut before: impl FnMut(usize, &mut Link),
    mut after: impl FnMut(&Engine, &[f32], &[f32]),
) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0; blocks * block];
    let mut right = vec![0.0; blocks * block];
    for k in 0..blocks {
        before(k, link);
        // Blocks are whole segments here: the events of the segment the block starts with.
        let ev: Vec<Event> = events(k * block / SEG)
            .into_iter()
            .map(|kind| Event { offset: 0, kind })
            .collect();
        let (l, r) = (
            &mut left[k * block..(k + 1) * block],
            &mut right[k * block..(k + 1) * block],
        );
        assert_no_alloc(|| engine.process(l, r, &ev));
        after(engine, l, r);
        link.collect();
    }
    (left, right)
}

#[test]
fn the_tap_never_changes_the_output() {
    let run = |tap: Option<Arc<Tap>>| {
        let (mut e, mut link) =
            Engine::with_link(plan(&routed_patch()).0, SEED, LinkCapacity::default());
        if let Some(t) = tap {
            t.set_enabled(true);
            e.attach_tap(t);
        }
        render(&mut e, &mut link, 600, 64, |_, _| {}, |_, _, _| {})
    };
    let (l0, r0) = run(None);
    let tap = Tap::new(TapCapacity::default());
    let (l1, r1) = run(Some(Arc::clone(&tap)));
    assert!(tap.generation() > 0, "it published");
    assert_eq!(bits(&l1), bits(&l0));
    assert_eq!(bits(&r1), bits(&r0));
    // A tiny tap that overflows everywhere changes nothing either.
    let small = Tap::new(TapCapacity {
        params: 1,
        modulators: 1,
        scope: 32,
    });
    let (l2, _) = run(Some(small));
    assert_eq!(bits(&l2), bits(&l0));
}

#[test]
fn the_tap_carries_the_modulated_values_of_the_display_voice() {
    let (pl, map) = plan(&routed_patch());
    let ids: Vec<ParamId> = pl.tap_params().to_vec();
    let mods: Vec<String> = pl
        .tap_modulators()
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(ids.len(), 7, "one per routed destination");
    // Voice modulators first (the MSEG joined `every_kind_patch` with INT-S2a), then the global LFO.
    assert_eq!(mods, ["env1", "lfo1", "mseg1", "lfo2"]);
    assert!(map.addr(ids[0]).is_some());
    let tap = Tap::new(TapCapacity::default());
    tap.set_enabled(true);
    let (mut e, mut link) = Engine::with_link(pl, SEED, LinkCapacity::default());
    e.attach_tap(Arc::clone(&tap));
    let mut frame = tap.frame();
    let mut checked = 0;
    let mut held = Vec::new();
    render(
        &mut e,
        &mut link,
        150,
        64,
        |_, _| {},
        |e, _, _| {
            tap.read(&mut frame);
            held.push(frame.held);
            assert_eq!(frame.epoch, 0);
            assert_eq!(frame.voices as usize, e.active_voices().len());
            assert_eq!(frame.params_len, ids.len());
            assert_eq!(frame.modulators_len, 4);
            assert_eq!(frame.stats, e.stats());
            let Some(v) = frame.display_voice else { return };
            let v = v as usize;
            // The newest held voice.
            let newest = e
                .active_voices()
                .iter()
                .copied()
                .max_by_key(|&v| e.notes().note_index[v])
                .unwrap();
            assert_eq!(v, newest);
            for (k, &id) in ids.iter().enumerate() {
                assert_eq!(
                    frame.params[k].to_bits(),
                    e.value(id, v).unwrap().to_bits(),
                    "{}",
                    map.addr(id).unwrap()
                );
            }
            checked += 1;
        },
    );
    assert!(checked > 100);
    assert_eq!(
        held[99], 16,
        "every key down until the release at block 100"
    );
    assert_eq!(held[100], 0);
    assert!(frame.peaks[0] > 0.0 && frame.peaks[1] > 0.0);
}

#[test]
fn the_scope_holds_the_newest_mono_samples_and_a_small_ring_keeps_only_the_newest() {
    for capacity in [32, 4096] {
        let tap = Tap::new(TapCapacity {
            scope: capacity,
            ..TapCapacity::default()
        });
        tap.set_enabled(true);
        let (mut e, mut link) =
            Engine::with_link(plan(&routed_patch()).0, SEED, LinkCapacity::default());
        e.attach_tap(Arc::clone(&tap));
        let mut scope = vec![0.0f32; 2048];
        let (l, r) = render(&mut e, &mut link, 20, 512, |_, _| {}, |_, _, _| {});
        let written = tap.scope(&mut scope);
        assert_eq!(written, 20 * 512);
        let n = capacity.min(scope.len());
        let mono: Vec<f32> = l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect();
        assert_eq!(
            bits(&scope[scope.len() - n..]),
            bits(&mono[mono.len() - n..])
        );
        assert!(
            scope[..scope.len() - n].iter().all(|x| *x == 0.0),
            "older than the ring"
        );
    }
}

#[test]
fn overflow_drops_and_counts_and_never_allocates() {
    // One parameter and one modulator of room for seven routed parameters and four modulators.
    let tap = Tap::new(TapCapacity {
        params: 1,
        modulators: 1,
        scope: 32,
    });
    tap.set_enabled(true);
    let (mut e, mut link) =
        Engine::with_link(plan(&routed_patch()).0, SEED, LinkCapacity::default());
    e.attach_tap(Arc::clone(&tap));
    let mut frame = tap.frame();
    render(&mut e, &mut link, 10, 4096, |_, _| {}, |_, _, _| {});
    tap.read(&mut frame);
    assert_eq!(frame.params_len, 1);
    assert_eq!(frame.modulators_len, 1);
    assert_eq!(
        frame.dropped,
        10 * (6 + 3),
        "six parameters and three modulators per publish"
    );
    assert_eq!(tap.capacity().scope, 32);
}

#[test]
fn silence_stops_publishing_and_the_wake_handshake_works() {
    let tap = Tap::new(TapCapacity::default());
    // The saw and the default envelope (400 ms release): silent soon after its note.
    let (mut e, _link) =
        Engine::with_link(plan(&common::saw_patch()).0, SEED, LinkCapacity::default());
    e.attach_tap(Arc::clone(&tap));
    let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
    let note = [Event {
        offset: 0,
        kind: on(60, 99),
    }];
    // Disabled: nothing is published.
    assert_no_alloc(|| e.process(&mut l, &mut r, &note));
    assert_eq!(tap.generation(), 0);
    tap.set_enabled(true);
    let mut gens = Vec::new();
    let release = [Event {
        offset: 0,
        kind: off(60, 99),
    }];
    assert_no_alloc(|| e.process(&mut l, &mut r, &release));
    for _ in 0..4000 {
        assert_no_alloc(|| e.process(&mut l, &mut r, &[]));
        gens.push(tap.generation());
    }
    assert_eq!(e.active_voices().len(), 0);
    let last = *gens.last().unwrap();
    let stopped = gens.iter().position(|&g| g == last).unwrap();
    assert!(
        stopped < 3900,
        "the generation stops once silence fills the scope"
    );
    // The editor sleeps on the last generation it drew; the next publish with sound wakes it once.
    assert!(!tap.sleep(last - 1), "newer data: stay awake");
    assert!(tap.sleep(last));
    assert!(!tap.take_wake());
    assert_no_alloc(|| e.process(&mut l, &mut r, &note));
    assert!(tap.take_wake(), "woken");
    assert!(!tap.take_wake(), "once");
    assert_eq!(tap.generation(), last + 1);
}

#[test]
fn a_plan_swap_changes_the_layout_with_the_epoch() {
    let tap = Tap::new(TapCapacity::default());
    tap.set_enabled(true);
    let base = routed_patch();
    let mut edited = base.clone();
    edited
        .modulators
        .push(ModuleInstance::new(id("lfo3"), ModuleKind::Lfo));
    route(&mut edited, "lfo3", "osc1.level", 10.0);
    let (p1, _) = plan(&edited);
    let n1 = p1.tap_params().len();
    let (mut e, mut link) = Engine::with_link(plan(&base).0, SEED, LinkCapacity::default());
    e.attach_tap(Arc::clone(&tap));
    let mut p1 = Some(p1);
    let mut frame = tap.frame();
    let mut seen = Vec::new();
    render(
        &mut e,
        &mut link,
        40,
        64,
        |k, link| {
            if k == 10 {
                link.send_plan(p1.take().unwrap()).unwrap();
            }
        },
        |_, _, _| {
            tap.read(&mut frame);
            seen.push((frame.epoch, frame.params_len, frame.modulators_len));
        },
    );
    assert_eq!(seen[9], (0, 7, 4));
    assert_eq!(seen[10], (1, n1, 5), "published with the new plan's order");
    assert_eq!(n1, 8);
}

/// F1b review, issue 1: a reader on another thread, while the engine swaps plans of different layouts back and forth,
/// never pairs one plan's epoch with another plan's lengths. (The seqlock in `Tap::read`; the unit tests in `tap.rs`
/// run the same contract against a synthetic writer.)
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "a test of the concurrent contract: the audio thread publishes while the editor thread reads"
)]
fn a_reader_never_pairs_an_epoch_with_another_plans_layout() {
    let base = routed_patch();
    let mut wide = base.clone();
    wide.modulators
        .push(ModuleInstance::new(id("lfo3"), ModuleKind::Lfo));
    route(&mut wide, "lfo3", "osc1.level", 10.0);
    let (narrow_plan, _) = plan(&base);
    let layouts = [
        (
            narrow_plan.tap_params().len(),
            narrow_plan.tap_modulators().len(),
        ),
        {
            let (p, _) = plan(&wide);
            (p.tap_params().len(), p.tap_modulators().len())
        },
    ];
    assert_ne!(
        layouts[0], layouts[1],
        "the two plans publish different layouts"
    );

    let tap = Tap::new(TapCapacity::default());
    tap.set_enabled(true);
    let (mut e, mut link) = Engine::with_link(narrow_plan, SEED, LinkCapacity::default());
    e.attach_tap(Arc::clone(&tap));
    let done = std::sync::atomic::AtomicBool::new(false);
    let mut checked = 0u64;
    std::thread::scope(|s| {
        s.spawn(|| {
            // Epoch 0 is the narrow plan; every plan sent flips the layout, so epoch k has layout k % 2.
            for k in 0..400usize {
                if k % 4 == 0 {
                    let source = if (k / 4) % 2 == 0 { &wide } else { &base };
                    let _ = link.send_plan(plan(source).0);
                }
                let ev: Vec<Event> = events(k * 64 / SEG)
                    .into_iter()
                    .map(|kind| Event { offset: 0, kind })
                    .collect();
                let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
                assert_no_alloc(|| e.process(&mut l, &mut r, &ev));
                link.collect();
            }
            done.store(true, std::sync::atomic::Ordering::Release);
        });
        let mut frame = tap.frame();
        while !done.load(std::sync::atomic::Ordering::Acquire) {
            tap.read(&mut frame);
            if frame.params_len == 0 && frame.modulators_len == 0 {
                continue; // nothing published yet, or the writer was busy for every try
            }
            let want = layouts[(frame.epoch % 2) as usize];
            assert_eq!(
                (frame.params_len, frame.modulators_len),
                want,
                "epoch {} with another plan's layout",
                frame.epoch
            );
            checked += 1;
        }
    });
    eprintln!("{checked} frames checked across the swaps");
}

// ---------------------------------------------------------------------------------------------------------------
// The quiet rule (P1b lane ED2): in silence after silence the tap publishes only what changed.
// ---------------------------------------------------------------------------------------------------------------

/// Plays one short note, then renders silent 64-frame blocks under `assert_no_alloc` until the generation has stood
/// still for 64 blocks (the scope ring is full of silence and nothing else moves). Returns the generation.
fn until_quiet(e: &mut Engine, link: &mut Link, tap: &Tap) -> u64 {
    let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
    let note = [Event {
        offset: 0,
        kind: on(60, 7),
    }];
    let release = [Event {
        offset: 0,
        kind: off(60, 7),
    }];
    assert_no_alloc(|| e.process(&mut l, &mut r, &note));
    assert_no_alloc(|| e.process(&mut l, &mut r, &release));
    let (mut last, mut still) = (tap.generation(), 0);
    for _ in 0..20_000 {
        assert_no_alloc(|| e.process(&mut l, &mut r, &[]));
        link.collect();
        let g = tap.generation();
        still = if g == last { still + 1 } else { 0 };
        last = g;
        if still == 64 {
            assert_eq!(e.active_voices().len(), 0);
            return g;
        }
    }
    panic!("the tap never went quiet");
}

/// One silent 64-frame block under `assert_no_alloc`.
fn silent_block(e: &mut Engine, link: &mut Link) {
    let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
    assert_no_alloc(|| e.process(&mut l, &mut r, &[]));
    link.collect();
}

/// A short release, so silence comes soon after the note.
fn short_patch() -> Patch {
    let mut p = common::saw_patch();
    p.modulators[0].values[enth_patch::catalogue::AdsrParam::Release.index()] = 5.0;
    p
}

#[test]
fn an_editor_opened_in_silence_sees_the_plan_sent_while_it_was_closed() {
    let tap = Tap::new(TapCapacity::default());
    tap.set_enabled(true);
    let (mut e, mut link) =
        Engine::with_link(plan(&short_patch()).0, SEED, LinkCapacity::default());
    e.attach_tap(Arc::clone(&tap));
    let quiet = until_quiet(&mut e, &mut link, &tap);
    let mut written = [0.0; 1];
    let scope_before = tap.scope(&mut written);

    // The editor closes; a structural edit swaps in a plan with a routed parameter while nobody watches.
    tap.set_enabled(false);
    let mut edited = short_patch();
    route(&mut edited, "macro1", "osc1.level", 30.0);
    let epoch = link.send_plan(plan(&edited).0).unwrap();
    for _ in 0..8 {
        silent_block(&mut e, &mut link);
    }
    assert_eq!(e.epoch(), epoch, "the plan swapped in");
    assert_eq!(tap.generation(), quiet, "disabled: nothing published");

    // The editor opens in silence: the first block publishes the new epoch and its order, once.
    tap.set_enabled(true);
    silent_block(&mut e, &mut link);
    assert_eq!(
        tap.generation(),
        quiet + 1,
        "one publish for the changed frame"
    );
    let mut frame = tap.frame();
    tap.read(&mut frame);
    assert_eq!((frame.epoch, frame.params_len), (epoch, 1));
    assert_eq!(frame.voices, 0);
    for _ in 0..64 {
        silent_block(&mut e, &mut link);
    }
    assert_eq!(tap.generation(), quiet + 1, "then quiet again");
    assert_eq!(
        tap.scope(&mut written),
        scope_before,
        "a quiet publish leaves the silent scope ring alone"
    );
}

#[test]
fn a_global_modulator_keeps_publishing_in_silence() {
    let tap = Tap::new(TapCapacity::default());
    tap.set_enabled(true);
    let mut p = short_patch();
    let mut lfo = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo.values[enth_patch::catalogue::LfoParam::Scope.index()] =
        enth_patch::catalogue::LfoScope::Global.index() as f32;
    lfo.values[enth_patch::catalogue::LfoParam::Rate.index()] = 5.0;
    p.modulators.push(lfo);
    let (mut e, mut link) = Engine::with_link(plan(&p).0, SEED, LinkCapacity::default());
    e.attach_tap(Arc::clone(&tap));
    // Play a note and let the scope fill with silence: the LFO never stops, so neither does the tap.
    let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
    assert_no_alloc(|| {
        e.process(
            &mut l,
            &mut r,
            &[Event {
                offset: 0,
                kind: on(60, 1),
            }],
        );
    });
    assert_no_alloc(|| {
        e.process(
            &mut l,
            &mut r,
            &[Event {
                offset: 0,
                kind: off(60, 1),
            }],
        );
    });
    for _ in 0..200 {
        silent_block(&mut e, &mut link);
    }
    assert_eq!(e.active_voices().len(), 0);
    let mut written = [0.0; 1];
    let scope = tap.scope(&mut written);
    let mut frame = tap.frame();
    let mut outputs = Vec::new();
    let g0 = tap.generation();
    for _ in 0..50 {
        silent_block(&mut e, &mut link);
        tap.read(&mut frame);
        // The global LFO is the second modulator (voice modulators first: env1).
        outputs.push(frame.modulators[1]);
    }
    assert_eq!(
        tap.generation(),
        g0 + 50,
        "every block publishes the moving LFO"
    );
    outputs.dedup();
    assert_eq!(outputs.len(), 50, "and each publish carries a new output");
    assert_eq!(
        tap.scope(&mut written),
        scope,
        "the silent scope is not rewritten"
    );
}

#[test]
fn a_macro_or_a_value_moved_in_silence_publishes_until_it_settles() {
    let tap = Tap::new(TapCapacity::default());
    tap.set_enabled(true);
    let mut p = short_patch();
    route(&mut p, "velocity", "osc1.level", 20.0);
    let (pl, map) = plan(&p);
    let level = map.get(&"osc1.level".parse().unwrap()).unwrap();
    let (mut e, mut link) = Engine::with_link(pl, SEED, LinkCapacity::default());
    e.attach_tap(Arc::clone(&tap));
    let quiet = until_quiet(&mut e, &mut link, &tap);

    // A macro the host moves in silence: published while its 10 ms smoothing runs, then quiet on the settled value.
    link.send_macro(0, 0.8).unwrap();
    let mut frame = tap.frame();
    for _ in 0..64 {
        silent_block(&mut e, &mut link);
    }
    let after_macro = tap.generation();
    assert!(after_macro > quiet, "the macro's ramp was published");
    tap.read(&mut frame);
    assert!((frame.macros[0] - 0.8).abs() < 1e-6, "{}", frame.macros[0]);
    for _ in 0..64 {
        silent_block(&mut e, &mut link);
    }
    assert_eq!(tap.generation(), after_macro, "settled: quiet again");

    // A routed value edited in silence (no voice: its base is what the knob's ring shows).
    link.send_param(e.epoch(), level, 50.0).unwrap();
    silent_block(&mut e, &mut link);
    assert!(tap.generation() > after_macro);
    tap.read(&mut frame);
    assert_eq!(frame.params[0], 50.0);
    for _ in 0..64 {
        silent_block(&mut e, &mut link);
    }
    let settled = tap.generation();
    silent_block(&mut e, &mut link);
    assert_eq!(tap.generation(), settled, "quiet once nothing moves");
}
