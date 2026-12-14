//! A partial-bank reading (lane SNP, 2026-12-15): the strongest spectral peaks of a window as the partials of the
//! hidden `partials` module — each one's ratio to a pitch, its level, and its decay from a second window later in
//! the sound. `enth spectrum FILE@START --partials` prints it.
//!
//! - **The partials** are the window's free peaks ([`Spectrum::peaks`]: [`super::PEAK_DB`] over the local floor,
//!   within [`super::PEAK_RANGE_DB`] of the strongest, refined on the window's own DTFT): the strongest
//!   [`MAX_PARTIALS`], in rising frequency. Each ratio is its frequency over the caller's pitch (the snapshot's).
//! - **The decay** of each partial: its amplitude in a second window of the same length, `gap` seconds later, read
//!   at the frequency the first found (refined within one padded bin). Equal windows weight an exponential decay
//!   alike, so the two amplitudes' ratio is the decay over `gap`: `T60 = 60 · gap / fall_dB`. A fall under
//!   [`HOLD_DB`] holds; a partial under the second window's floor ([`super::DETECT_DB`] over it) is gone, its T60
//!   at most what the floor gives.
//! - **The onset level**: a window reads a decaying partial's amplitude weighted by the window, `Σ w[n] e^(−αn) /
//!   Σ w` of its amplitude at the window's start (about its amplitude at the centre), with `α` from the fall; the
//!   onset amplitude divides that back out (for a gone partial, at least that). A bank started at the window's start
//!   then sounds as the sound did there.
//!
//! Two partials closer than the window resolves (a bell's doublets) beat: read with a longer window, or the decay is
//! the beat's.

use core::f64::consts::{LN_10, PI};

use super::{BH, DETECT_DB, Spectrum, amp_db};
use crate::fft::{FftPath, FftPlanner};

/// The partials a bank holds.
pub const MAX_PARTIALS: usize = 16;

/// A fall smaller than this between the windows is no decay (dB).
pub const HOLD_DB: f64 = 0.1;

/// How a partial decays between the two windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Decay {
    /// It falls 60 dB in this many seconds.
    T60(f64),
    /// It falls by less than [`HOLD_DB`], or rises.
    Holds,
    /// It is under the second window's floor: it falls 60 dB in at most this many seconds.
    Gone(f64),
}

/// One partial.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Partial {
    /// Its frequency in the first window (Hz).
    pub hz: f64,
    /// Its frequency over the pitch.
    pub ratio: f64,
    /// Its amplitude in the first window.
    pub amp: f64,
    /// Its amplitude at the first window's start: [`Partial::amp`] with the decay inside the half window added back
    /// (the same without a decay).
    pub onset_amp: f64,
    /// Its amplitude in the second window, when one was read and it stands out there.
    pub amp2: Option<f64>,
    /// Its decay, when a second window was read.
    pub decay: Option<Decay>,
}

/// A bank reading.
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    /// The pitch the ratios are read against (Hz).
    pub f0_hz: f64,
    /// The partials, in rising frequency, at most [`MAX_PARTIALS`].
    pub partials: Vec<Partial>,
    /// Peaks left out: weaker than the strongest [`MAX_PARTIALS`].
    pub dropped: usize,
    /// The seconds between the windows' starts (0 without a second window).
    pub gap_s: f64,
}

impl Bank {
    /// The loudest partial's onset amplitude.
    #[must_use]
    pub fn loudest(&self) -> f64 {
        self.partials
            .iter()
            .map(|p| p.onset_amp)
            .fold(0.0, f64::max)
    }

    /// Partial `p`'s level at the onset against the loudest there (dB).
    #[must_use]
    pub fn onset_db(&self, p: &Partial) -> f64 {
        amp_db(p.onset_amp, self.loudest())
    }

    /// Partial `p`'s level in the first window against the loudest there (dB).
    #[must_use]
    pub fn window_db(&self, p: &Partial) -> f64 {
        let loud = self.partials.iter().map(|p| p.amp).fold(0.0, f64::max);
        amp_db(p.amp, loud)
    }
}

/// Read `first` (and `second`, of the same length, starting `gap_s` seconds after it) as a bank of partials of
/// `f0_hz`. `None` when the first window holds no peak.
///
/// # Panics
/// If `second` is not as long as `first`, or `first` is shorter than [`super::MIN_WINDOW`].
#[must_use]
pub fn read(
    first: &[f32],
    second: Option<&[f32]>,
    gap_s: f64,
    sample_rate: f64,
    f0_hz: f64,
) -> Option<Bank> {
    if let Some(s) = second {
        assert_eq!(s.len(), first.len(), "the two windows are as long");
    }
    let mut planner = FftPlanner::new(FftPath::Scalar);
    let spec = Spectrum::new(&mut planner, first, sample_rate);
    let mut peaks = spec.peaks();
    if peaks.is_empty() {
        return None;
    }
    // peaks() lists the strongest first.
    let dropped = peaks.len().saturating_sub(MAX_PARTIALS);
    peaks.truncate(MAX_PARTIALS);
    peaks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let later = second.map(|s| Spectrum::new(&mut planner, s, sample_rate));
    let len = first.len();
    let partials = peaks
        .iter()
        .map(|&(hz, power)| {
            let amp = spec.amp_of(power);
            let (amp2, fall, decay) = match &later {
                None => (None, 0.0, None),
                Some(l) => {
                    let (_, p2) = l.refine(hz);
                    let floor = l.floor[l.bin(hz)] * libm::pow(10.0, DETECT_DB / 10.0);
                    if p2 <= floor {
                        let fall = amp_db(amp, l.amp_of(floor)).max(HOLD_DB);
                        (None, fall, Some(Decay::Gone(60.0 * gap_s / fall)))
                    } else {
                        let a2 = l.amp_of(p2);
                        let fall = amp_db(amp, a2);
                        if fall < HOLD_DB {
                            (Some(a2), 0.0, Some(Decay::Holds))
                        } else {
                            (Some(a2), fall, Some(Decay::T60(60.0 * gap_s / fall)))
                        }
                    }
                }
            };
            let onset_amp = if fall > 0.0 && gap_s > 0.0 {
                amp / weighted(len, fall * LN_10 / 20.0 / (gap_s * sample_rate))
            } else {
                amp
            };
            Partial {
                hz,
                ratio: hz / f0_hz,
                amp,
                onset_amp,
                amp2,
                decay,
            }
        })
        .collect();
    Some(Bank {
        f0_hz,
        partials,
        dropped,
        gap_s: if second.is_some() { gap_s } else { 0.0 },
    })
}

/// `Σ w[n] e^(−αn) / Σ w[n]` over a Blackman-Harris window of `len` samples: what a window reads of an amplitude
/// that falls by `α` nepers a sample, against its value at the window's start.
fn weighted(len: usize, alpha: f64) -> f64 {
    let (mut num, mut den) = (0.0, 0.0);
    for n in 0..len {
        let t = 2.0 * PI * n as f64 / len as f64;
        let w =
            BH[0] - BH[1] * libm::cos(t) + BH[2] * libm::cos(2.0 * t) - BH[3] * libm::cos(3.0 * t);
        num += w * libm::exp(-alpha * n as f64);
        den += w;
    }
    num / den
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    /// Partials `(ratio, dB, T60 s)` on `f0`, 0 dB at 0.2, decaying exponentially from t = 0 (T60 0: held).
    fn ring(f0: f64, partials: &[(f64, f64, f64)], seconds: f64) -> Vec<f32> {
        (0..(seconds * SR) as usize)
            .map(|i| {
                let t = i as f64 / SR;
                partials
                    .iter()
                    .enumerate()
                    .map(|(j, &(r, db, t60))| {
                        let env = if t60 > 0.0 {
                            libm::exp(-6.907_755_278_982_137 * t / t60)
                        } else {
                            1.0
                        };
                        0.2 * libm::pow(10.0, db / 20.0)
                            * env
                            * libm::sin(core::f64::consts::TAU * f0 * r * t + 0.7 * j as f64)
                    })
                    .sum::<f64>() as f32
            })
            .collect()
    }

    #[test]
    fn a_glass_reads_back_with_its_ratios_levels_and_decays() {
        let modes = [
            (1.0, 0.0, 6.0),
            (2.32, -4.0, 3.5),
            (4.25, -9.0, 2.0),
            (6.63, -14.0, 1.2),
            (9.38, -20.0, 0.8),
        ];
        let x = ring(523.25, &modes, 1.0);
        // A 250 ms window from 0, a second from 0.5 s.
        let n = 12_000;
        let bank = read(&x[..n], Some(&x[24_000..24_000 + n]), 0.5, SR, 523.25).unwrap();
        assert_eq!(bank.partials.len(), 5);
        assert_eq!(bank.dropped, 0);
        for (p, (r, db, t60)) in bank.partials.iter().zip(modes) {
            let Some(Decay::T60(t)) = p.decay else {
                panic!("{p:?}")
            };
            let (onset, window) = (bank.onset_db(p), bank.window_db(p));
            eprintln!(
                "ratio {:.5} (want {r}), onset {onset:+.3} dB (want {db}), window {window:+.3} dB, T60 {t:.4} s (want {t60})",
                p.ratio
            );
            assert!((p.ratio - r).abs() < 1e-4, "{p:?}");
            assert!((t / t60 - 1.0).abs() < 0.002, "{t} vs {t60}");
            assert!((onset - db).abs() < 0.05, "{onset} vs {db}");
            // In the window, each has lost about what it loses in 125 ms (the window's centre), against the first's
            // loss; a little less, since the window weights the louder start alike.
            let lost = |t60: f64| 60.0 * 0.125 / t60;
            assert!(
                (window - (db - lost(t60) + lost(6.0))).abs() < 0.5,
                "{window}"
            );
        }
    }

    #[test]
    fn held_and_gone() {
        let x = ring(700.0, &[(1.0, 0.0, 0.0), (3.71, -6.0, 0.05)], 1.0);
        let n = 4_800;
        let bank = read(&x[..n], Some(&x[24_000..24_000 + n]), 0.5, SR, 700.0).unwrap();
        assert_eq!(bank.partials.len(), 2, "{bank:?}");
        assert_eq!(bank.partials[0].decay, Some(Decay::Holds));
        assert_eq!(bank.partials[0].onset_amp, bank.partials[0].amp);
        assert!(
            matches!(bank.partials[1].decay, Some(Decay::Gone(t)) if t < 0.5),
            "{:?}",
            bank.partials[1]
        );
        assert!((bank.partials[1].ratio - 3.71).abs() < 1e-3);
        // Without a second window there is no decay.
        let one = read(&x[..n], None, 0.0, SR, 700.0).unwrap();
        assert!(
            one.partials
                .iter()
                .all(|p| p.decay.is_none() && p.onset_amp == p.amp)
        );
        assert_eq!(one.gap_s, 0.0);
        assert!(read(&vec![0.0; n], None, 0.0, SR, 700.0).is_none());
    }

    #[test]
    fn more_than_sixteen_peaks_keep_the_strongest() {
        let modes: Vec<(f64, f64, f64)> = (1..=20)
            .map(|k| (f64::from(k) * 1.013, -f64::from(k), 0.0))
            .collect();
        let x = ring(200.0, &modes, 0.3);
        let bank = read(&x[..9_600], None, 0.0, SR, 200.0).unwrap();
        assert_eq!(bank.partials.len(), MAX_PARTIALS);
        assert_eq!(bank.dropped, 4);
        assert!(bank.partials.windows(2).all(|w| w[0].hz < w[1].hz));
        assert!(bank.partials.last().unwrap().ratio < 1.013 * 16.5);
    }
}
