use super::*;
use crate::alias::{Measure, alias_db};
use crate::wavetable::{LEVELS, alias_limit, level_len};

const SR: f32 = 48_000.0;
const N: usize = 32;

/// A still segment at `hz` with the given `Rd`: no tilt, no breath, no irregularity.
fn still(t: &Table, hz: f32, rd: f32) -> Segment<'_, N> {
    let dt = hz / SR;
    let fp = frame_pos(rd);
    Segment {
        table: t,
        limit: alias_limit(SR),
        dt: [dt, dt],
        frame_pos: [fp, fp],
        tilt: [0.0, 0.0],
        breath: [0.0, 0.0],
        pulse: [0.5, 0.5],
        flutter: 0.0,
        flutter_step: flutter_steps(N, SR),
        jitter: 0.0,
        shimmer: 0.0,
    }
}

fn render(v: &mut Voice, s: &Segment<'_, N>, samples: usize) -> Vec<f32> {
    let mut x = Vec::with_capacity(samples + N);
    let mut out = [0.0; N];
    while x.len() < samples {
        v.render(s, &mut out);
        x.extend_from_slice(&out);
    }
    x.truncate(samples);
    x
}

fn sq(x: f64) -> f64 {
    x * x
}

fn db(x: f64) -> f64 {
    10.0 * math::log10(x)
}

#[test]
fn fants_regressions_give_the_published_shapes() {
    // Rd 1.0: Ra 0.038, Rk 0.342; Eq. 4 solved for Rg, then Fig. 1's definitions.
    let lf = Lf::from_rd(1.0);
    assert!((lf.ta - 0.038).abs() < 1e-12);
    let rk = (lf.te - lf.tp) / lf.tp;
    assert!((rk - 0.342).abs() < 1e-12, "Rk {rk}");
    // Eq. 4 gives the Rd back for every frame.
    for f in 0..FRAMES {
        let rd = rd_of_frame(f);
        let lf = Lf::from_rd(rd);
        let (ra, rk, rg) = (lf.ta, (lf.te - lf.tp) / lf.tp, 1.0 / (2.0 * lf.tp));
        let back = (0.5 + 1.2 * rk) * (rk / (4.0 * rg) + ra) / 0.11;
        assert!((back - rd).abs() < 1e-12 * rd, "frame {f}: {back} vs {rd}");
        // The open quotient grows from pressed to breathy and stays inside the period.
        assert!(lf.tp < lf.te && lf.te + lf.ta < 1.0, "frame {f}: {lf:?}");
    }
    // Values from the prototype (scratch py/lf.py, scipy's brentq), to 4 digits.
    let pressed = Lf::from_rd(0.3);
    let breathy = Lf::from_rd(2.7);
    for (got, want) in [
        (pressed.te, 0.3522),
        (pressed.eps, 227.3),
        (pressed.alpha, 10.04),
        (lf.tp, 0.4844),
        (lf.te, 0.6500),
        (lf.eps, 26.31),
        (lf.alpha, 2.81),
        (breathy.te, 0.7870),
        (breathy.eps, 6.06),
        (breathy.alpha, 0.42),
    ] {
        assert!(((got - want) / want).abs() < 5e-3, "{got} vs {want}");
    }
}

#[test]
fn the_pulse_meets_the_lf_constraints() {
    for f in 0..FRAMES {
        let lf = Lf::from_rd(rd_of_frame(f));
        // E(0) = 0, E(Te) = −Ee = −1, continuous at Te, E(1) = 0.
        assert!(lf.derivative(0.0).abs() < 1e-12);
        assert!((lf.derivative(lf.te) + 1.0).abs() < 1e-9, "frame {f}");
        let after = lf.derivative(lf.te + 1e-12);
        assert!((after + 1.0).abs() < 1e-6, "frame {f}: {after}");
        assert!(lf.derivative(1.0 - 1e-15).abs() < 1e-9);
        // The flow returns to zero (the area balance) and peaks at Tp.
        assert!(lf.flow(1.0 - 1e-15).abs() < 1e-9, "frame {f}");
        let peak = lf.flow_peak();
        for i in 0..1000 {
            assert!(lf.flow(f64::from(i) / 1000.0) <= peak + 1e-12);
        }
        // ε solves its equation.
        let g = lf.eps * lf.ta - 1.0 + math::exp(-lf.eps * (1.0 - lf.te));
        assert!(g.abs() < 1e-12, "frame {f}: {g}");
    }
}

#[test]
fn closed_form_coefficients_match_numeric_integration() {
    const M: usize = 1 << 17;
    for rd in [0.3, 1.0, 2.7] {
        let lf = Lf::from_rd(rd);
        // Midpoint rule over one period; the samples' phasors turn by a multiplication per step, renormalised.
        let e: Vec<f64> = (0..M)
            .map(|n| lf.derivative((n as f64 + 0.5) / M as f64))
            .collect();
        let c1 = lf.coefficient(1).norm_sqr().sqrt();
        let mut worst = 0.0f64;
        for k in 1..=40 {
            let (mut re, mut im) = (0.0, 0.0);
            for (n, x) in e.iter().enumerate() {
                let a = -2.0 * PI * k as f64 * (n as f64 + 0.5) / M as f64;
                re += x * math::cos(a);
                im += x * math::sin(a);
            }
            let c = lf.coefficient(k);
            let err = (sq(c.re - re / M as f64) + sq(c.im - im / M as f64)).sqrt();
            worst = worst.max(err / c1);
        }
        assert!(worst < 1e-6, "Rd {rd}: {worst:e}");
    }
}

#[test]
fn neighbouring_frames_cross_fade_close_to_the_exact_pulse() {
    // Half way between two frames the voice plays the average of their (aligned, scaled) coefficients; compare it
    // with the exact pulse at the Rd half way in frame position.
    let reference = Lf::from_rd(RD_REFERENCE).power();
    let scaled = |rd: f64| {
        let lf = Lf::from_rd(rd);
        let g = (reference / lf.power()).sqrt().min(1.0);
        lf.aligned_coefficients()
            .into_iter()
            .map(|c| c.scale(g))
            .collect::<Vec<_>>()
    };
    let mut worst = 0.0f64;
    let mut dip = 0.0f64;
    for f in 0..FRAMES - 1 {
        let (a, b) = (scaled(rd_of_frame(f)), scaled(rd_of_frame(f + 1)));
        let mid =
            f64::from(RD_MIN) * math::exp(LN_RD_SPAN * (f as f64 + 0.5) / (FRAMES - 1) as f64);
        let exact = scaled(mid);
        let top = exact.iter().map(|c| c.norm_sqr()).fold(0.0, f64::max);
        let (mut p_mix, mut p_exact) = (0.0, 0.0);
        for k in 0..100 {
            let m = a[k].add(b[k]).scale(0.5);
            p_mix += m.norm_sqr();
            p_exact += exact[k].norm_sqr();
            if exact[k].norm_sqr() > top * 1e-5 {
                worst = worst.max(db(m.norm_sqr() / exact[k].norm_sqr()).abs());
            }
        }
        dip = dip.min(db(p_mix / p_exact));
    }
    eprintln!("cross-fade: worst harmonic {worst:.2} dB, level {dip:.3} dB");
    assert!(worst < 0.8, "{worst} dB");
    assert!(dip > -0.05, "{dip} dB");
}

#[test]
fn the_table_has_its_shape_size_and_level() {
    let t = Table::shared();
    // 25 frames × 20,507 floats, plus 25 envelopes of 129.
    let frame_floats: usize = (0..LEVELS).map(|l| level_len(l) + 3).sum();
    assert_eq!(t.bytes(), (FRAMES * frame_floats + FRAMES * ENV_ROW) * 4);
    eprintln!("table: {} bytes", t.bytes());
    // Breathier than the reference: equal power; pressed: Ee = 1.
    let ms = |f: usize| {
        let row = t.frames().row(f, 0);
        let n = level_len(0);
        row[1..=n]
            .iter()
            .map(|&x| f64::from(x) * f64::from(x))
            .sum::<f64>()
            / n as f64
    };
    let reference = (0..FRAMES)
        .find(|&f| rd_of_frame(f) >= RD_REFERENCE - 1e-9)
        .expect("Rd 1 is in the range");
    for f in 0..FRAMES {
        let rel = db(ms(f) / ms(reference));
        if rd_of_frame(f) >= RD_REFERENCE - 1e-9 {
            assert!(rel.abs() < 0.01, "frame {f}: {rel:.3} dB");
            assert!(t.gain(f) <= 1.0);
        } else {
            assert!(t.gain(f) == 1.0 && rel < 0.0, "frame {f}: {rel:.3} dB");
        }
    }
    let peak = (0..FRAMES)
        .flat_map(|f| t.frames().row(f, 0).iter().copied())
        .fold(0.0f32, |m, x| m.max(x.abs()));
    eprintln!(
        "peak {peak:.3}; reference RMS {:.2} dBFS; pressed {:.2} dB",
        db(ms(reference)),
        db(ms(0) / ms(reference))
    );
    assert!(peak > 0.9 && peak < 1.3, "peak {peak}");
    // The closure (the negative peak) is at phase 0.75 in every frame.
    for f in 0..FRAMES {
        let row = &t.frames().row(f, 0)[1..=level_len(0)];
        let (i, _) =
            row.iter().enumerate().fold(
                (0, f32::MAX),
                |(bi, bv), (i, &v)| if v < bv { (i, v) } else { (bi, bv) },
            );
        let at = i as f32 / level_len(0) as f32;
        assert!((at - CLOSURE).abs() < 0.01, "frame {f}: closure at {at}");
    }
    // The envelopes: 0 to 1, open where the pulse is.
    for f in 0..FRAMES {
        let row = t.env_row(f);
        assert_eq!(row[ENV_POINTS], row[0]);
        assert!(row.iter().all(|&u| (0.0..=1.0).contains(&u)));
        assert!(row.iter().any(|&u| u > 0.99));
        // The flow is least between the closure and the next opening (Te later); pressed voices are shut there
        // for most of the cycle, breathy ones only just reach zero at the period's end (the LF model's Tc = T0).
        let te = Lf::from_rd(rd_of_frame(f)).te as f32;
        let (i, low) =
            row[..ENV_POINTS]
                .iter()
                .enumerate()
                .fold(
                    (0, f32::MAX),
                    |(bi, bv), (i, &v)| if v < bv { (i, v) } else { (bi, bv) },
                );
        let mut after = i as f32 / ENV_POINTS as f32 - CLOSURE;
        if after < 0.0 {
            after += 1.0;
        }
        assert!(
            low < 0.01 && after <= 1.0 - te + 1.0 / ENV_POINTS as f32,
            "frame {f}: {low} at +{after}"
        );
    }
}

#[test]
fn the_table_is_pinned() {
    // The table is the same on every platform (f64, pinned libm, the compiler's fixed order); pin it so a change
    // anywhere in the chain shows. Golden cases pin the voice.
    let t = Table::shared();
    assert_eq!(t.fingerprint(), Table::build().fingerprint());
    eprintln!("fingerprint {:#018x}", t.fingerprint());
    assert_eq!(t.fingerprint(), PINNED);
}

/// [`Table::fingerprint`] on `x86_64` (2026-12-15).
const PINNED: u64 = 0xd5ea_4e39_ff4a_0e84;

#[test]
fn the_tables_are_band_limited_when_played() {
    let t = Table::shared();
    let mut worst = f64::NEG_INFINITY;
    for rd in [0.3f32, 1.0, 2.7] {
        for key in [36.0f32, 48.0, 60.0, 67.0, 79.0, 91.0] {
            let hz = 440.0 * math::powf(2.0, (key - 69.0) / 12.0);
            let s = still(&t, hz, rd);
            let mut v = Voice::new(1, 0.0);
            let x = render(&mut v, &s, crate::alias::FFT_LEN + 4096);
            let a = alias_db(&x, f64::from(hz), f64::from(SR), &Measure::REPORT_02);
            worst = worst.max(a);
            assert!(a < -85.0, "Rd {rd} key {key}: {a:.1} dB");
        }
    }
    eprintln!("worst alias {worst:.1} dB");
}

#[test]
fn renders_are_deterministic_and_the_breath_moves_nothing_else() {
    let t = Table::shared();
    let mut s = still(&t, 196.0, 1.0);
    s.jitter = 0.01 / MEAN_ABS_DIFF;
    s.shimmer = 0.3 / (DB_PER_NEPER * MEAN_ABS_DIFF);
    s.flutter = 0.002;
    s.tilt = [0.3, 0.3];
    let dry = render(&mut Voice::new(7, 0.0), &s, 48_000);
    assert_eq!(dry, render(&mut Voice::new(7, 0.0), &s, 48_000));
    assert_ne!(dry, render(&mut Voice::new(8, 0.0), &s, 48_000));
    // With breath the voice's own streams and state are unchanged: the difference is the noise alone.
    let mut a = Voice::new(7, 0.0);
    let mut b = Voice::new(7, 0.0);
    let mut sb = s;
    sb.breath = [0.2, 0.2];
    let x = render(&mut a, &s, 48_000);
    let y = render(&mut b, &sb, 48_000);
    assert_eq!(a.phase.to_bits(), b.phase.to_bits());
    assert_eq!(a.jit.to_bits(), b.jit.to_bits());
    assert_eq!(a.gain, b.gain);
    assert_eq!(a.tilt.to_bits(), b.tilt.to_bits());
    assert_eq!(a.periods, b.periods);
    assert_eq!(a.gains, b.gains);
    assert_eq!(a.breath, b.breath);
    // The noise's power is the breath's: a fifth of a full-scale white noise (variance 1/3).
    let p = x
        .iter()
        .zip(&y)
        .map(|(a, b)| sq(f64::from(b - a)))
        .sum::<f64>()
        / x.len() as f64;
    let want = 0.04 / 3.0;
    assert!(db(p / want).abs() < 0.2, "{:.2} dB", db(p / want));
}

#[test]
fn the_breath_follows_the_glottal_flow() {
    let t = Table::shared();
    let hz = 130.0;
    let rd = 1.0;
    let mut quiet = still(&t, hz, rd);
    quiet.breath = [0.0, 0.0];
    let mut loud = quiet;
    loud.breath = [0.3, 0.3];
    // Phase-locked: no irregularity, so sample n's phase is known; bin the noise power by phase.
    for depth in [0.0f32, 0.5, 1.0] {
        quiet.pulse = [depth, depth];
        loud.pulse = [depth, depth];
        let x = render(&mut Voice::new(3, 0.0), &quiet, 480_000);
        let y = render(&mut Voice::new(3, 0.0), &loud, 480_000);
        let mut bins = [(0.0f64, 0usize); 16];
        let dt = hz / SR;
        let mut ph = 0.0f32;
        for (a, b) in x.iter().zip(&y) {
            let k = (ph * 16.0) as usize;
            bins[k].0 += sq(f64::from(b - a));
            bins[k].1 += 1;
            ph += dt;
            if ph >= 1.0 {
                ph -= 1.0;
            }
        }
        let p: Vec<f64> = bins.iter().map(|(s, n)| s / *n as f64).collect();
        let mean = p.iter().sum::<f64>() / 16.0;
        let max = p.iter().copied().fold(0.0, f64::max);
        let min = p.iter().copied().fold(f64::MAX, f64::min);
        eprintln!(
            "pulse {depth}: power {:.2} dB of the breath's, max/min {:.1} dB",
            db(mean / (0.09 / 3.0)),
            db(max / min.max(1e-30))
        );
        assert!(db(mean / (0.09 / 3.0)).abs() < 0.3);
        match depth {
            0.0 => assert!(db(max / min) < 0.5),
            // Klatt's 50 %: half the amplitude where the flow is zero, so 6 dB below the flow's peak.
            0.5 => assert!(db(max / min) > 5.5),
            _ => assert!(min < max * 1e-3),
        }
        // The loudest bin is in the open phase (before the closure at 0.75), the quietest after it.
        let loudest = p.iter().position(|&x| x == max).expect("a bin");
        if depth > 0.0 {
            assert!((4..12).contains(&loudest), "loudest bin {loudest}");
        }
    }
}

#[test]
fn the_jitter_and_shimmer_are_the_local_measures() {
    // The draw's mean absolute difference, by drawing.
    let mut r = Rng::new(11);
    let n = 400_000;
    let mut prev = draw(&mut r);
    let (mut sum, mut sq) = (0.0f64, 0.0f64);
    for _ in 0..n {
        let x = draw(&mut r);
        sum += f64::from((x - prev).abs());
        sq += f64::from(x * x);
        prev = x;
    }
    let c = sum / f64::from(n);
    assert!((c / f64::from(MEAN_ABS_DIFF) - 1.0).abs() < 0.005, "{c}");
    assert!((sq / f64::from(n) - 1.0).abs() < 0.01);

    // Through the voice: closure to closure, measured on the rendered pulse at Rd 2.7 (a broad negative peak whose
    // minimum a parabola finds well).
    let t = Table::shared();
    let hz = 130.0;
    let mut s = still(&t, hz, 2.7);
    let jitter = 0.01;
    let shimmer_db = 0.4;
    s.jitter = jitter / MEAN_ABS_DIFF;
    s.shimmer = shimmer_db / (DB_PER_NEPER * MEAN_ABS_DIFF);
    let x = render(&mut Voice::new(5, 0.0), &s, 48_000 * 20);
    let period = SR / hz;
    let mut minima = Vec::new();
    let mut i = 1;
    while i + 1 < x.len() {
        let w = (period * 0.3) as usize;
        if x[i] < x[i - 1] && x[i] <= x[i + 1] && x[i] < -0.3 {
            let lo = i.saturating_sub(w);
            let hi = (i + w).min(x.len() - 1);
            if x[lo..=hi].iter().all(|&v| v >= x[i]) {
                let (a, b, c) = (x[i - 1], x[i], x[i + 1]);
                let off = 0.5 * (a - c) / (a - 2.0 * b + c);
                let depth = b - 0.25 * (a - c) * off;
                minima.push((i as f32 + off, -depth));
                i += w;
                continue;
            }
        }
        i += 1;
    }
    let periods: Vec<f32> = minima.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let mean = periods.iter().sum::<f32>() / periods.len() as f32;
    let local = periods.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>()
        / (periods.len() - 1) as f32
        / mean;
    let shim = minima
        .windows(2)
        .map(|w| (20.0 * math::log10f(w[1].1 / w[0].1)).abs())
        .sum::<f32>()
        / (minima.len() - 1) as f32;
    eprintln!(
        "{} cycles: mean period {mean:.2} samples (nominal {period:.2}), local jitter {:.3} %, local shimmer {shim:.3} dB",
        periods.len(),
        local * 100.0
    );
    assert!((mean / period - 1.0).abs() < 0.002);
    assert!((local / jitter - 1.0).abs() < 0.1, "jitter {local}");
    assert!((shim / shimmer_db - 1.0).abs() < 0.15, "shimmer {shim}");
}

#[test]
fn the_flutter_is_klatts() {
    let t = Table::shared();
    let mut s = still(&t, 200.0, 1.0);
    // FL 25 %: each sine at 25 / 5000 of the frequency.
    s.flutter = 25.0 / 5000.0;
    let mut v = Voice::new(9, 0.0);
    let mut out = [0.0; N];
    let mut f = Vec::new();
    for _ in 0..(48_000 * 60 / N) {
        v.render(&s, &mut out);
        f.push(v.flutter_factor);
    }
    let cents: Vec<f64> = f
        .iter()
        .map(|&x| 1200.0 * math::log2(f64::from(x)))
        .collect();
    let rms = (cents.iter().map(|c| c * c).sum::<f64>() / cents.len() as f64).sqrt();
    let peak = cents.iter().fold(0.0f64, |m, c| m.max(c.abs()));
    eprintln!("flutter 25 %: {rms:.1} cents RMS, {peak:.1} peak");
    // Three unit sines: RMS √(3/2), peak below 3; 0.005 of the frequency is 8.66 cents.
    assert!((rms / (8.66 * 1.5f64.sqrt()) - 1.0).abs() < 0.05, "{rms}");
    assert!(peak < 3.0 * 8.67);
    // Off: exactly 1, so the voice plays the pitch.
    s.flutter = 0.0;
    v.render(&s, &mut out);
    v.render(&s, &mut out);
    assert_eq!(v.flutter_factor, 1.0);
}

#[test]
fn the_tilt_is_tl_db_down_at_3k() {
    for sr in [44_100.0f32, 48_000.0, 96_000.0] {
        let c = tilt_cos(sr);
        assert_eq!(tilt_pole(0.0, c), 0.0);
        assert_eq!(tilt_pole(-3.0, c), 0.0);
        for tl in [1.0f32, 3.0, 6.0, 12.0, 24.0, 40.0] {
            let a = f64::from(tilt_pole(tl, c));
            assert!((0.0..1.0).contains(&a));
            // |H|² of (1 − a) / (1 − a z⁻¹) at 3 kHz.
            let h = sq(1.0 - a) / (1.0 - 2.0 * a * c + a * a);
            assert!(
                (db(h) + f64::from(tl)).abs() < 1e-3,
                "{sr} Hz, TL {tl}: {}",
                db(h)
            );
        }
    }
}

#[test]
fn a_tilt_of_zero_is_the_identity_and_the_state_stays_normal() {
    let t = Table::shared();
    let s = still(&t, 220.0, 0.8);
    let mut z = s;
    z.tilt = [0.0, 0.0];
    assert_eq!(
        render(&mut Voice::new(2, 0.0), &s, 4800),
        render(&mut Voice::new(2, 0.0), &z, 4800)
    );
    let mut v = Voice::new(2, 0.0);
    let mut low = s;
    low.tilt = [0.99, 0.99];
    render(&mut v, &low, 48_000);
    assert!(!v.has_subnormal());
}

#[test]
fn rd_and_level_moves_are_smooth() {
    // Rd swept over the whole range in 0.2 s and back, pitch held: no sample-to-sample step larger than the
    // still pulses' own (the pulse's sharpest edge).
    let t = Table::shared();
    let hz = 220.0;
    let still_steps = |rd: f32| {
        let x = render(&mut Voice::new(4, 0.0), &still(&t, hz, rd), 4800);
        x.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    let bound = still_steps(0.3).max(still_steps(2.7));
    let mut v = Voice::new(4, 0.0);
    let mut out = [0.0; N];
    let segs = 9600 / N;
    let mut x = Vec::new();
    for i in 0..2 * segs {
        let pos = |j: usize| {
            let u = if j <= segs { j } else { 2 * segs - j };
            (FRAMES - 1) as f32 * u as f32 / segs as f32
        };
        let mut s = still(&t, hz, 1.0);
        s.frame_pos = [pos(i), pos(i + 1)];
        v.render(&s, &mut out);
        x.extend_from_slice(&out);
    }
    let worst = x
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    eprintln!("sweep: largest step {worst:.4}, still pulses' {bound:.4}");
    assert!(worst <= bound * 1.05);
}

#[test]
fn the_frame_position_maps_rd() {
    assert_eq!(frame_pos(0.3), 0.0);
    assert_eq!(frame_pos(0.1), 0.0);
    assert_eq!(frame_pos(10.0), (FRAMES - 1) as f32);
    assert!((frame_pos(2.7) - (FRAMES - 1) as f32).abs() < 1e-4);
    assert!((frame_pos(0.9) - 12.0).abs() < 1e-4);
    for f in 0..FRAMES {
        assert!((frame_pos(rd_of_frame(f) as f32) - f as f32).abs() < 1e-3);
    }
}
