//! **Lane TEX** (2026-12-15): a short mono sound prepared to play at any pitch (docs/assets.md, docs/dsp/attack.md).
//! The `attack` and `grain` kinds read their asset through it.
//!
//! **Preparing** ([`Bank::build`], at plan compile and never on the audio thread). The samples (`i16 / 32768`, exact in
//! `f64`) get a 1 ms raised-cosine fade to 0 at their end (at most half the sound), so a read that runs off the end
//! never clicks. Level 0 is the sound upsampled 2× by a half-band Kaiser FIR (pass to 0.45 of the asset's rate, stop
//! from 0.55, 90 dB; the even samples are the source's own); level `k + 1` is level `k` low-passed (pass 0.1125, stop
//! 0.1375 of level `k`'s rate, 90 dB) and decimated 2:1. So level `k` holds the content below `0.45 · rate / 2^k` at
//! `2 · rate / 2^k` samples per second: every level is 2× oversampled, which is what the read assumes. The filters
//! are symmetric and centred (zero phase), so every level lines up with the source, and each level keeps its filter's
//! tail after the sound's end, so it dies away instead of being cut. Last, every level is **pre-emphasised**: the read's
//! polynomial is not flat in its pass band (−1.1 dB at 0.1 of the level's rate, −5.8 dB at 0.225, by design: the
//! paper "presumes pre-emphasis throughout", its section 8), so each level goes through a 65-tap zero-phase FIR whose
//! response is the inverse of the polynomial's up to 0.25 of the rate, held above it ([`emphasis_taps`]): a read is
//! then flat to within 0.05 dB up to 0.45 of the asset's rate, and the images stay about 110 dB down. `f64`
//! throughout (the pinned `libm` for the filters' `sin` and `cos`, a fixed loop order), rounded to `f32` once: the
//! same bits on every target. Levels are built while a level holds 4 frames of the sound or more, at most
//! [`MAX_LEVELS`].
//!
//! **Reading** ([`Bank::read`]). A position is a 32.32 fixed-point count of source frames. The level is the finest
//! whose step is at most 2 of its own frames ([`level_for`]: `inc ≤ 2^k`, with a semitone of hysteresis on the way
//! down so a vibrato across the boundary does not flicker), so the content read lies below 0.45 of the output rate;
//! the value is Olli Niemitalo's 6-point, 5th-order "optimal 2×" polynomial (*Polynomial Interpolators for
//! High-Quality Resampling of Oversampled Audio*, 2001, section 6.13; the paper says "Distribute, host and use this
//! paper freely"; [`OPTIMAL_2X_6P5O`]), about 40 operations a sample in `f32` with `+ − ×` only. A caller that changes
//! level cross-fades the two reads over a segment.
//!
//! **Sharing** ([`shared`]). A per-thread memo keyed by the asset's id (the SHA-256 of its canonical PCM): every module
//! and plan that plays an asset holds one `Arc<Bank>`, and an edit that keeps the asset rebuilds nothing. Weak handles,
//! as `pad`'s tables: the memo never keeps a bank alive.

use std::cell::RefCell;
use std::sync::{Arc, OnceLock, Weak};

/// The most mip levels.
pub const MAX_LEVELS: usize = 8;
/// Zero frames before and after every level, so a 6-point read near either end stays in bounds.
pub const GUARD: usize = 4;
/// The fade at the sound's end, seconds (at most half the sound).
pub const END_FADE_S: f64 = 0.001;
/// One semitone down, the hysteresis of [`level_for`]: `2^(−1/12)`.
pub const SEMITONE_DOWN: f64 = 0.943_874_312_681_693_5;
/// The stopband attenuation the filters are designed for, dB.
pub const ATTENUATION_DB: f64 = 90.0;
/// `2^−24`: a 32.32 position's top 24 fraction bits to an `f32` in `[0, 1)`, exactly.
const FRAC_SCALE: f32 = 1.0 / 16_777_216.0;

/// A sound prepared for reading at any pitch: the mip levels of its 2× upsampled samples.
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    rate: u32,
    frames: u32,
    /// Level `k`: [`GUARD`] zeros, `lens[k]` samples, [`GUARD`] zeros.
    levels: Vec<Vec<f32>>,
    lens: Vec<usize>,
    /// The first position (32.32 source frames) from which every level reads 0.
    end: u64,
}

impl Bank {
    /// Prepare `pcm` (mono, at `rate` Hz). Allocates; never call it on the audio thread.
    #[must_use]
    pub fn build(rate: u32, pcm: &[i16]) -> Bank {
        let mut x: Vec<f64> = pcm.iter().map(|&s| f64::from(s) / 32768.0).collect();
        let n = x.len();
        let fade = ((END_FADE_S * f64::from(rate)).round() as usize).min(n / 2);
        for (i, v) in x[n - fade..].iter_mut().enumerate() {
            // From just under 1 to exactly 0 at the last frame.
            let t = (i + 1) as f64 / fade as f64;
            *v *= 0.5 + 0.5 * libm::cos(core::f64::consts::PI * t);
        }
        let mut flat: Vec<Vec<f64>> = vec![upsample2(&x)];
        while flat.len() < MAX_LEVELS && (2 * n) >> flat.len() >= 4 {
            let next = decimate2(&flat[flat.len() - 1]);
            flat.push(next);
        }
        let levels_f64: Vec<Vec<f64>> = flat.iter().map(|l| emphasise(l)).collect();
        let lens: Vec<usize> = levels_f64.iter().map(Vec::len).collect();
        // Level k's sample j sits at source frame j · 2^k / 2; one past its last read (GUARD − 1 zeros after it).
        let end = lens
            .iter()
            .enumerate()
            .map(|(k, &len)| (((len + 2) as u64) << 32 << k) >> 1)
            .max()
            .unwrap_or(0);
        let levels = levels_f64
            .iter()
            .map(|l| {
                let mut v = vec![0.0f32; l.len() + 2 * GUARD];
                for (o, &s) in v[GUARD..].iter_mut().zip(l) {
                    *o = s as f32;
                }
                v
            })
            .collect();
        Bank {
            rate,
            frames: n as u32,
            levels,
            lens,
            end,
        }
    }

    /// The source's rate, Hz.
    #[must_use]
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The source's length in frames.
    #[must_use]
    pub fn frames(&self) -> u32 {
        self.frames
    }

    /// How many levels were built (1 to [`MAX_LEVELS`]).
    #[must_use]
    pub fn levels(&self) -> usize {
        self.levels.len()
    }

    /// Level `k`'s samples (its tail included), without the guards.
    #[must_use]
    pub fn level(&self, k: usize) -> &[f32] {
        &self.levels[k][GUARD..GUARD + self.lens[k]]
    }

    /// Floats held, all levels with their guards (4 bytes each).
    #[must_use]
    pub fn floats(&self) -> usize {
        self.levels.iter().map(Vec::len).sum()
    }

    /// The value at `pos` (32.32 fixed point, in source frames) read from level `k` (clamped to the levels built):
    /// Niemitalo's 6-point "optimal 2×" polynomial on the level's samples. 0 from [`end`](Self::end) on.
    #[inline]
    #[must_use]
    pub fn read(&self, k: usize, pos: u64) -> f32 {
        let k = k.min(self.levels.len() - 1);
        // Level k has 2 / 2^k of its samples per source frame.
        let p = if k == 0 { pos << 1 } else { pos >> (k - 1) };
        let i = (p >> 32) as usize;
        let data = &self.levels[k];
        if i + GUARD + 3 >= data.len() {
            return 0.0;
        }
        let frac = ((p as u32) >> 8) as f32 * FRAC_SCALE;
        optimal_2x_6p5o(&data[i + GUARD - 2..i + GUARD + 4], frac)
    }

    /// The first position (32.32 source frames) from which every level reads 0: a voice past it is done.
    #[inline]
    #[must_use]
    pub fn end(&self) -> u64 {
        self.end
    }
}

/// The largest step a [`Reader`] takes: 256 source frames per output sample (8 octaves up at the same rate), 32.32.
pub const MAX_STEP: u64 = 256 << 32;

/// The 32.32 step for a read of `frames_per_sample` source frames per output sample: rounded to the nearest
/// 2^−32, at least that, at most [`MAX_STEP`]. 0 for a value that is not a positive number.
#[must_use]
pub fn step(frames_per_sample: f64) -> u64 {
    if frames_per_sample.is_nan() || frames_per_sample <= 0.0 {
        return 0;
    }
    let v = (frames_per_sample * 4_294_967_296.0).round();
    if v >= MAX_STEP as f64 {
        MAX_STEP
    } else {
        (v as u64).max(1)
    }
}

/// One read through a [`Bank`]: a 32.32 position in source frames and the level it reads, for a voice or a grain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reader {
    /// The next sample's position (32.32 source frames).
    pub pos: u64,
    /// The level read now.
    pub level: usize,
    /// No block read yet: the first takes its level without hysteresis.
    fresh: bool,
}

impl Reader {
    /// A read starting at `pos` (32.32 source frames).
    #[must_use]
    pub const fn new(pos: u64) -> Reader {
        Reader {
            pos,
            level: 0,
            fresh: true,
        }
    }

    /// Fill `out` with the sound read at a step of `inc` (32.32 source frames per sample, [`step`]) from the level
    /// [`level_for`] chooses; when that is not the level read so far, the block cross-fades linearly from the old
    /// level's read to the new one's. No allocation; the same bits on every target.
    pub fn read(&mut self, bank: &Bank, inc: u64, out: &mut [f32]) {
        let per_sample = inc as f64 / 4_294_967_296.0;
        let want = if self.fresh {
            level_at(per_sample, bank.levels())
        } else {
            level_for(per_sample, self.level, bank.levels())
        };
        let old = if self.fresh { want } else { self.level };
        self.fresh = false;
        let mut pos = self.pos;
        if want == old {
            for o in out.iter_mut() {
                *o = bank.read(want, pos);
                pos = pos.saturating_add(inc);
            }
        } else {
            let n = out.len() as f32;
            for (i, o) in out.iter_mut().enumerate() {
                let r = (i + 1) as f32 / n;
                let a = bank.read(old, pos);
                let b = bank.read(want, pos);
                *o = a + (b - a) * r;
                pos = pos.saturating_add(inc);
            }
        }
        self.level = want;
        self.pos = pos;
    }
}

/// The level for a read that advances `inc` source frames per output sample, from `current` (the level the voice reads
/// now): up as soon as `inc > 2^current`, down only once `inc ≤ 2^(current − 1)` a semitone under. `levels` is
/// [`Bank::levels`].
#[must_use]
pub fn level_for(inc: f64, current: usize, levels: usize) -> usize {
    let top = levels.saturating_sub(1);
    let mut k = current.min(top);
    while k < top && inc > pow2(k) {
        k += 1;
    }
    while k > 0 && inc <= pow2(k - 1) * SEMITONE_DOWN {
        k -= 1;
    }
    k
}

/// The finest level without hysteresis (a voice's first segment).
#[must_use]
pub fn level_at(inc: f64, levels: usize) -> usize {
    let top = levels.saturating_sub(1);
    let mut k = 0;
    while k < top && inc > pow2(k) {
        k += 1;
    }
    k
}

fn pow2(k: usize) -> f64 {
    f64::from(1u32 << k.min(31))
}

/// Niemitalo's 6-point, 5th-order polynomial "optimal" for 2× oversampled input (deip.pdf, section 6.13), `y[0..6]` being
/// the samples at offsets −2 … 3 and `x` in `[0, 1)` the position between offsets 0 and 1. The coefficients are the
/// paper's digits ([`OPTIMAL_2X_6P5O`]), rounded to `f32` once.
#[inline(always)]
#[must_use]
pub fn optimal_2x_6p5o(y: &[f32], x: f32) -> f32 {
    const K: [[f32; 3]; 6] = {
        let mut k = [[0.0f32; 3]; 6];
        let mut r = 0;
        while r < 6 {
            let mut c = 0;
            while c < 3 {
                k[r][c] = OPTIMAL_2X_6P5O[r][c] as f32;
                c += 1;
            }
            r += 1;
        }
        k
    };
    let z = x - 0.5;
    let even1 = y[3] + y[2];
    let odd1 = y[3] - y[2];
    let even2 = y[4] + y[1];
    let odd2 = y[4] - y[1];
    let even3 = y[5] + y[0];
    let odd3 = y[5] - y[0];
    let c0 = even1 * K[0][0] + even2 * K[0][1] + even3 * K[0][2];
    let c1 = odd1 * K[1][0] + odd2 * K[1][1] + odd3 * K[1][2];
    let c2 = even1 * K[2][0] + even2 * K[2][1] + even3 * K[2][2];
    let c3 = odd1 * K[3][0] + odd2 * K[3][1] + odd3 * K[3][2];
    let c4 = even1 * K[4][0] + even2 * K[4][1] + even3 * K[4][2];
    let c5 = odd1 * K[5][0] + odd2 * K[5][1] + odd3 * K[5][2];
    ((((c5 * z + c4) * z + c3) * z + c2) * z + c1) * z + c0
}

/// The coefficients of [`optimal_2x_6p5o`], verbatim from deip.pdf section 6.13 ("6-point, 5th-order optimal 2x"): row `i`
/// gives `c_i` from (`even1`, `even2`, `even3`) for even `i` and (`odd1`, `odd2`, `odd3`) for odd `i`.
#[allow(
    clippy::excessive_precision,
    reason = "the paper's digits, kept verbatim so they can be checked against it"
)]
pub const OPTIMAL_2X_6P5O: [[f64; 3]; 6] = [
    [
        0.40513396007145713,
        0.09251794438424393,
        0.00234806603570670,
    ],
    [
        0.28342806338906690,
        0.21703277024054901,
        0.01309294748731515,
    ],
    [
        -0.191337682540351941,
        0.16187844487943592,
        0.02946017143111912,
    ],
    [
        -0.16471626190554542,
        -0.00154547203542499,
        0.03399271444851909,
    ],
    [
        0.03845798729588149,
        -0.05712936104242644,
        0.01866750929921070,
    ],
    [
        0.04317950185225609,
        -0.01802814255926417,
        0.00152170021558204,
    ],
];

// ---------------------------------------------------------------------------------------------------------------
// The filters (f64)
// ---------------------------------------------------------------------------------------------------------------

/// Kaiser's β for a stopband attenuation of `a` dB (a > 50).
fn kaiser_beta(a: f64) -> f64 {
    0.1102 * (a - 8.7)
}

/// Kaiser's estimate of the taps for `a` dB over a transition `df` (a share of the rate): `(a − 8) / (2.285 · 2π df)`.
fn kaiser_taps(a: f64, df: f64) -> usize {
    ((a - 8.0) / (2.285 * 2.0 * core::f64::consts::PI * df)).ceil() as usize
}

/// The modified Bessel function I0, by its series (terms until they no longer change the sum).
fn bessel_i0(x: f64) -> f64 {
    let q = x * x / 4.0;
    let mut term = 1.0;
    let mut sum = 1.0;
    let mut k = 1.0;
    loop {
        term *= q / (k * k);
        let next = sum + term;
        if next == sum {
            return sum;
        }
        sum = next;
        k += 1.0;
    }
}

/// A windowed-sinc low-pass of cut-off `fc` (a share of the rate) with half-length `half` (2·half + 1 taps), its DC
/// gain normalised to 1: `h[half + m]` for `m` in `−half..=half`.
fn lowpass(fc: f64, half: usize) -> Vec<f64> {
    let beta = kaiser_beta(ATTENUATION_DB);
    let i0b = bessel_i0(beta);
    let mut h: Vec<f64> = (0..=2 * half)
        .map(|j| {
            let m = j as f64 - half as f64;
            let t = m / half as f64;
            let w = bessel_i0(beta * (1.0 - t * t).max(0.0).sqrt()) / i0b;
            let s = if m == 0.0 {
                2.0 * fc
            } else {
                libm::sin(2.0 * core::f64::consts::PI * fc * m) / (core::f64::consts::PI * m)
            };
            s * w
        })
        .collect();
    let dc: f64 = h.iter().sum();
    for v in &mut h {
        *v /= dc;
    }
    h
}

/// The upsampler's odd-phase taps `c[j]`, `j = 0, 1, …`: the half-band low-pass at a quarter of the doubled rate
/// (pass 0.225, stop 0.275), gain 2, so `y[2n + 1] = Σ c[j] (x[n − j] + x[n + 1 + j])` and `y[2n] = x[n]`.
fn upsampler_taps() -> &'static [f64] {
    static TAPS: OnceLock<Vec<f64>> = OnceLock::new();
    TAPS.get_or_init(|| {
        // Odd half-length L = 2J − 1, so the outermost taps are odd (the even ones are zero in a half-band).
        let n = kaiser_taps(ATTENUATION_DB, 0.05);
        let j_count = n.div_ceil(4);
        let half = 2 * j_count - 1;
        let h = lowpass(0.25, half);
        // h is normalised to a DC gain of 1 at the doubled rate; zero-stuffing halves the gain, so the odd phase is
        // 2·h at odd offsets. Renormalise those to sum to exactly 1 (the half-band's odd taps carry half the gain).
        let mut c: Vec<f64> = (0..j_count).map(|j| 2.0 * h[half + 2 * j + 1]).collect();
        let sum: f64 = c.iter().map(|v| 2.0 * v).sum();
        for v in &mut c {
            *v /= sum;
        }
        c
    })
}

/// The mip low-pass (pass 0.1125, stop 0.1375 of the level's rate), centred.
fn mip_taps() -> &'static [f64] {
    static TAPS: OnceLock<Vec<f64>> = OnceLock::new();
    TAPS.get_or_init(|| {
        let half = kaiser_taps(ATTENUATION_DB, 0.025).div_ceil(2);
        lowpass(0.125, half)
    })
}

/// The read's polynomial ([`optimal_2x_6p5o`], in `f64`) at `x` in `[0, 1]` for `y` (offsets −2 … 3).
fn polynomial(y: &[f64; 6], x: f64) -> f64 {
    let k = &OPTIMAL_2X_6P5O;
    let z = x - 0.5;
    let (even1, odd1) = (y[3] + y[2], y[3] - y[2]);
    let (even2, odd2) = (y[4] + y[1], y[4] - y[1]);
    let (even3, odd3) = (y[5] + y[0], y[5] - y[0]);
    let c = [
        even1 * k[0][0] + even2 * k[0][1] + even3 * k[0][2],
        odd1 * k[1][0] + odd2 * k[1][1] + odd3 * k[1][2],
        even1 * k[2][0] + even2 * k[2][1] + even3 * k[2][2],
        odd1 * k[3][0] + odd2 * k[3][1] + odd3 * k[3][2],
        even1 * k[4][0] + even2 * k[4][1] + even3 * k[4][2],
        odd1 * k[5][0] + odd2 * k[5][1] + odd3 * k[5][2],
    ];
    ((((c[5] * z + c[4]) * z + c[3]) * z + c[2]) * z + c[1]) * z + c[0]
}

/// The read's frequency response at `f` (a share of the level's rate): the polynomial's continuous impulse response
/// (a unit sample read from the six segments around it) against `cos(2π f t)`, by Simpson's rule, 64 steps a segment.
#[must_use]
pub fn read_response(f: f64) -> f64 {
    const STEPS: usize = 64;
    let mut total = 0.0;
    for seg in -3i32..3 {
        // In segment [seg, seg + 1) the unit sample at 0 sits at offset −seg, index 2 − seg of y.
        let mut y = [0.0; 6];
        y[(2 - seg) as usize] = 1.0;
        let mut acc = 0.0;
        for i in 0..=STEPS {
            let x = i as f64 / STEPS as f64;
            let w = if i == 0 || i == STEPS {
                1.0
            } else if i % 2 == 1 {
                4.0
            } else {
                2.0
            };
            acc += w
                * polynomial(&y, x)
                * libm::cos(core::f64::consts::TAU * f * (f64::from(seg) + x));
        }
        total += acc / (3.0 * STEPS as f64);
    }
    total
}

/// The half-length of the pre-emphasis FIR (65 taps).
const EMPHASIS_HALF: usize = 32;
/// Its Kaiser window's β.
const EMPHASIS_BETA: f64 = 8.0;
/// Above this share of the level's rate the emphasis holds its gain (the levels hold nothing there).
const EMPHASIS_TOP: f64 = 0.25;

/// The pre-emphasis FIR, `e[m]` for `m` in `0..=EMPHASIS_HALF` (symmetric): the inverse transform of `1 / H(f)`
/// (`H` = [`read_response`], `f` held at [`EMPHASIS_TOP`] above it) by Simpson's rule on 2048 steps, Kaiser-windowed,
/// scaled so that a constant reads back exactly.
fn emphasis_taps() -> &'static [f64] {
    static TAPS: OnceLock<Vec<f64>> = OnceLock::new();
    TAPS.get_or_init(|| {
        const STEPS: usize = 2048;
        let target: Vec<f64> = (0..=STEPS)
            .map(|i| 1.0 / read_response((0.5 * i as f64 / STEPS as f64).min(EMPHASIS_TOP)))
            .collect();
        let beta_i0 = bessel_i0(EMPHASIS_BETA);
        let mut e: Vec<f64> = (0..=EMPHASIS_HALF)
            .map(|m| {
                let mut acc = 0.0;
                for (i, d) in target.iter().enumerate() {
                    let w = if i == 0 || i == STEPS {
                        1.0
                    } else if i % 2 == 1 {
                        4.0
                    } else {
                        2.0
                    };
                    let f = 0.5 * i as f64 / STEPS as f64;
                    acc += w * d * libm::cos(core::f64::consts::TAU * f * m as f64);
                }
                // 2 ∫₀^½ D(f) cos(2π f m) df.
                let coef = 2.0 * acc * (0.5 / STEPS as f64) / 3.0;
                let t = m as f64 / EMPHASIS_HALF as f64;
                coef * bessel_i0(EMPHASIS_BETA * (1.0 - t * t).sqrt()) / beta_i0
            })
            .collect();
        // E(0) = e[0] + 2 Σ e[m]: make E(0) · H(0) = 1.
        let dc = e[0] + 2.0 * e[1..].iter().sum::<f64>();
        let scale = 1.0 / (dc * read_response(0.0));
        for v in &mut e {
            *v *= scale;
        }
        e
    })
}

/// A level pre-emphasised: `y` through [`emphasis_taps`] (zero phase), its tail included (`len + EMPHASIS_HALF`).
fn emphasise(y: &[f64]) -> Vec<f64> {
    let e = emphasis_taps();
    let at = |i: usize| y.get(i).copied().unwrap_or(0.0);
    (0..y.len() + EMPHASIS_HALF)
        .map(|j| {
            let mut acc = 0.0;
            for m in (1..=EMPHASIS_HALF).rev() {
                let a = j.checked_sub(m).map_or(0.0, at);
                acc += e[m] * (a + at(j + m));
            }
            acc + e[0] * at(j)
        })
        .collect()
}

/// Level 0: `x` upsampled 2× with the filter's tail (`2 · (len + J)` samples, `J` the odd phase's taps; the even
/// ones are `x`, then zeros).
fn upsample2(x: &[f64]) -> Vec<f64> {
    let c = upsampler_taps();
    let at = |i: isize| -> f64 {
        usize::try_from(i)
            .ok()
            .and_then(|i| x.get(i))
            .copied()
            .unwrap_or(0.0)
    };
    let mut y = Vec::with_capacity(2 * (x.len() + c.len()));
    for n in 0..(x.len() + c.len()) as isize {
        y.push(at(n));
        let mut acc = 0.0;
        // Outermost taps first: a fixed order.
        for (j, &cj) in c.iter().enumerate().rev() {
            let j = j as isize;
            acc += cj * (at(n - j) + at(n + 1 + j));
        }
        y.push(acc);
    }
    y
}

/// The next level: `y` low-passed by [`mip_taps`] at every other sample, its tail included.
fn decimate2(y: &[f64]) -> Vec<f64> {
    let h = mip_taps();
    let half = (h.len() - 1) / 2;
    let at = |i: usize| y.get(i).copied().unwrap_or(0.0);
    (0..(y.len() + half).div_ceil(2))
        .map(|i| {
            let centre = 2 * i;
            // Pairs of equal taps (symmetric filter), outermost to innermost, then the centre: a fixed order.
            let mut acc = 0.0;
            for m in (1..=half).rev() {
                let a = centre.checked_sub(m).map_or(0.0, at);
                acc += h[half + m] * (a + at(centre + m));
            }
            acc + h[half] * at(centre)
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// The per-thread memo
// ---------------------------------------------------------------------------------------------------------------

thread_local! {
    /// The banks built on this thread that some plan still holds, by asset id: a memo of a pure function, so a hit
    /// gives the same bits as a build. Weak handles, so the memo never keeps a bank alive; dead entries go at the
    /// next insert. Per thread because core crates take no lock; plans compile on one thread, the audio thread never.
    static CACHE: RefCell<Vec<([u8; 32], Weak<Bank>)>> = const { RefCell::new(Vec::new()) };
}

/// Intervals of the [`rise_table`].
pub const RISE_POINTS: usize = 1024;

/// A raised cosine rising from 0 to 1, `0.5 − 0.5·cos(π·i/1024)` at `i = 0..=1024`, computed in `f64` with the
/// pinned `libm` and rounded to `f32` once: the edges of a grain's window ([`rise`]). Built on the first call (no
/// allocation); call it when a module is prepared, never first on the audio thread.
#[must_use]
pub fn rise_table() -> &'static [f32; RISE_POINTS + 1] {
    static TABLE: OnceLock<[f32; RISE_POINTS + 1]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = [0.0f32; RISE_POINTS + 1];
        for (i, v) in t.iter_mut().enumerate() {
            *v = (0.5 - 0.5 * libm::cos(core::f64::consts::PI * i as f64 / RISE_POINTS as f64))
                as f32;
        }
        t
    })
}

/// The raised cosine at `x` in `[0, 1]` (clamped), read from `table` ([`rise_table`]) with linear interpolation:
/// within `10⁻⁶` of `0.5 − 0.5·cos(πx)` (the chord error, `π²/(16·1024²)`, plus `f32` rounding).
#[inline]
#[must_use]
pub fn rise(table: &[f32; RISE_POINTS + 1], x: f32) -> f32 {
    let at = x.clamp(0.0, 1.0) * RISE_POINTS as f32;
    let i = (at as usize).min(RISE_POINTS - 1);
    let f = at - i as f32;
    table[i] + (table[i + 1] - table[i]) * f
}

/// The bank of the asset `id` (its samples `pcm` at `rate`): the one this thread already holds, else built now.
#[must_use]
pub fn shared(id: [u8; 32], rate: u32, pcm: &[i16]) -> Arc<Bank> {
    if let Some(b) = CACHE.with(|c| {
        c.borrow()
            .iter()
            .find(|(k, _)| *k == id)
            .and_then(|(_, w)| w.upgrade())
    }) {
        return b;
    }
    let bank = Arc::new(Bank::build(rate, pcm));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|(_, w)| w.strong_count() > 0);
        c.push((id, Arc::downgrade(&bank)));
    });
    bank
}

#[cfg(test)]
mod tests;
