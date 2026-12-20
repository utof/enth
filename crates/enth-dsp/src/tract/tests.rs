//! White-box tests of the vocal tract (lane V3F, 2026-12-20): each path against its closed form, the consonant bands'
//! edges, the breath's own widths and gains, the order of the centres, the cascade's ceiling, silence and pass-through,
//! the noise stream, linearity, and stability under jumping controls. Written in a low-compute lane and not run there:
//! the lane's VERIFY.md lists them.

use super::*;
use crate::alias::fft;
use crate::util::rng::Rng;

const SR: f32 = 48_000.0;

/// The catalogue's defaults: an 'a' through the cascade, Klatt's median widths, the breath twice as wide, the first
/// consonant band a 4-octave 'th' at 6 kHz, the second off.
fn defaults() -> Shape {
    Shape {
        formants: [850.0, 1_610.0, 2_700.0, 3_300.0],
        widths: [70.0, 100.0, 140.0, 250.0],
        shift: 0.0,
        breath_width: 2.0,
        breath_db: [0.0; FORMANTS],
        bands: [
            Band {
                freq: 6_000.0,
                width: 4.0,
                level_db: 0.0,
            },
            Band {
                freq: 3_000.0,
                width: 1.5,
                level_db: vocal::LEVEL_OFF_DB,
            },
        ],
    }
}

fn seg(t: Tuning, mix: f32, voice: f32, breath: f32, consonant: f32) -> Segment {
    Segment {
        from: t,
        to: t,
        mix: [mix; 2],
        voice: [voice; 2],
        breath: [breath; 2],
        consonant: [consonant; 2],
    }
}

/// A shape drawn over the catalogue's ranges.
fn random_shape(rng: &mut Rng) -> Shape {
    let formants = [
        rng.range_f32(100.0, 1_000.0),
        rng.range_f32(400.0, 4_000.0),
        rng.range_f32(1_000.0, 4_000.0),
        rng.range_f32(2_000.0, 5_000.0),
    ];
    let widths = [
        20.0 * math::exp2f(rng.range_f32(0.0, 5.64)),
        20.0 * math::exp2f(rng.range_f32(0.0, 5.64)),
        20.0 * math::exp2f(rng.range_f32(0.0, 5.64)),
        20.0 * math::exp2f(rng.range_f32(0.0, 5.64)),
    ];
    let shift = rng.range_f32(-24.0, 24.0);
    let breath_width = math::exp2f(rng.range_f32(0.0, 3.0));
    let breath_db = [
        rng.range_f32(-60.0, 12.0),
        rng.range_f32(-60.0, 12.0),
        rng.range_f32(-60.0, 12.0),
        rng.range_f32(-60.0, 12.0),
    ];
    let mut draw_band = || Band {
        freq: 1_000.0 * math::exp2f(rng.range_f32(0.0, 4.0)),
        width: rng.range_f32(0.5, 6.0),
        level_db: rng.range_f32(-60.0, 12.0),
    };
    let bands = [draw_band(), draw_band()];
    Shape {
        formants,
        widths,
        shift,
        breath_width,
        breath_db,
        bands,
    }
}

/// `n` samples of the vowel path's impulse response (voice and mix at 100 %, no noise).
fn vowel_impulse(t: Tuning, n: usize) -> Vec<f64> {
    let mut st = State::new(1);
    let mut out = Vec::with_capacity(n);
    let mut first = true;
    while out.len() < n {
        let mut io = [0.0f32; 32];
        if first {
            io[0] = 1.0;
            first = false;
        }
        process_block(&mut st, &seg(t, 1.0, 1.0, 0.0, 0.0), &mut io);
        out.extend(io.iter().map(|&x| f64::from(x)));
    }
    out
}

/// `n` samples of a parallel branch's impulse response (`sections` and `out` at amount 1), through the loop the
/// noise takes.
fn parallel_impulse<const M: usize>(sections: &[Coeffs; M], out: &[f32; M], n: usize) -> Vec<f64> {
    let mut st = [[0.0f32; 2]; M];
    let mut res = Vec::with_capacity(n);
    let mut first = true;
    while res.len() < n {
        let mut nz = [0.0f32; 32];
        if first {
            nz[0] = 1.0;
            first = false;
        }
        let mut wet = [0.0f32; 32];
        run_parallel::<false, M, 32>(
            &mut st,
            (sections, out),
            (sections, out),
            [1.0, 1.0],
            &nz,
            &mut wet,
        );
        res.extend(wet.iter().map(|&x| f64::from(x)));
    }
    res
}

/// The worst |measured − closed form| in dB of an impulse response against `want(f)` (linear magnitude), between
/// `lo` and `hi` Hz, wherever the closed form is above −90 dB (below it the f32 response's rounding floor shows).
fn worst_db(mut re: Vec<f64>, want: impl Fn(f64) -> f64, lo: f64, hi: f64) -> f64 {
    let n = re.len();
    let mut im = vec![0.0f64; n];
    fft(&mut re, &mut im);
    let mut worst = 0.0f64;
    for j in 1..n / 2 {
        let f = j as f64 * f64::from(SR) / n as f64;
        let w = 20.0 * math::log10(want(f));
        if !(lo..=hi).contains(&f) || w < -90.0 {
            continue;
        }
        let got = 10.0 * math::log10(re[j] * re[j] + im[j] * im[j]);
        worst = worst.max((got - w).abs());
    }
    worst
}

/// The −3 dB width in Hz of a single peak of `resp` near `centre` (a log grid of 40,000 points over an octave each
/// side, interpolated linearly in frequency at each crossing).
fn peak_width(resp: impl Fn(f64) -> f64, centre: f64) -> f64 {
    let grid: Vec<(f64, f64)> = (0..40_000)
        .map(|i| {
            let f = centre * 0.5 * math::exp2(f64::from(i) / 40_000.0 * 2.0);
            (f, resp(f))
        })
        .collect();
    let (top, peak) =
        grid.iter().enumerate().fold(
            (0, 0.0f64),
            |(bi, bv), (i, &(_, v))| {
                if v > bv { (i, v) } else { (bi, bv) }
            },
        );
    let level = peak * core::f64::consts::FRAC_1_SQRT_2;
    let cross = |a: (f64, f64), b: (f64, f64)| a.0 + (b.0 - a.0) * (level - a.1) / (b.1 - a.1);
    let lo = (1..=top)
        .rev()
        .find(|&i| grid[i - 1].1 < level)
        .map(|i| cross(grid[i - 1], grid[i]))
        .expect("a lower edge in range");
    let hi = (top..grid.len() - 1)
        .find(|&i| grid[i + 1].1 < level)
        .map(|i| cross(grid[i], grid[i + 1]))
        .expect("an upper edge in range");
    hi - lo
}

#[test]
fn the_vowel_is_its_closed_form() {
    let mut worst = 0.0f64;
    for (formants, widths, shift) in [
        (
            [850.0f32, 1_610.0, 2_700.0, 3_300.0],
            [70.0f32, 100.0, 140.0, 250.0],
            0.0f32,
        ),
        (
            [260.0, 2_070.0, 3_020.0, 3_500.0],
            [60.0, 90.0, 150.0, 200.0],
            0.0,
        ),
        (
            [350.0, 900.0, 2_200.0, 3_000.0],
            [40.0, 300.0, 60.0, 500.0],
            -5.0,
        ),
        (
            [500.0, 1_500.0, 3_900.0, 4_800.0],
            [200.0, 25.0, 400.0, 30.0],
            3.0,
        ),
    ] {
        let s = Shape {
            formants,
            widths,
            shift,
            ..defaults()
        };
        let t = Tuning::new(&s, SR);
        let w = worst_db(
            vowel_impulse(t, 1 << 16),
            |f| tract_response(&t, f, f64::from(SR)),
            50.0,
            10_000.0,
        );
        worst = worst.max(w);
    }
    eprintln!("vowel against its closed form: worst {worst:.4} dB");
    assert!(worst < 0.1, "{worst}");
}

#[test]
fn the_breath_and_the_consonant_are_their_closed_forms() {
    let mut rng = Rng::new(3);
    let mut shapes = vec![defaults()];
    for _ in 0..6 {
        shapes.push(random_shape(&mut rng));
    }
    let (mut wb, mut wc) = (0.0f64, 0.0f64);
    for s in &shapes {
        let t = Tuning::new(s, SR);
        wb = wb.max(worst_db(
            parallel_impulse(&t.breath, &t.breath_out, 1 << 17),
            |f| breath_response(&t, f, f64::from(SR)),
            50.0,
            20_000.0,
        ));
        wc = wc.max(worst_db(
            parallel_impulse(&t.bands, &t.band_out, 1 << 17),
            |f| consonant_response(&t, f, f64::from(SR)),
            50.0,
            20_000.0,
        ));
    }
    eprintln!("breath against its closed form: worst {wb:.4} dB; consonant: {wc:.4} dB");
    assert!(wb < 0.1, "breath {wb}");
    assert!(wc < 0.1, "consonant {wc}");
}

/// Both −3 dB edges of a consonant band sit where asked, `width` octaves apart, at every sample rate, as long as the
/// upper edge is below 0.45·fs; above it the upper edge is that clamp and the lower edge is still exact.
#[test]
fn a_consonant_band_is_its_octaves_wide_at_every_sample_rate() {
    let third_db = core::f64::consts::FRAC_1_SQRT_2;
    let mut worst = 0.0f64;
    for sr in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
        for (freq, width) in [
            (6_000.0f32, 4.0f32),
            (7_000.0, 1.0),
            (3_000.0, 1.5),
            (1_000.0, 6.0),
            (1_000.0, 0.5),
            (16_000.0, 0.5),
            (16_000.0, 6.0),
        ] {
            let b = Band {
                freq,
                width,
                level_db: 0.0,
            };
            let (c, w) = band(&b, sr);
            assert_eq!(w, c.k, "unity peak at 0 dB");
            let (lo, hi) = band_edges(freq, width, sr);
            let unclamped = freq * math::exp2f(0.5 * width) <= svf::MAX_CUTOFF_FRACTION * sr;
            if unclamped {
                let octaves = math::log2(f64::from(hi) / f64::from(lo));
                assert!(
                    (octaves - f64::from(width)).abs() < 1e-4,
                    "{sr} {freq} {width}: {octaves} oct"
                );
            } else {
                assert_eq!(hi, svf::MAX_CUTOFF_FRACTION * sr, "{sr} {freq} {width}");
            }
            for edge in [lo, hi] {
                let r = vocal::consonant_response(&c, f64::from(edge), f64::from(sr));
                let err = (r / third_db - 1.0).abs();
                worst = worst.max(err);
                assert!(err < 1e-3, "{sr} {freq} {width}: {r} at {edge} Hz");
            }
        }
    }
    eprintln!("consonant edges: worst |H/(1/sqrt 2) - 1| {worst:.2e}");
}

/// A band peaks at its level (unity at 0 dB), and −60 dB turns it off exactly.
#[test]
fn a_consonant_band_peaks_at_its_level_and_minus_60_is_off() {
    for level in [0.0f32, -6.0, 6.0, 12.0] {
        let b = Band {
            freq: 4_000.0,
            width: 1.0,
            level_db: level,
        };
        let t = Tuning::new(
            &Shape {
                bands: [
                    b,
                    Band {
                        level_db: vocal::LEVEL_OFF_DB,
                        ..b
                    },
                ],
                ..defaults()
            },
            SR,
        );
        assert_eq!(t.band_out[1], 0.0);
        let best = (0..20_000)
            .map(|i| {
                let f = 2_000.0 * math::exp2(f64::from(i) / 20_000.0 * 2.0);
                consonant_response(&t, f, f64::from(SR))
            })
            .fold(0.0f64, f64::max);
        let want = f64::from(level_gain(level));
        assert!(
            (best / want - 1.0).abs() < 1e-3,
            "{level}: {best} vs {want}"
        );
    }
}

/// The breath bank sits on the vowel's own centres (the same warped frequency, shift included) and is `breath_width`
/// times wider than the vowel's formants, each band constant in Hz; its levels scale its bands.
#[test]
fn the_breath_has_the_vowels_centres_and_its_own_widths_and_levels() {
    for shift in [0.0f32, 12.0] {
        for spread in [1.0f32, 2.0, 4.0] {
            let s = Shape {
                shift,
                breath_width: spread,
                ..defaults()
            };
            let t = Tuning::new(&s, SR);
            for i in 0..FORMANTS {
                let gt = t.tract[i].a2 / t.tract[i].a1;
                let gb = t.breath[i].a2 / t.breath[i].a1;
                assert!((gb / gt - 1.0).abs() < 1e-5, "{shift} {spread} {i}");
            }
            // Each band alone (the others off): `widths · spread · 2^(shift/12)` Hz wide within 2 %.
            for i in 0..FORMANTS {
                let mut alone = s;
                alone.breath_db = [vocal::LEVEL_OFF_DB; FORMANTS];
                alone.breath_db[i] = 0.0;
                let ta = Tuning::new(&alone, SR);
                let centre = f64::from(centres(&s.formants, shift)[i]);
                let got = peak_width(|f| breath_response(&ta, f, f64::from(SR)), centre);
                let want = f64::from(s.widths[i])
                    * f64::from(spread)
                    * math::exp2(f64::from(shift) / 12.0);
                assert!(
                    (got / want - 1.0).abs() < 0.02,
                    "shift {shift} spread {spread} band {i}: {got} Hz, want {want}"
                );
                // At 0 dB the band peaks at unity.
                let peak = breath_response(&ta, centre, f64::from(SR));
                assert!((peak - 1.0).abs() < 0.01, "{i}: peak {peak}");
            }
        }
    }
    // The levels scale the weights; −60 dB is off.
    let mut s = defaults();
    s.breath_db = [-6.0, vocal::LEVEL_OFF_DB, 6.0, 0.0];
    let t = Tuning::new(&s, SR);
    let base = Tuning::new(&defaults(), SR);
    assert_eq!(t.breath_out[1], 0.0);
    assert!((t.breath_out[0] / base.breath_out[0] - level_gain(-6.0)).abs() < 1e-6);
    assert!((t.breath_out[2] / base.breath_out[2] - level_gain(6.0)).abs() < 1e-6);
    assert_eq!(t.breath_out[3], base.breath_out[3]);
    assert_eq!(
        BREATH_SIGNS.map(f32::signum),
        base.breath_out.map(f32::signum)
    );
}

/// Each path's own controls leave the other paths' coefficients bit for bit, and the shift moves the tract and the
/// breath but not the consonant bands.
#[test]
fn each_paths_controls_touch_only_their_path() {
    let base = Tuning::new(&defaults(), SR);
    let mut breath = defaults();
    breath.breath_width = 5.0;
    breath.breath_db = [-12.0, 3.0, 0.0, 6.0];
    let tb = Tuning::new(&breath, SR);
    assert_eq!((tb.tract, tb.gain), (base.tract, base.gain));
    assert_eq!((tb.bands, tb.band_out), (base.bands, base.band_out));
    assert_ne!(tb.breath_out, base.breath_out);
    let mut cons = defaults();
    cons.bands[0].freq = 7_000.0;
    cons.bands[1].level_db = -3.0;
    let tc = Tuning::new(&cons, SR);
    assert_eq!((tc.tract, tc.gain), (base.tract, base.gain));
    assert_eq!((tc.breath, tc.breath_out), (base.breath, base.breath_out));
    let mut shifted = defaults();
    shifted.shift = 7.0;
    let ts = Tuning::new(&shifted, SR);
    assert_ne!(ts.tract, base.tract);
    assert_ne!(ts.breath, base.breath);
    assert_eq!((ts.bands, ts.band_out), (base.bands, base.band_out));
    // The vowel's widths move the breath's too (it is `breath_width` times them), never the bands.
    let mut wide = defaults();
    wide.widths[1] = 400.0;
    let tw = Tuning::new(&wide, SR);
    assert_ne!(tw.breath[1], base.breath[1]);
    assert_eq!(tw.breath[0], base.breath[0]);
    assert_eq!((tw.bands, tw.band_out), (base.bands, base.band_out));
}

#[test]
fn the_centres_keep_their_order() {
    let mut rng = Rng::new(5);
    for _ in 0..5_000 {
        let s = random_shape(&mut rng);
        let c = centres(&s.formants, s.shift);
        for i in 1..SECTIONS {
            assert!(
                c[i] >= c[i - 1] * CASCADE_SPACING * (1.0 - 1e-6),
                "{:?} {}: {c:?}",
                s.formants,
                s.shift
            );
        }
    }
    // Already spaced (the defaults, Klatt's vowels): nothing moves.
    let c = centres(&defaults().formants, 0.0);
    assert_eq!(
        c.map(f32::to_bits),
        [850.0f32, 1_610.0, 2_700.0, 3_300.0, F5_HZ].map(f32::to_bits)
    );
}

/// The cascade passes the fundamental at its input gain (unity at DC), and at the defaults the ceiling does not act.
#[test]
fn the_vowel_keeps_the_low_harmonics() {
    let t = Tuning::new(&defaults(), SR);
    assert_eq!(t.gain.to_bits(), GAIN.to_bits());
    let dc = 20.0 * math::log10(tract_response(&t, 20.0, f64::from(SR)));
    let want = 20.0 * math::log10(f64::from(GAIN));
    assert!((dc - want).abs() < 0.1, "{dc} against {want}");
}

/// Narrow, clustered formants: the gain drops so the cascade's estimated peak stays at the ceiling, and the exact
/// response, scanned, is at most a little above it (the estimate reads the peak at the centres).
#[test]
fn narrow_clustered_formants_meet_the_ceiling() {
    for (formants, widths) in [
        ([1_000.0f32, 1_100.0, 1_200.0, 2_000.0], [20.0f32; 4]),
        (
            [300.0, 330.0, 2_000.0, 2_100.0],
            [20.0, 20.0, 1_000.0, 20.0],
        ),
    ] {
        let t = Tuning::new(
            &Shape {
                formants,
                widths,
                ..defaults()
            },
            SR,
        );
        assert!(t.gain < GAIN, "{formants:?}: the ceiling did not act");
        let estimate = t.gain * vocal::cascade_peak_estimate(&t.tract);
        assert!(
            (estimate / CASCADE_CEILING - 1.0).abs() < 1e-4,
            "{formants:?}: {estimate}"
        );
        let scanned = (0..40_000)
            .map(|i| {
                tract_response(
                    &t,
                    50.0 * math::exp2(f64::from(i) / 40_000.0 * 8.0),
                    f64::from(SR),
                )
            })
            .fold(0.0f64, f64::max);
        assert!(
            scanned < 1.5 * f64::from(CASCADE_CEILING),
            "{formants:?}: {scanned}"
        );
    }
}

/// `mix` 0 passes the input bit for bit with every path at full; the voice, the breath and the consonant at 0 give
/// silence at `mix` 100 %.
#[test]
fn mix_zero_passes_the_input_and_paths_at_zero_are_silent() {
    let t = Tuning::new(&defaults(), SR);
    let mut st = State::new(9);
    for block in 0..200 {
        let input: [f32; 32] =
            core::array::from_fn(|i| 0.7 * math::sinf(0.05 * (block * 32 + i) as f32));
        let mut io = input;
        process_block(&mut st, &seg(t, 0.0, 1.0, 1.0, 1.0), &mut io);
        assert_eq!(
            io.map(f32::to_bits),
            input.map(f32::to_bits),
            "block {block}"
        );
    }
    let mut st = State::new(9);
    for block in 0..200 {
        let mut io: [f32; 32] =
            core::array::from_fn(|i| 0.7 * math::sinf(0.05 * (block * 32 + i) as f32));
        process_block(&mut st, &seg(t, 1.0, 0.0, 0.0, 0.0), &mut io);
        assert!(io.iter().all(|&x| x == 0.0), "block {block}: {io:?}");
        assert!(st.noise_branches_are_silent());
    }
}

/// The stream advances one draw per sample whatever the amounts, so no setting shifts it; and twice the breath is
/// exactly twice the breath (the amount scales the branch's output).
#[test]
fn the_noise_stream_never_depends_on_the_amounts() {
    let mut rng = Rng::new(21);
    let t = Tuning::new(&defaults(), SR);
    let (mut a, mut b) = (State::new(77), State::new(77));
    for _ in 0..500 {
        let mut x = [0.0f32; 32];
        let mut y = [0.0f32; 32];
        let amounts = |rng: &mut Rng| {
            let mut pick = || {
                if rng.unit_f32() < 0.3 {
                    0.0
                } else {
                    rng.unit_f32()
                }
            };
            [pick(), pick(), pick(), pick()]
        };
        let (p, q) = (amounts(&mut rng), amounts(&mut rng));
        process_block(&mut a, &seg(t, p[0], p[1], p[2], p[3]), &mut x);
        process_block(&mut b, &seg(t, q[0], q[1], q[2], q[3]), &mut y);
        assert_eq!(a.white(), b.white());
    }
    let breath_only = |amount: f32| {
        let mut st = State::new(5);
        let mut out = Vec::new();
        for _ in 0..300 {
            let mut io = [0.0f32; 32];
            process_block(&mut st, &seg(t, 1.0, 0.0, amount, 0.0), &mut io);
            out.extend(io);
        }
        out
    };
    let (one, two) = (breath_only(0.3), breath_only(0.6));
    assert!(one.iter().any(|&x| x != 0.0));
    for (i, (&x, &y)) in one.iter().zip(&two).enumerate() {
        assert_eq!(2.0 * x, y, "sample {i}");
    }
}

/// The three paths add: everything at once equals the vowel alone plus the breath alone plus the consonant alone,
/// sample for sample (each path runs the same way whatever the others do, and the sum is taken in the same order).
#[test]
fn the_paths_add() {
    let mut rng = Rng::new(8);
    let tunings: Vec<Tuning> = (0..40)
        .map(|_| Tuning::new(&random_shape(&mut rng), SR))
        .collect();
    let run = |voice: f32, breath: f32, consonant: f32| {
        let mut st = State::new(31);
        let mut out = Vec::new();
        for (block, w) in tunings.windows(2).enumerate() {
            for rep in 0..8 {
                let mut io: [f32; 32] = core::array::from_fn(|i| {
                    0.5 * math::sinf(0.01 * ((block * 8 + rep) * 32 + i) as f32)
                });
                let s = Segment {
                    from: if rep == 0 { w[0] } else { w[1] },
                    to: w[1],
                    mix: [1.0; 2],
                    voice: [voice; 2],
                    breath: [breath; 2],
                    consonant: [consonant; 2],
                };
                process_block(&mut st, &s, &mut io);
                out.extend(io);
            }
        }
        out
    };
    let all = run(0.8, 0.4, 0.3);
    let (v, b, c) = (run(0.8, 0.0, 0.0), run(0.0, 0.4, 0.0), run(0.0, 0.0, 0.3));
    for i in 0..all.len() {
        assert_eq!(all[i], (v[i] + b[i]) + c[i], "sample {i}");
    }
}

/// Every control jumping to a random setting every segment, with ±0.5 noise in and every amount ramping: finite and
/// bounded for 20 s; then 30 s of silence ring out to exact zero with no subnormal state.
#[test]
fn a_tract_under_jumping_controls_stays_bounded_and_rings_out() {
    let mut rng = Rng::new(13);
    let mut st = State::new(3);
    let mut from = Tuning::new(&defaults(), SR);
    let mut amounts = [1.0f32; 4];
    let mut peak = 0.0f32;
    let segments = 20 * 48_000 / 32;
    for _ in 0..segments {
        let to = Tuning::new(&random_shape(&mut rng), SR);
        let next = [
            rng.unit_f32(),
            rng.unit_f32(),
            rng.unit_f32(),
            rng.unit_f32(),
        ];
        let s = Segment {
            from,
            to,
            mix: [amounts[0], next[0]],
            voice: [amounts[1], next[1]],
            breath: [amounts[2], next[2]],
            consonant: [amounts[3], next[3]],
        };
        let mut io: [f32; 32] = core::array::from_fn(|_| 0.5 * rng.bipolar_f32());
        process_block(&mut st, &s, &mut io);
        for x in io {
            assert!(x.is_finite());
            peak = peak.max(x.abs());
        }
        (from, amounts) = (to, next);
    }
    eprintln!(
        "tract under jumping controls: output peak {peak}, state peak {}",
        st.peak()
    );
    assert!(peak < 1_000.0, "{peak}");
    let quiet = seg(from, 1.0, 1.0, 0.0, 0.0);
    for _ in 0..30 * 48_000 / 32 {
        let mut io = [0.0f32; 32];
        process_block(&mut st, &quiet, &mut io);
        assert!(!st.has_subnormal());
    }
    assert_eq!(st.peak(), 0.0, "the tract rings out to exact zero");
}

/// A branch that falls silent is cleared, so the next breath or consonant starts cold and does not depend on how
/// long ago the last one was.
#[test]
fn an_idle_noise_branch_starts_cold() {
    let t = Tuning::new(&defaults(), SR);
    let consonant_after = |gap: usize| {
        let mut st = State::new(4);
        let mut io = [0.0f32; 32];
        process_block(&mut st, &seg(t, 1.0, 0.0, 0.7, 0.7), &mut io);
        let fade = Segment {
            breath: [0.7, 0.0],
            consonant: [0.7, 0.0],
            ..seg(t, 1.0, 0.0, 0.0, 0.0)
        };
        process_block(&mut st, &fade, &mut io);
        for _ in 0..gap {
            process_block(&mut st, &seg(t, 1.0, 0.0, 0.0, 0.0), &mut io);
        }
        assert!(st.noise_branches_are_silent());
        st
    };
    let (a, b) = (consonant_after(1), consonant_after(5));
    assert_eq!(a.breath, b.breath);
    assert_eq!(a.bands, b.bands);
}
