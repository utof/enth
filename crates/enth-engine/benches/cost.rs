//! The CPU budget table (lane SAF, 2026-12-14): one instruction count per module kind in a standard setting, and one
//! per reference patch, all at 16 voices, via gungraun (callgrind). `cargo xtask cost` runs this file and prints the
//! table of `docs/dsp/cost.md` (instructions per frame, and per voice-sample for the per-voice kinds); `--write`
//! puts it into the page.
//!
//! - **Standard setting:** [`common::base_patch`] (one saw, the default envelope at 100 % sustain, polyphony 16)
//!   plus one module of the kind with its catalogue defaults, in its section ([`common::patch_with`]), holding a
//!   16-note chord for 1 s at 48 kHz in 512-frame blocks. `base_16v` is the base patch alone: a kind's own cost is
//!   its count minus `base_16v`'s. A modulator is added unrouted (what it costs to run, not what it moves), and an
//!   `lfo` or `mseg` at its default `scope = voice`.
//! - **Reference patches (16 voices, the same chord):** `init_16v` is the factory Init (`content/presets/
//!   init.patch.json`, a plain subtractive voice: osc into the filter, two envelopes, two LFOs, its effects off) with
//!   `polyphony` 16; `g1_16v` the G1 reference (two oscillators and noise into a resonant filter, comp and reverb;
//!   `benches/common/g1.rs`); `heavy_16v` S2a's G2 growl (`wt` with 7-copy unison, `dist`, `ladder`, `formant`,
//!   `mseg`, `ott`, `chorus`, `delay`; `benches/common/g2.rs`) with 16 voices instead of its 4, and
//!   `heavy_safety_16v` the same with a `safety` stage at its defaults (what the stage costs on a loud patch).
//!
//! Every case has an absolute hard limit, the measured count plus 10 % rounded up to 1,000 (docs/benchmarks.md), so
//! `cargo xtask bench` (and CI's `budget` workflow) fails when a kind or a reference patch gets dearer. A new module
//! kind gets a line here: `cargo xtask cost` refuses to print the table while a catalogue kind has no case.
//!
//! Instruction counts are exact and independent of runner load; they under-report subnormal penalties and memory
//! stalls, so they are a budget, not a wall-clock time (docs/benchmarks.md).
#![allow(missing_docs, reason = "benchmark harness")]

#[path = "common/mod.rs"]
mod common;

#[path = "common/g1.rs"]
mod g1_patch;

#[path = "common/g2.rs"]
mod g2_patch;

use enth_patch::catalogue::VoiceParam;
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch};
use gungraun::{library_benchmark, library_benchmark_group, main};

/// Voices of every case.
const VOICES: usize = 16;
/// Seconds rendered per case.
const SECONDS: f32 = 1.0;

/// The factory Init preset, as the plugin's fresh instance plays it.
const INIT: &str = include_str!("../../../content/presets/init.patch.json");

fn with_polyphony(mut p: Patch) -> Patch {
    p.voice.values[VoiceParam::Polyphony.index()] = VOICES as f32;
    p
}

fn base() -> common::Prepared {
    common::prepare(&common::base_patch(), VOICES, SECONDS)
}

fn kind(kind: ModuleKind) -> common::Prepared {
    common::prepare(&common::patch_with(kind), VOICES, SECONDS)
}

fn init() -> common::Prepared {
    let p = enth_patch::file::load(INIT)
        .expect("the Init preset loads")
        .patch;
    common::prepare(&with_polyphony(p), VOICES, SECONDS)
}

fn g1() -> common::Prepared {
    common::prepare(&with_polyphony(g1_patch::g1_patch()), VOICES, SECONDS)
}

fn heavy_patch() -> Patch {
    g2_patch::G2 {
        voices: VOICES as u32,
        ..g2_patch::G2::default()
    }
    .patch()
}

fn heavy() -> common::Prepared {
    common::prepare(&heavy_patch(), VOICES, SECONDS)
}

/// The heavy patch with a `safety` stage at its defaults (the engine runs it last, after `master.level`).
fn heavy_safety() -> common::Prepared {
    let mut p = heavy_patch();
    p.fx.push(ModuleInstance::new(
        ModuleId::new("safety1").expect("valid id"),
        ModuleKind::Safety,
    ));
    common::prepare(&p, VOICES, SECONDS)
}

#[library_benchmark]
#[bench::base_16v(setup = base)]
#[bench::init_16v(setup = init)]
#[bench::g1_16v(setup = g1)]
#[bench::heavy_16v(setup = heavy)]
#[bench::heavy_safety_16v(setup = heavy_safety)]
fn reference(p: common::Prepared) -> f32 {
    common::render(p)
}

#[library_benchmark]
#[bench::osc(args = (ModuleKind::Osc,), setup = kind)]
#[bench::noise(args = (ModuleKind::Noise,), setup = kind)]
#[bench::svf(args = (ModuleKind::Svf,), setup = kind)]
#[bench::adsr(args = (ModuleKind::Adsr,), setup = kind)]
#[bench::lfo(args = (ModuleKind::Lfo,), setup = kind)]
#[bench::reverb(args = (ModuleKind::Reverb,), setup = kind)]
#[bench::comp(args = (ModuleKind::Comp,), setup = kind)]
#[bench::dist(args = (ModuleKind::Dist,), setup = kind)]
#[bench::wt(args = (ModuleKind::Wt,), setup = kind)]
#[bench::ott(args = (ModuleKind::Ott,), setup = kind)]
#[bench::comb(args = (ModuleKind::Comb,), setup = kind)]
#[bench::formant(args = (ModuleKind::Formant,), setup = kind)]
#[bench::mseg(args = (ModuleKind::Mseg,), setup = kind)]
#[bench::chorus(args = (ModuleKind::Chorus,), setup = kind)]
#[bench::phaser(args = (ModuleKind::Phaser,), setup = kind)]
#[bench::eq(args = (ModuleKind::Eq,), setup = kind)]
#[bench::delay(args = (ModuleKind::Delay,), setup = kind)]
#[bench::ladder(args = (ModuleKind::Ladder,), setup = kind)]
#[bench::vocal(args = (ModuleKind::Vocal,), setup = kind)]
#[bench::width(args = (ModuleKind::Width,), setup = kind)]
#[bench::reverb_send(args = (ModuleKind::ReverbSend,), setup = kind)]
#[bench::delay_send(args = (ModuleKind::DelaySend,), setup = kind)]
#[bench::spectrum(args = (ModuleKind::Spectrum,), setup = kind)]
#[bench::safety(args = (ModuleKind::Safety,), setup = kind)]
fn module_kind(p: common::Prepared) -> f32 {
    common::render(p)
}

library_benchmark_group!(name = cost, benchmarks = [reference, module_kind]);
main!(library_benchmark_groups = cost);
