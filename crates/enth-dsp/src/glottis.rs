//! The `glottis` source (lane GLO, 2026-12-15; `docs/dsp/glottis.md`): a voiced source for the `vocal` filter. A
//! glottal pulse shaped by one control, Fant's `Rd` (pressed to breathy), with a spectral tilt, slight seeded cycle
//! irregularity (Klatt's flutter, jitter and shimmer) and breath noise that pulses with the glottal cycle.
//!
//! # The pulse: the LF model driven by `Rd`
//!
//! The glottal flow derivative `E(t)` of Fant, Liljencrants and Lin (1985), one period long (`T0 = 1`), with the
//! return phase ending at the period's end (`Tc = T0`) and the excitation `Ee = 1`:
//!
//! ```text
//! E(t) = E0 · e^(α t) · sin(ωg t)                         0 ≤ t ≤ Te      (open phase, ωg = π / Tp)
//! E(t) = −(e^(−ε (t − Te)) − e^(−ε (1 − Te))) / (ε Ta)     Te < t ≤ 1      (return phase)
//! ε Ta = 1 − e^(−ε (1 − Te))                                               (the return phase's time constant)
//! E(Te) = −Ee = −1                                                         (E0 from α)
//! ∫₀¹ E(t) dt = 0                                                          (the flow returns to zero: α)
//! ```
//!
//! `Tp`, `Te` and `Ta` come from `Rd` through Fant's regressions (G. Fant, "The LF-model revisited. Transformations
//! and frequency domain analysis", STL-QPSR 36(2–3), 1995, p. 122, Eqs. 2–4, read from the paper):
//!
//! ```text
//! Ra = (−1 + 4.8 Rd) / 100        Rk = (22.4 + 11.8 Rd) / 100
//! Rg = Rk (0.5 + 1.2 Rk) / (4 (0.11 Rd − Ra (0.5 + 1.2 Rk)))       (Eq. 4 solved for Rg, as Fant advises)
//! Ta = Ra,  Tp = 1 / (2 Rg),  Te = Tp (1 + Rk)                     (Fig. 1's definitions, in periods)
//! ```
//!
//! `ε` is found by Newton's method from `1 / Ta` (it converges from above on the convex equation), `α` by bisection on
//! the area balance (one sign change on `[−50, 100]` for every `Rd` of the range, checked on a fine grid). Written
//! from the papers' equations; no code was ported.
//!
//! # The tables: exact harmonics, aligned on the closure
//!
//! Each harmonic's coefficient is the closed-form integral `C_k = ∫₀¹ E(t) e^(−i 2π k t) dt` (an exponential times a
//! sinusoid on each phase), computed in `f64` with the pinned `libm` for `k = 1 … 256`, so the band-limited pulse is
//! exact (no sampling, no FFT). [`FRAMES`] = 25 frames at `Rd = 0.3 · 9^(f / 24)` (log-spaced over 0.3–2.7) go
//! through the spectral compiler ([`crate::spectral`]) into the `wt` layout (9 mip levels, Hermite read).
//!
//! - **Closure-aligned.** Every frame is shifted in time so its closure instant `Te` (the sharp negative peak, where
//!   the high harmonics come from) sits at phase [`CLOSURE`] = 0.75. Without the shift, a linear cross-fade between
//!   neighbouring frames cancels the high harmonics (their phases turn with `Te`: 20–35 dB errors); with it, the
//!   cross-fade half way between two of the 25 frames is within 0.63 dB of the exact pulse at that `Rd` for the first
//!   100 harmonics (those within 50 dB of the strongest). Phase 0 then falls where the pulse is quiet, so a note that
//!   starts at phase 0 starts softly.
//! - **Level.** From `Rd` 1.0 up every frame has the same power (the reference: the `Rd` 1.0 pulse with `Ee = 1`);
//!   below it `Ee` stays 1 (pressed pulses are spikier, so equal power would push their peak far above 1). So the
//!   level is steady from modal to breathy, and up to 6 dB lower in power toward pressed, where the brighter spectrum
//!   makes up some of the loudness. The tables' largest sample is close to 1 (measured in the tests).
//! - **Shared once per process** ([`Table::shared`]): the table depends on no parameter.
//!
//! # The voice
//!
//! Per sample: the table read at the phase (frame position from `Rd`, cross-faded like `wt`'s), times the shimmer
//! gain, through the tilt; plus the breath. Per segment: the flutter. Per cycle (at each closure): the jitter and the
//! shimmer draws.
//!
//! - **Tilt** (Klatt and Klatt's TL): a one-pole low-pass `y = x + a·(y₁ − x)` whose gain at 3 kHz is `−TL` dB against
//!   its gain at DC ([`tilt_pole`]); `TL` 0 is `a = 0`, the identity.
//! - **Flutter** (Klatt and Klatt 1990): the increment times `1 + FL/5000 · (sin 2π·12.7 t + sin 2π·7.1 t + sin 2π·4.7 t)`,
//!   with the three phases drawn per note; evaluated at each segment's end (three `sin` per voice per segment) and
//!   ramped across it.
//! - **Jitter**: each cycle (closure to closure) gets its own period factor `1 + σ·x`, drawn at the closure that
//!   starts it; `x` is a sum of four uniforms scaled to unit variance (bounded at ±3.46). `σ = jitter / c` with
//!   `c = E|x₁ − x₂|` = [`MEAN_ABS_DIFF`], so the **local jitter** (the mean absolute difference of consecutive periods
//!   over the mean period, Praat's "jitter (local)") is the parameter.
//! - **Shimmer**: each closure gets a gain `e^(σ·x)` with `σ = shimmer_dB / (20 / ln 10 · c)`, so the **local shimmer
//!   in dB** (the mean absolute dB difference of consecutive cycles' peaks) is the parameter. The gain moves linearly
//!   from one closure's value to the next across the cycle, so it never steps; at each closure it is exactly that
//!   closure's draw.
//! - **Breath** (Klatt 1980; Klatt and Klatt 1990): white noise (`noise`'s xorshift32) times the envelope
//!   `(1 − d) + d·U(φ)/U_max`, where `U` is the glottal **flow** of the same frame (a 128-point table per frame,
//!   aligned like the pulse) and `d` the `breath_pulse`: at 0 % a steady hiss, at 100 % noise only while the glottis
//!   is open. The envelope is divided by its RMS over the cycle, so `breath` sets the noise **power** whatever the
//!   pulse depth and `Rd`: a `breath` of 10 % is as much noise as a `noise` generator at 10 %, only gathered into the
//!   open phase.
//!
//! **Seeded streams.** One note seed gives four independent streams (`derive(seed, 1 … 4)`): the flutter phases, the
//! periods, the gains and the breath. The breath is drawn every sample whatever its level, and the periods and gains
//! at every closure whatever their spreads, so no amount ever shifts another stream, and the voice with the breath on
//! is the voice with it off plus the noise, sample for sample.
//!
//! Per sample everything is `f32` `+ − ×` and comparisons (no `mul_add`); `libm` runs per segment (flutter, through
//! [`math`]) and per cycle (the shimmer's `exp`), so the stream is the same on every platform.

use core::f64::consts::PI;
use std::sync::{Arc, OnceLock};

use crate::noise::White;
use crate::spectral::{Frames, Normalise, compile_fn};
use crate::util::flush::flush;
use crate::util::math;
use crate::util::rng::{Rng, derive};
use crate::wavetable::{Cursor, LEVELS, MAX_HARMONIC, cursor_rows, fingerprint_of, level_for};

#[cfg(test)]
mod tests;

/// The lowest `Rd` (pressed): the start of Fant's range.
pub const RD_MIN: f32 = 0.3;
/// The highest `Rd` (breathy): the end of Fant's main range (above it the voicing turns into an abducted offset).
pub const RD_MAX: f32 = 2.7;
/// The `Rd` whose power every breathier frame keeps (with `Ee = 1`; see the module docs, "Level").
pub const RD_REFERENCE: f64 = 1.0;
/// Frames over the `Rd` range, log-spaced.
pub const FRAMES: usize = 25;
/// The phase every frame puts its closure instant at.
pub const CLOSURE: f32 = 0.75;
/// Points per cycle of the flow envelope (plus one guard point).
pub const ENV_POINTS: usize = 128;
/// One envelope row: [`ENV_POINTS`] and the guard (the first point again).
const ENV_ROW: usize = ENV_POINTS + 1;
/// Klatt's flutter frequencies, Hz.
pub const FLUTTER_HZ: [f32; 3] = [12.7, 7.1, 4.7];
/// `E|x₁ − x₂|` for two independent draws of the unit-variance sum of four uniforms: `√3 · E|S₈ − 4|` with `S₈` an
/// Irwin–Hall(8) variable (integrated numerically to 8 digits; a test checks it by drawing).
pub const MEAN_ABS_DIFF: f32 = 1.135_608_3;
/// `20 / ln 10`: dB per neper.
const DB_PER_NEPER: f32 = 8.685_889;
/// `ln 9`, the `Rd` range's log span.
const LN_RD_SPAN: f64 = 2.197_224_577_336_219_6;

/// The four streams of a note's seed.
const STREAM_FLUTTER: u64 = 1;
const STREAM_PERIOD: u64 = 2;
const STREAM_GAIN: u64 = 3;
const STREAM_BREATH: u64 = 4;

/// `Rd` of frame `f`: `0.3 · 9^(f / 24)`.
#[must_use]
pub fn rd_of_frame(f: usize) -> f64 {
    f64::from(RD_MIN) * math::exp(LN_RD_SPAN * f as f64 / (FRAMES - 1) as f64)
}

/// The frame position (`0 ..= FRAMES − 1`) of an `Rd` (clamped to the range).
#[must_use]
pub fn frame_pos(rd: f32) -> f32 {
    let x = math::logf(rd / RD_MIN) * ((FRAMES - 1) as f64 / LN_RD_SPAN) as f32;
    x.max(0.0).min((FRAMES - 1) as f32)
}

/// The tilt's one-pole coefficient: the `a` of `y = x + a·(y₁ − x)` whose power gain at 3 kHz is `10^(−TL/10)` of its
/// gain at DC, at a sample rate whose `cos(2π · 3000 / fs)` is `cos_w` (Klatt and Klatt's TL, "dB down at 3 kHz").
/// 0 for `TL ≤ 0`. The smaller root of `(1 − G)·a² − 2(1 − G·cos ω)·a + (1 − G) = 0`, in the stable form.
#[must_use]
pub fn tilt_pole(tl_db: f32, cos_w: f64) -> f32 {
    if tl_db.is_nan() || tl_db <= 0.0 {
        return 0.0;
    }
    let g = math::pow(10.0, -f64::from(tl_db) / 10.0);
    let q = 1.0 - g * cos_w;
    let r = 1.0 - g;
    (r / (q + (q * q - r * r).sqrt())) as f32
}

/// [`Segment::jitter`] for a local jitter in percent.
#[must_use]
pub fn jitter_spread(percent: f32) -> f32 {
    percent * 0.01 / MEAN_ABS_DIFF
}

/// [`Segment::shimmer`] for a local shimmer in dB.
#[must_use]
pub fn shimmer_spread(db: f32) -> f32 {
    db / (DB_PER_NEPER * MEAN_ABS_DIFF)
}

/// [`Segment::flutter`] for Klatt's `FL` in percent: each sine's relative amplitude, `FL / 5000`.
#[must_use]
pub fn flutter_amount(percent: f32) -> f32 {
    percent / 5_000.0
}

/// [`Segment::flutter_step`] for segments of `n` samples at `sample_rate`.
#[must_use]
pub fn flutter_steps(n: usize, sample_rate: f32) -> [f32; 3] {
    FLUTTER_HZ.map(|f| f * n as f32 / sample_rate)
}

/// `cos(2π · 3000 Hz / fs)`, the tilt's reference.
#[must_use]
pub fn tilt_cos(sample_rate: f32) -> f64 {
    math::cos(2.0 * PI * 3_000.0 / f64::from(sample_rate))
}

// -----------------------------------------------------------------------------------------------------------------
// The LF model
// -----------------------------------------------------------------------------------------------------------------

/// A complex number in `f64` (the coefficients' arithmetic; nothing here needs a crate).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Complex {
    /// Real part.
    pub re: f64,
    /// Imaginary part.
    pub im: f64,
}

impl Complex {
    const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    fn add(self, o: Self) -> Self {
        Self::new(self.re + o.re, self.im + o.im)
    }

    fn sub(self, o: Self) -> Self {
        Self::new(self.re - o.re, self.im - o.im)
    }

    fn mul(self, o: Self) -> Self {
        Self::new(
            self.re * o.re - self.im * o.im,
            self.re * o.im + self.im * o.re,
        )
    }

    fn scale(self, s: f64) -> Self {
        Self::new(self.re * s, self.im * s)
    }

    fn div(self, o: Self) -> Self {
        let n = o.re * o.re + o.im * o.im;
        Self::new(
            (self.re * o.re + self.im * o.im) / n,
            (self.im * o.re - self.re * o.im) / n,
        )
    }

    /// `e^(re + i·im)`.
    fn exp(self) -> Self {
        let m = math::exp(self.re);
        Self::new(m * math::cos(self.im), m * math::sin(self.im))
    }

    /// `e^(i·x)`.
    fn cis(x: f64) -> Self {
        Self::new(math::cos(x), math::sin(x))
    }

    /// `|z|²`.
    #[must_use]
    pub fn norm_sqr(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
}

/// One LF pulse (period 1, `Ee = 1`), from an `Rd`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lf {
    /// The `Rd` it was made from.
    pub rd: f64,
    /// The flow peak, in periods.
    pub tp: f64,
    /// The closure instant (the derivative's negative peak), in periods: the open quotient.
    pub te: f64,
    /// The return phase's effective duration, in periods.
    pub ta: f64,
    /// The return phase's decay rate (per period).
    pub eps: f64,
    /// The open phase's growth rate (per period).
    pub alpha: f64,
    /// The open phase's amplitude.
    pub e0: f64,
    /// `π / Tp`.
    pub wg: f64,
    /// `e^(−ε (1 − Te))`.
    pub d: f64,
}

/// `ε` of `ε Ta = 1 − e^(−ε (1 − Te))` by Newton's method from `1 / Ta` (monotone from above: the function is convex
/// and increasing there), until a step changes nothing or after 100 steps.
fn return_rate(te: f64, ta: f64) -> f64 {
    let span = 1.0 - te;
    let mut e = 1.0 / ta;
    for _ in 0..100 {
        let x = math::exp(-e * span);
        let g = e * ta - 1.0 + x;
        let dg = ta - span * x;
        let next = e - g / dg;
        if next == e {
            break;
        }
        e = next;
    }
    e
}

impl Lf {
    /// The pulse of `rd` (meant for 0.3–2.7, Fant's range; the regressions hold there).
    #[must_use]
    pub fn from_rd(rd: f64) -> Self {
        let ra = (-1.0 + 4.8 * rd) / 100.0;
        let rk = (22.4 + 11.8 * rd) / 100.0;
        let rg = rk * (0.5 + 1.2 * rk) / (4.0 * (0.11 * rd - ra * (0.5 + 1.2 * rk)));
        let tp = 1.0 / (2.0 * rg);
        let te = tp * (1.0 + rk);
        let ta = ra;
        let wg = PI / tp;
        let eps = return_rate(te, ta);
        let d = math::exp(-eps * (1.0 - te));
        // The return phase's area, and the open phase's as a function of α (E0 eliminated through E(Te) = −1).
        let area_return = -((1.0 - d) / eps - (1.0 - te) * d) / (eps * ta);
        let (s, c) = (math::sin(wg * te), math::cos(wg * te));
        let area_open =
            |al: f64| -((al * s - wg * c) + wg * math::exp(-al * te)) / ((al * al + wg * wg) * s);
        let (mut lo, mut hi) = (-50.0f64, 100.0f64);
        for _ in 0..200 {
            let mid = f64::midpoint(lo, hi);
            if mid == lo || mid == hi {
                break;
            }
            if area_open(mid) + area_return > 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let alpha = f64::midpoint(lo, hi);
        let e0 = -1.0 / (math::exp(alpha * te) * s);
        Self {
            rd,
            tp,
            te,
            ta,
            eps,
            alpha,
            e0,
            wg,
            d,
        }
    }

    /// `E(t)`, the flow derivative (`t` in periods, any value: it repeats).
    #[must_use]
    pub fn derivative(&self, t: f64) -> f64 {
        let t = t - t.floor();
        if t <= self.te {
            self.e0 * math::exp(self.alpha * t) * math::sin(self.wg * t)
        } else {
            -(math::exp(-self.eps * (t - self.te)) - self.d) / (self.eps * self.ta)
        }
    }

    /// `U(t) = ∫₀ᵗ E`, the flow (`t` in periods, any value: it repeats); zero at the opening and the period's end.
    #[must_use]
    pub fn flow(&self, t: f64) -> f64 {
        let t = t - t.floor();
        let open = |x: f64| {
            let (al, w) = (self.alpha, self.wg);
            self.e0 * (math::exp(al * x) * (al * math::sin(w * x) - w * math::cos(w * x)) + w)
                / (al * al + w * w)
        };
        if t <= self.te {
            open(t)
        } else {
            let x = t - self.te;
            open(self.te)
                - ((1.0 - math::exp(-self.eps * x)) / self.eps - self.d * x) / (self.eps * self.ta)
        }
    }

    /// The flow's peak, `U(Tp)` (where the derivative crosses zero in the open phase).
    #[must_use]
    pub fn flow_peak(&self) -> f64 {
        self.flow(self.tp)
    }

    /// `C_k = ∫₀¹ E(t) e^(−i 2π k t) dt` (`k ≥ 1`), in closed form: `E(t) = Σ_k 2·Re(C_k e^(i 2π k t))`.
    #[must_use]
    pub fn coefficient(&self, k: usize) -> Complex {
        let om = 2.0 * PI * k as f64;
        let (al, w, te) = (self.alpha, self.wg, self.te);
        // Open phase: E0 / (2i) · [ (e^(p1 Te) − 1) / p1 − (e^(p2 Te) − 1) / p2 ].
        let one = Complex::new(1.0, 0.0);
        let p1 = Complex::new(al, w - om);
        let p2 = Complex::new(al, -(w + om));
        let i1 = p1.scale(te).exp().sub(one).div(p1);
        let i2 = p2.scale(te).exp().sub(one).div(p2);
        let open = i1.sub(i2).mul(Complex::new(0.0, -0.5)).scale(self.e0);
        // Return phase: −1/(ε Ta) · [ (e^(−iΩTe) − D) / (ε + iΩ) − D (e^(−iΩTe) − 1) / (iΩ) ] (e^(−iΩ) = 1).
        let at_te = Complex::cis(-om * te);
        let r1 = at_te
            .sub(Complex::new(self.d, 0.0))
            .div(Complex::new(self.eps, om));
        let r2 = at_te.sub(one).scale(self.d).div(Complex::new(0.0, om));
        let ret = r1.sub(r2).scale(-1.0 / (self.eps * self.ta));
        open.add(ret)
    }

    /// The coefficients `C_1 … C_256`, shifted so the closure falls at phase [`CLOSURE`]: `C_k · e^(i 2π k (Te − 0.75))`.
    #[must_use]
    pub fn aligned_coefficients(&self) -> Vec<Complex> {
        let shift = self.te - f64::from(CLOSURE);
        (1..=MAX_HARMONIC)
            .map(|k| {
                self.coefficient(k)
                    .mul(Complex::cis(2.0 * PI * k as f64 * shift))
            })
            .collect()
    }

    /// The mean square of the pulse band-limited to 256 harmonics, `2·Σ|C_k|²`.
    #[must_use]
    pub fn power(&self) -> f64 {
        (1..=MAX_HARMONIC)
            .map(|k| 2.0 * self.coefficient(k).norm_sqr())
            .sum()
    }
}

// -----------------------------------------------------------------------------------------------------------------
// The table
// -----------------------------------------------------------------------------------------------------------------

/// The 25 band-limited pulse frames and their flow envelopes.
pub struct Table {
    frames: Frames,
    /// [`FRAMES`] rows of [`ENV_ROW`]: `U/U_max` at `i / 128` of the aligned cycle, the first point repeated.
    env: Box<[f32]>,
    /// Per frame, the envelope row's mean and mean square over the cycle.
    moments: [[f32; 2]; FRAMES],
    /// Per frame, the gain its `Ee = 1` pulse was scaled by.
    gains: [f64; FRAMES],
}

impl core::fmt::Debug for Table {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("glottis::Table")
            .field("frames", &FRAMES)
            .finish_non_exhaustive()
    }
}

impl Table {
    /// Build the table (about a sixth of a second in a release build; allocates). Prefer [`Table::shared`].
    #[must_use]
    pub fn build() -> Self {
        let reference = Lf::from_rd(RD_REFERENCE).power();
        let pulses: Vec<Lf> = (0..FRAMES).map(|f| Lf::from_rd(rd_of_frame(f))).collect();
        let mut gains = [1.0f64; FRAMES];
        for (g, lf) in gains.iter_mut().zip(&pulses) {
            *g = (reference / lf.power()).sqrt().min(1.0);
        }
        let frames = compile_fn(FRAMES, Normalise::Gain(1.0), &mut |f, s| {
            let g = gains[f];
            for (i, c) in pulses[f].aligned_coefficients().into_iter().enumerate() {
                // 2·Re(C e^(ikx)) = 2·Re(C)·cos(kx) − 2·Im(C)·sin(kx).
                s.set_coefficients(i + 1, -2.0 * c.im * g, 2.0 * c.re * g);
            }
        });
        let mut env = vec![0.0f32; FRAMES * ENV_ROW].into_boxed_slice();
        let mut moments = [[0.0f32; 2]; FRAMES];
        for (f, lf) in pulses.iter().enumerate() {
            let row = &mut env[f * ENV_ROW..][..ENV_ROW];
            let peak = lf.flow_peak();
            let shift = lf.te - f64::from(CLOSURE);
            let (mut m1, mut m2) = (0.0f64, 0.0f64);
            for (i, x) in row.iter_mut().take(ENV_POINTS).enumerate() {
                let u = (lf.flow(i as f64 / ENV_POINTS as f64 + shift) / peak).clamp(0.0, 1.0);
                *x = u as f32;
                m1 += u;
                m2 += u * u;
            }
            row[ENV_POINTS] = row[0];
            moments[f] = [
                (m1 / ENV_POINTS as f64) as f32,
                (m2 / ENV_POINTS as f64) as f32,
            ];
        }
        Self {
            frames,
            env,
            moments,
            gains,
        }
    }

    /// The process-wide table: built on first use, then shared (a memo of a pure function; the audio path never
    /// touches the lock).
    #[must_use]
    pub fn shared() -> Arc<Table> {
        static CACHE: OnceLock<Arc<Table>> = OnceLock::new();
        Arc::clone(CACHE.get_or_init(|| Arc::new(Table::build())))
    }

    /// The pulse frames.
    #[must_use]
    pub fn frames(&self) -> &Frames {
        &self.frames
    }

    /// Frame `f`'s flow envelope: [`ENV_POINTS`] + 1 values in `[0, 1]`.
    #[must_use]
    pub fn env_row(&self, f: usize) -> &[f32] {
        &self.env[f * ENV_ROW..][..ENV_ROW]
    }

    /// The gain frame `f`'s `Ee = 1` pulse was scaled by.
    #[must_use]
    pub fn gain(&self, f: usize) -> f64 {
        self.gains[f]
    }

    /// Bytes of sample data (frames and envelopes).
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.frames.bytes() + self.env.len() * core::mem::size_of::<f32>()
    }

    /// FNV-1a over the frames' floats, then the envelopes'.
    #[must_use]
    pub fn fingerprint(&self) -> u64 {
        fingerprint_of(self.frames.data()) ^ fingerprint_of(&self.env).rotate_left(1)
    }

    /// Where `fp` falls: the pulse cursor at `level` and the two envelope rows with their weight.
    #[inline(always)]
    fn at(&self, level: usize, fp: f32) -> At<'_> {
        let last = FRAMES - 1;
        let fp = fp.max(0.0).min(last as f32);
        let fi = (fp as usize).min(last);
        At {
            pulse: self.frames.cursor(level, fp),
            env_a: self.env_row(fi),
            env_b: self.env_row((fi + 1).min(last)),
            weight: fp - fi as f32,
        }
    }

    /// The frame pair under every position from `lo` to `hi` when they share one (the same clamp and index as
    /// [`Table::at`]), so a segment whose position moves inside it looks the rows up once.
    #[inline(always)]
    fn pair(&self, level: usize, lo: f32, hi: f32) -> Option<Pair<'_>> {
        let last = FRAMES - 1;
        let index = |fp: f32| (fp.max(0.0).min(last as f32) as usize).min(last);
        let fi = index(lo);
        let lv = level.min(LEVELS - 1);
        (fi == index(hi)).then(|| Pair {
            a: self.frames.row(fi, lv),
            b: self.frames.row((fi + 1).min(last), lv),
            env_a: self.env_row(fi),
            env_b: self.env_row((fi + 1).min(last)),
            fi: fi as f32,
            level: lv,
        })
    }

    /// `1 / RMS` of the envelope `(1 − d) + d·u` over a cycle at frame position `fp` (moments interpolated linearly).
    #[must_use]
    pub fn breath_norm(&self, fp: f32, d: f32) -> f32 {
        let last = FRAMES - 1;
        let fp = fp.max(0.0).min(last as f32);
        let fi = (fp as usize).min(last);
        let w = fp - fi as f32;
        let (a, b) = (self.moments[fi], self.moments[(fi + 1).min(last)]);
        let m1 = a[0] + (b[0] - a[0]) * w;
        let m2 = a[1] + (b[1] - a[1]) * w;
        let c = 1.0 - d;
        let ms = c * c + 2.0 * c * d * m1 + d * d * m2;
        1.0 / ms.sqrt()
    }
}

/// The rows of one frame pair at one level (see [`Table::pair`]).
#[derive(Clone, Copy)]
struct Pair<'a> {
    a: &'a [f32],
    b: &'a [f32],
    env_a: &'a [f32],
    env_b: &'a [f32],
    fi: f32,
    level: usize,
}

impl<'a> Pair<'a> {
    /// [`Table::at`] at `fp`, which lies in this pair: only the weight is computed.
    #[inline(always)]
    fn at(&self, fp: f32) -> At<'a> {
        let weight = fp.max(0.0).min((FRAMES - 1) as f32) - self.fi;
        At {
            pulse: cursor_rows(self.a, self.b, weight, self.level),
            env_a: self.env_a,
            env_b: self.env_b,
            weight,
        }
    }
}

/// One frame position's readers.
#[derive(Clone, Copy)]
struct At<'a> {
    pulse: Cursor<'a>,
    env_a: &'a [f32],
    env_b: &'a [f32],
    weight: f32,
}

impl At<'_> {
    /// The flow envelope at `phase` (`0 ≤ phase < 1`): linear in phase, then between the two frames.
    #[inline(always)]
    fn env(&self, phase: f32) -> f32 {
        let x = phase * ENV_POINTS as f32;
        let i = (x as usize).min(ENV_POINTS - 1);
        let fr = x - i as f32;
        let a = self.env_a[i] + (self.env_a[i + 1] - self.env_a[i]) * fr;
        let b = self.env_b[i] + (self.env_b[i + 1] - self.env_b[i]) * fr;
        a + (b - a) * self.weight
    }
}

// -----------------------------------------------------------------------------------------------------------------
// The voice
// -----------------------------------------------------------------------------------------------------------------

/// What a segment renders with. Ramped values are `[start, end]`, per sample `start + (end − start)·(i + 1)/N`.
#[derive(Clone, Copy, Debug)]
pub struct Segment<'a, const N: usize> {
    /// The table.
    pub table: &'a Table,
    /// [`crate::wavetable::alias_limit`] of the sample rate.
    pub limit: f32,
    /// The phase increment from the pitch alone (cycles per sample, already clamped).
    pub dt: [f32; 2],
    /// The frame position, `0 ..= FRAMES − 1` ([`frame_pos`]).
    pub frame_pos: [f32; 2],
    /// The tilt's pole ([`tilt_pole`]).
    pub tilt: [f32; 2],
    /// The breath's level (0–1, a fraction of a full-scale white noise's power).
    pub breath: [f32; 2],
    /// The breath's pulse depth (0–1).
    pub pulse: [f32; 2],
    /// Flutter: each sine's relative amplitude at the segment's end (`FL% / 5000`).
    pub flutter: f32,
    /// Turns each flutter sine advances per segment (`FLUTTER_HZ · N / fs`).
    pub flutter_step: [f32; 3],
    /// The spread of the period factor: local jitter (a fraction) / [`MEAN_ABS_DIFF`].
    pub jitter: f32,
    /// The spread of the per-cycle log gain: local shimmer in dB / (20 / ln 10 · [`MEAN_ABS_DIFF`]).
    pub shimmer: f32,
}

/// "No level yet" (a voice that has not rendered).
const NO_LEVEL: u8 = u8::MAX;

/// [`Voice::run`]'s position modes: still, moving between two frames, crossing a frame.
const STILL: u8 = 0;
const IN_PAIR: u8 = 1;
const ACROSS: u8 = 2;

/// One voice: the phase, the cycle's period factor and gains, the tilt's state, the flutter and the four streams.
#[derive(Clone, Copy, Debug)]
pub struct Voice {
    phase: f32,
    /// The period factor of the cycle under way.
    jit: f32,
    /// The gain at the last closure and at the next.
    gain: [f32; 2],
    /// The tilt's state.
    tilt: f32,
    /// The flutter sines' phases, turns.
    flutter: [f32; 3],
    /// The flutter factor at the end of the last segment; NaN before the first.
    flutter_factor: f32,
    /// The mip level of the last segment.
    level: u8,
    periods: Rng,
    gains: Rng,
    breath: White,
}

/// A unit-variance draw bounded at ±2√3: the sum of four uniforms, centred and scaled.
#[inline(always)]
fn draw(rng: &mut Rng) -> f32 {
    let s = rng.unit_f32() + rng.unit_f32() + rng.unit_f32() + rng.unit_f32();
    (s - 2.0) * 1.732_050_8
}

/// The per-sample ramp weights `(i + 1) / N`.
struct Ramp<const N: usize>;

impl<const N: usize> Ramp<N> {
    const W: [f32; N] = {
        let mut r = [0.0; N];
        let mut i = 0;
        while i < N {
            r[i] = (i + 1) as f32 / N as f32;
            i += 1;
        }
        r
    };
}

impl Voice {
    /// A voice starting at `phase` (`0 ≤ phase < 1`, else 0) whose streams come from `seed`.
    #[must_use]
    pub fn new(seed: u64, phase: f32) -> Self {
        let phase = if (0.0..1.0).contains(&phase) {
            phase
        } else {
            0.0
        };
        let mut f = Rng::new(derive(seed, STREAM_FLUTTER));
        Self {
            phase,
            jit: 1.0,
            gain: [1.0, 1.0],
            tilt: 0.0,
            flutter: [f.unit_f32(), f.unit_f32(), f.unit_f32()],
            flutter_factor: f32::NAN,
            level: NO_LEVEL,
            periods: Rng::new(derive(seed, STREAM_PERIOD)),
            gains: Rng::new(derive(seed, STREAM_GAIN)),
            breath: White::from_seed(derive(seed, STREAM_BREATH)),
        }
    }

    /// The phase in cycles, `[0, 1)`: the closure is at [`CLOSURE`].
    #[must_use]
    pub fn phase(&self) -> f32 {
        self.phase
    }

    /// The period factor of the cycle under way.
    #[must_use]
    pub fn period_factor(&self) -> f32 {
        self.jit
    }

    /// The mip level the previous segment read (`None` before the first segment).
    #[must_use]
    pub fn level(&self) -> Option<usize> {
        (self.level != NO_LEVEL).then_some(usize::from(self.level))
    }

    /// Whether any state value is subnormal.
    #[must_use]
    pub fn has_subnormal(&self) -> bool {
        self.phase.is_subnormal() || self.tilt.is_subnormal()
    }

    /// `1 + a·Σ sin(2π·φᵢ)` at the current flutter phases.
    fn flutter_at(&self, amount: f32) -> f32 {
        if amount == 0.0 {
            return 1.0;
        }
        let s = math::sinf(core::f32::consts::TAU * self.flutter[0])
            + math::sinf(core::f32::consts::TAU * self.flutter[1])
            + math::sinf(core::f32::consts::TAU * self.flutter[2]);
        1.0 + amount * s
    }

    /// Render `N` frames into `out`.
    ///
    /// Kept out of line: whether the compiler inlines it into the engine's `Glottis::process` depends on how the
    /// engine crate falls into codegen units, and inlined it ran 6 % more instructions (the `glottis` cost case,
    /// 118.6 M against 111.8 M; lane TEX, 2026-12-15, after two new kinds moved it). The same bits either way.
    #[inline(never)]
    pub fn render<const N: usize>(&mut self, s: &Segment<'_, N>, out: &mut [f32; N]) {
        // 1. The flutter factor at the segment's start (the last segment's end) and end.
        let f0 = if self.flutter_factor.is_nan() {
            self.flutter_at(s.flutter)
        } else {
            self.flutter_factor
        };
        for (p, step) in self.flutter.iter_mut().zip(s.flutter_step) {
            *p += step;
            if *p >= 1.0 {
                *p -= 1.0;
            }
        }
        let f1 = self.flutter_at(s.flutter);
        self.flutter_factor = f1;
        let inc = [s.dt[0] * f0, s.dt[1] * f1];

        // 2. The mip level: the largest increment the segment can reach, jitter included.
        let bound = (1.0 + 3.5 * s.jitter).max(self.jit);
        let level = level_for(inc[0].max(inc[1]) * bound, s.limit);
        let fade = self.level != NO_LEVEL && usize::from(self.level) != level;
        let old = if fade { usize::from(self.level) } else { level };
        let moving = s.frame_pos[0].to_bits() != s.frame_pos[1].to_bits();
        // A moving position usually stays between two frames for a whole segment: the first and last positions the
        // loop reads bound the rest (the ramp is monotonic), so one lookup serves every sample.
        let (p0, dp) = (s.frame_pos[0], s.frame_pos[1] - s.frame_pos[0]);
        let pair = if moving {
            s.table.pair(
                level,
                p0 + dp * Ramp::<N>::W[0],
                p0 + dp * Ramp::<N>::W[N - 1],
            )
        } else {
            None
        };
        match (moving, pair, fade) {
            (false, _, false) => self.run::<N, STILL, false>(s, inc, level, old, None, out),
            (false, _, true) => self.run::<N, STILL, true>(s, inc, level, old, None, out),
            (true, Some(_), false) => self.run::<N, IN_PAIR, false>(s, inc, level, old, pair, out),
            (true, Some(_), true) => self.run::<N, IN_PAIR, true>(s, inc, level, old, pair, out),
            (true, None, false) => self.run::<N, ACROSS, false>(s, inc, level, old, None, out),
            (true, None, true) => self.run::<N, ACROSS, true>(s, inc, level, old, None, out),
        }
        self.level = level as u8;
        self.tilt = flush(self.tilt);
        self.phase = flush(self.phase);
    }

    /// The sample loop. `MOVE`: [`STILL`], [`IN_PAIR`] (the position moves between the frames of `pair`) or
    /// [`ACROSS`] (it crosses a frame); `FADE`: cross-fade the mip level `old` into `level`.
    #[inline(always)]
    fn run<const N: usize, const MOVE: u8, const FADE: bool>(
        &mut self,
        s: &Segment<'_, N>,
        inc: [f32; 2],
        level: usize,
        old: usize,
        pair: Option<Pair<'_>>,
        out: &mut [f32; N],
    ) {
        const { assert!(MOVE <= ACROSS) };
        let t = s.table;
        let (p0, dp) = (s.frame_pos[0], s.frame_pos[1] - s.frame_pos[0]);
        let fixed = t.at(level, s.frame_pos[1]);
        let fixed_old = t.frames.cursor(old, s.frame_pos[1]);
        let (i0, di) = (inc[0], inc[1] - inc[0]);
        let (a0, da) = (s.tilt[0], s.tilt[1] - s.tilt[0]);
        let (d0, dd) = (s.pulse[0], s.pulse[1] - s.pulse[0]);
        // The breath's level times its envelope's 1/RMS, at both ends.
        let b = [
            s.breath[0] * t.breath_norm(s.frame_pos[0], s.pulse[0]),
            s.breath[1] * t.breath_norm(s.frame_pos[1], s.pulse[1]),
        ];
        let (b0, db) = (b[0], b[1] - b[0]);
        let quiet = s.breath[0] == 0.0 && s.breath[1] == 0.0;
        let (mut phase, mut jit, mut g, mut y1) = (self.phase, self.jit, self.gain, self.tilt);
        for (i, o) in out.iter_mut().enumerate() {
            let w = Ramp::<N>::W[i];
            let at = match (MOVE, pair) {
                (IN_PAIR, Some(pair)) => pair.at(p0 + dp * w),
                (STILL, _) => fixed,
                _ => t.at(level, p0 + dp * w),
            };
            let mut x = at.pulse.read(phase);
            if FADE {
                let c = if MOVE == STILL {
                    fixed_old
                } else {
                    t.frames.cursor(old, p0 + dp * w)
                };
                let o = c.read(phase);
                x = o + (x - o) * w;
            }
            // Shimmer: the gain moves from the last closure's to the next across the cycle.
            let mut u = phase + (1.0 - CLOSURE);
            if u >= 1.0 {
                u -= 1.0;
            }
            x *= g[0] + (g[1] - g[0]) * u;
            // Tilt.
            y1 = x + (a0 + da * w) * (y1 - x);
            // Breath, pulsed by the flow; its noise advances every sample, heard or not.
            let n = self.breath.next_f32();
            *o = if quiet {
                y1
            } else {
                let d = d0 + dd * w;
                let e = (1.0 - d) + d * at.env(phase);
                y1 + (b0 + db * w) * e * n
            };
            // Advance; a new cycle at the closure.
            let next = phase + (i0 + di * w) * jit;
            if phase < CLOSURE && next >= CLOSURE {
                jit = 1.0 + s.jitter * draw(&mut self.periods);
                g[0] = g[1];
                g[1] = math::expf(s.shimmer * draw(&mut self.gains));
            }
            phase = if next >= 1.0 { next - 1.0 } else { next };
        }
        self.phase = phase;
        self.jit = jit;
        self.gain = g;
        self.tilt = y1;
    }
}
