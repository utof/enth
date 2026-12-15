#![allow(
    clippy::print_stdout,
    reason = "the measurements print what docs/dsp/string.md records"
)]

use super::*;
use core::fmt::Write as _;

const SR: f32 = 48_000.0;
const L: usize = 32;

fn ramp() -> [f32; L] {
    core::array::from_fn(|i| (i + 1) as f32 / L as f32)
}

fn note_hz(note: f64) -> f64 {
    440.0 * math::exp2((note - 69.0) / 12.0)
}

fn cents(got: f64, want: f64) -> f64 {
    1200.0 * math::log2(got / want)
}

// ---------------------------------------------------------------------------------------------------------------
// The loop's poles, solved exactly in f64 (the reference the design and the kernel are held to).
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Z(f64, f64);

impl Z {
    fn add(self, o: Z) -> Z {
        Z(self.0 + o.0, self.1 + o.1)
    }
    fn sub(self, o: Z) -> Z {
        Z(self.0 - o.0, self.1 - o.1)
    }
    fn div(self, o: Z) -> Z {
        let d = o.0 * o.0 + o.1 * o.1;
        Z(
            (self.0 * o.0 + self.1 * o.1) / d,
            (self.1 * o.0 - self.0 * o.1) / d,
        )
    }
    fn scale(self, k: f64) -> Z {
        Z(self.0 * k, self.1 * k)
    }
    fn ln(self) -> Z {
        Z(
            0.5 * math::log(self.0 * self.0 + self.1 * self.1),
            math::atan2(self.1, self.0),
        )
    }
    fn exp(self) -> Z {
        let m = math::exp(self.0);
        Z(m * math::cos(self.1), m * math::sin(self.1))
    }
}

/// `ln(loop(e^s))` for a design, each factor's principal log summed (so the phase is not wrapped).
fn ln_loop(d: &Design, s: Z) -> Z {
    let w = s.scale(-1.0).exp(); // z⁻¹
    let one = Z(1.0, 0.0);
    let loss = Z(1.0 - d.pole, 0.0).div(one.sub(w.scale(d.pole)));
    let stiff = Z(d.stiff, 0.0).add(w).div(one.add(w.scale(d.stiff)));
    let thiran = Z(d.eta, 0.0).add(w).div(one.add(w.scale(d.eta)));
    Z(math::log(d.gain), 0.0)
        .add(loss.ln())
        .add(stiff.ln().scale(SECTIONS as f64))
        .add(thiran.ln())
        .sub(s.scale(d.whole))
}

/// The pole of partial `k` near `hz`: (frequency in Hz, T60 in s).
fn pole_of(d: &Design, k: u32, hz: f64) -> (f64, f64) {
    let fs = d.sample_rate;
    let mut s = Z(-LN_1000 / (d.t60_s * fs), TAU * hz / fs);
    let target = Z(0.0, -TAU * f64::from(k));
    for _ in 0..60 {
        let f = ln_loop(d, s).sub(target);
        let h = 1e-7;
        let df = ln_loop(d, s.add(Z(h, 0.0)))
            .sub(ln_loop(d, s.sub(Z(h, 0.0))))
            .scale(0.5 / h);
        let step = f.div(df);
        s = s.sub(step);
        if step.0.abs() + step.1.abs() < 1e-15 {
            break;
        }
    }
    (s.1 * fs / TAU, -LN_1000 / (s.0 * fs))
}

/// The fundamental's pole sits on the note and its radius on the decay, exactly, over the whole range: C1 to C8,
/// decays from 10 ms to 60 s, damping open to full, stiffness off to the top.
#[test]
fn the_design_puts_the_fundamental_on_the_note_and_the_decay() {
    let (mut worst_ct, mut worst_t60) = (0.0f64, 0.0f64);
    let mut note = 24.0;
    while note <= 108.0 {
        for &t60 in &[0.01f32, 0.2, 3.0, 60.0] {
            for &damping in &[0.0f32, 0.3, 1.0] {
                for &stiff in &[0.0f32, 0.5, 1.0] {
                    let f0 = note_hz(note);
                    let d = design(f0 as f32, t60, damping, inharmonicity(stiff), SR);
                    let (hz, t) = pole_of(&d, 1, d.freq_hz);
                    worst_ct = worst_ct.max(cents(hz, d.freq_hz).abs());
                    worst_t60 = worst_t60.max((t / f64::from(t60) - 1.0).abs() * 100.0);
                }
            }
        }
        note += 3.0;
    }
    println!("fundamental: worst {worst_ct:.2e} ct, T60 worst {worst_t60:.2e} %");
    assert!(worst_ct < 0.02, "{worst_ct} ct");
    assert!(worst_t60 < 0.01, "{worst_t60} %");
}

/// The per-note limits. The design page expected the stiffness to be clamped at the top of the keyboard, where the
/// period is short; it never is: the sections' and the loss filter's delays fit the period everywhere in the
/// string's range at 44.1, 48 and 96 kHz (the stiffness solve matches the highest partial below 0.45·fs, so high
/// notes ask the sections for little), so both budget clamps are guards only. The limit that does act is at the
/// bottom: below about C1 (48 kHz) high `stiffness` asks for more stretch than four sections can make, and the
/// coefficient stays at [`STIFF_MIN`]. The test prints the highest note where that happens.
#[test]
fn the_budget_clamps_never_act_in_range() {
    let mut report = String::new();
    for &sr in &[44_100.0f32, SR, 96_000.0] {
        let mut highest = [0.0f64; 3];
        let mut note = 12.0;
        while note <= 127.0 {
            for &t60 in &[0.01f32, 0.2, 3.0, 60.0] {
                for &damping in &[0.0f32, 0.3, 1.0] {
                    for (i, &stiff) in [0.63f32, 0.8, 1.0].iter().enumerate() {
                        let d =
                            design(note_hz(note) as f32, t60, damping, inharmonicity(stiff), sr);
                        let at = format!(
                            "{sr} Hz, note {note}, {t60} s, damping {damping}, stiffness {stiff}"
                        );
                        assert!(!d.loss_clamped, "{at}");
                        if d.stiff_clamped {
                            assert_eq!(
                                d.stiff.to_bits(),
                                STIFF_MIN.to_bits(),
                                "{at}: a = {}",
                                d.stiff
                            );
                            highest[i] = highest[i].max(note);
                        }
                    }
                }
            }
            note += 1.0;
        }
        let _ = writeln!(
            report,
            "{sr} Hz: a at its stiffest up to note {} / {} / {} at stiffness 63 / 80 / 100 %",
            highest[0], highest[1], highest[2]
        );
        assert!(
            highest[2] < if sr > 50_000.0 { 36.0 } else { 24.0 },
            "{report}"
        );
    }
    let top = design(note_hz(108.0) as f32, 2.0, 0.0, inharmonicity(1.0), SR);
    let _ = writeln!(report, "C8 at stiffness 100 %: a = {:.3}", top.stiff);
    print!("{report}");
    assert!(top.stiff > -0.1, "{}", top.stiff);
}

/// The page's reason for solving `η` exactly at the note: the low-frequency Thiran formula's phase delay at `f₀`,
/// at `Δ` of 0.5 and 1.5, against the exact one.
#[test]
fn the_low_frequency_thiran_formula_is_off_at_the_top_and_the_exact_one_is_not() {
    for &(note, bound) in &[(60.0, 0.01), (84.0, 0.3), (96.0, 1.0), (108.0, 8.0)] {
        let f0 = note_hz(note);
        let w0 = TAU * f0 / f64::from(SR);
        let period = f64::from(SR) / f0;
        let mut worst = 0.0f64;
        for &frac in &[0.5f64, 0.75, 1.25, 1.5] {
            let approx = (1.0 - frac) / (1.0 + frac);
            let exact = math::sin(w0 * (1.0 - frac) * 0.5) / math::sin(w0 * (1.0 + frac) * 0.5);
            let delay = |eta: f64| {
                1.0 - 2.0 / w0 * math::atan2(eta * math::sin(w0), 1.0 + eta * math::cos(w0))
            };
            assert!((delay(exact) - frac).abs() < 1e-12);
            let err = cents(period, period - frac + delay(approx));
            worst = worst.max(err.abs());
        }
        println!("note {note}: the approximate eta is off by up to {worst:.3} ct");
        assert!(worst < bound, "{note}: {worst}");
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The kernel.
// ---------------------------------------------------------------------------------------------------------------

struct Voice {
    line: Vec<f32>,
    hist: Vec<f32>,
    state: State,
    tuning: Tuning,
}

impl Voice {
    fn new(t: Tuning) -> Self {
        Self {
            line: vec![0.0; line_len(SR)],
            hist: vec![0.0; hist_len(SR)],
            state: State::ZERO,
            tuning: t,
        }
    }

    /// One block towards `to`, fully wet at gain 1.
    fn block(&mut self, to: Tuning, pick: [Pick; 2], input: &[f32; L]) -> [f32; L] {
        let seg = Segment {
            tuning: [self.tuning, to],
            pick,
            excite: [1.0, 1.0],
            gain: [1.0, 1.0],
            mix: [1.0, 1.0],
        };
        let mut io = *input;
        process(
            &mut self.line,
            &mut self.hist,
            &mut self.state,
            &seg,
            &ramp(),
            input,
            &mut io,
        );
        self.tuning = to;
        io
    }
}

/// `n` samples from `input` (zero after it) through a still string.
fn ring(t: Tuning, pick: Pick, input: &[f32], n: usize) -> Vec<f32> {
    let mut v = Voice::new(t);
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let i = out.len();
        let block: [f32; L] = core::array::from_fn(|j| input.get(i + j).copied().unwrap_or(0.0));
        out.extend_from_slice(&v.block(t, [pick, pick], &block));
    }
    out.truncate(n);
    out
}

/// The Blackman-Harris window of `n` points (sidelobes under −92 dB: a click excites every partial equally, and a
/// plain fit of one would hear its neighbours).
fn window(n: usize) -> Vec<f64> {
    let a = [0.358_75, 0.488_29, 0.141_28, 0.011_68];
    (0..n)
        .map(|i| {
            let x = TAU * i as f64 / n as f64;
            a[0] - a[1] * math::cos(x) + a[2] * math::cos(2.0 * x) - a[3] * math::cos(3.0 * x)
        })
        .collect()
}

/// The windowed DTFT of `y[at .. at + n]` at `omega` (phase referred to sample 0): (amplitude, phase).
fn tone(y: &[f32], at: usize, n: usize, omega: f64) -> (f64, f64) {
    let w = window(n);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, (&s, &wi)) in y[at..at + n].iter().zip(&w).enumerate() {
        let a = -omega * (at + i) as f64;
        re += f64::from(s) * wi * math::cos(a);
        im += f64::from(s) * wi * math::sin(a);
    }
    let sum: f64 = w.iter().sum();
    (2.0 * (re * re + im * im).sqrt() / sum, math::atan2(im, re))
}

/// A partial measured near `hz` from two windows `gap` samples apart: (Hz, T60 in s).
fn measure(y: &[f32], at: usize, gap: usize, n: usize, hz: f64) -> (f64, f64) {
    let omega = TAU * hz / f64::from(SR);
    let (a0, p0) = tone(y, at, n, omega);
    let (a1, p1) = tone(y, at + gap, n, omega);
    let mut dp = p1 - p0;
    dp -= TAU * libm::round(dp / TAU);
    let got = hz + dp * f64::from(SR) / (TAU * gap as f64);
    let fall = 20.0 * math::log10(a0 / a1);
    (got, 60.0 * gap as f64 / f64::from(SR) / fall)
}

/// The kernel (f32, ramped coefficients, the hop logic) rings where the f64 design's poles are: the fundamental and
/// partials 2 to 6 at several notes and settings, frequency and T60. (The window spans 16 periods, so the
/// neighbouring partials sit in its sidelobes; the gap between the two windows is a tenth of each partial's T60.)
#[test]
fn the_kernel_rings_at_the_designs_poles() {
    let click = [1.0f32];
    for &(note, t60, damping, stiff) in &[
        (36.0, 3.0f32, 0.0f32, 0.0f32),
        (48.0, 2.0, 0.3, 0.5),
        (60.0, 1.5, 1.0, 0.0),
        (72.0, 1.0, 0.3, 0.7),
        (84.0, 0.8, 0.5, 0.3),
    ] {
        let d = design(note_hz(note) as f32, t60, damping, inharmonicity(stiff), SR);
        let t = Tuning::of(&d);
        let n = ((16.0 * d.period) as usize).next_power_of_two();
        let at = 1024;
        let y = ring(
            t,
            Pick::OFF,
            &click,
            at + n + (f64::from(t60) * f64::from(SR)) as usize,
        );
        for k in 1..=6u32 {
            let guess = d.freq_hz * law(f64::from(k), d.inharmonicity);
            let (hz, t60k) = pole_of(&d, k, guess);
            let gap = (t60k * f64::from(SR) * 0.1) as usize;
            if gap < n / 8 {
                println!(
                    "note {note}: partial {k} ({t60k:.3} s) dies inside one window, not measured"
                );
                continue;
            }
            let (got, got_t60) = measure(&y, at, gap, n, hz);
            let ct = cents(got, hz);
            let te = (got_t60 / t60k - 1.0) * 100.0;
            println!(
                "note {note} damping {damping} stiffness {stiff}: partial {k} {hz:.3} Hz, kernel {ct:+.4} ct; T60 {t60k:.4} s, kernel {te:+.3} %"
            );
            assert!(ct.abs() < 0.01, "note {note} k {k}: {ct} ct");
            assert!(te.abs() < 0.1, "note {note} k {k}: T60 {te} %");
        }
    }
}

/// The stiffness law at partials 2 to 8, through the exact poles: within a bound that grows with `B` (the shape of
/// four first-order sections), the same at every note from C1 to C5, with damping open or at 30 % (the solve takes
/// the loss filter's own dispersion out). Prints the table `docs/dsp/string.md` records.
#[test]
fn the_partials_follow_the_stiff_string_law() {
    for &(stiff, bound) in &[
        (0.3f32, 0.5),
        (0.5, 1.5),
        (0.63, 3.5),
        (0.8, 9.0),
        (1.0, 20.0),
    ] {
        let b = inharmonicity(stiff);
        let mut row = String::new();
        for &damping in &[0.0f32, 0.3] {
            let mut worst = 0.0f64;
            for note in [24.0, 36.0, 48.0, 60.0, 72.0] {
                let d = design(note_hz(note) as f32, 5.0, damping, b, SR);
                for k in 2..=8u32 {
                    let want = d.freq_hz * law(f64::from(k), b);
                    let (hz, _) = pole_of(&d, k, want);
                    worst = worst.max(cents(hz, want).abs());
                }
            }
            write!(row, " damping {damping}: {worst:.2} ct;").unwrap();
            assert!(
                worst < bound,
                "stiffness {stiff} damping {damping}: {worst} ct"
            );
        }
        println!(
            "stiffness {stiff} (B {b:.2e}), partials 2-8 off the law at worst, C1-C5 at a 5 s decay:{row}"
        );
    }
}

/// Partials 1 to 8 over the range, without stiffness, through the exact poles (the kernel rings on them, above): their
/// tuning against `k·f₀` and their T60 against the damping law `T60₁ / (1 + (d/2)(k² − 1))`, C1 to C7 at a 2 s
/// decay, damping open to full: the table `docs/dsp/string.md` records.
///
/// - The fundamental is exact everywhere (tuning and T60).
/// - The upper partials are sharp by the loss filter's own dispersion (it delays the low partials more than the high
///   ones), which grows with damping and falls with the note; at C6 and C7 the Thiran filter adds a little near the
///   Nyquist frequency.
/// - The law is the small-loss limit of the one-pole: its loss per period grows as `ln(1 + k²ε)`, not `k²·ln(1 + ε)`,
///   so where the fundamental loses much per period (low notes, short decays) the upper partials ring longer than
///   the law, never shorter. Each partial's T60 is what the loop's gain at `k·f₀` predicts, and the partials die in
///   order (higher first); without damping all ring as long as the fundamental.
#[test]
fn partials_one_to_eight_over_the_range() {
    for &damping in &[0.0f32, 0.3, 1.0] {
        let mut row = String::new();
        for octave in 1..=7 {
            let note = 12.0 * f64::from(octave + 1);
            let d = design(note_hz(note) as f32, 2.0, damping, 0.0, SR);
            let (mut sharp, mut over_law) = (0.0f64, 0.0f64);
            let mut prev_t60 = f64::INFINITY;
            for k in 1..=8u32 {
                let want = d.freq_hz * f64::from(k);
                if want > 0.45 * f64::from(SR) {
                    break;
                }
                let (hz, t60k) = pole_of(&d, k, want);
                let ct = cents(hz, want);
                if ct.abs() > sharp.abs() {
                    sharp = ct;
                }
                let law = 2.0 / (1.0 + f64::from(damping) * 0.5 * f64::from(k * k - 1));
                over_law = over_law.max((t60k / law - 1.0) * 100.0);
                // The loop's gain at the partial on the unit circle, g·|L| (the allpasses are 1 there), once per trip
                // round the loop: its group delay there.
                let w = TAU * hz / d.sample_rate;
                let (p, c) = (d.pole, math::cos(w));
                let loss = (1.0 - p) / (1.0 - 2.0 * p * c + p * p).sqrt();
                let allpass = |a: f64| (1.0 - a * a) / (1.0 + 2.0 * a * c + a * a);
                let trip = d.whole
                    + allpass(d.eta)
                    + SECTIONS as f64 * allpass(d.stiff)
                    + (p * c - p * p) / (1.0 - 2.0 * p * c + p * p);
                let per_sample = -math::log(d.gain * loss) / trip;
                let predicted = LN_1000 / (per_sample * d.sample_rate);
                let pe = (t60k / predicted - 1.0) * 100.0;
                assert!(
                    pe.abs() < 1.0,
                    "C{octave} damping {damping} k {k}: {pe} % off the loop gain"
                );
                assert!(
                    t60k >= law * 0.999,
                    "C{octave} damping {damping} k {k}: faster than the law"
                );
                if damping == 0.0 {
                    assert!((t60k / 2.0 - 1.0).abs() < 5e-3, "C{octave} k {k}: {t60k}");
                } else {
                    assert!(
                        t60k < prev_t60,
                        "C{octave} damping {damping} k {k}: out of order"
                    );
                }
                prev_t60 = t60k;
                if k == 1 {
                    assert!(ct.abs() < 0.02, "C{octave} damping {damping}: {ct} ct");
                }
            }
            let bound = if octave <= 5 { 50.0 } else { 3.5 };
            assert!(
                sharp.abs() < bound,
                "C{octave} damping {damping}: {sharp} ct"
            );
            write!(
                row,
                " C{octave} {sharp:+.2} ct, T60 up to {over_law:+.0} % over the law;"
            )
            .unwrap();
        }
        println!("damping {damping}:{row}");
    }
}

/// A bend of an octave down over 2 s (90 changes of the line's whole delay) makes no click. In every 50 ms window the
/// largest sample step is no larger than a held note's at the bend's top pitch, and the largest third difference (a
/// click detector that the partials barely reach) at most 1.25 times it. Each hop leaves a zig-zag of about
/// 4·10⁻⁵ in the third difference on a ring of 0.5, about −100 dB: the Thiran filter at `Δ` 1.5 and at `Δ` 0.5 agree
/// exactly at the note and only nearly above it. Re-reading nothing at a hop (the plain way) gave 96 to 156 times the
/// held note's in the prototype (`docs/dsp/string.md`).
#[test]
fn a_slow_bend_through_many_hops_makes_no_click() {
    let hz = |t: f64| 523.25 * math::exp2(-((t - 0.2).clamp(0.0, 2.0) / 2.0));
    // A smooth strike and full damping: the ring is nearly the fundamental, so a hop's step would stand out.
    let strike: Vec<f32> = (0..64)
        .map(|i| math::sin(core::f64::consts::PI * f64::from(i) / 64.0) as f32)
        .collect();
    let blocks = (2.4 * f64::from(SR)) as usize / L;
    let at = |f: f64| Tuning::new(f as f32, 3.0, 1.0, 0.0, SR);
    let render = |track: &dyn Fn(f64) -> f64| {
        let mut v = Voice::new(at(track(0.0)));
        let mut out = Vec::new();
        let mut hops = 0;
        for b in 0..blocks {
            let t = ((b + 1) * L) as f64 / f64::from(SR);
            let block: [f32; L] =
                core::array::from_fn(|j| strike.get(b * L + j).copied().unwrap_or(0.0));
            let before = v.state.whole;
            out.extend_from_slice(&v.block(at(track(t)), [Pick::OFF; 2], &block));
            if b > 0 && v.state.whole != before {
                hops += 1;
            }
        }
        (out, hops)
    };
    let (bent, hops) = render(&hz);
    let (held, _) = render(&|_| 523.25);
    let step = |y: &[f32], i: usize| (y[i] - y[i - 1]).abs();
    let third = |y: &[f32], i: usize| (y[i] - 3.0 * y[i - 1] + 3.0 * y[i - 2] - y[i - 3]).abs();
    let win = (0.05 * f64::from(SR)) as usize;
    let (mut worst_step, mut worst_third) = (0.0f32, 0.0f32);
    let mut start = (0.2 * f64::from(SR)) as usize;
    while start + win <= bent.len() {
        let peak = |y: &[f32], f: &dyn Fn(&[f32], usize) -> f32| {
            (start..start + win).map(|i| f(y, i)).fold(0.0f32, f32::max)
        };
        worst_step = worst_step.max(peak(&bent, &step) / peak(&held, &step));
        worst_third = worst_third.max(peak(&bent, &third) / peak(&held, &third));
        start += win;
    }
    println!(
        "bend through {hops} hops: worst window's largest step {worst_step:.3} x the held note's, third difference {worst_third:.3} x"
    );
    assert!(hops >= 80, "{hops}");
    assert!(worst_step <= 1.0, "{worst_step}");
    assert!(worst_third <= 1.25, "{worst_third}");
}

/// The pick comb: at position 20 % (a fifth of the string) partials 5 and 10 are gone and the others keep the comb's
/// level `2·|sin(π k β)| / √2`.
#[test]
fn the_pick_comb_notches_the_partials_at_the_position() {
    let note = 48.0;
    let d = design(note_hz(note) as f32, 3.0, 0.0, 0.0, SR);
    let t = Tuning::of(&d);
    let pick = Pick::new(0.2, d.freq_hz as f32, SR);
    let click = [1.0f32];
    let open = ring(t, Pick::OFF, &click, 2048 + 8192);
    let picked = ring(t, pick, &click, 2048 + 8192);
    for k in 1..=10u32 {
        let (hz, _) = pole_of(&d, k, d.freq_hz * f64::from(k));
        let omega = TAU * hz / f64::from(SR);
        let (a0, _) = tone(&open, 2048, 8192, omega);
        let (a1, _) = tone(&picked, 2048, 8192, omega);
        let got = 20.0 * math::log10(a1 / a0);
        let want_lin =
            2.0 * math::sin(core::f64::consts::PI * f64::from(k) * 0.2).abs() / 2f64.sqrt();
        println!(
            "partial {k}: {got:+.2} dB (comb {:+.2} dB)",
            20.0 * math::log10(want_lin.max(1e-12))
        );
        if k % 5 == 0 {
            assert!(got < -40.0, "partial {k}: {got} dB");
        } else {
            assert!(
                (got - 20.0 * math::log10(want_lin)).abs() < 0.2,
                "partial {k}: {got} dB"
            );
        }
    }
}

/// `mix` 0 passes the input bit for bit; at `mix` 1 and position 0 a click is the first sample of the ring.
#[test]
fn mix_zero_passes_the_input_and_the_click_starts_the_ring() {
    let t = Tuning::new(220.0, 2.0, 0.3, 0.0, SR);
    let mut v = Voice::new(t);
    let input: [f32; L] = core::array::from_fn(|i| math::sinf(i as f32 * 0.37));
    let seg = Segment {
        tuning: [t, t],
        pick: [Pick::OFF; 2],
        excite: [0.3, 0.3],
        gain: [1.0, 1.0],
        mix: [0.0, 0.0],
    };
    let mut io = input;
    process(
        &mut v.line,
        &mut v.hist,
        &mut v.state,
        &seg,
        &ramp(),
        &input,
        &mut io,
    );
    assert_eq!(io.map(f32::to_bits), input.map(f32::to_bits));
    let y = ring(t, Pick::OFF, &[1.0], 64);
    assert_eq!(y[0], 1.0);
}

/// After the input stops, the ring falls to exact zero with no subnormal anywhere.
#[test]
fn a_ring_ends_in_true_silence() {
    for &(f, stiff) in &[(55.0f32, 1.0f32), (880.0, 0.5), (5_000.0, 0.0)] {
        let t = Tuning::new(f, 0.05, 0.5, inharmonicity(stiff), SR);
        let pick = Pick::new(0.1, f, SR);
        let mut v = Voice::new(t);
        let mut block: [f32; L] = core::array::from_fn(|i| if i < 16 { 1.0 } else { 0.0 });
        let mut last = [1.0f32; L];
        for _ in 0..(3 * SR as usize / L) {
            last = v.block(t, [pick, pick], &block);
            block = [0.0; L];
        }
        assert!(last.iter().all(|&x| x == 0.0), "{f} Hz");
        assert!(!v.state.has_subnormal());
        assert!(
            v.line.iter().chain(&v.hist).all(|x| !x.is_subnormal()),
            "{f} Hz"
        );
        assert!(v.line.iter().all(|&x| x == 0.0), "{f} Hz");
    }
}

/// Every coefficient jumping at random every segment over the whole range, with noise in: every output finite and
/// under the ceiling, the loop's own level bounded.
#[test]
fn wild_modulation_stays_bounded() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut rand = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut v = Voice::new(Tuning::new(220.0, 1.0, 0.0, 0.0, SR));
    let mut prev_pick = Pick::OFF;
    let mut worst_line = 0.0f32;
    for _ in 0..20_000 {
        let f = 20.0 * math::exp2(rand() * 9.0);
        let t = Tuning::new(
            f as f32,
            (0.01 * math::exp2(rand() * 12.6)) as f32,
            rand() as f32,
            inharmonicity(rand() as f32),
            SR,
        );
        let pick = Pick::new((rand() * 0.5) as f32, f as f32, SR);
        let input: [f32; L] = core::array::from_fn(|_| (rand() - 0.5) as f32);
        let seg = Segment {
            tuning: [v.tuning, t],
            pick: [prev_pick, pick],
            excite: [1.0, (rand() as f32).max(0.01)],
            gain: [1.0, 1.0],
            mix: [1.0, 1.0],
        };
        let mut io = input;
        process(
            &mut v.line,
            &mut v.hist,
            &mut v.state,
            &seg,
            &ramp(),
            &input,
            &mut io,
        );
        v.tuning = t;
        prev_pick = pick;
        assert!(io.iter().all(|x| x.is_finite() && x.abs() <= 2.0));
        worst_line = v.line.iter().fold(worst_line, |m, x| m.max(x.abs()));
    }
    println!("wild modulation: the loop's largest value {worst_line:.2}");
    assert!(worst_line.is_finite() && worst_line < 1e4);
}

/// Above C5 the Thiran filter's own dispersion, which the stiffness solve leaves out (it depends on the delay's
/// fraction, so it changes from note to note; folding it into the solve makes the coefficient jump with the pitch and
/// was worse at C7), moves partials 2 to 8 off the law by up to 30 ct; they sit at 4 to 17 kHz there.
#[test]
fn above_c5_the_thiran_filter_moves_the_upper_partials() {
    let mut worst = 0.0f64;
    for note in [84.0, 90.0, 96.0] {
        let mut row = String::new();
        for stiff in [0.0f32, 0.3, 0.5, 1.0] {
            let b = inharmonicity(stiff);
            let d = design(note_hz(note) as f32, 5.0, 0.0, b, SR);
            let mut off = 0.0f64;
            for k in 2..=8u32 {
                let want = d.freq_hz * law(f64::from(k), b);
                if want > 0.45 * f64::from(SR) {
                    break;
                }
                let (hz, _) = pole_of(&d, k, want);
                let ct = cents(hz, want);
                if ct.abs() > off.abs() {
                    off = ct;
                }
            }
            worst = worst.max(off.abs());
            write!(row, " stiffness {stiff}: {off:+.1} ct;").unwrap();
        }
        println!("note {note}:{row}");
    }
    assert!(worst < 30.0, "{worst}");
}
