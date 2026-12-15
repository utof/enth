//! Instruction counts for the hidden `partials` module (lane SNP, 2026-12-15), via gungraun (callgrind), set up like
//! `benches/spectrum.rs` so the numbers compare: the engine skeleton, the default `adsr` and `osc1` are in every
//! number, and `skeleton_16v` (that alone) is here to subtract.
//!
//! - `plain_*`: the default `partials2` (16 held partials at a saw's levels).
//! - `glass_16v`: five partials at the wine glass's ratios with their own decays (the other eleven off): the bank
//!   costs the same whatever its levels, since all 16 run.
//! - `vibrato_16v`: the default bank under a voice LFO on `fine` (5 Hz, ±50 ct): the pitch moves every segment, so
//!   every segment recomputes the 16 rotations (`sinf`, `cosf`). `tremolo_16v` is the same LFO on `level`, which
//!   moves no rotation: the difference is what a moving pitch costs.
//! - `spectrum_16v`, `wt_16v`: the default `spectrum2` and `wt2` in the same run, for the comparison.
//!
//! Needs valgrind and a `gungraun-runner` of the same version as the gungraun crate.
#![allow(missing_docs, reason = "benchmark harness")]

#[path = "common/mod.rs"]
mod common;

use enth_patch::catalogue::{LfoParam, PartialField, partial_param};
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Route};
use gungraun::{library_benchmark, library_benchmark_group, main};

fn plain(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::Partials), voices, 1.0)
}

fn skeleton(voices: usize) -> common::Prepared {
    common::prepare(&common::base_patch(), voices, 1.0)
}

fn glass(voices: usize) -> common::Prepared {
    let mut p = common::patch_with(ModuleKind::Partials);
    let v = &mut p.generators[1].values;
    let modes = [
        (1.0, 0.0, 6_000.0),
        (2.32, -4.0, 3_500.0),
        (4.25, -9.0, 2_000.0),
        (6.63, -14.0, 1_200.0),
        (9.38, -20.0, 800.0),
    ];
    for k in 1..=16 {
        let (r, l, d) = modes
            .get(k - 1)
            .copied()
            .unwrap_or((k as f32, -60.0, 60_000.0));
        v[partial_param(PartialField::Ratio, k).expect("k").index()] = r;
        v[partial_param(PartialField::Level, k).expect("k").index()] = l;
        v[partial_param(PartialField::Decay, k).expect("k").index()] = d;
    }
    common::prepare(&p, voices, 1.0)
}

fn vibrato(voices: usize) -> common::Prepared {
    lfo_on("partials2.fine", voices)
}

fn tremolo(voices: usize) -> common::Prepared {
    lfo_on("partials2.level", voices)
}

fn lfo_on(dst: &str, voices: usize) -> common::Prepared {
    let mut p = common::patch_with(ModuleKind::Partials);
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

fn spectrum(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::Spectrum), voices, 1.0)
}

fn wt(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::Wt), voices, 1.0)
}

// Budgets: measured on x86_64 Linux with the pinned toolchain (2026-12-15, 1 s at 48 kHz), plus 10 %, rounded up to
// 1,000. Over skeleton_16v that is 81.2 instructions per sample and voice for a still bank of 16 partials (any
// levels: glass_16v is the same), 96.1 for a still `spectrum` and 97.9 for a still `wt`; 89.4 with the LFO on
// `level` and 134.9 with it on `fine`, so a pitch that moves every segment costs 45.6 more (16 `sinf` and `cosf`
// pairs per segment). docs/dsp/partials.md has the table.
#[library_benchmark]
#[bench::skeleton_16v(args = (16,), setup = skeleton, config = common::budget(BUDGET_SKELETON_16V))]
#[bench::plain_1v(args = (1,), setup = plain, config = common::budget(BUDGET_PLAIN_1V))]
#[bench::plain_16v(args = (16,), setup = plain, config = common::budget(BUDGET_PLAIN_16V))]
#[bench::glass_16v(args = (16,), setup = glass, config = common::budget(BUDGET_GLASS_16V))]
#[bench::vibrato_16v(args = (16,), setup = vibrato, config = common::budget(BUDGET_VIBRATO_16V))]
#[bench::tremolo_16v(args = (16,), setup = tremolo, config = common::budget(BUDGET_TREMOLO_16V))]
#[bench::spectrum_16v(args = (16,), setup = spectrum, config = common::budget(BUDGET_SPECTRUM_16V))]
#[bench::wt_16v(args = (16,), setup = wt, config = common::budget(BUDGET_WT_16V))]
fn render(p: common::Prepared) -> f32 {
    common::render(p)
}

// Measured 2026-12-15: 37,403,344 (skeleton_16v), 9,461,133 (plain_1v), 99,789,581 (plain_16v), 99,789,484
// (glass_16v), 141,019,361 (vibrato_16v), 106,044,059 (tremolo_16v), 111,195,080 (spectrum_16v), 112,566,469 (wt_16v).
const BUDGET_SKELETON_16V: u64 = 41_144_000;
const BUDGET_PLAIN_1V: u64 = 10_408_000;
const BUDGET_PLAIN_16V: u64 = 109_769_000;
const BUDGET_GLASS_16V: u64 = 109_769_000;
const BUDGET_VIBRATO_16V: u64 = 155_122_000;
const BUDGET_TREMOLO_16V: u64 = 116_649_000;
const BUDGET_SPECTRUM_16V: u64 = 122_315_000;
const BUDGET_WT_16V: u64 = 123_824_000;

library_benchmark_group!(name = partials, benchmarks = [render]);
main!(library_benchmark_groups = partials);
