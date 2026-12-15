//! Instruction counts for the hidden `modal` voice effect (lane RES, 2026-12-15), via gungraun (callgrind), set up like
//! `benches/partials.rs` so the numbers compare: the engine skeleton, the default `adsr` and `osc1` (the saw, which
//! drives the bank) are in every number, and `skeleton_16v` (that alone) is here to subtract.
//!
//! - `plain_*`: the default `modal2` (16 modes, struck for 1 ms at each note's start; the bank runs on after it).
//! - `open_16v`: the same with `strike` at the top (the bank takes the whole saw): the window costs nothing either way.
//! - `vibrato_16v`: a voice LFO on `semi` (5 Hz, ±24 st): the pitch moves every segment, so every segment recomputes
//!   the 16 poles (`sin`, `cos`). `damping_16v` is the same LFO on `damping`, which also recomputes each mode's
//!   radius (`exp`) and Rings' laws: the dearest a modulated bank gets.
//! - `comb_16v`, `partials_16v`: the default `comb2` and `partials2` in the same run, for the comparison.
//!
//! Needs valgrind and a `gungraun-runner` of the same version as the gungraun crate.
#![allow(missing_docs, reason = "benchmark harness")]

#[path = "common/mod.rs"]
mod common;

use enth_patch::catalogue::{LfoParam, ModalParam};
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Route};
use gungraun::{library_benchmark, library_benchmark_group, main};

fn plain(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::Modal), voices, 1.0)
}

fn skeleton(voices: usize) -> common::Prepared {
    common::prepare(&common::base_patch(), voices, 1.0)
}

fn open(voices: usize) -> common::Prepared {
    let mut p = common::patch_with(ModuleKind::Modal);
    p.voice_fx[0].values[ModalParam::Strike.index()] = 10_000.0;
    p.voice_fx[0].values[ModalParam::Gain.index()] = -80.0;
    common::prepare(&p, voices, 1.0)
}

fn vibrato(voices: usize) -> common::Prepared {
    lfo_on("modal2.semi", voices)
}

fn damping(voices: usize) -> common::Prepared {
    lfo_on("modal2.damping", voices)
}

fn lfo_on(dst: &str, voices: usize) -> common::Prepared {
    let mut p = common::patch_with(ModuleKind::Modal);
    let mut lfo = ModuleInstance::new(ModuleId::new("lfo1").expect("an id"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 5.0;
    p.modulators.push(lfo);
    p.routes.push(Route {
        src: "lfo1".parse().expect("route source"),
        dst: dst.parse().expect("route destination"),
        depth: 50.0,
    });
    common::prepare(&p, voices, 1.0)
}

fn comb(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::Comb), voices, 1.0)
}

fn partials(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::Partials), voices, 1.0)
}

// Budgets: measured on x86_64 Linux with the pinned toolchain (2026-12-15, 1 s at 48 kHz), plus 10 %, rounded up to
// 1,000. Over skeleton_16v that is 118.5 instructions per sample and voice for the default bank (struck or held: the
// window costs nothing), 184.2 with the LFO on `damping` and 202.0 with it on `semi` (the 16 poles' `sin` and `cos`
// every segment, the LFO's own 8 or so included), against 54.0 for a `comb` and 81.2 for a `partials` bank in the
// same run. docs/dsp/modal.md has the table.
#[library_benchmark]
#[bench::skeleton_16v(args = (16,), setup = skeleton, config = common::budget(BUDGET_SKELETON_16V))]
#[bench::plain_1v(args = (1,), setup = plain, config = common::budget(BUDGET_PLAIN_1V))]
#[bench::plain_16v(args = (16,), setup = plain, config = common::budget(BUDGET_PLAIN_16V))]
#[bench::open_16v(args = (16,), setup = open, config = common::budget(BUDGET_OPEN_16V))]
#[bench::vibrato_16v(args = (16,), setup = vibrato, config = common::budget(BUDGET_VIBRATO_16V))]
#[bench::damping_16v(args = (16,), setup = damping, config = common::budget(BUDGET_DAMPING_16V))]
#[bench::comb_16v(args = (16,), setup = comb, config = common::budget(BUDGET_COMB_16V))]
#[bench::partials_16v(args = (16,), setup = partials, config = common::budget(BUDGET_PARTIALS_16V))]
fn render(p: common::Prepared) -> f32 {
    common::render(p)
}

// Measured 2026-12-15: 37,518,843 (skeleton_16v), 11,306,942 (plain_1v), 128,505,870 (plain_16v), 128,531,390
// (open_16v), 192,644,078 (vibrato_16v), 178,983,291 (damping_16v), 79,027,349 (comb_16v), 99,905,083 (partials_16v).
const BUDGET_SKELETON_16V: u64 = 41_271_000;
const BUDGET_PLAIN_1V: u64 = 12_438_000;
const BUDGET_PLAIN_16V: u64 = 141_357_000;
const BUDGET_OPEN_16V: u64 = 141_385_000;
const BUDGET_VIBRATO_16V: u64 = 211_909_000;
const BUDGET_DAMPING_16V: u64 = 196_882_000;
const BUDGET_COMB_16V: u64 = 86_931_000;
const BUDGET_PARTIALS_16V: u64 = 109_896_000;

library_benchmark_group!(name = modal, benchmarks = [render]);
main!(library_benchmark_groups = modal);
