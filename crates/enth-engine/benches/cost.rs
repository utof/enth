//! The CPU budget table (lane SAF, 2026-12-14): one instruction count per module kind in a standard setting, and one
//! per reference patch, all at 16 voices, via gungraun (callgrind). `cargo xtask cost` runs this file and prints the
//! table of `docs/dsp/cost.md` (instructions per frame, and per voice-sample for the per-voice kinds); `--write`
//! puts it into the page.
//!
//! - **Standard setting:** [`common::base_patch`] (one saw, the default envelope at 100 % sustain, polyphony 16)
//!   plus one module of the kind with its catalogue defaults, in its section ([`common::patch_with`]), holding a
//!   16-note chord for 1 s at 48 kHz in 512-frame blocks. `base_16v` is the base patch alone: a kind's own cost is
//!   its count minus `base_16v`'s. A modulator is added unrouted (what it costs to run, not what it moves), and an
//!   `lfo`, `mseg` or `lag` at its default `scope = voice`.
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

use std::sync::Arc;

use enth_patch::catalogue::VoiceParam;
use enth_patch::{Asset, ModuleId, ModuleInstance, ModuleKind, Op, Patch};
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

/// `p` with a synthesised 2 s noise at 44.1 kHz (a 32-bit LCG) put in and given to `module` (lane TEX's kinds play
/// nothing without an asset). The bank is built in the setup (at compile), outside the count.
fn with_noise(mut p: Patch, module: &str) -> Patch {
    let mut x: u32 = 1;
    let noise: Vec<i16> = (0..88_200)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((x >> 16) as u16 as i16) / 4
        })
        .collect();
    let a = Arc::new(Asset::from_pcm(44_100, noise).expect("a valid asset"));
    let id = ModuleId::new(module).expect("valid id");
    for op in [
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::clone(&a)),
        },
        Op::UseAsset {
            module: id,
            asset: Some(a.id()),
        },
    ] {
        enth_patch::apply(&mut p, op).expect("the module takes the asset");
    }
    p
}

/// `attack` (lane TEX): `attack2` at its defaults (key tracking off) reads the noise for the whole second at a step of
/// 0.919 frames, as a recorded layer plays.
fn attack(kind: ModuleKind) -> common::Prepared {
    common::prepare(
        &with_noise(common::patch_with(kind), "attack2"),
        VOICES,
        SECONDS,
    )
}

/// `grain` (lane TEX): `grain2` at its defaults (20 grains a second of 80 ms: 1.6 sounding on average) reads the
/// noise.
fn grain(kind: ModuleKind) -> common::Prepared {
    common::prepare(
        &with_noise(common::patch_with(kind), "grain2"),
        VOICES,
        SECONDS,
    )
}

/// `grain` at its ceiling: 100 grains a second of 500 ms, so all eight of a voice sound all the time (the rest are
/// skipped), with every spread wide. What a voice can cost at most.
fn grain_full(kind: ModuleKind) -> common::Prepared {
    use enth_patch::catalogue::GrainParam;
    let mut p = common::patch_with(kind);
    let m = p
        .generators
        .iter_mut()
        .find(|m| m.kind == ModuleKind::Grain)
        .expect("the grain module");
    for (k, v) in [
        (GrainParam::Density, 100.0),
        (GrainParam::Length, 500.0),
        (GrainParam::PositionSpread, 100.0),
        (GrainParam::PitchSpread, 12.0),
        (GrainParam::StereoSpread, 100.0),
    ] {
        m.values[k.index()] = v;
    }
    common::prepare(&with_noise(p, "grain2"), VOICES, SECONDS)
}

/// `harmonics` (lane MRF) with its `morph` moving: a voice LFO (its default 2 Hz, full depth from 50 %) on
/// `harmonics2.morph`, so every voice takes the morph law's 12 square roots every segment. What an automated morph
/// costs, beside the still `harmonics` case.
fn harmonics_morph(kind: ModuleKind) -> common::Prepared {
    use enth_patch::Route;
    use enth_patch::catalogue::HarmonicsParam;
    let mut p = common::patch_with(kind);
    let m = p
        .generators
        .iter_mut()
        .find(|m| m.kind == ModuleKind::Harmonics)
        .expect("the harmonics module");
    m.values[HarmonicsParam::Morph.index()] = 50.0;
    p.modulators.push(ModuleInstance::new(
        ModuleId::new("lfo1").expect("valid id"),
        ModuleKind::Lfo,
    ));
    p.routes.push(Route {
        src: "lfo1".parse().expect("route source"),
        dst: "harmonics2.morph".parse().expect("route destination"),
        depth: 100.0,
    });
    common::prepare(&p, VOICES, SECONDS)
}

// Budgets: measured 2026-12-15 on x86_64 Linux with the pinned toolchain (lane SAF's merge of main 90292ee2), plus
// 10 %, rounded up to 1,000 (`cargo xtask cost --save` keeps the counts; docs/dsp/cost.md has the table).
// `glottis`: lane GLO, 2026-12-15, on its merge of main c40de6dd.
// `pad`: lane PAD, 2026-12-15 (172,512,545; the stereo voice path a `pad` turns on is part of its own cost).
// `attack`, `grain`, `grain_full`: lane TEX, 2026-12-15, on its merge of main 11c2d095 (130,648,466, 251,704,463 and
// 1,008,896,430; each with the 2 s noise asset its setup gives it).
// `harmonics`, `harmonics_morph`: lane MRF, 2026-12-20, NOT MEASURED (no bench could run in the lane): provisional
// limits, `partials`' own for the still case (12 partials on `partials`' kernel against its 16) and that plus 20 M for
// the moving morph (an LFO, a route and 12 square roots per voice and segment). Replace both with the measured count
// plus 10 % (`cargo xtask cost`; the lane's VERIFY.md).
#[library_benchmark]
#[bench::base_16v(setup = base, config = common::budget(41_271_000))]
#[bench::init_16v(setup = init, config = common::budget(71_743_000))]
#[bench::g1_16v(setup = g1, config = common::budget(331_743_000))]
#[bench::heavy_16v(setup = heavy, config = common::budget(1_270_226_000))]
#[bench::heavy_safety_16v(setup = heavy_safety, config = common::budget(1_272_074_000))]
fn reference(p: common::Prepared) -> f32 {
    common::render(p)
}

#[library_benchmark]
#[bench::osc(args = (ModuleKind::Osc,), setup = kind, config = common::budget(71_279_000))]
#[bench::noise(args = (ModuleKind::Noise,), setup = kind, config = common::budget(59_873_000))]
#[bench::svf(args = (ModuleKind::Svf,), setup = kind, config = common::budget(63_331_000))]
#[bench::adsr(args = (ModuleKind::Adsr,), setup = kind, config = common::budget(43_289_000))]
#[bench::lfo(args = (ModuleKind::Lfo,), setup = kind, config = common::budget(44_318_000))]
#[bench::reverb(args = (ModuleKind::Reverb,), setup = kind, config = common::budget(166_305_000))]
#[bench::comp(args = (ModuleKind::Comp,), setup = kind, config = common::budget(51_549_000))]
#[bench::dist(args = (ModuleKind::Dist,), setup = kind, config = common::budget(443_415_000))]
#[bench::wt(args = (ModuleKind::Wt,), setup = kind, config = common::budget(123_951_000))]
#[bench::ott(args = (ModuleKind::Ott,), setup = kind, config = common::budget(87_671_000))]
#[bench::comb(args = (ModuleKind::Comb,), setup = kind, config = common::budget(86_931_000))]
#[bench::formant(args = (ModuleKind::Formant,), setup = kind, config = common::budget(82_027_000))]
#[bench::mseg(args = (ModuleKind::Mseg,), setup = kind, config = common::budget(46_436_000))]
#[bench::chorus(args = (ModuleKind::Chorus,), setup = kind, config = common::budget(57_540_000))]
#[bench::phaser(args = (ModuleKind::Phaser,), setup = kind, config = common::budget(60_197_000))]
#[bench::eq(args = (ModuleKind::Eq,), setup = kind, config = common::budget(57_164_000))]
#[bench::delay(args = (ModuleKind::Delay,), setup = kind, config = common::budget(49_616_000))]
#[bench::ladder(args = (ModuleKind::Ladder,), setup = kind, config = common::budget(86_650_000))]
#[bench::vocal(args = (ModuleKind::Vocal,), setup = kind, config = common::budget(107_653_000))]
#[bench::width(args = (ModuleKind::Width,), setup = kind, config = common::budget(49_057_000))]
#[bench::reverb_send(args = (ModuleKind::ReverbSend,), setup = kind, config = common::budget(172_647_000))]
#[bench::delay_send(args = (ModuleKind::DelaySend,), setup = kind, config = common::budget(55_979_000))]
#[bench::spectrum(args = (ModuleKind::Spectrum,), setup = kind, config = common::budget(122_442_000))]
#[bench::safety(args = (ModuleKind::Safety,), setup = kind, config = common::budget(45_303_000))]
#[bench::glottis(args = (ModuleKind::Glottis,), setup = kind, config = common::budget(175_792_000))]
#[bench::partials(args = (ModuleKind::Partials,), setup = kind, config = common::budget(109_896_000))]
#[bench::modal(args = (ModuleKind::Modal,), setup = kind, config = common::budget(141_357_000))]
#[bench::pad(args = (ModuleKind::Pad,), setup = kind, config = common::budget(189_764_000))]
#[bench::string(args = (ModuleKind::String,), setup = kind, config = common::budget(116_352_000))]
#[bench::attack(args = (ModuleKind::Attack,), setup = attack, config = common::budget(143_714_000))]
#[bench::grain(args = (ModuleKind::Grain,), setup = grain, config = common::budget(276_875_000))]
#[bench::grain_full(args = (ModuleKind::Grain,), setup = grain_full, config = common::budget(1_109_787_000))]
#[bench::lag(args = (ModuleKind::Lag,), setup = kind, config = common::budget(43_820_000))]
#[bench::harmonics(args = (ModuleKind::Harmonics,), setup = kind, config = common::budget(109_896_000))]
#[bench::harmonics_morph(args = (ModuleKind::Harmonics,), setup = harmonics_morph, config = common::budget(129_896_000))]
fn module_kind(p: common::Prepared) -> f32 {
    common::render(p)
}

library_benchmark_group!(name = cost, benchmarks = [reference, module_kind]);
main!(library_benchmark_groups = cost);
