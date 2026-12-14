//! White-box tests of the Width stage (lane WID). Engine-level tests: `crates/enth-engine/tests/width.rs`.

use super::*;
use crate::util::rng::Rng;

const SR: f32 = 48_000.0;
const B: usize = 32;
/// 2⁻²².
const TWO_POW_M22: f64 = 2.384_185_791_015_625e-7;

/// Run `x` (stereo) through `w` in 32-frame blocks with fixed parameters.
fn run(w: &mut Width, p: &WidthParams, l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let (mut ol, mut or) = (l.to_vec(), r.to_vec());
    let (lc, _) = ol.as_chunks_mut::<B>();
    let (rc, _) = or.as_chunks_mut::<B>();
    for (bl, br) in lc.iter_mut().zip(rc.iter_mut()) {
        w.process(p, bl, br);
    }
    (ol, or)
}

fn noise(seed: u64, n: usize, amp: f32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    (0..n).map(|_| amp * rng.bipolar_f32()).collect()
}

fn sine(hz: f64, n: usize, amp: f64) -> Vec<f32> {
    (0..n)
        .map(|i| {
            (amp * math::sin(2.0 * core::f64::consts::PI * hz * i as f64 / f64::from(SR))) as f32
        })
        .collect()
}

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum()
}

fn db(ratio: f64) -> f64 {
    10.0 * math::log10(ratio)
}

/// `ρ = Σ L·R / sqrt(Σ L² · Σ R²)`.
fn correlation(l: &[f32], r: &[f32]) -> f64 {
    let lr: f64 = l
        .iter()
        .zip(r)
        .map(|(a, b)| f64::from(*a) * f64::from(*b))
        .sum();
    lr / (energy(l) * energy(r)).sqrt()
}

/// A reference LR4-matching all-pass in `f64`: the bilinear transform with pre-warping of
/// `(s² − √2·s + 1)/(s² + √2·s + 1)`, in direct form I. Independent of the SVF code.
fn ap2_reference(x: &[f32], fc: f64) -> Vec<f64> {
    let k = math::tan(core::f64::consts::PI * fc / f64::from(SR));
    let r2 = core::f64::consts::SQRT_2;
    let a0 = 1.0 + r2 * k + k * k;
    let b0 = (1.0 - r2 * k + k * k) / a0;
    let b1 = (2.0 * k * k - 2.0) / a0;
    let (b2, a1, a2) = (1.0, b1, b0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&v| {
            let v = f64::from(v);
            let y = b0 * v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y
        })
        .collect()
}

#[test]
fn the_velvet_sequence_has_unit_energy_and_one_tap_per_millisecond() {
    for sr in [8_000.0, 44_100.0, 48_000.0, 96_000.0, 384_000.0] {
        let taps = velvet(sr);
        let e: f64 = taps
            .iter()
            .map(|t| f64::from(t.gain) * f64::from(t.gain))
            .sum();
        assert!((e - 1.0).abs() < 1e-6, "{sr}: energy {e}");
        let seg = VELVET_MS * 0.001 * f64::from(sr) / VELVET_TAPS as f64;
        for (j, t) in taps.iter().enumerate() {
            assert!(t.delay >= 1);
            assert!(
                t.delay as f64 >= (j as f64 * seg).floor()
                    && (t.delay as f64) < (j as f64 + 1.0) * seg + 1.0
            );
            assert_ne!(t.gain, 0.0);
        }
        assert!(
            taps.windows(2).all(|w| w[0].delay < w[1].delay),
            "{sr}: sorted"
        );
        // Both signs occur, and the envelope falls: the last tap is about 20 dB under the first.
        assert!(taps.iter().any(|t| t.gain > 0.0) && taps.iter().any(|t| t.gain < 0.0));
        let fall = 20.0
            * math::log10(
                f64::from(taps[VELVET_TAPS - 1].gain.abs()) / f64::from(taps[0].gain.abs()),
            );
        assert!((-21.5..=-17.0).contains(&fall), "{sr}: {fall} dB");
    }
    // A constant seed: the same sequence every time.
    assert_eq!(velvet(SR), velvet(SR));
}

#[test]
fn at_unity_the_stage_is_the_lr4_allpass_on_both_channels() {
    let n = 48_000;
    let (l, r) = (noise(1, n, 0.5), noise(2, n, 0.5));
    for fc in [40.0f32, 120.0, 400.0, 1_000.0] {
        let mut w = Width::new(SR);
        let p = WidthParams {
            crossover_hz: fc,
            ..WidthParams::UNITY
        };
        let (ol, or) = run(&mut w, &p, &l, &r);
        let (rl, rr) = (
            ap2_reference(&l, f64::from(fc)),
            ap2_reference(&r, f64::from(fc)),
        );
        let err = ol
            .iter()
            .zip(&rl)
            .chain(or.iter().zip(&rr))
            .map(|(a, b)| (f64::from(*a) - b).abs())
            .fold(0.0, f64::max);
        assert!(err < 2e-5, "{fc} Hz: largest difference from AP2 {err}");
        // The magnitude is unchanged: each channel keeps its energy (an all-pass), within 0.01 dB.
        assert!(db(energy(&ol) / energy(&l)).abs() < 0.01);
        assert!(db(energy(&or) / energy(&r)).abs() < 0.01);
    }
}

/// The mono sum is `2·AP2(M)` at every setting: the mid section never sees the side settings, so its state is the same
/// bits whatever they are, and the output's `L + R` differs from the unity stage's only by the rounding of the final
/// `ap ± s` and of the sum (a relative bound of 2⁻²²).
#[test]
fn the_mono_sum_does_not_depend_on_the_widths_or_the_stereoize() {
    let n = 24_000;
    let (l, r) = (noise(3, n, 0.7), noise(4, n, 0.7));
    let settings = [
        (0.0, 1.0, 0.0),
        (0.0, 2.0, 1.0),
        (2.0, 0.0, 0.5),
        (0.0, 0.0, 0.0),
        (1.3, 0.4, 0.8),
    ];
    for fc in [60.0f32, 120.0, 700.0] {
        let unity = WidthParams {
            crossover_hz: fc,
            ..WidthParams::UNITY
        };
        let mut a = Width::new(SR);
        let (ul, ur) = run(&mut a, &unity, &l, &r);
        for (low, high, st) in settings {
            let p = WidthParams {
                crossover_hz: fc,
                low,
                high,
                stereoize: st,
            };
            let mut b = Width::new(SR);
            let (mut ol, mut or) = (l.clone(), r.clone());
            let mut a2 = Width::new(SR);
            let (mut ul2, mut ur2) = (l.clone(), r.clone());
            for k in 0..n / B {
                let s = k * B..(k + 1) * B;
                b.process::<B>(
                    &p,
                    (&mut ol[s.clone()]).try_into().unwrap(),
                    (&mut or[s.clone()]).try_into().unwrap(),
                );
                a2.process::<B>(
                    &unity,
                    (&mut ul2[s.clone()]).try_into().unwrap(),
                    (&mut ur2[s]).try_into().unwrap(),
                );
                assert_eq!(
                    b.s.mid, a2.s.mid,
                    "{fc} Hz, {low}/{high}/{st}: the mid section's state"
                );
            }
            for i in 0..n {
                let (sa, sb) = (
                    f64::from(ul[i]) + f64::from(ur[i]),
                    f64::from(ol[i]) + f64::from(or[i]),
                );
                let bound = TWO_POW_M22
                    * f64::from(ul[i].abs() + ur[i].abs() + ol[i].abs() + or[i].abs())
                    + 1e-30;
                let got = f64::from(ol[i] + or[i]) - f64::from(ul[i] + ur[i]);
                assert!(
                    got.abs() <= bound,
                    "{fc} Hz, {low}/{high}/{st}, frame {i}: mono sums {sa} and {sb} differ by {got}"
                );
            }
        }
    }
}

#[test]
fn low_width_zero_makes_the_bass_mono_and_leaves_the_highs() {
    let n = 96_000;
    let fc = 120.0f32;
    let p = WidthParams {
        crossover_hz: fc,
        low: 0.0,
        high: 1.0,
        stereoize: 0.0,
    };
    // A pure side signal at 30, 60, 1,000 and 5,000 Hz: how much side is left.
    for (hz, want_db) in [(30.0, -46.0), (60.0, -23.0), (1_000.0, 0.0), (5_000.0, 0.0)] {
        let x = sine(hz, n, 0.5);
        let neg: Vec<f32> = x.iter().map(|v| -v).collect();
        let mut w = Width::new(SR);
        let (ol, or) = run(&mut w, &p, &x, &neg);
        let side: Vec<f32> = ol.iter().zip(&or).map(|(a, b)| (a - b) * 0.5).collect();
        let mid: Vec<f32> = ol.iter().zip(&or).map(|(a, b)| (a + b) * 0.5).collect();
        let tail = n / 2..n;
        let left = db(energy(&side[tail.clone()]) / energy(&x[tail.clone()]));
        if want_db < 0.0 {
            assert!(left <= want_db, "{hz} Hz: side at {left:.1} dB");
        } else {
            assert!(left.abs() < 0.1, "{hz} Hz: side at {left:.2} dB");
        }
        // Nothing of the side leaks into the mid.
        assert!(energy(&mid[tail]) < 1e-12, "{hz} Hz: mid");
    }
}

#[test]
fn stereoize_decorrelates_mono_highs_and_keeps_the_mono_bass_and_mono_sum() {
    let n = 96_000;
    let x = noise(9, n, 0.5);
    let fc = 200.0f32;
    let p = WidthParams {
        crossover_hz: fc,
        low: 0.0,
        high: 1.0,
        stereoize: 1.0,
    };
    let mut w = Width::new(SR);
    let (ol, or) = run(&mut w, &p, &x, &x);
    let tail = n / 4..n;
    let (ol, or) = (&ol[tail.clone()], &or[tail.clone()]);
    let rho = correlation(ol, or);
    // Mono white noise: the input's correlation is 1; most of its energy is above the crossover, where the side now
    // carries a decorrelated copy of the same energy.
    assert!(rho < 0.15, "broadband correlation {rho}");
    // The side holds only the highs: below fc/4 the side is at least 40 dB under the mid.
    let lp = |v: &[f32]| -> Vec<f32> {
        // A plain LR4 low-pass at fc/4 (two Butterworth sections), for the measurement only.
        let c = Coeffs::new(fc / 4.0, K_BUTTERWORTH, SR);
        let (mut s1, mut s2) = (State::ZERO, State::ZERO);
        v.iter()
            .map(|&x| {
                let (_, a) = s1.solve(c.a1, c.a2, c.a3, x);
                s2.solve(c.a1, c.a2, c.a3, a).1
            })
            .collect()
    };
    let side: Vec<f32> = ol.iter().zip(or).map(|(a, b)| (a - b) * 0.5).collect();
    let mid: Vec<f32> = ol.iter().zip(or).map(|(a, b)| (a + b) * 0.5).collect();
    let low_side = db(energy(&lp(&side)) / energy(&lp(&mid)));
    assert!(
        low_side < -40.0,
        "low-band side energy {low_side:.1} dB re the mid"
    );
    // The mono sum is the unity stage's.
    let mut u = Width::new(SR);
    let (ul, ur) = run(
        &mut u,
        &WidthParams {
            crossover_hz: fc,
            ..WidthParams::UNITY
        },
        &x,
        &x,
    );
    let (ul, ur) = (&ul[tail.clone()], &ur[tail]);
    let worst = ol
        .iter()
        .zip(or)
        .zip(ul.iter().zip(ur))
        .map(|((a, b), (c, d))| (f64::from(a + b) - f64::from(c + d)).abs())
        .fold(0.0, f64::max);
    assert!(worst < 1e-5, "mono sums differ by {worst}");
}

#[test]
fn idle_skips_silence_and_wakes_at_the_blocks_own_values() {
    let mut w = Width::new(SR);
    assert!(w.is_idle());
    let p = WidthParams {
        crossover_hz: 300.0,
        low: 0.5,
        high: 1.5,
        stereoize: 0.3,
    };
    let mut z = [0.0f32; B];
    let mut z2 = [0.0f32; B];
    w.process(&p, &mut z, &mut z2);
    assert!(w.is_idle());
    assert_eq!(z, [0.0; B]);
    // A burst, then silence until it goes idle again.
    let x = noise(5, 4_096, 0.3);
    let (mut l, mut r) = (x.clone(), x.clone());
    l.extend(vec![0.0; 48_000]);
    r.extend(vec![0.0; 48_000]);
    let (ol, _) = run(&mut w, &p, &l, &r);
    assert!(w.is_idle(), "back to idle after the burst");
    assert!(ol[4_096..].iter().rev().take(1_000).all(|v| *v == 0.0));
    // From idle, a stage that was fed zeros and one that skipped them give the same bits.
    let mut a = w.clone();
    let mut b = w.clone();
    for _ in 0..100 {
        let (mut zl, mut zr) = ([0.0f32; B], [0.0f32; B]);
        a.process(&p, &mut zl, &mut zr);
    }
    let y = noise(6, 4_096, 0.3);
    let q = WidthParams {
        crossover_hz: 90.0,
        ..p
    };
    assert_eq!(run(&mut a, &q, &y, &y), run(&mut b, &q, &y, &y));
}

#[test]
fn copy_and_take_carry_everything() {
    let p = WidthParams {
        crossover_hz: 150.0,
        low: 0.0,
        high: 1.4,
        stereoize: 0.6,
    };
    let x = noise(7, 8_192, 0.4);
    let y = noise(8, 8_192, 0.4);
    let mut a = Width::new(SR);
    run(&mut a, &p, &x, &y);
    let mut b = Width::new(SR);
    assert!(b.copy_state_from(&a));
    let mut c = Width::new(SR);
    let mut a_moved = a.clone();
    assert!(c.take_state_from(&mut a_moved));
    let z = noise(9, 4_096, 0.4);
    let want = run(&mut a, &p, &z, &x[..4_096]);
    assert_eq!(run(&mut b, &p, &z, &x[..4_096]), want);
    assert_eq!(run(&mut c, &p, &z, &x[..4_096]), want);
    assert!(!Width::new(44_100.0).copy_state_from(&a));
}

#[test]
fn nan_and_huge_input_stay_finite_and_the_tail_never_goes_subnormal() {
    let mut w = Width::new(SR);
    let p = WidthParams {
        crossover_hz: 80.0,
        low: 2.0,
        high: 2.0,
        stereoize: 1.0,
    };
    let mut l = noise(10, 2_048, 1.0);
    let mut r = noise(11, 2_048, 1.0);
    l[100] = f32::NAN;
    r[200] = f32::INFINITY;
    l[300] = 1e30;
    l.extend(vec![0.0; 96_000]);
    r.extend(vec![0.0; 96_000]);
    let (mut ol, mut or) = (l.clone(), r.clone());
    let (lc, _) = ol.as_chunks_mut::<B>();
    let (rc, _) = or.as_chunks_mut::<B>();
    for (k, (bl, br)) in lc.iter_mut().zip(rc.iter_mut()).enumerate() {
        w.process::<B>(&p, bl, br);
        assert_eq!(w.count_subnormals(), 0, "block {k}");
    }
    assert!(ol.iter().chain(&or).all(|v| v.is_finite()));
    assert!(ol.iter().chain(&or).all(|v| !v.is_subnormal()));
    assert!(w.is_idle());
}

#[test]
fn a_crossover_sweep_stays_bounded() {
    // The crossover moved every block from 20 Hz to 2 kHz and back on full-scale noise: no blow-up.
    let mut w = Width::new(SR);
    let x = noise(12, 96_000, 1.0);
    let y = noise(13, 96_000, 1.0);
    let (mut ol, mut or) = (x.clone(), y.clone());
    let (lc, _) = ol.as_chunks_mut::<B>();
    let (rc, _) = or.as_chunks_mut::<B>();
    for (k, (bl, br)) in lc.iter_mut().zip(rc.iter_mut()).enumerate() {
        let t = (k % 200) as f32 / 200.0;
        let tri = if t < 0.5 { 2.0 * t } else { 2.0 - 2.0 * t };
        let p = WidthParams {
            crossover_hz: 20.0 * math::powf(100.0, tri),
            low: 0.0,
            high: 2.0,
            stereoize: 1.0,
        };
        w.process::<B>(&p, bl, br);
    }
    let peak = ol.iter().chain(&or).fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak < 8.0, "peak {peak}");
}
