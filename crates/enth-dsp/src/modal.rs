//! A bank of ringing modes that an input excites (lane RES, 2026-12-15): the kernel of the hidden `modal` voice
//! effect (`enth-engine/src/modules/modal.rs`). Notes and measurements: `docs/dsp/modal.md`.
//!
//! # The resonator
//!
//! Each mode is a complex one-pole filter, Mathews and Smith's "phasor filter" (*Methods for synthesizing very high
//! Q parametrically well behaved two pole filters*, SMAC 2003): a state `z` turned and shrunk by the pole
//! `p = r·e^{iω}` once a sample, the input added to its real part,
//!
//! ```text
//! z[n] = p·z[n−1] + x[n]          y[n] = Σ_k g_k · im z_k[n]
//! ```
//!
//! so a one-sample click of height 1 rings each mode as `g_k · r_k^n · sin(n·ω_k)`: a sine from phase 0 (no click
//! at the strike) at the mode's gain, falling 60 dB in `T60` (`r = 10^(−3 / (T60·fs))`). The same click into a
//! `partials` bank's rotators, which are this recurrence with `r = 1` and no input, gives the same partials.
//!
//! - **Written as an increment.** The pole is stored as `d = p − 1` and the state updated as `z + d·z + x`
//!   (four multiplies and five adds a mode), so a pole within `10⁻⁶` of the unit circle (a 60 s ring) keeps its
//!   radius to `f32`'s relative precision instead of the absolute one: the plain form `p·z` rounds `|p|` by up to
//!   `3·10⁻⁸`, which moves a 60 s T60 by about 1 % (the tests measure both). The Faust library's `modeFilter`
//!   notes the same effect for its Chamberlin form ("each state is updated by adding a small increment").
//! - **Transient-free under modulation.** Changing `ω` between samples only changes how far `z` turns next: `|z|`
//!   is untouched, so a bend or a fast vibrato moves the ringing pitch with no amplitude jump. That is the reason
//!   for this form over a state-variable band-pass, whose stored energy is rescaled by a coefficient change (the
//!   tests compare the two).
//! - **Gains at the output.** The mode gains `g_k` (level, strike position, alias fade, the module's gain) multiply
//!   the ringing, ramped linearly across each block, so moving them never clicks and never disturbs the state.
//! - **A soft ceiling on the sum** ([`ceiling`]): the identity up to full scale, at most +6 dBFS. A mode driven at its
//!   own frequency gains up to `1 / (2(1 − r))` (+71 dB for a 1 s ring), so a held oscillator on a mode's pitch would
//!   otherwise be unbounded in practice; a strike at sane levels never reaches it.
//!
//! The modes of one bank run side by side in fixed arrays (one loop over the 16 modes per sample: lane-wise IEEE
//! operations, the same bits whether or not the compiler uses SIMD lanes), and their outputs are summed in one fixed
//! order ([`sum`]). No FMA (Rust never contracts `a * b + c`); the coefficients come from the pinned `libm` in `f64`
//! and are rounded to `f32` once. The state is flushed to zero below `1e-15` at the end of every block.
//!
//! # The shaping laws (ported from Mutable Instruments' Rings)
//!
//! [`stiffness`], [`stretch`], [`q_loss`] and [`position_weight`] are the laws of `rings/dsp/resonator.cc` and
//! `rings/resources/lookup_tables.py` (Emilie Gillet, 2015, MIT; the notice is in `THIRD_PARTY_NOTICES.md`), applied
//! to a bank whose modes come from lists instead of the harmonic series. Where they differ from Rings:
//!
//! - Rings reads the stiffness from a 257-point table of the formula; here the formula itself is evaluated.
//! - Rings' STRUCTURE knob runs 0 … 1 with no stretch from 0.25 to 0.3; here `structure` runs −100 … +100 % with no
//!   stretch at 0 only: −100 … 0 % is Rings' 0 … 0.25 (negative stiffness: the upper modes squeezed together) and
//!   0 … +100 % its 0.3 … 1 (positive: spread apart, as a stiff string, then a bar).
//! - Rings' Q loss shortens each mode's Q (and so, at a fixed base Q, its decay) by a factor per mode; here the same
//!   factors multiply each mode's own decay from the lists. Rings' clipping guard (a narrower brightness range at a
//!   very low structure) is left out: the bank has no fixed-point headroom to guard.
//! - Rings applies its amplitudes with a cheap cosine recurrence per sample; here each weight is computed once per
//!   change of position, `cos` from `libm`.

use crate::util::flush::flush;
use crate::util::math;

/// Modes in a bank.
pub const MODES: usize = 16;

/// `ln 1000`: an amplitude fall of 60 dB.
pub const LN_1000: f64 = 6.907_755_278_982_137;

/// A mode is at full gain up to this fraction of the sample rate …
pub const FADE_LO: f64 = 0.40;
/// … and silent from this one on (a linear fade between: the gain follows the pitch per block, so a glide through
/// the band fades a mode in or out without a click).
pub const FADE_HI: f64 = 0.45;

/// The shortest decay a mode is given, in samples (shorter ones, from a list's 10 ms divided by the damping and the
/// Q loss, ring this long): keeps `r` above 0.
pub const MIN_T60_SAMPLES: f64 = 1.0;

/// A bank's state: each mode's `z = re + i·im`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// The real parts.
    pub re: [f32; MODES],
    /// The imaginary parts (the output, before the gains).
    pub im: [f32; MODES],
}

impl State {
    /// Every mode at rest.
    pub const ZERO: Self = Self {
        re: [0.0; MODES],
        im: [0.0; MODES],
    };

    /// Whether any state value is subnormal (never, with the flush; for the engine's audit).
    #[must_use]
    pub fn has_subnormal(&self) -> bool {
        self.re.iter().chain(&self.im).any(|x| x.is_subnormal())
    }
}

/// A bank's poles, each as `d = p − 1` (see the module docs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Poles {
    /// `r·cos ω − 1`.
    pub dr: [f32; MODES],
    /// `r·sin ω`.
    pub di: [f32; MODES],
}

impl Poles {
    /// Every pole at 1 (`d = 0`): modes that hold whatever they hold. Only a starting value: [`pole`] gives every
    /// real pole a radius below 1.
    pub const ONE: Self = Self {
        dr: [0.0; MODES],
        di: [0.0; MODES],
    };
}

/// The radius per sample for a 60 dB fall in `t60_samples` samples, `10^(−3 / T60)` (at least
/// [`MIN_T60_SAMPLES`]).
#[must_use]
pub fn radius(t60_samples: f64) -> f64 {
    math::exp(-LN_1000 / t60_samples.max(MIN_T60_SAMPLES))
}

/// The pole `d = r·e^{iω} − 1` for `omega` radians a sample and radius `r`, in `f64`, rounded once: `(dr, di)`.
#[must_use]
pub fn pole(omega: f64, r: f64) -> (f32, f32) {
    // `r cos ω − 1` is formed as `−(1 − r cos ω)` in f64, whose absolute error (1e-16) is far below f32's relative
    // step at the result: the rounding to f32 keeps the radius to f32's relative precision.
    (
        (r * math::cos(omega) - 1.0) as f32,
        (r * math::sin(omega)) as f32,
    )
}

/// The alias guard for a mode at `rel` cycles a sample: 1 up to [`FADE_LO`], 0 from [`FADE_HI`], linear between.
#[must_use]
pub fn fade(rel: f64) -> f64 {
    ((FADE_HI - rel) / (FADE_HI - FADE_LO)).clamp(0.0, 1.0)
}

/// Sum 16 values in one fixed order: four lanes of four, then the lanes pairwise (the `partials` kernel's order).
#[inline(always)]
#[must_use]
pub fn sum(y: &[f32; MODES]) -> f32 {
    let a: [f32; 4] = core::array::from_fn(|j| (y[j] + y[j + 4]) + (y[j + 8] + y[j + 12]));
    (a[0] + a[1]) + (a[2] + a[3])
}

/// The wet output is the identity up to this magnitude (full scale) …
pub const CEILING_KNEE: f32 = 1.0;
/// … and never more than this (+6 dBFS), reached with slope 0 at three times the knee.
pub const CEILING_LIMIT: f32 = 2.0;

/// The soft ceiling on the bank's output: the identity up to [`CEILING_KNEE`], then `knee + t − t²/(4·knee)`
/// (`t = |u| − knee`), a C¹ curve that reaches [`CEILING_LIMIT`] with slope 0 at `|u| = 3·knee`, and exactly ±limit
/// beyond (`delay`'s soft clip, scaled up). Odd, `+ − × ÷` only; NaN passes as NaN.
#[inline(always)]
#[must_use]
pub fn ceiling(u: f32) -> f32 {
    let a = u.abs();
    if a <= CEILING_KNEE {
        u
    } else if a >= 3.0 * CEILING_KNEE {
        CEILING_LIMIT.copysign(u)
    } else {
        let t = a - CEILING_KNEE;
        (CEILING_KNEE + t - t * t / (4.0 * CEILING_KNEE)).copysign(u)
    }
}

/// One block of a bank. For each sample `i`: every mode takes the bank's input `drive[i]`, `z ← z + d·z + drive`,
/// and the output is `(1 − m)·io[i] + m·ceiling(Σ g_k·im z_k)`, with each gain `g_k` going linearly from `g0[k]` to
/// `g1[k]` and the mix `m` from `mix[0]` to `mix[1]` along `ramp` (`ramp[i] = (i + 1) / L` in the engine: the last
/// sample has the end values). `io` is the dry signal on entry and the output on return; `drive` is usually the same
/// signal, or that signal through the module's strike window. At a mix of exactly 0 throughout the dry signal passes
/// bit for bit (the bank still rings, so a later mix hears it). The state is flushed at the end.
#[allow(
    clippy::too_many_arguments,
    reason = "one kernel call per voice and block; a parameter struct would only rename these"
)]
pub fn process<const L: usize>(
    state: &mut State,
    poles: &Poles,
    g0: &[f32; MODES],
    g1: &[f32; MODES],
    mix: [f32; 2],
    ramp: &[f32; L],
    drive: &[f32; L],
    io: &mut [f32; L],
) {
    // The common cases skip their ramps: gains that hold through the block, and a fully wet bank.
    let still = g0.map(f32::to_bits) == g1.map(f32::to_bits);
    let wet = mix == [1.0, 1.0];
    let k = Block { poles, g0, g1, mix };
    match (still, wet) {
        (true, true) => run::<false, false, L>(state, &k, ramp, drive, io),
        (true, false) => run::<false, true, L>(state, &k, ramp, drive, io),
        (false, true) => run::<true, false, L>(state, &k, ramp, drive, io),
        (false, false) => run::<true, true, L>(state, &k, ramp, drive, io),
    }
    state.re = state.re.map(flush);
    state.im = state.im.map(flush);
}

/// What a block runs with, besides the signals.
struct Block<'a> {
    poles: &'a Poles,
    g0: &'a [f32; MODES],
    g1: &'a [f32; MODES],
    mix: [f32; 2],
}

/// [`process`]'s loop, with the gain ramp (`RAMP`) and the dry/wet blend (`BLEND`) compiled in or out. Without the
/// ramp the gains are `g1` (equal to `g0`), and without the blend the output is the bank alone. Which loop runs
/// depends on the values alone, so the bits do too.
#[inline(always)]
fn run<const RAMP: bool, const BLEND: bool, const L: usize>(
    state: &mut State,
    k: &Block<'_>,
    ramp: &[f32; L],
    drive: &[f32; L],
    io: &mut [f32; L],
) {
    let (mut re, mut im) = (state.re, state.im);
    let (dr, di) = (k.poles.dr, k.poles.di);
    let (g0, g1) = (k.g0, k.g1);
    let dg: [f32; MODES] = core::array::from_fn(|j| g1[j] - g0[j]);
    let dm = k.mix[1] - k.mix[0];
    for ((x, &input), &t) in io.iter_mut().zip(drive).zip(ramp) {
        let mut y = [0.0; MODES];
        for j in 0..MODES {
            let (a, b) = (re[j], im[j]);
            re[j] = a + (dr[j] * a - di[j] * b) + input;
            im[j] = b + (dr[j] * b + di[j] * a);
            y[j] = if RAMP { g0[j] + dg[j] * t } else { g1[j] } * im[j];
        }
        let wet = ceiling(sum(&y));
        *x = if BLEND {
            let m = k.mix[0] + dm * t;
            (1.0 - m) * *x + m * wet
        } else {
            wet
        };
    }
    state.re = re;
    state.im = im;
}

// ---------------------------------------------------------------------------------------------------------------
// The shaping laws (Rings, MIT; see the module docs)
// ---------------------------------------------------------------------------------------------------------------

/// Rings' STRUCTURE knob (0 … 1) for `structure` in −100 … +100 %: −100 … 0 % is 0 … 0.25, 0 … +100 % is 0.3 … 1.
#[must_use]
pub fn rings_structure(structure: f32) -> f64 {
    let x = f64::from(structure.clamp(-100.0, 100.0)) * 0.01;
    if x < 0.0 {
        0.25 * (1.0 + x)
    } else {
        0.3 + 0.7 * x
    }
}

/// The stiffness for `structure` (−100 … +100 %): Rings' `lut_stiffness` formula at [`rings_structure`]. 0 at 0 %;
/// down to −0.0625 at −100 %; up to 1 at +86 % and 2 at +100 %.
#[must_use]
pub fn stiffness(structure: f32) -> f64 {
    if structure == 0.0 {
        return 0.0;
    }
    let g = rings_structure(structure);
    if g < 0.25 {
        -(0.25 - g) * 0.25
    } else if g < 0.3 {
        0.0
    } else if g < 0.9 {
        0.01 * math::pow(10.0, (g - 0.3) / 0.6 * 2.005) - 0.01
    } else {
        let t = (g - 0.9) / 0.1;
        1.5 - math::cos(t * t * core::f64::consts::PI) / 2.0
    }
}

/// Each mode's frequency factor for `stiffness`: Rings' `stretch_factor`, 1 for the first mode, then each mode the
/// previous one's plus the stiffness, which shrinks by 0.93 a mode when negative (so the modes never fold back
/// below 0) and by 0.98 when positive.
#[must_use]
pub fn stretch(stiffness: f64) -> [f64; MODES] {
    let mut s = stiffness;
    let mut factor = 1.0;
    core::array::from_fn(|_| {
        let f = factor;
        factor += s;
        s *= if s < 0.0 { 0.93 } else { 0.98 };
        f
    })
}

/// Each mode's decay factor for `brightness` (0 … 100 %) and `structure` (−100 … +100 %): Rings' Q loss. The first
/// mode keeps its decay; each later one is the previous one's times a loss that starts at
/// `b·(2 − b)·0.85 + 0.15` (`b` the brightness, 0 … 1) and relaxes towards 1 by `s·(2 − s)·0.1` a mode (`s` Rings'
/// structure, [`rings_structure`]). At 100 % every factor is exactly 1.
#[must_use]
pub fn q_loss(brightness: f32, structure: f32) -> [f64; MODES] {
    let b = f64::from(brightness.clamp(0.0, 100.0)) * 0.01;
    let s = rings_structure(structure);
    let mut loss = b * (2.0 - b) * 0.85 + 0.15;
    let rate = s * (2.0 - s) * 0.1;
    let mut q = 1.0;
    core::array::from_fn(|_| {
        let f = q;
        q *= loss;
        loss += rate * (1.0 - loss);
        f
    })
}

/// Mode `k`'s (0-based) weight for a strike at `position` (0 … 50 %, the fraction of the length from the end):
/// Rings' `(1 + cos(2π·x·k)) / 2`. Every weight is 1 at 0 %; at 50 % the even-numbered modes (k = 1, 3, …) are
/// silent, as a string struck in the middle.
#[must_use]
pub fn position_weight(position: f32, k: usize) -> f64 {
    let x = f64::from(position.clamp(0.0, 50.0)) * 0.01;
    if x == 0.0 {
        return 1.0;
    }
    f64::midpoint(1.0, math::cos(core::f64::consts::TAU * x * k as f64))
}

/// The decay factor for `damping` (0 … 100 %): `10^(−2·damping)`, so 100 % rings a hundredth as long.
#[must_use]
pub fn damping_factor(damping: f32) -> f64 {
    let d = f64::from(damping.clamp(0.0, 100.0)) * 0.01;
    if d == 0.0 {
        return 1.0;
    }
    math::exp2(-2.0 * d * core::f64::consts::LOG2_10)
}

#[cfg(test)]
mod tests;
