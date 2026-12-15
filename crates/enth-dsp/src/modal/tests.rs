use super::*;

const SR: f64 = 48_000.0;
const L: usize = 32;

fn ramp() -> [f32; L] {
    core::array::from_fn(|i| (i + 1) as f32 / L as f32)
}

/// One mode at `hz` with a T60 of `t60` seconds in slot 0 of a bank, the others silent.
fn one(hz: f64, t60: f64) -> Poles {
    let mut p = Poles::ONE;
    let (dr, di) = pole(core::f64::consts::TAU * hz / SR, radius(t60 * SR));
    p.dr[0] = dr;
    p.di[0] = di;
    p
}

fn unit(k: usize) -> [f32; MODES] {
    let mut g = [0.0; MODES];
    g[k] = 1.0;
    g
}

/// `n` samples of the bank's output for a click of height 1 at sample 0, at gains `g`, fully wet.
fn click(poles: &Poles, g: &[f32; MODES], n: usize) -> Vec<f32> {
    let mut s = State::ZERO;
    let mut out = Vec::with_capacity(n);
    let mut block = [0.0f32; L];
    block[0] = 1.0;
    while out.len() < n {
        let d = block;
        process(&mut s, poles, g, g, [1.0, 1.0], &ramp(), &d, &mut block);
        out.extend_from_slice(&block);
        block = [0.0; L];
    }
    out.truncate(n);
    out
}

/// The amplitude and phase advance per sample of `y` around sample `at`, from a least-squares fit of a sine
/// (`a·sin(ω n) + b·cos(ω n)` over 2048 samples at the known `omega`): `(amplitude, phase)`.
fn fit(y: &[f32], at: usize, omega: f64) -> (f64, f64) {
    let (mut ss, mut sc, mut cc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (n, &yn) in y.iter().enumerate().skip(at).take(2048) {
        let (s, c) = (libm::sin(omega * n as f64), libm::cos(omega * n as f64));
        let v = f64::from(yn);
        ss += s * s;
        sc += s * c;
        cc += c * c;
        ys += v * s;
        yc += v * c;
    }
    let det = ss * cc - sc * sc;
    let a = (ys * cc - yc * sc) / det;
    let b = (yc * ss - ys * sc) / det;
    (libm::sqrt(a * a + b * b), libm::atan2(b, a))
}

/// A click rings each mode as `g·r^n·sin(nω)`: frequency and T60 within a hair of the design, from 30 Hz at 60 s
/// to 15 kHz at 0.2 s, and the output starts from 0 (sine phase).
#[test]
fn a_click_rings_each_mode_at_its_frequency_and_decay() {
    for &(hz, t60) in &[
        (30.0, 60.0),
        (55.0, 20.0),
        (440.0, 2.0),
        (4000.0, 0.5),
        (15_000.0, 0.2),
    ] {
        let p = one(hz, t60);
        // Two fits, `gap` apart: the level falls by 60 dB · gap / T60.
        let gap = (t60 * SR * 0.25) as usize;
        let y = click(&p, &unit(0), gap + 4096);
        assert_eq!(y[0], 0.0, "sine phase at the strike");
        let omega = core::f64::consts::TAU * hz / SR;
        let (a0, ph0) = fit(&y, 0, omega);
        let (a1, _) = fit(&y, gap, omega);
        let measured_t60 = 60.0 * gap as f64 / SR / (20.0 * libm::log10(a0 / a1));
        let t60_err = (measured_t60 / t60 - 1.0) * 100.0;
        // The level at the strike: r^n of the fit's centre is folded out by fitting from 0 (the fit spans 2048
        // samples, so compare with the mean of r^n over them).
        let r = radius(t60 * SR);
        let mean: f64 = (0..2048).map(|n| libm::pow(r, f64::from(n))).sum::<f64>() / 2048.0;
        let level_db = 20.0 * libm::log10(a0 / mean);
        // Frequency: the phase of the fit is 0 for a sine at exactly omega (a drift would turn it).
        let (_, ph1) = fit(&y, gap, omega);
        let cents = 1200.0 * (ph1 - ph0) / (omega * gap as f64) / core::f64::consts::LN_2;
        println!(
            "{hz:>7} Hz, T60 {t60:>4} s: T60 error {t60_err:+.4} %, level {level_db:+.4} dB, pitch {cents:+.5} ct"
        );
        assert!(t60_err.abs() < 0.05, "{hz} Hz: T60 {t60_err} %");
        assert!(level_db.abs() < 0.01, "{hz} Hz: level {level_db} dB");
        assert!(cents.abs() < 0.01, "{hz} Hz: {cents} ct");
    }
}

/// The plain form `z ← p·z + x` rounds the pole's radius to f32's absolute step, so long, low modes decay at the
/// wrong rate; the increment form keeps it (the reason for the form; docs/dsp/modal.md, "The kernel").
#[test]
fn the_increment_form_keeps_long_decays_where_the_plain_form_drifts() {
    for &(hz, t60) in &[(30.0, 60.0), (110.0, 30.0), (440.0, 10.0)] {
        let omega = core::f64::consts::TAU * hz / SR;
        let r = radius(t60 * SR);
        // The plain form's pole, rounded.
        let pr = (r * libm::cos(omega)) as f32;
        let pi = (r * libm::sin(omega)) as f32;
        let plain_r = libm::sqrt(f64::from(pr) * f64::from(pr) + f64::from(pi) * f64::from(pi));
        let (dr, di) = pole(omega, r);
        let inc_r = libm::sqrt(
            (1.0 + f64::from(dr)) * (1.0 + f64::from(dr)) + f64::from(di) * f64::from(di),
        );
        let t60_of = |rr: f64| -LN_1000 / libm::log(rr) / SR;
        let plain = (t60_of(plain_r) / t60 - 1.0) * 100.0;
        let inc = (t60_of(inc_r) / t60 - 1.0) * 100.0;
        // The state-variable band-pass in f32, struck: its T60 from the level fall over a quarter of the T60.
        let mut svf = SvfBank::new();
        svf.set(0, hz, t60);
        let gap = (t60 * SR * 0.25) as usize;
        let mut y = Vec::with_capacity(gap + 4096);
        for b in 0..(gap + 4096).div_ceil(L) {
            let mut io = [0.0f32; L];
            if b == 0 {
                io[0] = 1.0;
            }
            svf.block(&unit(0), &mut io);
            y.extend_from_slice(&io);
        }
        let (a0, _) = fit(&y, 0, omega);
        let (a1, _) = fit(&y, gap, omega);
        let svf_t60 = 60.0 * gap as f64 / SR / (20.0 * libm::log10(a0 / a1));
        let svf_err = (svf_t60 / t60 - 1.0) * 100.0;
        println!(
            "{hz:>5} Hz, T60 {t60:>4} s: T60 error, plain phasor {plain:+.4} %, increment phasor {inc:+.6} %, state-variable band-pass {svf_err:+.4} %"
        );
        assert!(inc.abs() < 0.001, "{inc}");
    }
}

#[test]
fn at_mix_zero_the_input_passes_bit_for_bit_and_at_one_only_the_bank_sounds() {
    let p = one(440.0, 1.0);
    let mut s = State::ZERO;
    let input: [f32; L] = core::array::from_fn(|i| ((i * 7919) % 13) as f32 / 13.0 - 0.5);
    let mut io = input;
    process(
        &mut s,
        &p,
        &unit(0),
        &unit(0),
        [0.0, 0.0],
        &ramp(),
        &input,
        &mut io,
    );
    assert_eq!(io.map(f32::to_bits), input.map(f32::to_bits));
    // The bank rang meanwhile.
    assert!(s.im[0] != 0.0);
    let mut io = [0.0f32; L];
    let mut s2 = s;
    process(
        &mut s2,
        &p,
        &[0.0; MODES],
        &[0.0; MODES],
        [1.0, 1.0],
        &ramp(),
        &[0.0; L],
        &mut io,
    );
    assert!(io.iter().all(|&x| x == 0.0), "gains 0: silent");
}

#[test]
fn the_ceiling_is_the_identity_to_full_scale_and_smooth_to_its_limit() {
    for u in [0.0f32, 0.25, -0.5, 1.0, -1.0] {
        assert_eq!(ceiling(u).to_bits(), u.to_bits());
    }
    assert_eq!(ceiling(3.0).to_bits(), CEILING_LIMIT.to_bits());
    assert_eq!(ceiling(-1e9).to_bits(), (-CEILING_LIMIT).to_bits());
    assert!(ceiling(f32::NAN).is_nan());
    // Monotonic, odd, slope at most 1 and continuous at the knee.
    let mut last = -CEILING_LIMIT;
    for i in -4000..=4000 {
        let u = i as f32 * 0.001;
        let c = ceiling(u);
        assert!(c >= last, "{u}");
        assert!(c - last <= 0.001 + 1e-6, "{u}");
        assert_eq!(ceiling(-u).to_bits(), (-c).to_bits());
        last = c;
    }
    assert!((ceiling(1.0001) - 1.0001).abs() < 1e-6);
}

#[test]
fn the_sum_is_in_a_fixed_order() {
    let y: [f32; MODES] = core::array::from_fn(|k| 1.0 / (k + 1) as f32);
    let want = ((y[0] + y[4]) + (y[8] + y[12]) + ((y[1] + y[5]) + (y[9] + y[13])))
        + (((y[2] + y[6]) + (y[10] + y[14])) + ((y[3] + y[7]) + (y[11] + y[15])));
    assert_eq!(sum(&y).to_bits(), want.to_bits());
}

#[test]
fn the_rings_laws_are_neutral_at_their_rest_values_and_reach_their_ends() {
    // Structure 0: no stretch.
    assert_eq!(stiffness(0.0), 0.0);
    assert!(stretch(0.0).iter().all(|&f| f == 1.0));
    // The ends of Rings' table: −0.0625 and 2.
    assert!((stiffness(-100.0) + 0.0625).abs() < 1e-12);
    assert!((stiffness(100.0) - 2.0).abs() < 1e-12);
    // Monotonic from −100 to +100 %, and nearly continuous where Rings' two positive pieces meet (g = 0.9).
    let mut last = f64::NEG_INFINITY;
    for i in -1000..=1000 {
        let s = stiffness(i as f32 * 0.1);
        assert!(s >= last - 1e-3, "{i}: {s} after {last}");
        last = s;
    }
    let below = stiffness(85.71);
    let above = stiffness(85.72);
    assert!((below - above).abs() < 0.01, "{below} {above}");
    // A small positive stiffness spreads the modes apart (a stiff string), a negative one squeezes them, and the
    // factors never reach 0.
    let spread = stretch(stiffness(30.0));
    assert!(spread.windows(2).all(|w| w[1] > w[0]));
    let squeeze = stretch(stiffness(-100.0));
    assert!(squeeze.windows(2).all(|w| w[1] < w[0] && w[1] > 0.0));
    // Brightness 100 %: no loss whatever the structure; lower: each mode below the one before.
    for s in [-100.0, 0.0, 50.0, 100.0] {
        assert!(q_loss(100.0, s).iter().all(|&f| f == 1.0));
        let dark = q_loss(30.0, s);
        assert_eq!(dark[0], 1.0);
        assert!(dark.windows(2).all(|w| w[1] < w[0]));
    }
    // Position 0: every weight 1; 50 %: the even-numbered modes silent, the odd-numbered at 1.
    for k in 0..MODES {
        assert_eq!(position_weight(0.0, k), 1.0);
        let w = position_weight(50.0, k);
        let want = if k % 2 == 0 { 1.0 } else { 0.0 };
        assert!((w - want).abs() < 1e-12, "{k}: {w}");
    }
    assert_eq!(damping_factor(0.0), 1.0);
    assert!((damping_factor(100.0) - 0.01).abs() < 1e-15);
    assert!((damping_factor(50.0) - 0.1).abs() < 1e-15);
}

// ---------------------------------------------------------------------------------------------------------------
// The kernel decision (docs/dsp/modal.md, "Why a phasor"): the phasor against a TPT state-variable band-pass.
// ---------------------------------------------------------------------------------------------------------------

/// A TPT state-variable band-pass bank (Simper's equations, as `crate::svf`), the alternative kernel: each mode's
/// band output `v1` (no gain normalisation), its gain scaled so a click rings at the same level as the phasor's.
struct SvfBank {
    a1: [f32; MODES],
    a2: [f32; MODES],
    a3: [f32; MODES],
    ic1: [f32; MODES],
    ic2: [f32; MODES],
}

impl SvfBank {
    fn new() -> Self {
        Self {
            a1: [0.0; MODES],
            a2: [0.0; MODES],
            a3: [0.0; MODES],
            ic1: [0.0; MODES],
            ic2: [0.0; MODES],
        }
    }

    /// Mode `k` at `hz` with a T60 of `t60` s: `g = tan(π f/fs)`, `k = ln 1000 / (π f T60)` (the analogue
    /// prototype's decay).
    fn set(&mut self, k: usize, hz: f64, t60: f64) {
        let g = libm::tan(core::f64::consts::PI * hz / SR);
        let damp = LN_1000 / (core::f64::consts::PI * hz * t60);
        let a1 = 1.0 / (1.0 + g * (g + damp));
        self.a1[k] = a1 as f32;
        self.a2[k] = (g * a1) as f32;
        self.a3[k] = (g * g * a1) as f32;
    }

    #[inline(always)]
    fn block(&mut self, g: &[f32; MODES], io: &mut [f32; L]) {
        let (mut ic1, mut ic2) = (self.ic1, self.ic2);
        for x in io.iter_mut() {
            let v0 = *x;
            let mut y = [0.0; MODES];
            for k in 0..MODES {
                let v3 = v0 - ic2[k];
                let v1 = self.a1[k] * ic1[k] + self.a2[k] * v3;
                let v2 = ic2[k] + self.a2[k] * ic1[k] + self.a3[k] * v3;
                ic1[k] = v1 + v1 - ic1[k];
                ic2[k] = v2 + v2 - ic2[k];
                y[k] = g[k] * v1;
            }
            *x = sum(&y);
        }
        self.ic1 = ic1.map(flush);
        self.ic2 = ic2.map(flush);
    }
}

/// The plain phasor `z ← p·z + x` (`p.dr`, `p.di` holding `p` itself here), for the cost comparison.
#[inline(always)]
fn plain_block(
    re: &mut [f32; MODES],
    im: &mut [f32; MODES],
    p: &Poles,
    g: &[f32; MODES],
    io: &mut [f32; L],
) {
    for x in io.iter_mut() {
        let input = *x;
        let mut y = [0.0; MODES];
        for k in 0..MODES {
            let (a, b) = (re[k], im[k]);
            re[k] = p.dr[k] * a - p.di[k] * b + input;
            im[k] = p.dr[k] * b + p.di[k] * a;
            y[k] = g[k] * im[k];
        }
        *x = sum(&y);
    }
}

/// The largest deviation, in dB, of `y`'s peak per 512-sample window from the ideal fall `r^n` (from the second
/// window on), with `y` scaled so its first window's peak matches.
fn envelope_error_db(y: &[f32], r: f64) -> f64 {
    let peak = |w: usize| {
        let s = &y[w * 512..(w + 1) * 512];
        let (i, v) = s
            .iter()
            .enumerate()
            .map(|(i, v)| (i, f64::from(v.abs())))
            .fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        (w * 512 + i, v)
    };
    let (i0, p0) = peak(0);
    let scale = p0 / libm::pow(r, i0 as f64);
    (1..y.len() / 512)
        .map(|w| {
            let (i, p) = peak(w);
            (20.0 * libm::log10(p / (scale * libm::pow(r, i as f64)))).abs()
        })
        .fold(0.0, f64::max)
}

/// A mode at 440 Hz with a 2 s T60, struck, then its pitch swept once a block (32 samples) by an LFO: how far its
/// level strays from the clean exponential fall, phasor against state-variable band-pass. The phasor's level never
/// moves (only rounding); the band-pass's jumps with every coefficient change, the more the faster and deeper the
/// sweep. Printed for the docs; the bound is on the phasor.
#[test]
fn under_a_fast_pitch_sweep_the_phasor_keeps_its_level_and_the_band_pass_does_not() {
    let t60 = 2.0;
    let r = radius(t60 * SR);
    let n = 48_000;
    for &(rate, depth_st) in &[(5.0, 1.0), (20.0, 12.0), (200.0, 12.0)] {
        let hz_at = |b: usize| {
            let t = (b * L) as f64 / SR;
            440.0 * libm::exp2(depth_st / 12.0 * libm::sin(core::f64::consts::TAU * rate * t))
        };
        // Phasor.
        let mut s = State::ZERO;
        let mut ph = Vec::with_capacity(n);
        // Band-pass.
        let mut svf = SvfBank::new();
        let mut bp = Vec::with_capacity(n);
        for b in 0..n / L {
            let hz = hz_at(b);
            let mut p = Poles::ONE;
            let (dr, di) = pole(core::f64::consts::TAU * hz / SR, r);
            p.dr[0] = dr;
            p.di[0] = di;
            svf.set(0, hz, t60);
            let mut io = [0.0f32; L];
            if b == 0 {
                io[0] = 1.0;
            }
            let mut io2 = io;
            let d = io;
            process(
                &mut s,
                &p,
                &unit(0),
                &unit(0),
                [1.0, 1.0],
                &ramp(),
                &d,
                &mut io,
            );
            svf.block(&unit(0), &mut io2);
            ph.extend_from_slice(&io);
            bp.extend_from_slice(&io2);
        }
        let e_ph = envelope_error_db(&ph, r);
        let e_bp = envelope_error_db(&bp, r);
        println!(
            "sweep {rate:>5} Hz × ±{depth_st:>4} st: level error, phasor {e_ph:.3} dB, state-variable band-pass {e_bp:.3} dB"
        );
        // The window peak of a sine sampled at a moving pitch reads up to a little under its envelope.
        assert!(e_ph < 0.2, "{e_ph}");
    }
}

/// Instruction counts per mode-sample for the docs: run under callgrind with `--toggle-collect='*cost_*'`
/// (docs/dsp/modal.md, "Why a phasor"). One second at 48 kHz of a full 16-mode bank, a white input.
#[test]
#[ignore = "a cost probe for callgrind, not a check"]
#[allow(
    clippy::disallowed_methods,
    reason = "the probe picks its kernel from the environment; it never runs in a check"
)]
fn cost_probe() {
    let which = std::env::var("MODAL_KERNEL").unwrap_or_default();
    let mut poles = Poles::ONE;
    let mut svf = SvfBank::new();
    for k in 0..MODES {
        let hz = 220.0 * (k + 1) as f64;
        let (dr, di) = pole(core::f64::consts::TAU * hz / SR, radius(1.0 * SR));
        poles.dr[k] = dr;
        poles.di[k] = di;
        svf.set(k, hz, 1.0);
    }
    let g = [0.25f32; MODES];
    let mut rng = crate::util::rng::Rng::new(1);
    let input: Vec<[f32; L]> = (0..48_000 / L)
        .map(|_| core::array::from_fn(|_| rng.bipolar_f32()))
        .collect();
    let out = match which.as_str() {
        "svf" => cost_svf(&mut svf, &g, &input),
        "plain" => {
            // The plain form's pole is p = 1 + d.
            let mut p = poles;
            for k in 0..MODES {
                p.dr[k] = 1.0 + poles.dr[k];
            }
            cost_plain(&p, &g, &input)
        }
        "ramp" => cost_ramp(&poles, &g, &input),
        _ => cost_phasor(&poles, &g, &input),
    };
    println!("{which}: {out}");
}

#[inline(never)]
fn cost_phasor(poles: &Poles, g: &[f32; MODES], input: &[[f32; L]]) -> f32 {
    let mut s = State::ZERO;
    let mut acc = 0.0;
    for block in input {
        let mut io = *block;
        process(&mut s, poles, g, g, [1.0, 1.0], &ramp(), block, &mut io);
        acc += io[0];
    }
    acc
}

/// The phasor with every gain and the mix moving in every block (the dearest loop).
#[inline(never)]
fn cost_ramp(poles: &Poles, g: &[f32; MODES], input: &[[f32; L]]) -> f32 {
    let mut s = State::ZERO;
    let mut acc = 0.0;
    let g2 = g.map(|x| x * 0.5);
    for (i, block) in input.iter().enumerate() {
        let mut io = *block;
        let (a, b) = if i % 2 == 0 { (g, &g2) } else { (&g2, g) };
        process(&mut s, poles, a, b, [0.5, 0.75], &ramp(), block, &mut io);
        acc += io[0];
    }
    acc
}

#[inline(never)]
fn cost_plain(poles: &Poles, g: &[f32; MODES], input: &[[f32; L]]) -> f32 {
    let (mut re, mut im) = ([0.0; MODES], [0.0; MODES]);
    let mut acc = 0.0;
    for block in input {
        let mut io = *block;
        plain_block(&mut re, &mut im, poles, g, &mut io);
        re = re.map(flush);
        im = im.map(flush);
        acc += io[0];
    }
    acc
}

#[inline(never)]
fn cost_svf(svf: &mut SvfBank, g: &[f32; MODES], input: &[[f32; L]]) -> f32 {
    let mut acc = 0.0;
    for block in input {
        let mut io = *block;
        svf.block(g, &mut io);
        acc += io[0];
    }
    acc
}
