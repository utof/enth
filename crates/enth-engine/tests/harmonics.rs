//! `harmonics` end to end (lane MRF, a hidden kind; written 2026-12-20, NOT RUN in the lane: the lane's VERIFY.md lists
//! it): what the module plays measured against its description (each harmonic's level from a Blackman-Harris DTFT at
//! its own frequency, its frequency from the phase advance between two windows, its decay from the level fall), the
//! morph keeping the level while harmonic 3 hands over to harmonic 4, no click when the morph moves fast, and the
//! module contract (the same bits for any host block, per-note phases, true silence after a fast decay).
//! `docs/dsp/harmonics.md` is to record the numbers (`cargo test -p enth-engine --test harmonics -- --nocapture`).
#![allow(
    clippy::print_stderr,
    reason = "the measurements print what docs/dsp/harmonics.md is to record"
)]

mod common;

use common::{SEED, SR, bits, drive, engine, events, id, note, render};
use enth_dsp::util::math;
use enth_engine::modules::Harmonics;
use enth_patch::catalogue::{
    AdsrParam, HARMONICS, HarmonicField, HarmonicsParam, MSEG_POINT_BASE, MsegMode, MsegParam,
    PhaseMode, harmonic_param,
};
use enth_patch::{ModuleInstance, ModuleKind, Patch, Route};

const SRATE: f64 = SR as f64;
/// The analysis window: 8192 frames (171 ms), Blackman-Harris (side lobes at −92 dB, main lobe ±4 bins = ±23 Hz).
const WIN: usize = 8_192;

/// `Patch::init()` with its oscillator replaced by `harmonics1`, under a gate envelope (sustain 100 %, no attack,
/// decay or release), every harmonic starting in sine phase.
fn rig(edit: impl FnOnce(&mut ModuleInstance)) -> Patch {
    let mut p = Patch::init();
    p.generators.clear();
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 0.0;
    let mut m = ModuleInstance::new(id("harmonics1"), ModuleKind::Harmonics);
    m.values[HarmonicsParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    edit(&mut m);
    p.generators.push(m);
    p
}

/// Set one field of harmonics 1.. from `list`; the harmonics after it take their rest value (off, 0 ct, hold).
fn set(m: &mut ModuleInstance, field: HarmonicField, list: &[f32]) {
    let rest = match field {
        HarmonicField::A | HarmonicField::B => -60.0,
        HarmonicField::Detune => 0.0,
        HarmonicField::Decay => 60_000.0,
    };
    for k in 1..=HARMONICS {
        m.values[harmonic_param(field, k).unwrap().index()] =
            list.get(k - 1).copied().unwrap_or(rest);
    }
}

/// The choir case (lane SPC's): harmonics 1 and 2 at 0 and −6 dB in both spectra, harmonic 3 at 0 dB in A and off in
/// B, harmonic 4 the other way round.
fn choir(m: &mut ModuleInstance) {
    set(m, HarmonicField::A, &[0.0, -6.0, 0.0]);
    set(m, HarmonicField::B, &[0.0, -6.0, -60.0, 0.0]);
}

/// A one-shot MSEG ramp 0 → 100 % over `ms`, routed to `harmonics1.morph` at full depth.
fn ramp_morph(p: &mut Patch, ms: f32) {
    let mut m = ModuleInstance::new(id("mseg1"), ModuleKind::Mseg);
    let v = &mut m.values;
    v[MsegParam::Mode.index()] = MsegMode::OneShot.index() as f32;
    v[MsegParam::Sync.index()] = 0.0;
    v[MsegParam::Length.index()] = ms;
    v[MsegParam::Points.index()] = 2.0;
    for (n, (time, level)) in [(0.0, 0.0), (100.0, 100.0)].into_iter().enumerate() {
        v[MSEG_POINT_BASE + 3 * n] = time;
        v[MSEG_POINT_BASE + 3 * n + 1] = level;
    }
    p.modulators.push(m);
    p.routes.push(Route {
        src: "mseg1".parse().unwrap(),
        dst: "harmonics1.morph".parse().unwrap(),
        depth: 100.0,
    });
}

fn blackman_harris(n: usize) -> Vec<f64> {
    let a = [0.358_75, 0.488_29, 0.141_28, 0.011_68];
    (0..n)
        .map(|i| {
            let x = core::f64::consts::TAU * i as f64 / n as f64;
            a[0] - a[1] * math::cos(x) + a[2] * math::cos(2.0 * x) - a[3] * math::cos(3.0 * x)
        })
        .collect()
}

/// The windowed DTFT of `x[start..start + n]` at `f` Hz: (amplitude of a sine there, phase at the window's start).
fn tone(x: &[f32], start: usize, f: f64, n: usize) -> (f64, f64) {
    let w = blackman_harris(n);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, (&s, &wi)) in x[start..start + n].iter().zip(&w).enumerate() {
        let a = -core::f64::consts::TAU * f * i as f64 / SRATE;
        re += f64::from(s) * wi * math::cos(a);
        im += f64::from(s) * wi * math::sin(a);
    }
    let sum: f64 = w.iter().sum();
    (2.0 * libm::hypot(re, im) / sum, libm::atan2(im, re))
}

/// A harmonic measured near `f` Hz from two windows `gap` frames apart starting at `start`: its frequency (from the
/// phase advance), its level at the first window (dB), its T60 (s; infinite when it holds).
fn measure(x: &[f32], start: usize, gap: usize, f: f64) -> (f64, f64, f64) {
    measure_n(x, start, gap, f, WIN)
}

/// [`measure`] with windows of `n` frames.
fn measure_n(x: &[f32], start: usize, gap: usize, f: f64, n: usize) -> (f64, f64, f64) {
    let (a1, p1) = tone(x, start, f, n);
    let (a2, p2) = tone(x, start + gap, f, n);
    let dt = gap as f64 / SRATE;
    let mut d = p2 - p1 - core::f64::consts::TAU * f * dt;
    d -= core::f64::consts::TAU * libm::round(d / core::f64::consts::TAU);
    let hz = f + d / (core::f64::consts::TAU * dt);
    let fall_db = 20.0 * math::log10(a1 / a2);
    let t60 = if fall_db > 1e-4 {
        60.0 * dt / fall_db
    } else {
        f64::INFINITY
    };
    (hz, 20.0 * math::log10(a1), t60)
}

fn cents(got: f64, want: f64) -> f64 {
    1200.0 * math::log2(got / want)
}

fn db(x: f64) -> f64 {
    20.0 * math::log10(x)
}

/// The RMS of `x[start..start + n]`.
fn rms(x: &[f32], start: usize, n: usize) -> f64 {
    (x[start..start + n]
        .iter()
        .map(|&s| f64::from(s) * f64::from(s))
        .sum::<f64>()
        / n as f64)
        .sqrt()
}

#[test]
fn the_harmonics_are_the_description() {
    // At A4 (440 Hz), A a falling series and B another, at morph 0, 30 and 100 %: each sounding harmonic's level
    // relative to the fundamental within 0.02 dB of `Harmonics::amplitudes` (the law the unit tests check), and its
    // frequency within 0.01 ct of `k · 2^(t_k/1200)` with the detunes on.
    let a = [0.0, -3.0, -9.0, -12.0, -20.0, -24.0];
    let b = [-4.0, 0.0, -6.0, -60.0, -10.0, -30.0];
    let detunes = [0.0, 3.0, -4.0, 5.0, -2.0, 1.0];
    for morph in [0.0f32, 30.0, 100.0] {
        let p = rig(|m| {
            set(m, HarmonicField::A, &a);
            set(m, HarmonicField::B, &b);
            set(m, HarmonicField::Detune, &detunes);
            m.values[HarmonicsParam::Morph.index()] = morph;
        });
        let values = &p.generators[0].values;
        let ratios = Harmonics::ratios(values);
        let amps = Harmonics::amplitudes(values, morph);
        let (l, _, _) = render(&p, &[note(69, 0, 24_000)], 24_000, 512, SEED);
        let mut worst = (0.0f64, 0.0f64);
        let (_, first, _) = measure(&l, 4_800, 4_800, 440.0 * f64::from(ratios[0]));
        for k in 0..a.len() {
            if amps[k] == 0.0 {
                continue;
            }
            let f = 440.0 * f64::from(ratios[k]);
            let (hz, level, _) = measure(&l, 4_800, 4_800, f);
            let want = db(f64::from(amps[k]) / f64::from(amps[0]));
            let (e_ct, e_db) = (cents(hz, f), (level - first) - want);
            eprintln!(
                "morph {morph} %: harmonic {} at {hz:.3} Hz ({e_ct:+.5} ct), {:+.3} dB (want {want:+.3}, {e_db:+.4})",
                k + 1,
                level - first
            );
            worst = (worst.0.max(e_ct.abs()), worst.1.max(e_db.abs()));
        }
        assert!(worst.0 < 0.01, "morph {morph}: {worst:?}");
        assert!(worst.1 < 0.02, "morph {morph}: {worst:?}");
        // The detunes are the description's.
        for k in 0..detunes.len() {
            let want = (k + 1) as f64 * libm::exp2(f64::from(detunes[k]) / 1200.0);
            assert!(cents(f64::from(ratios[k]), want).abs() < 1e-3, "{k}");
        }
    }
}

#[test]
fn every_harmonic_decays_on_its_own_whatever_the_morph() {
    // T60s of 6, 2, 1 and 0.5 s on harmonics 1 to 4 at A3 (220 Hz), at morph 0 and 60 %: each measured within 0.5 %.
    let decays = [6_000.0, 2_000.0, 1_000.0, 500.0];
    for morph in [0.0f32, 60.0] {
        let p = rig(|m| {
            set(m, HarmonicField::A, &[0.0, -3.0, -6.0, -9.0]);
            set(m, HarmonicField::B, &[-6.0, 0.0, -3.0, -6.0]);
            set(m, HarmonicField::Decay, &decays);
            m.values[HarmonicsParam::Morph.index()] = morph;
        });
        let (l, _, _) = render(&p, &[note(57, 0, 96_000)], 96_000, 512, SEED);
        for (k, &d) in decays.iter().enumerate() {
            let want = f64::from(d) * 0.001;
            // Two windows 10 dB of decay apart, on whole segments, each short enough that the harmonic falls by at
            // most 15 dB inside it (2048 frames at least: the harmonics are 220 Hz apart).
            let gap = ((want * SRATE / 6.0) as usize).clamp(2_400, 48_000) / 32 * 32;
            let n = ((want * SRATE / 4.0) as usize).clamp(2_048, WIN);
            let f = 220.0 * (k + 1) as f64;
            let (_, _, t60) = measure_n(&l, 960, gap, f, n);
            eprintln!(
                "morph {morph} %: harmonic {} T60 {t60:.4} s (want {want})",
                k + 1
            );
            assert!(
                (t60 / want - 1.0).abs() < 0.005,
                "harmonic {}: {t60}",
                k + 1
            );
        }
    }
}

#[test]
fn the_morph_keeps_the_level_while_harmonic_3_hands_over_to_4() {
    // Lane SPC's choir gesture on one straight ramp: morph 0 → 100 % over the first 3 s of a 3.5 s note (a one-shot
    // MSEG starts with the note), at C3 and G4. The RMS of every window of whole periods (about 0.1 s) stays within
    // 0.1 dB of the first one's (the equal-power law; `spectrum` measured −0.04 dB), and at the crossing (1.5 s)
    // harmonics 3 and 4 each sit about 3 dB under harmonic 3's level near the start.
    for key in [48u8, 67] {
        let mut p = rig(choir);
        ramp_morph(&mut p, 3_000.0);
        let frames = 168_000;
        let (l, _, _) = render(&p, &[note(key, 0, frames as u64)], frames, 512, SEED);
        let f0 = 440.0 * libm::exp2((f64::from(key) - 69.0) / 12.0);
        // A whole number of periods (within half a frame), so a held tone's window RMS does not depend on where the
        // window starts.
        let w = libm::round(libm::round(0.1 * f0) * SRATE / f0) as usize;
        let first = rms(&l, 2_400, w);
        let mut worst = 0.0f64;
        for start in (2_400..frames - w).step_by(w) {
            let d = db(rms(&l, start, w) / first);
            worst = worst.max(d.abs());
        }
        let (_, h3_start, _) = measure(&l, 2_400, 4_800, 3.0 * f0);
        let (_, h3_mid, _) = measure(&l, 72_000 - WIN / 2, 4_800, 3.0 * f0);
        let (_, h4_mid, _) = measure(&l, 72_000 - WIN / 2, 4_800, 4.0 * f0);
        eprintln!(
            "key {key}: RMS within {worst:.4} dB of the start; at the crossing H3 {:+.2} dB, H4 {:+.2} dB (against \
             H3 at the start)",
            h3_mid - h3_start,
            h4_mid - h3_start
        );
        assert!(worst < 0.1, "key {key}: {worst}");
        assert!(
            (h3_mid - h3_start + 3.01).abs() < 0.5,
            "{h3_mid} {h3_start}"
        );
        assert!(
            (h4_mid - h3_start + 3.01).abs() < 0.5,
            "{h4_mid} {h3_start}"
        );
    }
}

#[test]
fn a_fast_morph_does_not_click() {
    // The whole morph in 20 ms (an MSEG ramp) at A3: the largest sample-to-sample step while it moves is no larger
    // than 1.5 times the larger of the two held spectra's own (the gains ramp per sample within each segment).
    let step = |a: &[f32]| {
        a.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    let held = |morph: f32| {
        let p = rig(|m| {
            choir(m);
            m.values[HarmonicsParam::Morph.index()] = morph;
        });
        let (l, _, _) = render(&p, &[note(57, 0, 24_000)], 24_000, 512, SEED);
        step(&l[4_800..24_000])
    };
    let steady = held(0.0).max(held(100.0));
    let mut p = rig(choir);
    ramp_morph(&mut p, 20.0);
    let (l, _, _) = render(&p, &[note(57, 0, 24_000)], 24_000, 512, SEED);
    let moving = step(&l[0..2_400]);
    eprintln!("largest step: {moving:.5} while the morph moves, {steady:.5} held");
    assert!(moving <= steady * 1.5, "{moving} vs {steady}");
}

#[test]
fn the_same_bits_for_any_host_block_and_phases_per_mode() {
    let mut p = rig(|m| {
        choir(m);
        set(m, HarmonicField::Detune, &[0.0, 4.0, -3.0, 2.0]);
        set(m, HarmonicField::Decay, &[60_000.0, 3_000.0, 1_500.0]);
        m.values[HarmonicsParam::Morph.index()] = 50.0;
    });
    // A voice LFO on the morph, so the law runs every segment.
    p.modulators
        .push(ModuleInstance::new(id("lfo1"), ModuleKind::Lfo));
    p.routes.push(Route {
        src: "lfo1".parse().unwrap(),
        dst: "harmonics1.morph".parse().unwrap(),
        depth: 100.0,
    });
    let notes = [
        note(60, 0, 30_000),
        note(64, 9_000, 30_000),
        note(67, 18_000, 40_000),
    ];
    let (a, _, _) = render(&p, &notes, 48_000, 512, SEED);
    for block in [1, 37, 4_096] {
        let (b, _, _) = render(&p, &notes, 48_000, block, SEED);
        assert_eq!(bits(&a), bits(&b), "block {block}");
    }
    // Reset: every harmonic starts in sine phase, so the note starts from 0 and the render seed changes nothing.
    assert_eq!(a[0], 0.0);
    let (other, _, _) = render(&p, &notes, 48_000, 512, SEED + 1);
    assert_eq!(bits(&a), bits(&other));
    // Free: the render seed moves the phases; seeded: the module's seed does, not the render seed.
    p.generators[0].values[HarmonicsParam::PhaseMode.index()] = PhaseMode::Free.index() as f32;
    let (f1, _, _) = render(&p, &notes, 9_000, 512, SEED);
    let (f2, _, _) = render(&p, &notes, 9_000, 512, SEED + 1);
    assert_ne!(bits(&f1), bits(&f2));
    p.generators[0].values[HarmonicsParam::PhaseMode.index()] = PhaseMode::Seeded.index() as f32;
    let (s1, _, _) = render(&p, &notes, 9_000, 512, SEED);
    let (s2, _, _) = render(&p, &notes, 9_000, 512, SEED + 1);
    assert_eq!(bits(&s1), bits(&s2));
    p.generators[0].values[HarmonicsParam::Seed.index()] = 3.0;
    let (s3, _, _) = render(&p, &notes, 9_000, 512, SEED);
    assert_ne!(bits(&s1), bits(&s3));
}

#[test]
fn a_fast_decay_ends_in_true_silence() {
    // A 10 ms decay (the shortest) on the only harmonic of a 3 s note: it falls below −400 dB within a few hundred
    // milliseconds and is flushed to 0, so the output is exactly 0 and nothing is left subnormal.
    let p = rig(|m| {
        set(m, HarmonicField::A, &[0.0]);
        set(m, HarmonicField::B, &[0.0]);
        set(m, HarmonicField::Decay, &[10.0]);
    });
    let mut e = engine(&p, SEED);
    let (l, _) = drive(
        &mut e,
        &events(&[note(57, 0, 144_000)]),
        144_000,
        512,
        |_, _, _| {},
    );
    assert!(l[48_000..].iter().all(|&s| s == 0.0));
    assert_eq!(e.subnormals(), 0);
}
