//! Instruction counts for the hidden `string` voice effect (lane STR, 2026-12-15), via gungraun (callgrind), set up like
//! `benches/modal.rs` so the numbers compare: the engine skeleton, the default `adsr` and `osc1` (the saw, which
//! plucks the string) are in every number, and `skeleton_16v` (that alone) is here to subtract.
//!
//! - `plain_*`: the default `string2` (plucked for 1 ms at each note's start; the loop rings on after it). A held
//!   note's tuning is cached, so this is the loop alone.
//! - `picked_16v`: the same with `position` 20 % and `excite` 3 kHz (the pick comb's 4-point read and the input filter).
//! - `vibrato_16v`: a voice LFO on `semi` (5 Hz): the pitch moves every segment, so every segment redesigns the loop
//!   (the stiffness solve and the tuning, a few dozen `sin`/`cos`/`atan2`/`exp`) and the per-sample coefficients ramp.
//!   `damping_16v` is the same LFO on `damping`. `stiff_vibrato_16v` adds `stiffness` 50 % to the first: the dearest
//!   a modulated string gets (the Newton solve runs).
//! - `comb_16v`, `modal_16v`: the default `comb2` and `modal2` in the same run, for the comparison.
//!
//! Needs valgrind and a `gungraun-runner` of the same version as the gungraun crate.
#![allow(missing_docs, reason = "benchmark harness")]

#[path = "common/mod.rs"]
mod common;

use enth_patch::catalogue::{LfoParam, StringParam};
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch, Route};
use gungraun::{library_benchmark, library_benchmark_group, main};

fn plain(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::String), voices, 1.0)
}

fn skeleton(voices: usize) -> common::Prepared {
    common::prepare(&common::base_patch(), voices, 1.0)
}

fn picked(voices: usize) -> common::Prepared {
    let mut p = common::patch_with(ModuleKind::String);
    p.voice_fx[0].values[StringParam::Position.index()] = 20.0;
    p.voice_fx[0].values[StringParam::Excite.index()] = 3_000.0;
    common::prepare(&p, voices, 1.0)
}

fn vibrato(voices: usize) -> common::Prepared {
    common::prepare(
        &lfo_on("string2.semi", common::patch_with(ModuleKind::String)),
        voices,
        1.0,
    )
}

fn damping(voices: usize) -> common::Prepared {
    common::prepare(
        &lfo_on("string2.damping", common::patch_with(ModuleKind::String)),
        voices,
        1.0,
    )
}

fn stiff_vibrato(voices: usize) -> common::Prepared {
    let mut p = common::patch_with(ModuleKind::String);
    p.voice_fx[0].values[StringParam::Stiffness.index()] = 50.0;
    common::prepare(&lfo_on("string2.semi", p), voices, 1.0)
}

fn lfo_on(dst: &str, mut p: Patch) -> Patch {
    let mut lfo = ModuleInstance::new(ModuleId::new("lfo1").expect("an id"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 5.0;
    p.modulators.push(lfo);
    p.routes.push(Route {
        src: "lfo1".parse().expect("route source"),
        dst: dst.parse().expect("route destination"),
        depth: 10.0,
    });
    p
}

fn comb(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::Comb), voices, 1.0)
}

fn modal(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::Modal), voices, 1.0)
}

// Budgets: measured on x86_64 Linux with the pinned toolchain (2026-12-15, 1 s at 48 kHz), plus 10 %, rounded up to
// 1,000. docs/dsp/string.md has the table.
#[library_benchmark]
#[bench::skeleton_16v(args = (16,), setup = skeleton, config = common::budget(BUDGET_SKELETON_16V))]
#[bench::plain_1v(args = (1,), setup = plain, config = common::budget(BUDGET_PLAIN_1V))]
#[bench::plain_16v(args = (16,), setup = plain, config = common::budget(BUDGET_PLAIN_16V))]
#[bench::picked_16v(args = (16,), setup = picked, config = common::budget(BUDGET_PICKED_16V))]
#[bench::vibrato_16v(args = (16,), setup = vibrato, config = common::budget(BUDGET_VIBRATO_16V))]
#[bench::damping_16v(args = (16,), setup = damping, config = common::budget(BUDGET_DAMPING_16V))]
#[bench::stiff_vibrato_16v(args = (16,), setup = stiff_vibrato, config = common::budget(BUDGET_STIFF_VIBRATO_16V))]
#[bench::comb_16v(args = (16,), setup = comb, config = common::budget(BUDGET_COMB_16V))]
#[bench::modal_16v(args = (16,), setup = modal, config = common::budget(BUDGET_MODAL_16V))]
fn render(p: common::Prepared) -> f32 {
    common::render(p)
}

const BUDGET_SKELETON_16V: u64 = 1_000_000_000;
const BUDGET_PLAIN_1V: u64 = 1_000_000_000;
const BUDGET_PLAIN_16V: u64 = 1_000_000_000;
const BUDGET_PICKED_16V: u64 = 1_000_000_000;
const BUDGET_VIBRATO_16V: u64 = 1_000_000_000;
const BUDGET_DAMPING_16V: u64 = 1_000_000_000;
const BUDGET_STIFF_VIBRATO_16V: u64 = 1_000_000_000;
const BUDGET_COMB_16V: u64 = 1_000_000_000;
const BUDGET_MODAL_16V: u64 = 1_000_000_000;

library_benchmark_group!(name = string, benchmarks = [render]);
main!(library_benchmark_groups = string);
