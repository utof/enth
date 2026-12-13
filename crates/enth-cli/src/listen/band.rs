//! The band view of a listening clip (`--band LO-HI`), an "ear zoom": the clip high-passed at `LO` and low-passed at
//! `HI`, each edge **two cascaded 2-pole Butterworth sections** (24 dB per octave, −6 dB at the corner). That is what
//! an audio model did on its own in a real session (two 2-pole high-passes at 1.5 kHz or 4.2 kHz, then gain), so the
//! command offers it natively; the loudness match after it makes the band audible.
//!
//! The sections are the Audio EQ Cookbook's `HPF` and `LPF` (R. Bristow-Johnson, the W3C note; the equations, no
//! code) with `Q = 1/√2`, designed here because `enth-dsp`'s cookbook biquad designs peaks and shelves only; they run
//! in its [`Biquad`] (transposed direct form II, `f64` state, flushed in code), so the arithmetic is the project's.

use enth_dsp::biquad::{Biquad, Coeffs};
use enth_dsp::util::math;

/// The band's edges in Hz: `lo` high-passes, `hi` low-passes; `None` leaves that side open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// The high-pass corner.
    pub lo_hz: Option<f64>,
    /// The low-pass corner.
    pub hi_hz: Option<f64>,
}

/// Sections per edge.
pub const STAGES: usize = 2;

/// How the filter is described in the output.
pub const FILTER: &str =
    "2 cascaded 2-pole Butterworth sections per edge (24 dB/oct, -6 dB at the corner)";

fn section(high: bool, f0: f64, rate: u32) -> Coeffs {
    let w0 = core::f64::consts::TAU * (f0 / f64::from(rate));
    let (cs, sn) = (math::cos(w0), math::sin(w0));
    let alpha = sn / (2.0 * core::f64::consts::FRAC_1_SQRT_2);
    let a0 = 1.0 + alpha;
    let (b0, b1) = if high {
        (f64::midpoint(1.0, cs), -(1.0 + cs))
    } else {
        (0.5 * (1.0 - cs), 1.0 - cs)
    };
    Coeffs {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b0 / a0,
        a1: -2.0 * cs / a0,
        a2: (1.0 - alpha) / a0,
    }
}

/// The band's sections at `rate`, in the order they run (the high-pass first).
pub fn sections(band: Band, rate: u32) -> Vec<Coeffs> {
    let mut out = Vec::new();
    for (high, edge) in [(true, band.lo_hz), (false, band.hi_hz)] {
        if let Some(f0) = edge {
            out.extend(std::iter::repeat_n(section(high, f0, rate), STAGES));
        }
    }
    out
}

/// Filter `x` in place (each section from a cleared state).
pub fn apply(x: &mut [f32], band: Band, rate: u32) {
    for c in sections(band, rate) {
        Biquad::new(c).process(x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level_db(hz: f64, band: Band) -> f64 {
        let rate = 24_000u32;
        let n = rate as usize;
        let mut x: Vec<f32> = (0..n)
            .map(|i| math::sin(core::f64::consts::TAU * hz * i as f64 / f64::from(rate)) as f32)
            .collect();
        apply(&mut x, band, rate);
        let tail = &x[n / 2..];
        let mut s = 0.0f64;
        for v in tail {
            s += f64::from(*v) * f64::from(*v);
        }
        10.0 * math::log10(s / tail.len() as f64) + 3.0103
    }

    #[test]
    fn the_corners_are_6_db_down_and_the_slopes_24_db_per_octave() {
        let hp = Band {
            lo_hz: Some(1_500.0),
            hi_hz: None,
        };
        assert!(
            (level_db(1_500.0, hp) + 6.02).abs() < 0.1,
            "{}",
            level_db(1_500.0, hp)
        );
        assert!(level_db(6_000.0, hp).abs() < 0.1);
        assert!(
            (level_db(750.0, hp) + 24.6).abs() < 1.0,
            "{}",
            level_db(750.0, hp)
        );
        let lp = Band {
            lo_hz: None,
            hi_hz: Some(300.0),
        };
        assert!((level_db(300.0, lp) + 6.02).abs() < 0.1);
        assert!(level_db(50.0, lp).abs() < 0.1);
        assert!(level_db(2_400.0, lp) < -60.0);
        let open = Band {
            lo_hz: None,
            hi_hz: None,
        };
        assert_eq!(sections(open, 24_000).len(), 0);
        assert_eq!(
            sections(
                Band {
                    lo_hz: Some(200.0),
                    hi_hz: Some(2_000.0)
                },
                24_000
            )
            .len(),
            4
        );
    }
}
