//! An extended Karplus-Strong string (lane STR, 2026-12-15): the kernel of the hidden `string` voice effect
//! (`enth-engine/src/modules/string.rs`). Notes and measurements: `docs/dsp/string.md`.
//!
//! # The loop
//!
//! Per sample `n`, with `x` the module's input (the voice's own sound, after the strike window):
//!
//! ```text
//! e[n] = excite(x[n])                                   one-pole low-pass on the input (the pluck's colour)
//! u[n] = (e[n] − c·e[n − βP]) / √(1 + c²)               the pick-position comb (β = position, P the period)
//! v[n] = u[n] + g · L( S⁴( A_η( v[n − N] ) ) )          the string: delay, tuning allpass, stiffness, loss, gain
//! ```
//!
//! - `A_η(z) = (η + z⁻¹)/(1 + η z⁻¹)`: the first-order Thiran allpass for the delay's fraction `Δ ∈ [0.5, 1.5)`,
//!   with `η` solved for a phase delay of exactly `Δ` at the note (`η = sin(ω₀(1 − Δ)/2) / sin(ω₀(1 + Δ)/2)`, not the
//!   low-frequency `(1 − Δ)/(1 + Δ)`, which is 0.87 ct off at C7 and 6.6 ct at C8).
//! - `S(z) = (a + z⁻¹)/(1 + a z⁻¹)`, four equal sections (Van Duyne and Smith 1994): with `a < 0` the low
//!   frequencies take longer round the loop than the high ones, so the upper partials come out sharp, as in a stiff
//!   string. `a` is solved per note ([`design`]) so that partial 7 sits on the stiff-string law
//!   `f_k = k·f₀·√((1 + B k²)/(1 + B))` for the inharmonicity `B` the `stiffness` control asks for.
//! - `L(z) = (1 − p)/(1 − p z⁻¹)`: the loss filter, unity at DC, written `l += (1 − p)(y − l)` so its DC gain is
//!   exactly 1 in `f32`. `p` is solved per note so that the filter takes the share `d/2` of the fundamental's loss per
//!   period (`d` = `damping`), which makes the upper partials' decay a fixed fraction of the fundamental's at every
//!   note: `T60_k / T60_1 ≈ 1 / (1 + (d/2)(k² − 1))`.
//! - `g`: the loop gain, solved so the fundamental's pole sits at radius `10^(−3 / (T60·fs))`: the fundamental
//!   falls 60 dB in exactly `decay`.
//!
//! **Tuning at the pole.** The phases and magnitudes that set the delay and `g` are evaluated at the fundamental's
//! pole `z_p = r·e^{iω₀}` (`r` the radius above), not on the unit circle: with damping, the loss filter's magnitude
//! slope moves the pole off the zero-phase frequency (0.47 ct at C1 with a 2 s decay and full damping). So the
//! fundamental rings at the note and dies in `decay` exactly, at every setting (the tests measure both).
//!
//! **Bends and glide.** The caller computes a [`Tuning`] for the end of each 32-frame segment; [`process`] ramps the
//! delay, `η`'s correction, `g`, the loss and the stiffness linearly per sample. When the delay's integer part `N`
//! changes, the Thiran allpass's input state is re-read from the line at the new tap and its output state kept (both
//! paths delay the signal by the same total, so the output state is the right one): the hop costs nothing and makes
//! no click (measured against a held note and against an ideal 24-point fractional read, `docs/dsp/string.md`).
//!
//! **Level** (S2 rule 3, the exception `modal` documents): the input enters the loop unscaled, so a click of height 1
//! rings at height about 1; a held input on a partial builds up by up to `1/(1 − g)`. The caller's `gain` sets the
//! output level and [`crate::modal::ceiling`] bounds the wet signal at +6 dBFS.
//!
//! Determinism: the design runs in `f64` through the pinned `libm` (`sin`, `cos`, `exp`, `atan2`, `tan`, `cbrt`),
//! once per voice and changed segment; the per-sample code is `+ − × ÷` and integer index maths in `f32`. No
//! `mul_add`. The line is flushed on every write and the filter states once per block, so a tail reaches exact zero.
//!
//! Sources: D. Jaffe and J. O. Smith, "Extensions of the Karplus-Strong plucked-string algorithm", *Computer Music
//! Journal* 7(2), 1983; J. O. Smith, *Physical Audio Signal Processing* ("Thiran Allpass Interpolators");
//! S. Van Duyne and J. O. Smith, "A simplified approach to modeling dispersion caused by stiffness in strings and
//! plates", ICMC 1994; H. Fletcher, "Normal vibration frequencies of a stiff piano string", JASA 36(1), 1964 (the
//! law). Written from those equations; no code ported.

use crate::comb::weights;
use crate::util::flush::flush;
use crate::util::math;

/// Stiffness sections in the loop.
pub const SECTIONS: usize = 4;

/// The lowest string frequency, Hz: bounds the delay line to `fs / 20` samples (`comb`'s floor).
pub const MIN_FREQ_HZ: f32 = 20.0;

/// The highest string frequency as a fraction of the sample rate (6 kHz at 48 kHz, a period of 8 samples: room for
/// the four sections, the loss filter and at least one whole sample of line).
pub const MAX_FREQ_FRACTION: f32 = 0.125;

/// The shortest delay the line takes, in samples: `N ≥ 1` with `Δ ∈ [0.5, 1.5)`.
pub const MIN_DELAY: f64 = 1.5;

/// The partial the stiffness solve puts on the law (the highest one below 0.45·fs if partial 7 is above it).
pub const MATCH_PARTIAL: u32 = 7;

/// The inharmonicity `B` at `stiffness` 100 % (`B = B_max · s³`).
pub const INHARMONICITY_MAX: f64 = 4e-3;

/// The stiffest section coefficient.
pub const STIFF_MIN: f64 = -0.98;

/// The loss filter takes at most this much of the fundamental per period, as a power ratio (−20 dB).
pub const LOSS_FLOOR: f64 = 0.01;

/// The loss filter's pole at most.
pub const POLE_MAX: f64 = 0.9999;

/// The loop gain at most (a guard; the design gives at most `√G₁ < 1`).
pub const GAIN_MAX: f64 = 1.0 - 1.0 / 1_048_576.0;

/// The shortest and longest `decay`, seconds (the catalogue's range).
pub const T60_MIN_S: f32 = 0.01;
/// See [`T60_MIN_S`].
pub const T60_MAX_S: f32 = 60.0;

/// The pick-position comb fades in over positions `0 … PICK_FADE` (a fraction of the string): continuous at 0.
pub const PICK_FADE: f32 = 0.05;

/// The largest `position` (half the string).
pub const PICK_MAX: f32 = 0.5;

/// `ln 1000`: an amplitude fall of 60 dB.
const LN_1000: f64 = 6.907_755_278_982_137;

const TAU: f64 = core::f64::consts::TAU;

/// The length of one voice's delay line: a power of two holding the longest period (`fs / 20`) and a margin.
#[must_use]
pub fn line_len(sample_rate: f32) -> usize {
    ((sample_rate / MIN_FREQ_HZ).ceil() as usize + 4).next_power_of_two()
}

/// The length of one voice's input history for the pick comb: half the longest period and the interpolator's taps.
#[must_use]
pub fn hist_len(sample_rate: f32) -> usize {
    ((PICK_MAX * sample_rate / MIN_FREQ_HZ).ceil() as usize + 4).next_power_of_two()
}

/// The string frequency clamped to [`MIN_FREQ_HZ`]` … `[`MAX_FREQ_FRACTION`]`·fs` (a NaN becomes the minimum).
#[must_use]
pub fn clamp_freq(freq_hz: f32, sample_rate: f32) -> f32 {
    if freq_hz >= MIN_FREQ_HZ {
        freq_hz.min(MAX_FREQ_FRACTION * sample_rate)
    } else {
        MIN_FREQ_HZ
    }
}

/// The inharmonicity `B` for `stiffness` as a fraction (0 … 1, clamped; NaN is 0): `B_max · s³`.
#[must_use]
pub fn inharmonicity(stiffness: f32) -> f64 {
    let s = if stiffness.is_nan() {
        0.0
    } else {
        f64::from(stiffness.clamp(0.0, 1.0))
    };
    INHARMONICITY_MAX * s * s * s
}

/// The stiff-string law: partial `k`'s frequency over the fundamental's, `k·√((1 + B k²)/(1 + B))`.
#[must_use]
pub fn law(k: f64, b: f64) -> f64 {
    k * ((1.0 + b * k * k) / (1.0 + b)).sqrt()
}

/// A complex number in `f64` (the design's arithmetic only).
#[derive(Clone, Copy, Debug, PartialEq)]
struct C {
    re: f64,
    im: f64,
}

impl C {
    fn norm(self) -> f64 {
        (self.re * self.re + self.im * self.im).sqrt()
    }

    fn arg(self) -> f64 {
        math::atan2(self.im, self.re)
    }
}

/// `(a + w)/(1 + a·w)` at `w = z⁻¹`: a first-order allpass's value, as (magnitude, phase).
fn allpass_at(a: f64, w: C) -> (f64, f64) {
    let num = C {
        re: a + w.re,
        im: w.im,
    };
    let den = C {
        re: 1.0 + a * w.re,
        im: a * w.im,
    };
    let mut phase = num.arg() - den.arg();
    if phase > core::f64::consts::PI {
        phase -= TAU;
    } else if phase <= -core::f64::consts::PI {
        phase += TAU;
    }
    (num.norm() / den.norm(), phase)
}

/// The phase delay of the loss one-pole `p` at `w` (on the unit circle), in samples.
fn loss_delay(p: f64, w: f64, s: f64, c: f64) -> f64 {
    math::atan2(p * s, 1.0 - p * c) / w
}

/// The loss pole `p ∈ [0, 1)` whose power gain at `w` (cosine `c`) is `target ∈ (0, 1]`: the root of
/// `(1 − t)p² − 2(1 − t·c)p + (1 − t) = 0` in `[0, 1)`, in the stable form `B / (A + √(A² − B²))`.
fn loss_pole(c: f64, target: f64) -> f64 {
    if target >= 1.0 {
        return 0.0;
    }
    let a = 1.0 - target * c;
    let b = 1.0 - target;
    b / (a + (a * a - b * b).max(0.0).sqrt())
}

/// The loss pole whose phase delay at `w` is `delay` samples (for the budget at the highest notes), at most
/// [`POLE_MAX`]: `atan(p·s/(1 − p·c)) = delay·w` solved for `p`.
fn loss_pole_for_delay(delay: f64, w: f64, s: f64, c: f64) -> f64 {
    let psi = delay * w;
    if psi >= core::f64::consts::FRAC_PI_2 {
        return POLE_MAX;
    }
    if psi <= 0.0 {
        return 0.0;
    }
    let t = math::tan(psi);
    (t / (s + t * c)).clamp(0.0, POLE_MAX)
}

/// The section coefficient from the small-`ω` expansion: the four sections' phase delay falls by about
/// `M·C(r)·ω²` with `C(r) = (r/3)(1 + r)(1 + 2r)`, `r = −a/(1 + a)`, which puts the partials at `B ≈ M·C(r)·ω₀³/π`.
/// Solved for `r` (a cubic, Newton from an upper bound) and returned as `a = −r/(1 + r)`. The start of [`stiffness`].
fn stiff_taylor(w0: f64, b: f64) -> f64 {
    let ct = core::f64::consts::PI * b / (SECTIONS as f64 * w0 * w0 * w0);
    // 2r³ + 3r² + r = 3·Ct: both 3·Ct and ∛(1.5·Ct) bound the root from above, so Newton descends monotonically.
    let mut r = (3.0 * ct).min(math::cbrt(1.5 * ct));
    for _ in 0..6 {
        let f = ((2.0 * r + 3.0) * r + 1.0) * r - 3.0 * ct;
        let df = (6.0 * r + 6.0) * r + 1.0;
        r -= f / df;
    }
    let r = r.max(0.0);
    -r / (1.0 + r)
}

/// What the stiffness solve settled on.
struct Stiffness {
    a: f64,
    partial: u32,
    clamped: bool,
}

/// The section coefficient `a ∈ [`[`STIFF_MIN`]`, 0]` that puts partial [`MATCH_PARTIAL`] on the law for `b`, given
/// the loss pole `p` (whose own dispersion it subtracts) and the most delay the four sections may take at `w0`.
/// A safeguarded Newton iteration, six steps, from [`stiff_taylor`]. `a = 0` when `b` is 0 or the loss filter alone
/// already sharpens the partial past the law.
fn stiffness(w0: f64, s0: f64, c0: f64, period: f64, p: f64, b: f64, budget: f64) -> Stiffness {
    let none = Stiffness {
        a: 0.0,
        partial: 0,
        clamped: false,
    };
    if b <= 0.0 {
        return none;
    }
    let mut k = MATCH_PARTIAL;
    while k >= 2 && w0 * law(f64::from(k), b) > 0.45 * TAU {
        k -= 1;
    }
    if k < 2 {
        return none;
    }
    let wr = w0 * law(f64::from(k), b);
    let (sr, cr) = (math::sin(wr), math::cos(wr));
    // The four sections must make up the rest of the dispersion the law asks for at partial k.
    let rhs =
        period - TAU * f64::from(k) / wr + (loss_delay(p, wr, sr, cr) - loss_delay(p, w0, s0, c0));
    if rhs <= 0.0 {
        return Stiffness { partial: k, ..none };
    }
    let m = SECTIONS as f64;
    let f = |a: f64| {
        m * (2.0 / wr * math::atan2(a * sr, 1.0 + a * cr)
            - 2.0 / w0 * math::atan2(a * s0, 1.0 + a * c0))
            - rhs
    };
    let df = |a: f64| {
        m * (2.0 / wr * sr / (1.0 + 2.0 * a * cr + a * a)
            - 2.0 / w0 * s0 / (1.0 + 2.0 * a * c0 + a * a))
    };
    // The budget: the sections' phase delay at w0 is at most `budget`, i.e. `a ≥ a_fit` (closed form).
    let mut lo = STIFF_MIN;
    let per = budget / m;
    if per < 1.0 {
        return Stiffness {
            partial: k,
            clamped: true,
            ..none
        };
    }
    let phi = (1.0 - per) * w0 * 0.5;
    if phi > -core::f64::consts::FRAC_PI_2 {
        let t = math::tan(phi);
        lo = lo.max(t / (s0 - t * c0));
    }
    let mut hi = 0.0f64;
    if f(lo) <= 0.0 {
        return Stiffness {
            a: lo,
            partial: k,
            clamped: true,
        };
    }
    let mut a = stiff_taylor(w0, b).clamp(lo, hi);
    for _ in 0..6 {
        let fa = f(a);
        if fa > 0.0 {
            lo = a;
        } else {
            hi = a;
        }
        let next = a - fa / df(a);
        a = if (lo..=hi).contains(&next) {
            next
        } else {
            f64::midpoint(lo, hi)
        };
    }
    Stiffness {
        a,
        partial: k,
        clamped: false,
    }
}

/// Everything the design settles on for one note and setting, in `f64` (the tests and the docs read it; the kernel
/// runs on its [`Tuning`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Design {
    /// The string frequency after the clamp, Hz.
    pub freq_hz: f64,
    /// The sample rate, Hz.
    pub sample_rate: f64,
    /// The fundamental's T60 after the clamp, seconds.
    pub t60_s: f64,
    /// The period `fs / f₀`, samples.
    pub period: f64,
    /// The line's whole delay `N`.
    pub whole: f64,
    /// The Thiran allpass's fraction `Δ ∈ [0.5, 1.5)`.
    pub frac: f64,
    /// The Thiran coefficient `η`.
    pub eta: f64,
    /// The loss filter's pole `p`.
    pub pole: f64,
    /// The stiffness sections' coefficient `a`.
    pub stiff: f64,
    /// The loop gain `g`.
    pub gain: f64,
    /// The inharmonicity the law was asked for.
    pub inharmonicity: f64,
    /// The partial put on the law (0 without stiffness).
    pub partial: u32,
    /// The stiffness hit the per-note limit (the sections could not take the delay the law asks for).
    pub stiff_clamped: bool,
    /// The damping hit the per-note limit (the loss filter could not take its share at this period).
    pub loss_clamped: bool,
}

/// The design for a string at `freq_hz` (clamped by [`clamp_freq`]) whose fundamental falls 60 dB in `t60_s`
/// seconds (clamped to [`T60_MIN_S`]` … `[`T60_MAX_S`]), with `damping` (0 … 1) and the inharmonicity `b` (0 …
/// [`INHARMONICITY_MAX`]; see [`inharmonicity`]). NaNs fall to the bottom of their range.
#[must_use]
pub fn design(freq_hz: f32, t60_s: f32, damping: f32, b: f64, sample_rate: f32) -> Design {
    let fs = f64::from(sample_rate);
    let f0 = f64::from(clamp_freq(freq_hz, sample_rate));
    let t60 = f64::from(if t60_s.is_nan() {
        T60_MIN_S
    } else {
        t60_s.clamp(T60_MIN_S, T60_MAX_S)
    });
    let d = if damping.is_nan() {
        0.0
    } else {
        f64::from(damping.clamp(0.0, 1.0))
    };
    let b = if b.is_nan() {
        0.0
    } else {
        b.clamp(0.0, INHARMONICITY_MAX)
    };
    let m = SECTIONS as f64;
    let w0 = TAU * f0 / fs;
    let period = fs / f0;
    let alpha = LN_1000 / (t60 * fs);
    let (s0, c0) = (math::sin(w0), math::cos(w0));
    // The loss filter: its power gain at f0 is the fundamental's per-period power loss raised to `d`, i.e. it takes
    // the share d/2 of the loss in dB; never more than 20 dB, never a pole past POLE_MAX, never more delay than the
    // period leaves after the four sections and the shortest line.
    let target = math::exp(-alpha * period * d).max(LOSS_FLOOR);
    let mut pole = loss_pole(c0, target).min(POLE_MAX);
    let room = period - m - MIN_DELAY;
    let mut loss_clamped = false;
    if loss_delay(pole, w0, s0, c0) > room {
        pole = loss_pole_for_delay(room, w0, s0, c0);
        loss_clamped = true;
    }
    let budget = period - loss_delay(pole, w0, s0, c0) - MIN_DELAY;
    let st = stiffness(w0, s0, c0, period, pole, b, budget);
    // The tuning, at the fundamental's pole z_p = r·e^{iω₀}: w = 1/z_p.
    let r = math::exp(-alpha);
    let w = C {
        re: c0 / r,
        im: -s0 / r,
    };
    let loss_den = C {
        re: 1.0 - pole * w.re,
        im: -pole * w.im,
    };
    let loss_mag = (1.0 - pole) / loss_den.norm();
    let loss_arg = -loss_den.arg();
    let (stiff_mag, stiff_arg) = allpass_at(st.a, w);
    let delay = (period + (loss_arg + m * stiff_arg) / w0).max(MIN_DELAY);
    let whole = (delay - 0.5).floor();
    let frac = delay - whole;
    let eta = math::sin(w0 * (1.0 - frac) * 0.5) / math::sin(w0 * (1.0 + frac) * 0.5);
    let (thiran_mag, _) = allpass_at(eta, w);
    let stiff_pow = (stiff_mag * stiff_mag) * (stiff_mag * stiff_mag);
    let gain = (math::exp(-alpha * whole) / (loss_mag * stiff_pow * thiran_mag)).min(GAIN_MAX);
    Design {
        freq_hz: f0,
        sample_rate: fs,
        t60_s: t60,
        period,
        whole,
        frac,
        eta,
        pole,
        stiff: st.a,
        gain,
        inharmonicity: b,
        partial: st.partial,
        stiff_clamped: st.clamped,
        loss_clamped,
    }
}

/// The loop's run-time coefficients at one segment end, in `f32`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// The line's delay including the Thiran's fraction, `N + Δ`, samples.
    pub delay: f32,
    /// `η − (1 − Δ)/(1 + Δ)`: the exact coefficient's offset from the low-frequency Thiran formula, which the kernel
    /// evaluates per sample.
    pub eta_fix: f32,
    /// The loop gain `g`.
    pub gain: f32,
    /// `1 − p`, the loss filter's step.
    pub loss: f32,
    /// The stiffness sections' coefficient `a`.
    pub stiff: f32,
}

impl Tuning {
    /// The coefficients of a design.
    #[must_use]
    pub fn of(d: &Design) -> Self {
        let q = (1.0 - d.frac) / (1.0 + d.frac);
        Self {
            delay: (d.whole + d.frac) as f32,
            eta_fix: (d.eta - q) as f32,
            gain: d.gain as f32,
            loss: (1.0 - d.pole) as f32,
            stiff: d.stiff as f32,
        }
    }

    /// The coefficients for these settings (see [`design`]).
    #[must_use]
    pub fn new(freq_hz: f32, t60_s: f32, damping: f32, b: f64, sample_rate: f32) -> Self {
        Self::of(&design(freq_hz, t60_s, damping, b, sample_rate))
    }
}

/// The pick-position comb's coefficients at one segment end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    /// `β·P`, samples (at least 1).
    pub delay: f32,
    /// `c = min(1, β / `[`PICK_FADE`]`)`: 0 is no comb.
    pub depth: f32,
    /// `1/√(1 + c²)`: the comb's power gain for a broadband input is 1.
    pub norm: f32,
}

impl Pick {
    /// No comb.
    pub const OFF: Self = Self {
        delay: 1.0,
        depth: 0.0,
        norm: 1.0,
    };

    /// The comb for `position` (a fraction of the string, 0 … 0.5, clamped; NaN is 0) at `freq_hz` (clamped by
    /// [`clamp_freq`]).
    #[must_use]
    pub fn new(position: f32, freq_hz: f32, sample_rate: f32) -> Self {
        let beta = if position.is_nan() {
            0.0
        } else {
            position.clamp(0.0, PICK_MAX)
        };
        if beta == 0.0 {
            return Self::OFF;
        }
        let period = sample_rate / clamp_freq(freq_hz, sample_rate);
        let depth = (beta / PICK_FADE).min(1.0);
        Self {
            delay: (beta * period).max(1.0),
            depth,
            norm: (1.0 / (1.0 + f64::from(depth) * f64::from(depth)).sqrt()) as f32,
        }
    }
}

/// The input filter's step for a corner at `hz` (`1 − e^{−2π·hz/fs}`), or exactly 1 (no filter) at or above
/// `open_hz` or above 0.45·fs.
#[must_use]
pub fn excite_step(hz: f32, open_hz: f32, sample_rate: f32) -> f32 {
    if hz.is_nan() || hz >= open_hz || hz >= 0.45 * sample_rate {
        return 1.0;
    }
    let hz = f64::from(hz.max(1.0));
    (1.0 - math::exp(-TAU * hz / f64::from(sample_rate))) as f32
}

/// One voice's state besides its two lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// The loop line's write position (the line holds `v[n − 1]` at `write − 1`).
    write: u32,
    /// The input history's write position.
    hist_write: u32,
    /// The line's whole delay the Thiran allpass is reading at.
    whole: u32,
    /// The Thiran allpass's previous input.
    thiran_in: f32,
    /// The previous outputs of the Thiran allpass (`[0]`) and the four sections.
    out: [f32; SECTIONS + 1],
    /// The loss filter's memory.
    loss: f32,
    /// The input filter's memory.
    excite: f32,
}

impl State {
    /// A silent string (the lines must be zeroed too).
    pub const ZERO: Self = Self {
        write: 0,
        hist_write: 0,
        whole: 0,
        thiran_in: 0.0,
        out: [0.0; SECTIONS + 1],
        loss: 0.0,
        excite: 0.0,
    };

    /// Whether any state value is subnormal (never, with the flushes; for the engine's audit).
    #[must_use]
    pub fn has_subnormal(&self) -> bool {
        self.thiran_in.is_subnormal()
            || self.out.iter().any(|x| x.is_subnormal())
            || self.loss.is_subnormal()
            || self.excite.is_subnormal()
    }
}

/// One segment: every coefficient at its start (the previous segment's end) and its end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    /// The loop at the start and the end.
    pub tuning: [Tuning; 2],
    /// The pick comb at the start and the end.
    pub pick: [Pick; 2],
    /// The input filter's step at the start and the end ([`excite_step`]; 1 is no filter).
    pub excite: [f32; 2],
    /// The output gain (linear) at the start and the end.
    pub gain: [f32; 2],
    /// The mix (0 … 1) at the start and the end.
    pub mix: [f32; 2],
}

/// Run one block of one voice. `line` ([`line_len`] samples) and `hist` ([`hist_len`]) are the voice's loop line and
/// input history, both powers of two; `drive` is the input (the voice's signal through the caller's strike window);
/// `io` is the dry signal on entry and the output on return. Every coefficient ramps linearly from `seg.*[0]` to
/// `seg.*[1]` along `ramp` (`ramp[i] = (i + 1)/L`: the last sample has the end values). At a mix of exactly 0
/// throughout, `io` is not written (the dry signal passes bit for bit) while the string keeps ringing.
///
/// # Panics
/// In debug builds, if a line's length is not a power of two.
pub fn process<const L: usize>(
    line: &mut [f32],
    hist: &mut [f32],
    state: &mut State,
    seg: &Segment,
    ramp: &[f32; L],
    drive: &[f32; L],
    io: &mut [f32; L],
) {
    debug_assert!(line.len().is_power_of_two() && hist.len().is_power_of_two());
    let still = seg.tuning[0] == seg.tuning[1]
        && seg.pick[0] == seg.pick[1]
        && seg.excite[0].to_bits() == seg.excite[1].to_bits()
        && seg.gain[0].to_bits() == seg.gain[1].to_bits()
        && seg.mix[0].to_bits() == seg.mix[1].to_bits();
    let pick = seg.pick[0].depth != 0.0 || seg.pick[1].depth != 0.0;
    let excite = seg.excite[0] != 1.0 || seg.excite[1] != 1.0;
    let silent = seg.mix == [0.0, 0.0];
    let k = Block { seg, ramp, silent };
    match (still, pick, excite) {
        (true, false, false) => run::<false, false, false, L>(line, hist, state, &k, drive, io),
        (true, false, true) => run::<false, false, true, L>(line, hist, state, &k, drive, io),
        (true, true, false) => run::<false, true, false, L>(line, hist, state, &k, drive, io),
        (true, true, true) => run::<false, true, true, L>(line, hist, state, &k, drive, io),
        (false, false, false) => run::<true, false, false, L>(line, hist, state, &k, drive, io),
        (false, false, true) => run::<true, false, true, L>(line, hist, state, &k, drive, io),
        (false, true, false) => run::<true, true, false, L>(line, hist, state, &k, drive, io),
        (false, true, true) => run::<true, true, true, L>(line, hist, state, &k, drive, io),
    }
    state.thiran_in = flush(state.thiran_in);
    state.out = state.out.map(flush);
    state.loss = flush(state.loss);
    state.excite = flush(state.excite);
}

/// The block's inputs besides the buffers.
struct Block<'a, const L: usize> {
    seg: &'a Segment,
    ramp: &'a [f32; L],
    silent: bool,
}

/// A value at ramp position `t` from `a` to `a + d` (`d` the difference).
#[inline(always)]
fn lerp(a: f32, d: f32, t: f32) -> f32 {
    a + d * t
}

/// The coefficients at one sample.
#[derive(Clone, Copy)]
struct Now {
    whole: u32,
    eta: f32,
    gain: f32,
    loss: f32,
    stiff: f32,
    pick_whole: usize,
    pick_w: [f32; 4],
    depth: f32,
    norm: f32,
    excite: f32,
    out_gain: f32,
    mix: f32,
}

/// The line's whole delay and the Thiran coefficient for the delay `d` (clamped to the line) and the offset `fix`.
#[inline(always)]
fn thiran(d: f32, fix: f32, dmax: f32) -> (u32, f32) {
    let d = d.max(MIN_DELAY as f32).min(dmax);
    let whole = (d - 0.5).floor();
    let frac = d - whole;
    (whole as u32, (1.0 - frac) / (1.0 + frac) + fix)
}

/// The pick comb's whole tap and Lagrange weights for the delay `d` (clamped to `1 … hmax`).
#[inline(always)]
fn pick_tap(d: f32, hmax: f32) -> (usize, [f32; 4]) {
    let d = d.max(1.0).min(hmax);
    let whole = d as usize;
    (whole, weights(d - whole as f32))
}

#[inline(always)]
fn run<const MOVING: bool, const PICK: bool, const EXCITE: bool, const L: usize>(
    line: &mut [f32],
    hist: &mut [f32],
    state: &mut State,
    k: &Block<'_, L>,
    drive: &[f32; L],
    io: &mut [f32; L],
) {
    let seg = k.seg;
    let mask = line.len() - 1;
    let hmask = hist.len() - 1;
    let dmax = (line.len() - 4) as f32;
    let hmax = (hist.len() - 4) as f32;
    let [t0, t1] = seg.tuning;
    let [p0, p1] = seg.pick;
    // Start values and differences.
    let dd = [
        t1.delay - t0.delay,
        t1.eta_fix - t0.eta_fix,
        t1.gain - t0.gain,
        t1.loss - t0.loss,
        t1.stiff - t0.stiff,
        p1.delay - p0.delay,
        p1.depth - p0.depth,
        p1.norm - p0.norm,
        seg.excite[1] - seg.excite[0],
        seg.gain[1] - seg.gain[0],
        seg.mix[1] - seg.mix[0],
    ];
    let at = |t: f32| -> Now {
        let (whole, eta) = thiran(lerp(t0.delay, dd[0], t), lerp(t0.eta_fix, dd[1], t), dmax);
        let (pick_whole, pick_w) = if PICK {
            pick_tap(lerp(p0.delay, dd[5], t), hmax)
        } else {
            (1, [0.0; 4])
        };
        Now {
            whole,
            eta,
            gain: lerp(t0.gain, dd[2], t),
            loss: lerp(t0.loss, dd[3], t),
            stiff: lerp(t0.stiff, dd[4], t),
            pick_whole,
            pick_w,
            depth: lerp(p0.depth, dd[6], t),
            norm: lerp(p0.norm, dd[7], t),
            excite: lerp(seg.excite[0], dd[8], t),
            out_gain: lerp(seg.gain[0], dd[9], t),
            mix: lerp(seg.mix[0], dd[10], t),
        }
    };
    // Without a ramp, every coefficient is the end value for the whole block.
    let steady = if MOVING { None } else { Some(at(1.0)) };
    let mut w = state.write;
    let mut hw = state.hist_write;
    let mut whole_now = state.whole;
    let mut x1 = state.thiran_in;
    let mut o = state.out;
    let mut l = state.loss;
    let mut ex = state.excite;
    for (i, (y, &x)) in io.iter_mut().zip(drive).enumerate() {
        let c = match steady {
            Some(c) => c,
            None => at(k.ramp[i]),
        };
        // The input: the pluck's colour, then the pick-position comb.
        let e = if EXCITE {
            ex += c.excite * (x - ex);
            ex
        } else {
            x
        };
        hist[(hw as usize) & hmask] = flush(e);
        let u = if PICK {
            let back = |b: usize| hist[(hw.wrapping_sub(b as u32) as usize) & hmask];
            let m = c.pick_whole;
            let delayed = c.pick_w[0] * back(m - 1)
                + c.pick_w[1] * back(m)
                + c.pick_w[2] * back(m + 1)
                + c.pick_w[3] * back(m + 2);
            (e - c.depth * delayed) * c.norm
        } else {
            e
        };
        hw = hw.wrapping_add(1);
        // The hop: a new whole delay re-reads the allpass's input state from the line (its output state holds).
        if c.whole != whole_now {
            whole_now = c.whole;
            x1 = line[(w.wrapping_sub(whole_now + 1) as usize) & mask];
        }
        let xin = line[(w.wrapping_sub(whole_now) as usize) & mask];
        // The Thiran allpass, then the four stiffness sections: y = a·(x − y₁) + x₁ each.
        let s0 = c.eta * (xin - o[0]) + x1;
        x1 = xin;
        let s1 = c.stiff * (s0 - o[1]) + o[0];
        let s2 = c.stiff * (s1 - o[2]) + o[1];
        let s3 = c.stiff * (s2 - o[3]) + o[2];
        let s4 = c.stiff * (s3 - o[4]) + o[3];
        o = [s0, s1, s2, s3, s4];
        // The loss filter (unity at DC by construction) and the loop gain.
        l += c.loss * (s4 - l);
        let v = flush(u + c.gain * l);
        line[(w as usize) & mask] = v;
        w = w.wrapping_add(1);
        if !k.silent {
            let wet = crate::modal::ceiling(c.out_gain * v);
            *y = (1.0 - c.mix) * *y + c.mix * wet;
        }
    }
    state.write = w;
    state.hist_write = hw;
    state.whole = whole_now;
    state.thiran_in = x1;
    state.out = o;
    state.loss = l;
    state.excite = ex;
}

#[cfg(test)]
mod tests;
