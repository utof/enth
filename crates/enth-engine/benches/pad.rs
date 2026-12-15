//! Instruction counts for the hidden `pad` module (lane PAD, 2026-12-15) against the unison it replaces, via gungraun
//! (callgrind): a 4-note chord (C2, F2, A#2, D#3; `common::prepare`), 1 s at 48 kHz, every case on
//! `skeleton_4v` (the base patch with its oscillator removed: the engine and the default envelope alone), so a
//! case's own cost is its count minus the skeleton's.
//!
//! - `pad_4v`: the default `pad` (saw and square profiles, morph 0, spread 50 %: one table, `L` and `H` read).
//! - `pad_mono_4v`: spread 0 (`H` not read). `pad_morph_4v`: morph 30 % (three tables read). `pad_lfo_4v`: a voice
//!   LFO on morph (the weights per sample).
//! - The unison it replaces: `spectrum_4v` (one `spectrum`, mono: the "before 1" of `content/pad/`),
//!   `spectrum_x4_4v` (four detuned copies of it: "before 2"), `wt_4v` and `wt_unison7_4v` (`wt` with 7 unison
//!   copies, the stereo path on).
//!
//! The setup compiles the plan, which builds the tables (not counted). Needs valgrind and a `gungraun-runner` of the
//! same version as the gungraun crate.
#![allow(missing_docs, reason = "benchmark harness")]

#[path = "common/mod.rs"]
mod common;

use enth_patch::catalogue::{LfoParam, PadParam, SpectrumParam, WtParam};
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch, Route};
use gungraun::{library_benchmark, library_benchmark_group, main};

const VOICES: usize = 4;

/// The base patch without its oscillator.
fn skeleton_patch() -> Patch {
    let mut p = common::base_patch();
    p.generators.clear();
    p
}

fn with(kind: ModuleKind, n: usize, edit: impl Fn(usize, &mut ModuleInstance)) -> Patch {
    let mut p = skeleton_patch();
    for i in 0..n {
        let id = ModuleId::new(&format!("{}{}", kind.spec().id_prefix, i + 1)).expect("an id");
        let mut m = ModuleInstance::new(id, kind);
        edit(i, &mut m);
        p.generators.push(m);
    }
    p
}

fn skeleton(voices: usize) -> common::Prepared {
    common::prepare(&skeleton_patch(), voices, 1.0)
}

fn pad(voices: usize) -> common::Prepared {
    common::prepare(&with(ModuleKind::Pad, 1, |_, _| {}), voices, 1.0)
}

fn pad_mono(voices: usize) -> common::Prepared {
    let p = with(ModuleKind::Pad, 1, |_, m| {
        m.values[PadParam::Spread.index()] = 0.0;
    });
    common::prepare(&p, voices, 1.0)
}

fn pad_morph(voices: usize) -> common::Prepared {
    let p = with(ModuleKind::Pad, 1, |_, m| {
        m.values[PadParam::Morph.index()] = 30.0;
    });
    common::prepare(&p, voices, 1.0)
}

fn pad_lfo(voices: usize) -> common::Prepared {
    let mut p = with(ModuleKind::Pad, 1, |_, m| {
        m.values[PadParam::Morph.index()] = 30.0;
    });
    let mut lfo = ModuleInstance::new(ModuleId::new("lfo1").expect("an id"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 0.5;
    p.modulators.push(lfo);
    p.routes.push(Route {
        src: "lfo1".parse().expect("route source"),
        dst: "pad1.morph".parse().expect("route destination"),
        depth: 30.0,
    });
    common::prepare(&p, voices, 1.0)
}

fn spectrum(voices: usize) -> common::Prepared {
    common::prepare(&with(ModuleKind::Spectrum, 1, |_, _| {}), voices, 1.0)
}

fn spectrum_x4(voices: usize) -> common::Prepared {
    let p = with(ModuleKind::Spectrum, 4, |i, m| {
        m.values[SpectrumParam::Fine.index()] = [-15.0, -5.0, 5.0, 15.0][i];
        m.values[SpectrumParam::Level.index()] = 50.0;
    });
    common::prepare(&p, voices, 1.0)
}

fn wt(voices: usize) -> common::Prepared {
    common::prepare(&with(ModuleKind::Wt, 1, |_, _| {}), voices, 1.0)
}

fn wt_unison7(voices: usize) -> common::Prepared {
    let p = with(ModuleKind::Wt, 1, |_, m| {
        m.values[WtParam::Unison.index()] = 7.0;
        m.values[WtParam::Spread.index()] = 100.0;
    });
    common::prepare(&p, voices, 1.0)
}

// Budgets: measured on x86_64 Linux with the pinned toolchain (2026-12-15, 1 s at 48 kHz), plus 10 %, rounded up to
// 1,000. docs/dsp/pad.md, "Cost", has the table.
#[library_benchmark]
#[bench::skeleton_4v(args = (VOICES,), setup = skeleton, config = common::budget(BUDGET_SKELETON_4V))]
#[bench::pad_4v(args = (VOICES,), setup = pad, config = common::budget(BUDGET_PAD_4V))]
#[bench::pad_mono_4v(args = (VOICES,), setup = pad_mono, config = common::budget(BUDGET_PAD_MONO_4V))]
#[bench::pad_morph_4v(args = (VOICES,), setup = pad_morph, config = common::budget(BUDGET_PAD_MORPH_4V))]
#[bench::pad_lfo_4v(args = (VOICES,), setup = pad_lfo, config = common::budget(BUDGET_PAD_LFO_4V))]
#[bench::spectrum_4v(args = (VOICES,), setup = spectrum, config = common::budget(BUDGET_SPECTRUM_4V))]
#[bench::spectrum_x4_4v(args = (VOICES,), setup = spectrum_x4, config = common::budget(BUDGET_SPECTRUM_X4_4V))]
#[bench::wt_4v(args = (VOICES,), setup = wt, config = common::budget(BUDGET_WT_4V))]
#[bench::wt_unison7_4v(args = (VOICES,), setup = wt_unison7, config = common::budget(BUDGET_WT_UNISON7_4V))]
fn render(p: common::Prepared) -> f32 {
    common::render(p)
}

const BUDGET_SKELETON_4V: u64 = 3_808_000; // 3,461,200
const BUDGET_PAD_4V: u64 = 40_422_000; // 36,746,607
const BUDGET_PAD_MONO_4V: u64 = 38_726_000; // 35,204,607
const BUDGET_PAD_MORPH_4V: u64 = 52_460_000; // 47,690,607
const BUDGET_PAD_LFO_4V: u64 = 54_976_000; // 49,977,648
const BUDGET_SPECTRUM_4V: u64 = 24_258_000; // 22,052,059
const BUDGET_SPECTRUM_X4_4V: u64 = 86_746_000; // 78,859,746
const BUDGET_WT_4V: u64 = 24_723_000; // 22,474,888
const BUDGET_WT_UNISON7_4V: u64 = 68_135_000; // 61,940,096

library_benchmark_group!(name = pad, benchmarks = [render]);
main!(library_benchmark_groups = pad);
