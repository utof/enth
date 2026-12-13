//! A rational sample-rate converter for listening clips: a polyphase Kaiser-windowed sinc, offline and linear phase,
//! so an onset lands at the same time at every rate and two clips from files at 44.1 kHz and 48 kHz stay aligned.
//!
//! **Why not `enth-dsp`'s `resample`.** That module is a 2× and 4× half-band oversampler for distortion; a listening
//! clip goes from 48 kHz to 32 kHz (2:3), from 44.1 kHz to 24 kHz (147:80) and so on, and every clip of one call must
//! pass the same low-pass for an A/B to be fair. So this is one filter design for any pair of rates.
//!
//! **The filter.** Output sample `n` sits at input time `τ = n·in/out` (in input samples). It is the sum of the input
//! samples `x[k]` weighted by `h(τ − k)`, with `h(t) = 2·fc·sinc(2·fc·t)·w(t)`: the cut-off `fc` is
//! [`CUTOFF`]` × min(in, out)` (in cycles per input sample after dividing by `in`), `−6 dB` there, and `w` a Kaiser
//! window (β [`BETA`]) [`HALF_WIDTH`] samples of the lower rate to each side. Measured in the tests: flat within
//! 0.1 dB to 0.40 of the lower rate, at least 80 dB down from 0.50 (so nothing above the output's Nyquist folds back
//! audibly). `τ` has `L = out / gcd` phases; each phase's taps are computed once and **normalised to sum to 1**, so a
//! constant stays exactly constant whatever the phase.
//!
//! **Determinism.** `sin` comes from the pinned `libm` (through `enth_dsp::util::math`), the Bessel function is a
//! series of `+ × ÷`, and every sum runs in `f64` in one fixed order: the same bits on every platform and for any
//! number of threads. Equal rates are copied, not filtered.

use enth_dsp::util::math;

/// The cut-off as a fraction of the lower of the two rates (−6 dB): 0.45, so 10.8 kHz for a 24 kHz clip.
pub const CUTOFF: f64 = 0.45;
/// The Kaiser window's β: about 90 dB of side-lobe rejection.
pub const BETA: f64 = 9.0;
/// The kernel's half width in samples of the lower rate.
pub const HALF_WIDTH: f64 = 32.0;

/// The modified Bessel function of the first kind, order 0, by its power series (`+ × ÷` only).
fn bessel_i0(x: f64) -> f64 {
    let q = x * x / 4.0;
    let (mut sum, mut term) = (1.0f64, 1.0f64);
    for k in 1..500u32 {
        let k = f64::from(k);
        term *= q / (k * k);
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

const fn gcd(a: u64, b: u64) -> u64 {
    let (mut a, mut b) = (a, b);
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// A converter from one rate to another.
struct Kernel {
    /// Phases (`out / gcd`) and the input step per output sample (`in / gcd`).
    l: u64,
    m: u64,
    /// Taps on each side of the centre (in input samples).
    reach: i64,
    /// Cut-off in cycles per input sample.
    fc: f64,
    /// Half width in input samples.
    half: f64,
    i0_beta: f64,
    /// The phases' taps, computed when first needed (`2·reach + 1` each, offset `-reach..=reach`).
    rows: Vec<Option<Vec<f64>>>,
}

impl Kernel {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        let g = gcd(u64::from(in_rate), u64::from(out_rate));
        let (l, m) = (u64::from(out_rate) / g, u64::from(in_rate) / g);
        let low = f64::from(in_rate.min(out_rate));
        let fc = CUTOFF * low / f64::from(in_rate);
        let half = HALF_WIDTH * f64::from(in_rate) / low;
        Kernel {
            l,
            m,
            reach: half.ceil() as i64,
            fc,
            half,
            i0_beta: bessel_i0(BETA),
            rows: vec![None; usize::try_from(l).unwrap_or(usize::MAX)],
        }
    }

    /// `h(t)`, `t` in input samples.
    fn h(&self, t: f64) -> f64 {
        let r = t / self.half;
        if r.abs() >= 1.0 {
            return 0.0;
        }
        let x = 2.0 * self.fc * t;
        let sinc = if x == 0.0 {
            1.0
        } else {
            let px = core::f64::consts::PI * x;
            math::sin(px) / px
        };
        let w = bessel_i0(BETA * (1.0 - r * r).sqrt()) / self.i0_beta;
        2.0 * self.fc * sinc * w
    }

    /// The taps of phase `p` (output samples whose time is `i + p/L` input samples), normalised to sum to 1.
    fn row(&mut self, p: u64) -> &[f64] {
        let idx = usize::try_from(p).unwrap_or(0);
        if self.rows[idx].is_none() {
            let frac = p as f64 / self.l as f64;
            let mut taps: Vec<f64> = (-self.reach..=self.reach)
                .map(|d| self.h(frac - d as f64))
                .collect();
            let mut sum = 0.0;
            for t in &taps {
                sum += *t;
            }
            if sum != 0.0 {
                for t in &mut taps {
                    *t /= sum;
                }
            }
            self.rows[idx] = Some(taps);
        }
        self.rows[idx].as_deref().unwrap_or(&[])
    }
}

/// `x` (at `in_rate`, silent before its first and after its last sample) at `out_rate`, `frames` samples long:
/// output sample `n` is the signal at time `n / out_rate`.
pub fn resample(x: &[f64], in_rate: u32, out_rate: u32, frames: usize) -> Vec<f64> {
    if in_rate == out_rate {
        let mut y: Vec<f64> = x.iter().take(frames).copied().collect();
        y.resize(frames, 0.0);
        return y;
    }
    let mut k = Kernel::new(in_rate, out_rate);
    let reach = k.reach;
    let len = x.len() as i64;
    let (l, m) = (k.l, k.m);
    (0..frames as u64)
        .map(|n| {
            let pos = n * m;
            let (i, p) = ((pos / l) as i64, pos % l);
            let row = k.row(p);
            let mut acc = 0.0f64;
            for (j, c) in row.iter().enumerate() {
                let src = i + j as i64 - reach;
                if (0..len).contains(&src) {
                    acc += x[src as usize] * *c;
                }
            }
            acc
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, rate: u32, seconds: f64) -> Vec<f64> {
        let n = (seconds * f64::from(rate)) as usize;
        (0..n)
            .map(|i| math::sin(2.0 * core::f64::consts::PI * hz * i as f64 / f64::from(rate)))
            .collect()
    }

    /// The RMS level (dB) of the middle half of `y`, away from the edges.
    fn mid_db(y: &[f64]) -> f64 {
        let (a, b) = (y.len() / 4, 3 * y.len() / 4);
        let mut s = 0.0;
        for v in &y[a..b] {
            s += v * v;
        }
        10.0 * math::log10(s / (b - a) as f64) + 3.0103
    }

    #[test]
    fn the_series_matches_known_bessel_values() {
        assert!((bessel_i0(0.0) - 1.0).abs() < 1e-15);
        assert!((bessel_i0(1.0) - 1.266_065_877_752_008_4).abs() < 1e-14);
        assert!((bessel_i0(9.0) - 1_093.588_354_511_374_6).abs() < 1e-9);
    }

    #[test]
    fn the_passband_is_flat_and_the_stopband_is_80_db_down() {
        for (inr, outr) in [
            (48_000, 24_000),
            (44_100, 24_000),
            (48_000, 32_000),
            (22_050, 24_000),
        ] {
            let low = f64::from(inr.min(outr));
            for frac in [0.05, 0.2, 0.4] {
                let x = sine(frac * low, inr, 1.0);
                let y = resample(&x, inr, outr, outr as usize);
                let db = mid_db(&y);
                assert!(
                    db.abs() < 0.1,
                    "{inr}->{outr} at {} Hz: {db} dB",
                    frac * low
                );
            }
            if inr > outr {
                // Above the output's Nyquist: it would fold back into the clip.
                for frac in [0.5, 0.6, 0.9] {
                    let hz = frac * low;
                    if hz >= 0.5 * f64::from(inr) {
                        continue;
                    }
                    let x = sine(hz, inr, 1.0);
                    let y = resample(&x, inr, outr, outr as usize);
                    let db = mid_db(&y);
                    assert!(db < -80.0, "{inr}->{outr} at {hz} Hz: {db} dB");
                }
            }
        }
    }

    #[test]
    fn an_impulse_lands_at_the_same_time_and_dc_stays_exact() {
        for (inr, outr) in [
            (48_000u32, 24_000u32),
            (44_100, 24_000),
            (48_000, 32_000),
            (16_000, 24_000),
        ] {
            let mut x = vec![0.0; inr as usize];
            x[inr as usize / 2] = 1.0;
            let y = resample(&x, inr, outr, outr as usize);
            let peak = y
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .map(|(i, _)| i)
                .unwrap();
            assert_eq!(peak, outr as usize / 2, "{inr}->{outr}");
            let ones = vec![0.25; inr as usize];
            let y = resample(&ones, inr, outr, outr as usize);
            for v in &y[100..y.len() - 100] {
                assert!((v - 0.25).abs() < 1e-12, "{inr}->{outr}: {v}");
            }
        }
    }

    #[test]
    fn equal_rates_copy_and_lengths_are_exact() {
        let x = vec![0.5, -0.25, 0.125];
        assert_eq!(
            resample(&x, 24_000, 24_000, 5),
            vec![0.5, -0.25, 0.125, 0.0, 0.0]
        );
        assert_eq!(resample(&x, 24_000, 24_000, 2), vec![0.5, -0.25]);
        let y = resample(&sine(440.0, 48_000, 0.1), 48_000, 24_000, 2_400);
        assert_eq!(y.len(), 2_400);
        assert_eq!(
            y,
            resample(&sine(440.0, 48_000, 0.1), 48_000, 24_000, 2_400)
        );
    }
}
