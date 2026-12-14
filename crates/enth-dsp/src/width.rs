//! The Width stage of lane WID: stereo width by frequency, with the bass kept mono (`docs/dsp/width.md`).
//!
//! ```text
//! M = (L + R)/2                 S = (L − R)/2                       mid and side
//! S_in  = S + amount·D(M)                                           stereoize: a decorrelated mid, added to the side only
//! S_out = low·LP4(S_in) + high·HP4(S_in)                            the side split by a Linkwitz–Riley crossover (LR4)
//! M_out = AP2(M)                                                    the mid through the crossover's matching all-pass
//! L' = M_out + S_out            R' = M_out − S_out
//! ```
//!
//! - **The crossover is LR4**, two Butterworth sections (`k = √2`) in series for each band, built on the engine's
//!   TPT state-variable section ([`crate::svf::State::solve`]): one section gives the first low-pass and high-pass
//!   from the same state, and one more section each makes them fourth order. `LP4 + HP4` is exactly the second-order
//!   all-pass `AP2 = (s² − √2·s + 1)/(s² + √2·s + 1)` (Linkwitz), so at `low = high = 1` the side passes the same
//!   all-pass as the mid and the whole stage is `AP2` on both channels: the image and the mono sum keep their
//!   magnitude at every frequency. Nothing in the side can reach the mono sum: `L' + R' = 2·AP2(M)` whatever `low`,
//!   `high` and `amount` are (up to the rounding of the two final additions), and `low = 0` is mono bass.
//! - **Stereoize** adds a decorrelated copy of the mid to the side only, so it cancels exactly in a mono fold-down
//!   (no Haas delay between the channels, which would comb-filter in mono). `D` is a fixed velvet-noise FIR
//!   (Alary, Politis and Välimäki, "Velvet-noise decorrelator", DAFx-17): [`VELVET_TAPS`] taps of ±1, one at a
//!   random place in each of as many equal segments of [`VELVET_MS`], under an envelope that falls
//!   [`VELVET_DECAY_DB`] across the sequence, normalised to unit energy. The places and signs come from a constant
//!   seed ([`VELVET_SEED`]) at construction, so every instance, render and platform has the same decorrelator. It
//!   goes into the side **before** the split, so `low` decides how much of it reaches the bass (none at `low = 0`).
//! - **Zero latency.** Every path is causal and none is delayed against another; the velvet taps start one sample
//!   back.
//! - **Modulation-safe.** The crossover's coefficients ramp per sample from the previous block's to this block's (the
//!   TPT structure stays stable along the ramp, `docs/dsp/svf.md`), and the three gains ramp linearly.
//!
//! Determinism: `+ − × ÷` and `sqrt` in the audio path, one `tanf` per crossover change through the pinned `libm`, a
//! fixed summation order (taps in sequence order). No allocation after [`Width::new`] (the decorrelator's ring).
//! Recursive state is flushed once per block; the ring's input is flushed on write.

use crate::svf::{Coeffs, State};
use crate::util::flush::flush;
use crate::util::math;
use crate::util::rng::{Rng, fnv1a64};

/// The decorrelator's length in milliseconds.
pub const VELVET_MS: f64 = 30.0;
/// The decorrelator's taps: one per segment of `VELVET_MS / VELVET_TAPS` (1 ms).
pub const VELVET_TAPS: usize = 30;
/// How far the taps' envelope falls from the first segment to the end of the last, in dB.
pub const VELVET_DECAY_DB: f64 = 20.0;
/// The constant seed of the velvet sequence (`fnv1a64(b"enth.width.velvet")`): no render seed, module id or parameter
/// moves it.
pub const VELVET_SEED: u64 = fnv1a64(b"enth.width.velvet");

/// The Butterworth damping of each crossover section: `k = 1/Q = √2`.
pub const K_BUTTERWORTH: f32 = core::f32::consts::SQRT_2;

/// The lowest crossover the stage computes.
pub const MIN_CROSSOVER_HZ: f32 = 20.0;
/// The highest band gain (200 %).
pub const MAX_WIDTH: f32 = 2.0;

/// Input beyond this magnitude (+120 dBFS) is clamped; NaN becomes 0.
const INPUT_LIMIT: f32 = 1.0e6;

/// The stage's settings for one block (the values at its end; the stage ramps to them from the previous block's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidthParams {
    /// The crossover between the low and the high side band, in Hz (clamped to 20 Hz … 0.45 of the sample rate).
    pub crossover_hz: f32,
    /// The gain of the side below the crossover, 0–2 (0 is mono bass, 1 as it was, 2 twice as wide).
    pub low: f32,
    /// The gain of the side above the crossover, 0–2.
    pub high: f32,
    /// How much decorrelated mid goes into the side, 0–1.
    pub stereoize: f32,
}

impl WidthParams {
    /// Unity: the stage is the all-pass `AP2` on both channels.
    pub const UNITY: Self = Self {
        crossover_hz: 120.0,
        low: 1.0,
        high: 1.0,
        stereoize: 0.0,
    };

    /// Every field clamped into its range; NaN takes the unity value.
    #[must_use]
    pub fn clamped(&self) -> Self {
        let c = |x: f32, lo: f32, hi: f32, nan: f32| if x.is_nan() { nan } else { x.clamp(lo, hi) };
        Self {
            crossover_hz: c(self.crossover_hz, MIN_CROSSOVER_HZ, f32::MAX, 120.0),
            low: c(self.low, 0.0, MAX_WIDTH, 1.0),
            high: c(self.high, 0.0, MAX_WIDTH, 1.0),
            stereoize: c(self.stereoize, 0.0, 1.0, 0.0),
        }
    }
}

/// One velvet tap: how far back it reads, and its signed gain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tap {
    /// Samples back from the newest mid sample (at least 1).
    pub delay: usize,
    /// ±envelope, normalised so the taps' squares sum to 1.
    pub gain: f32,
}

/// The velvet-noise sequence for `sample_rate`: [`VELVET_TAPS`] taps, sorted by delay, unit energy. A pure function of
/// the sample rate (the seed is a constant).
#[must_use]
pub fn velvet(sample_rate: f32) -> [Tap; VELVET_TAPS] {
    let mut rng = Rng::new(VELVET_SEED);
    let seg = VELVET_MS * 0.001 * f64::from(sample_rate) / VELVET_TAPS as f64;
    let mut taps = [Tap {
        delay: 1,
        gain: 0.0,
    }; VELVET_TAPS];
    let mut env = [0.0f64; VELVET_TAPS];
    let mut energy = 0.0f64;
    for (j, (tap, e)) in taps.iter_mut().zip(env.iter_mut()).enumerate() {
        let t = j as f64 + rng.unit_f64();
        let sign = if rng.next_u32() & 1 == 0 { 1.0 } else { -1.0 };
        tap.delay = ((t * seg) as usize).max(1);
        // 10^(−decay·(t/N)/20) = 2^(−decay·log2(10)/20·t/N).
        *e = sign * math::exp2(-VELVET_DECAY_DB * math::DB_TO_LOG2 * t / VELVET_TAPS as f64);
        energy += *e * *e;
    }
    let norm = 1.0 / energy.sqrt();
    for (tap, e) in taps.iter_mut().zip(env) {
        tap.gain = (e * norm) as f32;
    }
    taps
}

/// NaN becomes 0 and anything beyond ±[`INPUT_LIMIT`] is clamped.
#[inline(always)]
fn sanitize(x: f32) -> f32 {
    if x.abs() <= INPUT_LIMIT {
        x
    } else if x.is_nan() {
        0.0
    } else {
        x.clamp(-INPUT_LIMIT, INPUT_LIMIT)
    }
}

/// The four sections and the gains at the end of the last block: a small `Copy` record, so a state copy cannot
/// forget a field.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sections {
    /// The side's first section (its low-pass and high-pass outputs share it).
    split: State,
    /// The side's second low-pass section.
    low: State,
    /// The side's second high-pass section.
    high: State,
    /// The mid's all-pass section.
    mid: State,
    /// The crossover's coefficients at the end of the last block (the next block ramps from them).
    coeffs: Coeffs,
    /// The crossover those coefficients were made for (so an unchanged crossover costs no `tanf`).
    crossover_hz: f32,
    /// The gains at the end of the last block.
    gain_low: f32,
    gain_high: f32,
    stereoize: f32,
    /// The next ring slot to write.
    w: usize,
    /// Consecutive frames whose ring writes were exact zeros.
    zero_run: usize,
    /// The ring is all zeros and the sections are at rest: silent input gives silent output and changes nothing.
    idle: bool,
}

impl Sections {
    fn fresh(sample_rate: f32) -> Self {
        let p = WidthParams::UNITY;
        Self {
            split: State::ZERO,
            low: State::ZERO,
            high: State::ZERO,
            mid: State::ZERO,
            coeffs: Coeffs::new(p.crossover_hz, K_BUTTERWORTH, sample_rate),
            crossover_hz: p.crossover_hz,
            gain_low: p.low,
            gain_high: p.high,
            stereoize: p.stereoize,
            w: 0,
            zero_run: 0,
            idle: true,
        }
    }

    fn at_rest(&self) -> bool {
        [self.split, self.low, self.high, self.mid]
            .iter()
            .all(|s| *s == State::ZERO)
    }
}

/// The Width stage. Build it with [`Width::new`].
#[derive(Clone, Debug)]
pub struct Width {
    sample_rate: f32,
    taps: [Tap; VELVET_TAPS],
    /// The mid's recent history for the decorrelator, a power of two long.
    ring: Box<[f32]>,
    mask: usize,
    s: Sections,
}

impl Width {
    /// A stage for `sample_rate`: allocates the decorrelator's ring (the next power of two above 30 ms: 8 KB at 48
    /// kHz). Idle, at unity.
    #[must_use]
    pub fn new(sample_rate: f32) -> Self {
        let taps = velvet(sample_rate);
        let longest = taps.iter().map(|t| t.delay).max().unwrap_or(1);
        let len = (longest + 1).next_power_of_two();
        Self {
            sample_rate,
            taps,
            ring: vec![0.0f32; len].into_boxed_slice(),
            mask: len - 1,
            s: Sections::fresh(sample_rate),
        }
    }

    /// The sample rate the stage was built for.
    #[must_use]
    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// The decorrelator's taps.
    #[must_use]
    pub fn taps(&self) -> &[Tap; VELVET_TAPS] {
        &self.taps
    }

    /// The bytes the ring holds.
    #[must_use]
    pub fn allocated_bytes(&self) -> usize {
        self.ring.len() * core::mem::size_of::<f32>()
    }

    /// Whether processing a block of exact zeros would give exact zeros and change nothing.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.s.idle
    }

    /// Forget everything: clear the ring (skipped when it already is) and go idle.
    pub fn reset(&mut self) {
        if !self.s.idle {
            self.ring.fill(0.0);
        }
        self.s = Sections::fresh(self.sample_rate);
    }

    /// The coefficients for a crossover of `hz`.
    fn coeffs(&self, hz: f32) -> Coeffs {
        Coeffs::new(hz, K_BUTTERWORTH, self.sample_rate)
    }

    /// Start running at `p`'s values with no ramp.
    fn wake(&mut self, p: &WidthParams) {
        let c = self.coeffs(p.crossover_hz);
        let s = &mut self.s;
        s.idle = false;
        s.zero_run = 0;
        s.coeffs = c;
        s.crossover_hz = p.crossover_hz;
        s.gain_low = p.low;
        s.gain_high = p.high;
        s.stereoize = p.stereoize;
    }

    /// Process one block in place: `left` and `right` hold the input and get the output. The parameters are the
    /// block's end values; the crossover and the gains ramp to them from the previous block's.
    pub fn process<const N: usize>(
        &mut self,
        params: &WidthParams,
        left: &mut [f32; N],
        right: &mut [f32; N],
    ) {
        let p = params.clamped();
        if self.s.idle {
            if left.iter().all(|x| *x == 0.0) && right.iter().all(|x| *x == 0.0) {
                return;
            }
            self.wake(&p);
        }
        let to = if p.crossover_hz == self.s.crossover_hz {
            self.s.coeffs
        } else {
            self.coeffs(p.crossover_hz)
        };
        let mut s = self.s;
        let from = s.coeffs;
        let ramp = from != to;
        let n = N as f32;
        let (mut a1, mut a2, mut a3) = if ramp {
            (from.a1, from.a2, from.a3)
        } else {
            (to.a1, to.a2, to.a3)
        };
        let (d1, d2, d3) = if ramp {
            ((to.a1 - a1) / n, (to.a2 - a2) / n, (to.a3 - a3) / n)
        } else {
            (0.0, 0.0, 0.0)
        };
        let k = K_BUTTERWORTH;
        let k2 = 2.0 * K_BUTTERWORTH;
        let (lo0, hi0, st0) = (s.gain_low, s.gain_high, s.stereoize);
        let (d_lo, d_hi, d_st) = (p.low - lo0, p.high - hi0, p.stereoize - st0);
        let stereoize = st0 != 0.0 || p.stereoize != 0.0;
        let ring = &mut self.ring[..];
        let mask = self.mask;
        let mut w = s.w;
        let mut nz = 0u32;

        for i in 0..N {
            let r = (i + 1) as f32 / n;
            if ramp {
                a1 += d1;
                a2 += d2;
                a3 += d3;
            }
            let l = sanitize(left[i]);
            let rr = sanitize(right[i]);
            let m = f32::midpoint(l, rr);
            let side = (l - rr) * 0.5;

            // The decorrelator: the mid goes into the ring; the taps read one sample back and more.
            let mw = flush(m);
            nz |= mw.to_bits();
            ring[w] = mw;
            let s_in = if stereoize {
                let mut d = 0.0f32;
                for t in &self.taps {
                    d += t.gain * ring[(w + mask + 1 - t.delay) & mask];
                }
                side + (st0 + d_st * r) * d
            } else {
                side
            };
            w = (w + 1) & mask;

            // The side's LR4 split.
            let (v1, v2) = s.split.solve(a1, a2, a3, s_in);
            let lp2 = v2;
            let hp2 = s_in - k * v1 - v2;
            let (_, v2) = s.low.solve(a1, a2, a3, lp2);
            let lp4 = v2;
            let (v1, v2) = s.high.solve(a1, a2, a3, hp2);
            let hp4 = hp2 - k * v1 - v2;
            let s_out = (lo0 + d_lo * r) * lp4 + (hi0 + d_hi * r) * hp4;

            // The mid's matching all-pass.
            let (v1, _) = s.mid.solve(a1, a2, a3, m);
            let ap = m - k2 * v1;

            left[i] = ap + s_out;
            right[i] = ap - s_out;
        }

        s.split.flush();
        s.low.flush();
        s.high.flush();
        s.mid.flush();
        s.coeffs = to;
        s.crossover_hz = p.crossover_hz;
        s.gain_low = p.low;
        s.gain_high = p.high;
        s.stereoize = p.stereoize;
        s.w = w;
        s.zero_run = if nz == 0 {
            s.zero_run.saturating_add(N)
        } else {
            0
        };
        if s.zero_run >= self.ring.len() && s.at_rest() {
            s.idle = true;
        }
        self.s = s;
    }

    /// Copy all state from `other` (a plan swap that crossfades). Returns `false`, changing nothing, if the two were
    /// built for different sample rates.
    pub fn copy_state_from(&mut self, other: &Self) -> bool {
        if self.ring.len() != other.ring.len()
            || self.sample_rate.to_bits() != other.sample_rate.to_bits()
        {
            return false;
        }
        if other.s.idle {
            if !self.s.idle {
                self.ring.fill(0.0);
            }
        } else {
            self.ring.copy_from_slice(&other.ring);
        }
        self.s = other.s;
        true
    }

    /// Take all state from `other`, which never runs again (an instant swap): the rings are exchanged in O(1).
    pub fn take_state_from(&mut self, other: &mut Self) -> bool {
        if self.ring.len() != other.ring.len()
            || self.sample_rate.to_bits() != other.sample_rate.to_bits()
        {
            return false;
        }
        core::mem::swap(&mut self.ring, &mut other.ring);
        self.s = other.s;
        true
    }

    /// Subnormal values in the ring and the sections (test support).
    #[must_use]
    pub fn count_subnormals(&self) -> usize {
        let states = [self.s.split, self.s.low, self.s.high, self.s.mid]
            .iter()
            .filter(|s| s.has_subnormal())
            .count();
        states + self.ring.iter().filter(|x| x.is_subnormal()).count()
    }
}

#[cfg(test)]
mod tests;
