//! A deterministic complex FFT for large power-of-two sizes (lane PAD, 2026-12-15): the inverse transform that turns
//! the `PADsynth` tables' spectra ([`crate::pad`]) into samples at plan-compile time.
//!
//! - **Why not `rustfft`.** It picks its code path by CPU (SIMD widths, its own twiddle computation), so its bits
//!   differ between machines; a table built at plan compile must be the same on `x86_64`, `AArch64` and `wasm32`.
//! - **What it is.** The iterative radix-2 decimation-in-time Cooley-Tukey FFT (a bit-reversal permutation, then
//!   `log2 N` stages of butterflies), in `f64`, with one twiddle table `e^(2πik/N)`, `k < N/2`, from the pinned
//!   `libm` ([`crate::util::math`]) and copied per stage. Each butterfly is
//!   `t = w·x[b]`, `x[b] = x[a] − t`, `x[a] = x[a] + t` with the complex product written out as
//!   `(br·wr − bi·wi, br·wi + bi·wr)`: only `+ − ×`, no `mul_add`, and every stage in a fixed order, so the result is
//!   the same on every platform. (The order of the butterflies within a stage does not change any bit: each one reads
//!   and writes its own two elements.)
//! - **Not `alias::fft`.** That one is the measurement harness's (it builds its twiddles on every call and stays as
//!   it is, so no measurement moves); this one keeps its twiddles, for the many transforms of one table build.
//!
//! Sources: none ported; the algorithm is the textbook one (J. W. Cooley and J. W. Tukey, "An algorithm for the
//! machine calculation of complex Fourier series", Math. Comp. 19(90), 1965).

use core::f64::consts::PI;

use crate::util::math;

/// Points per cache block of the first stages (4,096 complex `f64`: 64 KB, an L2's worth).
const BLOCK: usize = 4096;

/// A transform of one power-of-two size, with its twiddles.
pub struct Fft {
    log2: u32,
    /// Per stage of half-length `h` (1, 2, 4, … N/2), the `h` twiddles `cos(πk/h)` at `h − 1 + k`.
    cos: Box<[f64]>,
    /// The same for `sin(πk/h)` (the inverse transform's sign; the forward one negates it).
    sin: Box<[f64]>,
}

impl core::fmt::Debug for Fft {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Fft").field("len", &self.len()).finish()
    }
}

impl Fft {
    /// A transform of `2^log2` points (`1 ..= 24`). Allocates `2^log2` twiddles of each kind (16 bytes each) and
    /// calls `libm` `2^log2` times: build it once per table build, not per transform.
    ///
    /// # Panics
    /// If `log2` is 0 or above 24.
    #[must_use]
    pub fn new(log2: u32) -> Self {
        assert!((1..=24).contains(&log2), "an FFT of 2 to 2^24 points");
        let n = 1usize << log2;
        let half = n / 2;
        // The base table for the last stage (h = N/2): angle 2πk/N = πk/h.
        let base: Vec<(f64, f64)> = (0..half)
            .map(|k| {
                let a = 2.0 * PI * k as f64 / n as f64;
                (math::cos(a), math::sin(a))
            })
            .collect();
        let mut cos = vec![0.0; n - 1];
        let mut sin = vec![0.0; n - 1];
        let mut h = 1;
        while h <= half {
            let stride = half / h;
            for k in 0..h {
                let (c, s) = base[k * stride];
                cos[h - 1 + k] = c;
                sin[h - 1 + k] = s;
            }
            h *= 2;
        }
        Self {
            log2,
            cos: cos.into_boxed_slice(),
            sin: sin.into_boxed_slice(),
        }
    }

    /// The number of points.
    #[must_use]
    pub fn len(&self) -> usize {
        1 << self.log2
    }

    /// Never empty (at least 2 points); for clippy's `len_without_is_empty`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The inverse transform in place, **unscaled**: `x[n] = Σ_k X[k]·e^(+2πikn/N)` (no `1/N`).
    ///
    /// # Panics
    /// If `re` or `im` is not [`Fft::len`] long.
    pub fn inverse(&self, re: &mut [f64], im: &mut [f64]) {
        self.run::<true>(re, im);
    }

    /// The forward transform in place: `X[k] = Σ_n x[n]·e^(−2πikn/N)`.
    ///
    /// # Panics
    /// If `re` or `im` is not [`Fft::len`] long.
    pub fn forward(&self, re: &mut [f64], im: &mut [f64]) {
        self.run::<false>(re, im);
    }

    fn run<const INVERSE: bool>(&self, re: &mut [f64], im: &mut [f64]) {
        let n = self.len();
        assert!(
            re.len() == n && im.len() == n,
            "re and im must have {n} points"
        );
        // Bit-reversal permutation.
        let shift = usize::BITS - self.log2;
        for i in 0..n {
            let j = i.reverse_bits() >> shift;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        // The stages, blocked for the cache: the first stages (half-lengths below `BLOCK`) run block by block, each
        // block of `BLOCK` points through all of them while it is in the cache; the later stages stream through the
        // whole array. A butterfly of one stage only reads what the previous stage wrote in its own block, so this
        // order gives exactly the bits of stage-by-stage order.
        let block = BLOCK.min(n);
        for (rc, ic) in re.chunks_exact_mut(block).zip(im.chunks_exact_mut(block)) {
            let mut h = 1;
            while h < block {
                self.stage::<INVERSE>(rc, ic, h);
                h *= 2;
            }
        }
        let mut h = block;
        while h < n {
            self.stage::<INVERSE>(re, im, h);
            h *= 2;
        }
    }

    /// One stage of half-length `h` over `re`/`im` (a whole number of `2h` spans).
    #[inline]
    fn stage<const INVERSE: bool>(&self, re: &mut [f64], im: &mut [f64], h: usize) {
        if h == 1 {
            // The twiddle is 1: `t = x[b]`.
            let (re2, im2) = (re.as_chunks_mut::<2>().0, im.as_chunks_mut::<2>().0);
            for (rc, ic) in re2.iter_mut().zip(im2.iter_mut()) {
                let (ar, ai, br, bi) = (rc[0], ic[0], rc[1], ic[1]);
                rc[1] = ar - br;
                ic[1] = ai - bi;
                rc[0] = ar + br;
                ic[0] = ai + bi;
            }
            return;
        }
        let wc = &self.cos[h - 1..2 * h - 1];
        let ws = &self.sin[h - 1..2 * h - 1];
        for (rc, ic) in re.chunks_exact_mut(2 * h).zip(im.chunks_exact_mut(2 * h)) {
            let (ra, rb) = rc.split_at_mut(h);
            let (ia, ib) = ic.split_at_mut(h);
            for k in 0..h {
                let wr = wc[k];
                let wi = if INVERSE { ws[k] } else { -ws[k] };
                let (br, bi) = (rb[k], ib[k]);
                let tr = br * wr - bi * wi;
                let ti = br * wi + bi * wr;
                let (ar, ai) = (ra[k], ia[k]);
                rb[k] = ar - tr;
                ib[k] = ai - ti;
                ra[k] = ar + tr;
                ia[k] = ai + ti;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::rng::Rng;

    /// The plain `O(N²)` DFT in `f64`, the reference.
    fn dft(re: &[f64], im: &[f64], sign: f64) -> (Vec<f64>, Vec<f64>) {
        let n = re.len();
        let mut or = vec![0.0; n];
        let mut oi = vec![0.0; n];
        for k in 0..n {
            for t in 0..n {
                let a = sign * 2.0 * PI * ((k * t) % n) as f64 / n as f64;
                let (c, s) = (math::cos(a), math::sin(a));
                or[k] += re[t] * c - im[t] * s;
                oi[k] += re[t] * s + im[t] * c;
            }
        }
        (or, oi)
    }

    fn random(n: usize, seed: u64) -> (Vec<f64>, Vec<f64>) {
        let mut r = Rng::new(seed);
        let re = (0..n).map(|_| r.unit_f64() * 2.0 - 1.0).collect();
        let im = (0..n).map(|_| r.unit_f64() * 2.0 - 1.0).collect();
        (re, im)
    }

    #[test]
    fn it_matches_the_dft_both_ways() {
        for log2 in [1, 2, 3, 6, 9] {
            let fft = Fft::new(log2);
            let n = fft.len();
            let (re, im) = random(n, u64::from(log2));
            for inverse in [false, true] {
                let (er, ei) = dft(&re, &im, if inverse { 1.0 } else { -1.0 });
                let (mut r, mut i) = (re.clone(), im.clone());
                if inverse {
                    fft.inverse(&mut r, &mut i);
                } else {
                    fft.forward(&mut r, &mut i);
                }
                for k in 0..n {
                    assert!(
                        (r[k] - er[k]).abs() < 1e-11 && (i[k] - ei[k]).abs() < 1e-11,
                        "n {n}, inverse {inverse}, bin {k}"
                    );
                }
            }
        }
    }

    #[test]
    fn forward_then_inverse_is_n_times_the_input() {
        let fft = Fft::new(14);
        let n = fft.len();
        let (re, im) = random(n, 7);
        let (mut r, mut i) = (re.clone(), im.clone());
        fft.forward(&mut r, &mut i);
        fft.inverse(&mut r, &mut i);
        let worst = (0..n)
            .map(|k| {
                (r[k] / n as f64 - re[k])
                    .abs()
                    .max((i[k] / n as f64 - im[k]).abs())
            })
            .fold(0.0, f64::max);
        assert!(worst < 1e-13, "{worst}");
    }

    #[test]
    fn a_single_bin_is_a_complex_exponential() {
        // Bin 5 of 2^12, inverse: e^(2πi·5n/N), to within the twiddles' rounding.
        let fft = Fft::new(12);
        let n = fft.len();
        let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
        re[5] = 1.0;
        fft.inverse(&mut re, &mut im);
        for t in (0..n).step_by(37) {
            let a = 2.0 * PI * (5 * t) as f64 / n as f64;
            assert!((re[t] - math::cos(a)).abs() < 1e-13, "{t}");
            assert!((im[t] - math::sin(a)).abs() < 1e-13, "{t}");
        }
    }
}
