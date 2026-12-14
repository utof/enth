//! Instruction counts for the hidden `spectrum` module (lane SPC, 2026-12-14), via gungraun (callgrind), set up like
//! `benches/wt.rs` so the two compare: the engine skeleton, the default `adsr` and `osc1` are in every number, and
//! the compiled table is built at plan compile, in the setup, outside the measured function (docs/dsp/spectrum.md
//! records the table's build time apart).
//!
//! - `plain_*`: the default `spectrum2` (A a 24-harmonic saw, B a square), morph still at 0: the table read alone.
//! - `morph_16v`: the morph moved by a voice LFO (1 Hz, full depth from 50 %), so every segment reads two frames and
//!   the route is evaluated: the case an automated morph costs.
//! - `wt_position_16v`: `wt`'s `basic` table with the same LFO on `position`, the like-for-like `wt` number for
//!   `morph_16v` (`benches/wt.rs` has no moving-position case).
//! - `choir_before_16v` and `choir_after_16v`: the comparison kit's choir case (harmonic 3 falls as harmonic 4 rises;
//!   docs/dsp/spectrum.md): four sine `osc`s, one per harmonic, with two one-shot MSEGs on `osc3.level` and
//!   `osc4.level`, against one `spectrum` with one MSEG on `morph`. Both replace `osc1`'s saw, so the skeleton's
//!   oscillator is not in these two.
//!
//! Needs valgrind and a `gungraun-runner` of the same version as the gungraun crate.
#![allow(missing_docs, reason = "benchmark harness")]

#[path = "common/mod.rs"]
mod common;

use enth_patch::catalogue::{
    MSEG_POINT_BASE, MsegMode, MsegParam, OscParam, PhaseMode, SpectrumParam, Wave, WtParam,
    WtTable, spectrum_level_param,
};
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch, Route};
use gungraun::{library_benchmark, library_benchmark_group, main};

fn plain(voices: usize) -> common::Prepared {
    common::prepare(&common::patch_with(ModuleKind::Spectrum), voices, 1.0)
}

fn morph_patch() -> Patch {
    let mut p = common::patch_with(ModuleKind::Spectrum);
    p.generators[1].values[SpectrumParam::Morph.index()] = 50.0;
    p.modulators.push(module("lfo1", ModuleKind::Lfo));
    p.routes.push(route("lfo1", "spectrum2.morph", 100.0));
    p
}

fn morph(voices: usize) -> common::Prepared {
    common::prepare(&morph_patch(), voices, 1.0)
}

fn wt_position(voices: usize) -> common::Prepared {
    let mut p = common::patch_with(ModuleKind::Wt);
    p.generators[1].values[WtParam::Table.index()] = WtTable::Basic.index() as f32;
    p.generators[1].values[WtParam::Position.index()] = 50.0;
    p.modulators.push(module("lfo1", ModuleKind::Lfo));
    p.routes.push(route("lfo1", "wt2.position", 100.0));
    common::prepare(&p, voices, 1.0)
}

fn module(name: &str, kind: ModuleKind) -> ModuleInstance {
    ModuleInstance::new(ModuleId::new(name).expect("an id"), kind)
}

fn route(src: &str, dst: &str, depth: f32) -> Route {
    Route {
        src: src.parse().expect("route source"),
        dst: dst.parse().expect("route destination"),
        depth,
    }
}

/// A one-shot MSEG ramp 0 -> 100 % over 3 s.
fn ramp(name: &str) -> ModuleInstance {
    let mut m = module(name, ModuleKind::Mseg);
    let v = &mut m.values;
    v[MsegParam::Mode.index()] = MsegMode::OneShot.index() as f32;
    v[MsegParam::Sync.index()] = 0.0;
    v[MsegParam::Length.index()] = 3_000.0;
    v[MsegParam::Points.index()] = 2.0;
    for (n, (time, level)) in [(0.0, 0.0), (100.0, 100.0)].into_iter().enumerate() {
        v[MSEG_POINT_BASE + 3 * n] = time;
        v[MSEG_POINT_BASE + 3 * n + 1] = level;
    }
    m
}

fn choir_before(voices: usize) -> common::Prepared {
    let mut p = common::base_patch();
    p.generators.clear();
    for (i, (semi, fine, level)) in [
        (0.0, 0.0, 50.0),
        (12.0, 0.0, 25.0),
        (19.0, 1.955, 50.0),
        (24.0, 0.0, 0.0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut m = module(&format!("osc{}", i + 1), ModuleKind::Osc);
        m.values[OscParam::Wave.index()] = Wave::Sine.index() as f32;
        m.values[OscParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
        m.values[OscParam::Semi.index()] = semi;
        m.values[OscParam::Fine.index()] = fine;
        m.values[OscParam::Level.index()] = level;
        p.generators.push(m);
    }
    p.modulators.push(ramp("mseg1"));
    p.modulators.push(ramp("mseg2"));
    p.routes.push(route("mseg1", "osc3.level", -50.0));
    p.routes.push(route("mseg2", "osc4.level", 50.0));
    common::prepare(&p, voices, 1.0)
}

fn choir_after(voices: usize) -> common::Prepared {
    let mut p = common::base_patch();
    p.generators.clear();
    let mut m = module("spectrum1", ModuleKind::Spectrum);
    m.values[SpectrumParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    for k in 1..=24 {
        let (a, b) = match k {
            1 => (0.0, 0.0),
            2 => (-6.0, -6.0),
            3 => (0.0, -60.0),
            4 => (-60.0, 0.0),
            _ => (-60.0, -60.0),
        };
        m.values[spectrum_level_param(false, k).expect("a level").index()] = a;
        m.values[spectrum_level_param(true, k).expect("a level").index()] = b;
    }
    p.generators.push(m);
    p.modulators.push(ramp("mseg1"));
    p.routes.push(route("mseg1", "spectrum1.morph", 100.0));
    common::prepare(&p, voices, 1.0)
}

// Budgets: measured on x86_64 Linux with the pinned toolchain (2026-12-14, 1 s at 48 kHz), plus 10 %, rounded up to
// 1,000. Measured: 8,557,474 (plain_1v), 111,195,074 (plain_16v), 152,249,443 (morph_16v), 153,620,827
// (wt_position_16v), 191,110,342 (choir_before_16v) and 196,902,503 (choir_after_16v); the same day `wt`'s plain_1v
// and plain_16v were 8,743,373 and 112,566,468 and the `engine` bench's saw_16v 37,403,344. Over the engine bench that
// is 96.1 instructions per sample and voice for a still `spectrum` (`wt`: 97.9) and 149.5 with the LFO on `morph`
// (`wt` with it on `position`: 151.3): the same voice. A morph between frames reads two frames per sample: the
// choir's MSEG keeps it between frames all the time (+147 per sample and voice over a still morph, measured with
// probes not kept here), where the LFO from 50 % pins it at an end for two thirds of each cycle (+76). Four sine `osc`s
// and two MSEGs (choir_before) cost 248.8 per sample and voice in all, one `spectrum` and one MSEG (choir_after)
// 256.4. docs/dsp/spectrum.md has the table.
#[library_benchmark]
#[bench::plain_1v(args = (1,), setup = plain, config = common::budget(9_414_000))]
#[bench::plain_16v(args = (16,), setup = plain, config = common::budget(122_315_000))]
#[bench::morph_16v(args = (16,), setup = morph, config = common::budget(167_475_000))]
#[bench::wt_position_16v(args = (16,), setup = wt_position, config = common::budget(168_983_000))]
#[bench::choir_before_16v(args = (16,), setup = choir_before, config = common::budget(210_222_000))]
#[bench::choir_after_16v(args = (16,), setup = choir_after, config = common::budget(216_593_000))]
fn render(p: common::Prepared) -> f32 {
    common::render(p)
}

library_benchmark_group!(name = spectrum, benchmarks = [render]);
main!(library_benchmark_groups = spectrum);
