//! `width` through the engine (lane WID, 2026-12-14; `docs/dsp/width.md`): the mono fold-down is the input's mid
//! through the crossover's all-pass at every setting, `low_width` 0 removes the side below the crossover, the stereo
//! image above it is kept or widened, host block sizes never move a bit, a tail ends idle with no subnormals, and
//! `process` never allocates. The comparison kit's numbers (a wide unison pad with low notes, before and after) are
//! measured and printed by `the_comparison_kit_numbers` (run it with `--nocapture`).

mod common;

use common::{SEED, SR, bits, drive, events, id, note, reset_saw_patch};
use enth_engine::{Engine, EventKind, PrepareCfg, compile};
use enth_patch::catalogue::{AdsrParam, OscParam, WidthParam, WtParam};
use enth_patch::{ModuleInstance, ModuleKind, Patch};

/// A wide pad: the init patch's saw silenced, a seven-voice unison wavetable saw at full spread (today's way to widen
/// a sound), a slow envelope.
fn unison_pad() -> Patch {
    let mut p = reset_saw_patch();
    p.generators[0].values[OscParam::Level.index()] = 0.0;
    let mut wt = ModuleInstance::new(id("wt1"), ModuleKind::Wt);
    wt.values[WtParam::Unison.index()] = 7.0;
    wt.values[WtParam::Spread.index()] = 100.0;
    wt.values[WtParam::Detune.index()] = 25.0;
    // The basic table's saw (sine, triangle, saw, square across the position): a bright pad, not a sine.
    wt.values[WtParam::Position.index()] = 67.0;
    p.generators.push(wt);
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 20.0;
    env[AdsrParam::Release.index()] = 300.0;
    p
}

/// `p` with a `width1` set to (crossover Hz, low %, high %, stereoize %).
fn with_width(p: &Patch, crossover: f32, low: f32, high: f32, stereoize: f32) -> Patch {
    let mut p = p.clone();
    let mut w = ModuleInstance::new(id("width1"), ModuleKind::Width);
    w.values[WidthParam::Crossover.index()] = crossover;
    w.values[WidthParam::LowWidth.index()] = low;
    w.values[WidthParam::HighWidth.index()] = high;
    w.values[WidthParam::Stereoize.index()] = stereoize;
    p.fx.push(w);
    p
}

/// Low notes and a chord: C1 and C2 under a C3 triad, two seconds, then the release.
fn low_chord() -> Vec<(u64, EventKind)> {
    events(&[
        note(24, 0, 96_000),
        note(36, 0, 96_000),
        note(48, 0, 96_000),
        note(52, 0, 96_000),
        note(55, 0, 96_000),
    ])
}

fn render(p: &Patch, frames: usize, block: usize) -> (Vec<f32>, Vec<f32>, Engine) {
    let (plan, _) = compile(p, &PrepareCfg::new(SR)).expect("the patch compiles");
    let mut e = Engine::new(plan, SEED);
    let (l, r) = drive(&mut e, &low_chord(), frames, block, |_, _, _| {});
    (l, r, e)
}

/// The LR4-matching second-order all-pass at `fc`, in `f64` (bilinear with pre-warping), applied to `x`: an
/// independent reference for the mid path.
fn ap2(x: &[f64], fc: f64) -> Vec<f64> {
    let k = libm::tan(core::f64::consts::PI * fc / f64::from(SR));
    let r2 = core::f64::consts::SQRT_2;
    let a0 = 1.0 + r2 * k + k * k;
    let b0 = (1.0 - r2 * k + k * k) / a0;
    let b1 = (2.0 * k * k - 2.0) / a0;
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&v| {
            let y = b0 * v + b1 * x1 + x2 - b1 * y1 - b0 * y2;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y
        })
        .collect()
}

/// An LR4 low-pass (two Butterworth biquads) or high-pass at `fc`, in `f64`, for the measurements.
fn lr4(x: &[f64], fc: f64, high: bool) -> Vec<f64> {
    let k = libm::tan(core::f64::consts::PI * fc / f64::from(SR));
    let r2 = core::f64::consts::SQRT_2;
    let a0 = 1.0 + r2 * k + k * k;
    let (b0, b1, b2) = if high {
        (1.0 / a0, -2.0 / a0, 1.0 / a0)
    } else {
        (k * k / a0, 2.0 * k * k / a0, k * k / a0)
    };
    let a1 = (2.0 * k * k - 2.0) / a0;
    let a2 = (1.0 - r2 * k + k * k) / a0;
    let section = |x: &[f64]| -> Vec<f64> {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        x.iter()
            .map(|&v| {
                let y = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
                (x2, x1, y2, y1) = (x1, v, y1, y);
                y
            })
            .collect()
    };
    section(&section(x))
}

fn f64s(x: &[f32]) -> Vec<f64> {
    x.iter().map(|v| f64::from(*v)).collect()
}

fn energy(x: &[f64]) -> f64 {
    x.iter().map(|v| v * v).sum()
}

fn db(ratio: f64) -> f64 {
    10.0 * libm::log10(ratio)
}

/// `ρ = Σ L·R / sqrt(Σ L² · Σ R²)`.
fn correlation(l: &[f64], r: &[f64]) -> f64 {
    let lr: f64 = l.iter().zip(r).map(|(a, b)| a * b).sum();
    lr / (energy(l) * energy(r)).sqrt()
}

/// The stereo measurements of the comparison kit over `from..`: mono fold-down loss (dB), the correlation below `lo`
/// and above `hi` (LR4 bands, measured an octave either side of the crossover so its slopes do not blur them), and the
/// side's energy below `lo` against the mid's (dB).
#[derive(Debug)]
struct Image {
    fold_down_db: f64,
    rho_low: f64,
    rho_high: f64,
    low_side_db: f64,
}

fn image(l: &[f32], r: &[f32], from: usize, lo: f64, hi: f64) -> Image {
    let (l, r) = (f64s(l), f64s(r));
    let (ll, rl) = (lr4(&l, lo, false), lr4(&r, lo, false));
    let (lh, rh) = (lr4(&l, hi, true), lr4(&r, hi, true));
    let t = |x: &[f64]| x[from..].to_vec();
    let (l_, r_) = (t(&l), t(&r));
    let sum: Vec<f64> = l_.iter().zip(&r_).map(|(a, b)| a + b).collect();
    let mid: Vec<f64> = t(&ll)
        .iter()
        .zip(t(&rl))
        .map(|(a, b)| f64::midpoint(*a, b))
        .collect();
    let side: Vec<f64> = t(&ll)
        .iter()
        .zip(t(&rl))
        .map(|(a, b)| 0.5 * (a - b))
        .collect();
    Image {
        fold_down_db: db(energy(&sum) / (2.0 * (energy(&l_) + energy(&r_)))),
        rho_low: correlation(&t(&ll), &t(&rl)),
        rho_high: correlation(&t(&lh), &t(&rh)),
        low_side_db: db(energy(&side) / energy(&mid)),
    }
}

const FRAMES: usize = 120_000;

/// The mono fold-down through `width` is the input's fold-down through the matching all-pass, at every setting: the
/// side settings never reach it. Checked against an independent `f64` all-pass on the unprocessed render's `L + R`.
#[test]
fn the_mono_fold_down_is_the_inputs_through_the_allpass_at_every_setting() {
    let pad = unison_pad();
    let (l0, r0, _) = render(&pad, FRAMES, 256);
    let sum0: Vec<f64> = l0
        .iter()
        .zip(&r0)
        .map(|(a, b)| f64::from(*a) + f64::from(*b))
        .collect();
    let scale = sum0.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for (fc, low, high, st) in [
        (120.0, 0.0, 100.0, 0.0),
        (120.0, 0.0, 200.0, 100.0),
        (60.0, 200.0, 0.0, 50.0),
        (400.0, 100.0, 100.0, 0.0),
        (1_000.0, 30.0, 170.0, 80.0),
    ] {
        let (l, r, _) = render(&with_width(&pad, fc, low, high, st), FRAMES, 256);
        let want = ap2(&sum0, f64::from(fc));
        let worst = l
            .iter()
            .zip(&r)
            .zip(&want)
            .map(|((a, b), w)| (f64::from(*a) + f64::from(*b) - w).abs())
            .fold(0.0f64, f64::max);
        // The f32 SVF against the f64 biquad: a few float ulps of the signal's scale.
        assert!(
            worst < 2e-5 * scale.max(1.0),
            "{fc} Hz {low}/{high}/{st}: mono sum off by {worst} (scale {scale})"
        );
    }
}

/// Bit for bit, the mono sum does not depend on the side settings: two settings at one crossover give `L + R` that
/// differ only by the rounding of the final `mid ± side` (≤ 2⁻²² relative).
#[test]
fn the_mono_sum_is_the_same_bits_up_to_the_last_rounding_across_side_settings() {
    let pad = unison_pad();
    let (la, ra, _) = render(&with_width(&pad, 150.0, 100.0, 100.0, 0.0), FRAMES, 256);
    let (lb, rb, _) = render(&with_width(&pad, 150.0, 0.0, 180.0, 70.0), FRAMES, 256);
    for i in 0..FRAMES {
        let (sa, sb) = (la[i] + ra[i], lb[i] + rb[i]);
        let bound = 2.4e-7 * (la[i].abs() + ra[i].abs() + lb[i].abs() + rb[i].abs());
        assert!((sa - sb).abs() <= bound, "frame {i}: {sa} vs {sb}");
    }
}

#[test]
fn low_width_zero_leaves_no_side_in_the_bass_and_keeps_the_highs() {
    let pad = unison_pad();
    let from = 24_000;
    let (l0, r0, _) = render(&pad, FRAMES, 256);
    let before = image(&l0, &r0, from, 60.0, 480.0);
    let (l1, r1, _) = render(&with_width(&pad, 120.0, 0.0, 100.0, 0.0), FRAMES, 256);
    let after = image(&l1, &r1, from, 60.0, 480.0);
    // Today's unison spread leaves side in the bass; Width removes it below half the crossover (the LR4 slope: about
    // −25 dB at fc/2, −48 dB at fc/4).
    assert!(before.low_side_db > -10.0, "{before:?}");
    assert!(
        after.low_side_db < before.low_side_db - 20.0,
        "{before:?} {after:?}"
    );
    assert!(after.rho_low > 0.99, "{after:?}");
    // The highs keep their image (two octaves above the crossover; between, the side follows the LR4 slope).
    assert!(
        (after.rho_high - before.rho_high).abs() < 0.03,
        "{before:?} {after:?}"
    );
}

#[test]
fn host_block_sizes_never_move_a_bit() {
    let p = with_width(&unison_pad(), 130.0, 0.0, 150.0, 40.0);
    let (l, r, _) = render(&p, 30_000, 4_096);
    for block in [1, 64, 100] {
        let (l2, r2, _) = render(&p, 30_000, block);
        assert_eq!(bits(&l), bits(&l2), "block {block}");
        assert_eq!(bits(&r), bits(&r2), "block {block}");
    }
}

#[test]
fn a_tail_ends_in_exact_silence_with_no_subnormals() {
    let p = with_width(&unison_pad(), 120.0, 0.0, 200.0, 100.0);
    let (l, r, e) = render(&p, 240_000, 512);
    assert!(l[200_000..].iter().chain(&r[200_000..]).all(|v| *v == 0.0));
    assert_eq!(e.subnormals(), 0);
}

/// The comparison kit's numbers: a wide unison pad with low notes, today (spread only) and through `width` at its
/// defaults (mono bass below 120 Hz), and with stereoize on a mono source. Printed for `docs/dsp/width.md`.
#[test]
fn the_comparison_kit_numbers() {
    let pad = unison_pad();
    let from = 24_000;
    let (l0, r0, _) = render(&pad, FRAMES, 256);
    let (l1, r1, _) = render(&with_width(&pad, 120.0, 0.0, 100.0, 0.0), FRAMES, 256);
    let (l2, r2, _) = render(&with_width(&pad, 120.0, 0.0, 130.0, 0.0), FRAMES, 256);
    for (name, l, r) in [
        ("before (unison spread 100 %)", &l0, &r0),
        ("after (width: 120 Hz, low 0 %, high 100 %)", &l1, &r1),
        ("after (width: 120 Hz, low 0 %, high 130 %)", &l2, &r2),
    ] {
        let m = image(l, r, from, 60.0, 240.0);
        let h = image(l, r, from, 60.0, 480.0);
        let h2 = image(l, r, from, 60.0, 2_000.0);
        eprintln!(
            "{name}: fold-down {:+.2} dB, rho below 60 Hz {:.3}, above 240 Hz {:.3}, above 480 Hz {:.3}, above 2 kHz {:.3}, side/mid below 60 Hz {:.1} dB",
            m.fold_down_db, m.rho_low, m.rho_high, h.rho_high, h2.rho_high, m.low_side_db
        );
    }
    // Stereoize on a mono saw (no unison): from correlation 1 to well under it above the crossover, the bass mono.
    let mono = reset_saw_patch();
    let (l3, r3, _) = render(&mono, FRAMES, 256);
    let (l4, r4, _) = render(&with_width(&mono, 200.0, 0.0, 100.0, 100.0), FRAMES, 256);
    for (name, l, r) in [
        ("mono saw", &l3, &r3),
        ("mono saw, stereoize 100 %", &l4, &r4),
    ] {
        let m = image(l, r, from, 100.0, 400.0);
        eprintln!(
            "{name}: fold-down {:+.2} dB, rho below 100 Hz {:.3}, above 400 Hz {:.3}",
            m.fold_down_db, m.rho_low, m.rho_high
        );
    }
    let m = image(&l4, &r4, from, 100.0, 400.0);
    assert!(m.rho_high < 0.5 && m.rho_low > 0.99, "{m:?}");
}

#[cfg(debug_assertions)]
mod guarded {
    use super::*;
    use assert_no_alloc::{AllocDisabler, assert_no_alloc};
    use enth_engine::Event;

    #[global_allocator]
    static ALLOCATOR: AllocDisabler = AllocDisabler;

    #[test]
    fn process_does_not_allocate() {
        let p = with_width(&unison_pad(), 120.0, 0.0, 150.0, 60.0);
        let (plan, map) = compile(&p, &PrepareCfg::new(SR)).expect("compiles");
        let mut e = Engine::new(plan, SEED);
        let mut ev = low_chord();
        let addr = "width1.crossover".parse().unwrap();
        let pid = map.get(&addr).expect("width1.crossover");
        ev.push((
            5_000,
            EventKind::Param {
                id: pid,
                value: 600.0,
            },
        ));
        ev.sort_by_key(|(f, _)| *f);
        let mut left = vec![0.0f32; 20_000];
        let mut right = vec![0.0f32; 20_000];
        let mut next = 0;
        let mut start = 0;
        let mut chunk: Vec<Event> = Vec::with_capacity(16);
        while start < left.len() {
            let end = (start + 100).min(left.len());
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
        assert!(left.iter().any(|x| *x != 0.0));
    }
}
