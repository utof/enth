//! S2a's kinds (lane S0d, freeze F0m; reserved and hidden until INT-S2a listed them) through the plan compiler and
//! the segment loop: each compiles in its
//! section beside `Patch::init()` and renders finite samples without allocating in `process`, so the dispatch arms
//! the module lanes inherit are exercised end to end (the registry test in `modules/mod.rs` covers the roles, and
//! `tests/swap.rs` the state carry, for every kind). This holds whatever a lane puts in its stub.
#![cfg(debug_assertions)]

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use common::{SEED, engine, events, id, note};
use enth_engine::{Event, SEG};
use enth_patch::{ModuleInstance, ModuleKind, Patch};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn every_reserved_kind_compiles_and_renders_without_allocating() {
    // S2a's kinds, and the hidden kinds after them (lane SPC's `spectrum`, lane GLO's `glottis`, lane PAD's `pad`…).
    let after_s2a = ModuleKind::ALL
        .iter()
        .copied()
        .skip(7 + ModuleKind::S2A.len());
    for kind in ModuleKind::S2A.into_iter().chain(after_s2a) {
        let mut p = Patch::init();
        let m = ModuleInstance::new(id(&format!("{}1", kind.spec().id_prefix)), kind);
        p.section_mut(kind.section()).push(m);
        let mut e = engine(&p, SEED);
        let ev = events(&[note(60, 0, 4_000), note(67, 1_000, 6_000)]);
        let frames = 8_192;
        let (mut left, mut right) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        let mut chunk: Vec<Event> = Vec::with_capacity(ev.len());
        for (b, (l, r)) in left
            .chunks_mut(SEG * 4)
            .zip(right.chunks_mut(SEG * 4))
            .enumerate()
        {
            let start = (b * SEG * 4) as u64;
            chunk.clear();
            chunk.extend(
                ev.iter()
                    .filter(|(f, _)| (start..start + l.len() as u64).contains(f))
                    .map(|&(f, kind)| Event {
                        offset: (f - start) as u32,
                        kind,
                    }),
            );
            assert_no_alloc(|| e.process(l, r, &chunk));
        }
        assert!(
            left.iter().chain(&right).all(|x| x.is_finite()),
            "{kind}: finite"
        );
    }
}
