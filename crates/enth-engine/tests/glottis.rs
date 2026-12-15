//! `glottis` end to end (lane GLO, a hidden kind; docs/dsp/glottis.md): the harmonics against the LF model's closed
//! form at the frames' `Rd`, the tilt's 3 kHz drop, the seed rules of the three phase modes, `rd` moved by a route
//! (no click, the level as designed), host-block independence, a long tail with zero subnormals, the same bits under
//! every FTZ mode, and no allocation in `process` with every control routed. The white-box checks (the model, the
//! tables, the jitter, shimmer, flutter and breath statistics, aliasing) are in `enth-dsp`'s `glottis/tests.rs`.
//! `cargo test -p enth-engine --test glottis -- --nocapture` prints what the doc records.
#![allow(
    unsafe_code,
    reason = "the FTZ test emulates a host that sets FTZ/DAZ by writing MXCSR/FPCR directly"
)]
#![allow(
    clippy::print_stderr,
    reason = "the measurements print what docs/dsp/glottis.md records"
)]

mod common;

use common::{Note, SEED, SR, bits, drive, engine, events, id, note, render};
use enth_dsp::alias::{FFT_LEN, midi_hz, power_spectrum};
use enth_dsp::glottis::{Lf, tilt_cos, tilt_pole};
use enth_dsp::util::math;
use enth_engine::module::count_subnormals;
use enth_patch::catalogue::{AdsrParam, GlottisParam, LfoParam, PhaseMode};
use enth_patch::{ModuleInstance, ModuleKind, Patch, Route};

#[cfg(debug_assertions)]
use assert_no_alloc::{AllocDisabler, assert_no_alloc};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SRATE: f64 = SR as f64;
const FRAMES: usize = FFT_LEN + 8_192;

/// `Patch::init()` with its oscillator replaced by `glottis1`, under a gate envelope, the phase reset.
fn rig(set: &[(GlottisParam, f32)]) -> Patch {
    let mut p = Patch::init();
    p.generators.clear();
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 0.0;
    let mut m = ModuleInstance::new(id("glottis1"), ModuleKind::Glottis);
    m.values[GlottisParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    for &(p, v) in set {
        m.values[p.index()] = v;
    }
    p.generators.push(m);
    p
}

/// Voice-like settings: every irregularity and the breath on.
fn alive() -> Vec<(GlottisParam, f32)> {
    vec![
        (GlottisParam::Flutter, 25.0),
        (GlottisParam::Jitter, 0.5),
        (GlottisParam::Shimmer, 0.3),
        (GlottisParam::Breath, 3.0),
        (GlottisParam::Tilt, 6.0),
    ]
}

fn route(src: &str, dst: &str, depth: f32) -> Route {
    Route {
        src: src.parse().expect("route source"),
        dst: dst.parse().expect("route destination"),
        depth,
    }
}

fn lfo(name: &str, rate: f32) -> ModuleInstance {
    let mut m = ModuleInstance::new(id(name), ModuleKind::Lfo);
    m.values[LfoParam::Rate.index()] = rate;
    m
}

/// The amplitude of each harmonic 1..=n after the first 8,192 frames (Blackman-Harris, ±6 bins).
fn harmonics(x: &[f32], f0: f64, n: usize) -> Vec<f64> {
    let spec = power_spectrum(&x[8_192..8_192 + FFT_LEN]);
    let bin = |f: f64| (f * FFT_LEN as f64 / SRATE).round() as usize;
    (1..=n)
        .map(|k| {
            let c = bin(f0 * k as f64);
            spec[c.saturating_sub(6)..=c + 6].iter().sum::<f64>().sqrt()
        })
        .collect()
}

fn db(x: f64) -> f64 {
    20.0 * math::log10(x)
}

/// At the frames' own `Rd` the harmonics are the LF pulse's, from its closed-form coefficients.
#[test]
fn the_harmonics_are_the_lf_pulses() {
    let key = 45u8;
    let f0 = midi_hz(f64::from(key));
    for rd in [0.3f32, 0.9, 2.7] {
        let p = rig(&[(GlottisParam::Rd, rd)]);
        let (x, _, _) = render(&p, &[note(key, 0, FRAMES as u64)], FRAMES, 512, SEED);
        let got = harmonics(&x, f0, 12);
        let lf = Lf::from_rd(f64::from(rd));
        let c1 = lf.coefficient(1).norm_sqr().sqrt();
        let mut worst = 0.0f64;
        for k in 2..=12 {
            let want = db(lf.coefficient(k).norm_sqr().sqrt() / c1);
            let rel = db(got[k - 1] / got[0]) - want;
            worst = worst.max(rel.abs());
        }
        eprintln!(
            "Rd {rd}: H1-H2 {:+.2} dB, H1-H4 {:+.2} dB; worst harmonic 2-12 against the closed form {worst:.3} dB",
            db(got[0] / got[1]),
            db(got[0] / got[3])
        );
        assert!(worst < 0.05, "Rd {rd}: {worst} dB");
    }
}

/// `tilt` is `TL` dB down at 3 kHz, a one-pole's slope: the fundamental (187.5 Hz) follows the same closed form,
/// within a quarter of a dB up to `TL` 12 and 3 dB down at 24 (the corner falls near 3 kHz / √(10^(TL/10) − 1)).
#[test]
fn the_tilt_is_tl_down_at_3k() {
    // 187.5 Hz: harmonic 16 is 3 kHz.
    let key = 54u8;
    let fine = 100.0 * 12.0 * math::log2(187.5 / midi_hz(f64::from(key)));
    let f0 = 187.5;
    let base = [
        (GlottisParam::Rd, 0.9f32),
        (GlottisParam::Fine, fine as f32),
    ];
    let (x, _, _) = render(
        &rig(&base),
        &[note(key, 0, FRAMES as u64)],
        FRAMES,
        512,
        SEED,
    );
    let flat = harmonics(&x, f0, 16);
    for tl in [6.0f32, 12.0, 24.0] {
        let mut set = base.to_vec();
        set.push((GlottisParam::Tilt, tl));
        let (y, _, _) = render(
            &rig(&set),
            &[note(key, 0, FRAMES as u64)],
            FRAMES,
            512,
            SEED,
        );
        let tilted = harmonics(&y, f0, 16);
        let at_3k = db(tilted[15] / flat[15]);
        let at_f0 = db(tilted[0] / flat[0]);
        let a = f64::from(tilt_pole(tl, tilt_cos(SR)));
        let w = 2.0 * core::f64::consts::PI * f0 / SRATE;
        let want_f0 =
            10.0 * math::log10((1.0 - a) * (1.0 - a) / (1.0 - 2.0 * a * math::cos(w) + a * a));
        eprintln!(
            "tilt {tl} dB: {at_3k:+.2} dB at 3 kHz, {at_f0:+.2} dB at the fundamental (closed form {want_f0:+.2})"
        );
        assert!((at_3k + f64::from(tl)).abs() < 0.1, "TL {tl}: {at_3k}");
        assert!(
            (at_f0 - want_f0).abs() < 0.05,
            "TL {tl}: {at_f0} against {want_f0}"
        );
    }
}

/// Free takes the phase and the irregularity from the render seed, reset only the irregularity, seeded neither.
#[test]
fn the_phase_modes_pick_the_randomness() {
    let notes = [note(50, 0, 20_000), note(57, 5_000, 30_000)];
    let run = |p: &Patch, seed: u64| bits(&render(p, &notes, 40_000, 512, seed).0);
    // Reset with no irregularity and no breath: a plain pulse, whatever the render seed.
    let plain = rig(&[]);
    assert_eq!(run(&plain, SEED), run(&plain, SEED + 1));
    // Reset with irregularity: it comes from the render seed.
    let alive_reset = rig(&alive());
    assert_ne!(run(&alive_reset, SEED), run(&alive_reset, SEED + 1));
    // Seeded: the same in every render, and another `seed` is another voice.
    let mut set = alive();
    set.push((GlottisParam::PhaseMode, PhaseMode::Seeded.index() as f32));
    let seeded = rig(&set);
    assert_eq!(run(&seeded, SEED), run(&seeded, SEED + 1));
    set.push((GlottisParam::Seed, 7.0));
    assert_ne!(run(&seeded, SEED), run(&rig(&set), SEED));
    // Free (the default): the render seed moves the start phase even of a plain pulse.
    let free = rig(&[(GlottisParam::PhaseMode, PhaseMode::Free.index() as f32)]);
    assert_ne!(run(&free, SEED), run(&free, SEED + 1));
}

/// `rd` swept by an LFO over its whole range: no step larger than the still pulses' own sharpest edge, and the level
/// moves only as designed (equal power from `Rd` 1 up, at most about 6 dB quieter toward 0.3).
#[test]
fn a_routed_rd_never_clicks() {
    let key = 52u8;
    let still_step = |rd: f32| {
        let (x, _, _) = render(
            &rig(&[(GlottisParam::Rd, rd)]),
            &[note(key, 0, 24_000)],
            24_000,
            512,
            SEED,
        );
        x.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    let bound = still_step(0.3).max(still_step(2.7));
    let mut p = rig(&[(GlottisParam::Rd, 0.9)]);
    p.modulators.push(lfo("lfo1", 2.0));
    p.routes.push(route("lfo1", "glottis1.rd", 100.0));
    let (x, _, _) = render(&p, &[note(key, 0, 96_000)], 96_000, 512, SEED);
    let step = x
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    let rms: Vec<f64> = x[4_800..]
        .chunks(1_200)
        .map(|c| {
            (c.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / c.len() as f64).sqrt()
        })
        .collect();
    let (lo, hi) = rms
        .iter()
        .fold((f64::MAX, 0.0f64), |(l, h), &r| (l.min(r), h.max(r)));
    eprintln!(
        "rd swept: largest step {step:.4} (still pulses {bound:.4}), level range {:.2} dB",
        db(hi / lo)
    );
    assert!(step <= bound * 1.05);
    assert!(db(hi / lo) < 7.0);
}

/// Two `glottis` modules keep their own voices, and the render does not depend on the host block size.
#[test]
fn modules_are_separate_and_blocks_do_not_matter() {
    let mut p = rig(&alive());
    let mut second = ModuleInstance::new(id("glottis2"), ModuleKind::Glottis);
    second.values[GlottisParam::Semi.index()] = 7.0;
    second.values[GlottisParam::Rd.index()] = 2.0;
    second.values[GlottisParam::Jitter.index()] = 1.0;
    p.generators.push(second);
    p.modulators.push(lfo("lfo1", 5.0));
    p.routes.push(route("lfo1", "glottis1.rd", 40.0));
    p.routes.push(route("lfo1", "glottis2.breath", 30.0));
    let notes = [note(48, 0, 20_000), note(55, 5_000, 30_000)];
    let (a, _, _) = render(&p, &notes, 40_000, 512, SEED);
    let (b, _, _) = render(&p, &notes, 40_000, 37, SEED);
    assert_eq!(bits(&a), bits(&b));
    assert!(a.iter().all(|x| x.is_finite()));
    let mut only = rig(&[]);
    only.generators[0] = p.generators[1].clone();
    let (c, _, _) = render(&only, &notes, 40_000, 512, SEED);
    assert_ne!(bits(&a), bits(&c));
}

fn tail_notes() -> Vec<Note> {
    vec![
        note(36, 0, 24_000),
        note(60, 6_000, 30_000),
        note(79, 12_000, 36_000),
    ]
}

/// The darkest tilt and loud breath under a long release.
fn tail_patch(release_ms: f32) -> Patch {
    let mut set = alive();
    set.push((GlottisParam::Tilt, 40.0));
    set.push((GlottisParam::Breath, 50.0));
    set.push((GlottisParam::Rd, 2.7));
    let mut p = rig(&set);
    p.modulators[0].values[AdsrParam::Release.index()] = release_ms;
    p
}

#[test]
fn a_40_s_tail_holds_no_subnormals() {
    for release in [3_000.0f32, 20_000.0] {
        let p = tail_patch(release);
        let mut e = engine(&p, SEED);
        let (mut output, mut state, mut non_finite, mut calls) = (0usize, 0usize, 0usize, 0usize);
        drive(
            &mut e,
            &events(&tail_notes()),
            40 * SR as usize,
            512,
            |e, l, r| {
                output += count_subnormals(l) + count_subnormals(r);
                non_finite += l.iter().chain(r).filter(|x| !x.is_finite()).count();
                if calls.is_multiple_of(16) {
                    state = state.max(e.subnormals());
                }
                calls += 1;
            },
        );
        state = state.max(e.subnormals());
        assert_eq!(output, 0, "{release} ms: subnormal output");
        assert_eq!(state, 0, "{release} ms: subnormal state");
        assert_eq!(non_finite, 0, "{release} ms: non-finite output");
        assert_eq!(e.active_voices().len(), 0, "{release} ms: voices must end");
    }
}

#[cfg(debug_assertions)]
#[test]
fn a_glottis_never_allocates_in_process() {
    use enth_engine::Event;
    let mut p = tail_patch(400.0);
    p.modulators.push(lfo("lfo1", 30.0));
    for dst in [
        "rd",
        "tilt",
        "breath",
        "breath_pulse",
        "flutter",
        "jitter",
        "shimmer",
        "fine",
        "level",
    ] {
        p.routes
            .push(route("lfo1", &format!("glottis1.{dst}"), 60.0));
    }
    let mut e = engine(&p, SEED);
    let ev = events(&tail_notes());
    let frames = 48_000usize;
    let (mut left, mut right) = (vec![0.0f32; frames], vec![0.0f32; frames]);
    let mut chunk: Vec<Event> = Vec::with_capacity(ev.len() + 1);
    let (mut start, mut next) = (0usize, 0usize);
    while start < frames {
        let end = (start + 512).min(frames);
        chunk.clear();
        while let Some(&(f, kind)) = ev.get(next) {
            if f >= end as u64 {
                break;
            }
            chunk.push(Event {
                offset: (f - start as u64) as u32,
                kind,
            });
            next += 1;
        }
        let (l, r) = (&mut left[start..end], &mut right[start..end]);
        assert_no_alloc(|| e.process(l, r, &chunk));
        start = end;
    }
    assert!(left.iter().all(|x| x.is_finite()) && left.iter().any(|&x| x != 0.0));
}

#[cfg(target_arch = "x86_64")]
mod fp {
    use core::arch::asm;
    pub const FTZ: u64 = 1 << 15;
    pub const DAZ: u64 = 1 << 6;
    pub const MASK: u64 = FTZ | DAZ;
    pub fn get() -> u64 {
        let mut v: u32 = 0;
        // SAFETY: stmxcsr stores the 32-bit MXCSR to the address in the register; `v` is a valid u32.
        unsafe { asm!("stmxcsr [{}]", in(reg) &raw mut v, options(nostack, preserves_flags)) };
        u64::from(v)
    }
    pub fn set(v: u64) {
        let v = v as u32;
        // SAFETY: ldmxcsr loads MXCSR from a valid u32; only the FTZ/DAZ bits differ from the current value.
        unsafe { asm!("ldmxcsr [{}]", in(reg) &raw const v, options(nostack, preserves_flags)) };
    }
    pub const MODES: [(&str, u64); 3] = [
        ("IEEE (FTZ off)", 0),
        ("FTZ only (nice-plug)", FTZ),
        ("FTZ+DAZ", FTZ | DAZ),
    ];
}

#[cfg(target_arch = "aarch64")]
mod fp {
    use core::arch::asm;
    pub const FZ: u64 = 1 << 24;
    pub const MASK: u64 = FZ;
    pub fn get() -> u64 {
        let v: u64;
        // SAFETY: reads the FPCR system register.
        unsafe { asm!("mrs {}, fpcr", out(reg) v, options(nostack, preserves_flags)) };
        v
    }
    pub fn set(v: u64) {
        // SAFETY: writes the FPCR system register; only FZ differs from the current value.
        unsafe { asm!("msr fpcr, {}", in(reg) v, options(nostack)) };
    }
    pub const MODES: [(&str, u64); 2] = [("IEEE (FZ off)", 0), ("FZ on", FZ)];
}

/// Restores the previous FTZ/DAZ bits even if the closure panics.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
struct Restore(u64);
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
impl Drop for Restore {
    fn drop(&mut self) {
        fp::set(self.0);
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#[test]
fn a_glottis_renders_the_same_bits_under_every_ftz_mode() {
    let p = tail_patch(3_000.0);
    let run = || {
        let mut e = engine(&p, SEED);
        let (l, r) = drive(
            &mut e,
            &events(&tail_notes()),
            10 * SR as usize,
            512,
            |_, _, _| {},
        );
        (bits(&l), bits(&r))
    };
    let with_mode = |mode: u64| {
        let old = fp::get();
        let _restore = Restore(old);
        fp::set((old & !fp::MASK) | mode);
        std::hint::black_box(run())
    };
    let reference = with_mode(0);
    assert!(reference.0.iter().any(|&b| b != 0));
    for (name, mode) in fp::MODES {
        assert!(with_mode(mode) == reference, "under {name}");
    }
}
