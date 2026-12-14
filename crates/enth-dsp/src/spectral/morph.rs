//! The `spectrum` oscillator's table (lane SPC, 2026-12-14): two harmonic spectra, A and B, given as levels in dB,
//! three macros that act on both, and an equal-power morph between them baked into 13 frames that the `wt` voice
//! plays. The meanings are the catalogue's (`enth-patch/src/catalogue/spectrum.rs`); the measurements are in
//! `docs/dsp/spectrum.md`.
//!
//! - **Levels.** Harmonic `k`'s level `L_k` in dB; at or below [`OFF_DB`] it is off (amplitude exactly 0, whatever
//!   the macros add).
//! - **Macros**, the same for A and B: `L_k + tilt·log2 k + formant_gain·exp(−½·(log2(k / formant) / 0.5)²)` dB,
//!   then the amplitude `10^(dB/20)` times `1 − |odd_even|` for the even harmonics when `odd_even` < 0, or for the
//!   odd harmonics above the fundamental when `odd_even` > 0.
//! - **Equal loudness.** Each spectrum is scaled so that `Σ amp²` is 1 (a silent spectrum stays silent).
//! - **Equal-power morph.** Frame `j` (`m = j / 12`) holds `a_k = √((1 − m)·A_k² + m·B_k²)`, so `Σ a_k²` is the same in
//!   every frame and a harmonic swap never dips the level; between frames the `wt` voice cross-fades linearly, which
//!   dips at most a tenth of a dB (measured in the tests below).
//! - **Phases.** One fixed phase per harmonic in every frame (sine phase, or Newman's `(k − 1)² / 48` of a turn), so a
//!   cross-fade between frames is a per-harmonic interpolation.
//! - **Scale.** [`Normalise::Shared`]: the loudest frame peaks at 1.
//!
//! Every step is `f64` arithmetic and the pinned `libm`, so the table is the same on every platform.

use crate::spectral::{Frames, Normalise, compile_fn};
use crate::util::math;
use crate::wavetable::FRAMES;
use crate::wt::Table;

/// Harmonics per spectrum.
pub const HARMONICS: usize = 24;

/// A level at or below this is off, dB.
pub const OFF_DB: f32 = -60.0;

/// The width of the formant bump: its Gaussian's standard deviation, in octaves.
pub const FORMANT_WIDTH_OCT: f64 = 0.5;

/// The fixed phase of every harmonic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phases {
    /// Every harmonic in sine phase: a saw's spectrum gives a saw's shape.
    Sine,
    /// Newman's low-crest phases: harmonic `k` at `(k − 1)² / (2 · 24)` of a turn.
    Soft,
}

impl Phases {
    /// Harmonic `k`'s phase in turns.
    #[must_use]
    pub fn turns(self, k: usize) -> f64 {
        match self {
            Phases::Sine => 0.0,
            Phases::Soft => {
                let n = (k - 1) as f64;
                let t = n * n / (2.0 * HARMONICS as f64);
                t - t.floor()
            }
        }
    }
}

/// What a `spectrum` module's structural parameters describe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Description {
    /// Spectrum A's levels, harmonic 1 first, dB.
    pub a_db: [f32; HARMONICS],
    /// Spectrum B's levels, dB.
    pub b_db: [f32; HARMONICS],
    /// dB per octave above the fundamental, added to both.
    pub tilt_db: f32,
    /// −1 … 1: negative thins the even harmonics, positive the odd ones above the fundamental.
    pub odd_even: f32,
    /// The harmonic number the formant bump is centred on (1 … 24).
    pub formant: f32,
    /// The formant bump's gain at its centre, dB.
    pub formant_gain_db: f32,
    /// The phases.
    pub phases: Phases,
}

impl Description {
    /// The two spectra's amplitudes after the macros, each scaled to `Σ amp² = 1` (harmonic 1 first).
    #[must_use]
    pub fn amplitudes(&self) -> ([f64; HARMONICS], [f64; HARMONICS]) {
        (self.shaped(&self.a_db), self.shaped(&self.b_db))
    }

    /// One spectrum's amplitudes after the macros, scaled to unit power.
    fn shaped(&self, levels: &[f32; HARMONICS]) -> [f64; HARMONICS] {
        let mut amp = [0.0f64; HARMONICS];
        let tilt = f64::from(self.tilt_db);
        let gain = f64::from(self.formant_gain_db);
        let centre = f64::from(self.formant.max(1.0));
        let odd_even = f64::from(self.odd_even.clamp(-1.0, 1.0));
        let thin = 1.0 - odd_even.abs();
        for (i, (a, &level)) in amp.iter_mut().zip(levels).enumerate() {
            if level <= OFF_DB || level.is_nan() {
                continue;
            }
            let k = (i + 1) as f64;
            let octaves = math::log2(k);
            let mut db = f64::from(level) + tilt * octaves;
            if gain != 0.0 {
                let x = math::log2(k / centre) / FORMANT_WIDTH_OCT;
                db += gain * math::exp(-0.5 * x * x);
            }
            let mut g = math::pow(10.0, db / 20.0);
            let even = (i + 1) % 2 == 0;
            if (odd_even < 0.0 && even) || (odd_even > 0.0 && !even && i > 0) {
                g *= thin;
            }
            *a = g;
        }
        let power: f64 = amp.iter().map(|a| a * a).sum();
        if power > 0.0 {
            let scale = 1.0 / power.sqrt();
            for a in &mut amp {
                *a *= scale;
            }
        }
        amp
    }

    /// The 13 morph frames: frame `j` is the equal-power mix at `m = j / 12` (see the module docs).
    #[must_use]
    pub fn frames(&self) -> Frames {
        let (a, b) = self.amplitudes();
        compile_fn(FRAMES, Normalise::Shared, &mut |j, s| {
            let m = j as f64 / (FRAMES - 1) as f64;
            for k in 1..=HARMONICS {
                let amp = equal_power(a[k - 1], b[k - 1], m);
                if amp != 0.0 {
                    s.set(k, amp, self.phases.turns(k));
                }
            }
        })
    }

    /// The table the `wt` voice plays: [`Description::frames`] as a [`Table`].
    #[must_use]
    pub fn table(&self) -> Table {
        Table::compiled(self.frames()).expect("FRAMES frames")
    }
}

/// The equal-power mix of two amplitudes at `m` (0 is `a`, 1 is `b`): `√((1 − m)·a² + m·b²)`.
#[must_use]
pub fn equal_power(a: f64, b: f64, m: f64) -> f64 {
    ((1.0 - m) * a * a + m * b * b).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alias::{FFT_LEN, Measure, alias_db, fft};
    use crate::wavetable::{LEVELS, alias_limit, level_len};
    use crate::wt::{Segment, Voice, Warp};

    fn saw_db() -> [f32; HARMONICS] {
        core::array::from_fn(|i| (-20.0 * math::log10((i + 1) as f64)) as f32)
    }

    fn plain(a_db: [f32; HARMONICS], b_db: [f32; HARMONICS]) -> Description {
        Description {
            a_db,
            b_db,
            tilt_db: 0.0,
            odd_even: 0.0,
            formant: 6.0,
            formant_gain_db: 0.0,
            phases: Phases::Sine,
        }
    }

    /// Harmonic amplitudes of one row (level 0 unless the harmonic is above its top) by a DFT.
    fn row_amplitudes(row: &[f32]) -> Vec<f64> {
        let n = row.len() - 3;
        let mut re: Vec<f64> = row[1..=n].iter().map(|&x| f64::from(x)).collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        (0..=HARMONICS + 1)
            .map(|k| 2.0 * (re[k] * re[k] + im[k] * im[k]).sqrt() / n as f64)
            .collect()
    }

    /// The choir case: harmonic 3 falls as harmonic 4 rises.
    fn choir() -> Description {
        let mut a = [OFF_DB; HARMONICS];
        let mut b = [OFF_DB; HARMONICS];
        for (k, (la, lb)) in [
            (1, (0.0, 0.0)),
            (2, (-6.0, -6.0)),
            (3, (0.0, -60.0)),
            (4, (-60.0, 0.0)),
            (5, (-12.0, -12.0)),
        ] {
            a[k - 1] = la;
            b[k - 1] = lb;
        }
        plain(a, b)
    }

    #[test]
    fn each_frame_holds_the_equal_power_mix_of_the_shaped_spectra() {
        let d = choir();
        let (a, b) = d.amplitudes();
        let frames = d.frames();
        for j in 0..FRAMES {
            let m = j as f64 / (FRAMES - 1) as f64;
            let got = row_amplitudes(frames.row(j, 0));
            let scale = frames.scale(j);
            for k in 1..=HARMONICS {
                let want = equal_power(a[k - 1], b[k - 1], m) * scale;
                assert!(
                    (got[k] - want).abs() < 1e-6,
                    "frame {j} k {k}: {} vs {want}",
                    got[k]
                );
            }
            // Nothing above harmonic 5 and no DC.
            assert!(got[0].abs() < 1e-7 && got[6..].iter().all(|&x| x < 1e-7));
        }
    }

    #[test]
    fn off_levels_stay_off_and_the_macros_act_on_both() {
        let mut d = plain(saw_db(), saw_db());
        d.a_db[2] = OFF_DB;
        d.tilt_db = 6.0;
        d.formant_gain_db = 12.0;
        d.formant = 3.0;
        let (a, _) = d.amplitudes();
        assert_eq!(a[2], 0.0, "off stays off");
        // Each harmonic's level relative to the fundamental: its own level, the tilt and the bump.
        let bump = |k: f64| {
            let x = math::log2(k / 3.0) / FORMANT_WIDTH_OCT;
            12.0 * math::exp(-0.5 * x * x)
        };
        for k in [2usize, 8, 16] {
            let level =
                |k: usize| f64::from(saw_db()[k - 1]) + 6.0 * math::log2(k as f64) + bump(k as f64);
            let want_db = level(k) - level(1);
            let got_db = 20.0 * math::log10(a[k - 1] / a[0]);
            assert!(
                (got_db - want_db).abs() < 0.01,
                "k {k}: {got_db} vs {want_db}"
            );
        }
        // odd_even -100 % removes the even harmonics, +100 % the odd ones above the fundamental.
        d = plain(saw_db(), saw_db());
        d.odd_even = -1.0;
        let (a, _) = d.amplitudes();
        assert!(a.iter().skip(1).step_by(2).all(|&x| x == 0.0) && a[2] > 0.0);
        d.odd_even = 1.0;
        let (a, _) = d.amplitudes();
        assert!(a[0] > 0.0 && a[1] > 0.0 && a.iter().skip(2).step_by(2).all(|&x| x == 0.0));
        d.odd_even = -0.5;
        let (a, _) = d.amplitudes();
        let ratio = (a[1] / a[0]) / (0.5 * math::pow(10.0, f64::from(saw_db()[1]) / 20.0));
        assert!((ratio - 1.0).abs() < 0.01, "{ratio}");
    }

    #[test]
    fn a_silent_spectrum_fades_in() {
        let d = plain([OFF_DB; HARMONICS], saw_db());
        let frames = d.frames();
        assert!(frames.row(0, 0).iter().all(|&x| x == 0.0));
        let peak = |j: usize| frames.row(j, 0).iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!((peak(12) - 1.0).abs() < 1e-6);
        assert!(peak(3) < peak(6) && peak(6) < peak(12));
    }

    /// `seconds` of the `wt` voice at 187.5 Hz (a period of 256 samples) with the frame position moving from `p0`
    /// to `p1` (frames) linearly over the first `sweep` seconds, then held.
    fn sweep(t: &Table, p0: f32, p1: f32, sweep: f32, seconds: f32) -> Vec<f32> {
        const SR: f32 = 48_000.0;
        const N: usize = 32;
        let dt = 187.5 / SR;
        let blocks = (seconds * SR) as usize / N;
        let sweep_blocks = ((sweep * SR) as usize / N).max(1) as f32;
        let at = |b: usize| p0 + (p1 - p0) * (b as f32 / sweep_blocks).min(1.0);
        let mut v = Voice::new(0.0);
        let mut x = Vec::with_capacity(blocks * N);
        let mut out = [0.0f32; N];
        for b in 0..blocks {
            let seg: Segment<'_, N> = Segment {
                table: t,
                limit: alias_limit(SR),
                dt: [dt, dt],
                frame_pos: [at(b), at(b + 1)],
                warp: Warp::Off,
                warp_amount: [0.0, 0.0],
                pm: None,
                pm_gain: [0.0, 0.0],
                feedback: [0.0, 0.0],
            };
            v.render(&seg, &mut out);
            x.extend_from_slice(&out);
        }
        x
    }

    /// RMS per 1,024 samples (4 periods at 187.5 Hz).
    fn window_rms(x: &[f32]) -> Vec<f64> {
        x.as_chunks::<1024>()
            .0
            .iter()
            .map(|c| (c.iter().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>() / 1024.0).sqrt())
            .collect()
    }

    /// The largest sample-to-sample step.
    fn largest_step(x: &[f32]) -> f32 {
        x.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    }

    /// The same description's 13 frames with a plain linear law, `(1 − m)·A_k + m·B_k`: what the equal-power law is
    /// measured against.
    fn linear_table(d: &Description) -> Table {
        let (a, b) = d.amplitudes();
        Table::compiled(compile_fn(FRAMES, Normalise::Shared, &mut |j, s| {
            let m = j as f64 / (FRAMES - 1) as f64;
            for k in 1..=HARMONICS {
                let amp = (1.0 - m) * a[k - 1] + m * b[k - 1];
                if amp != 0.0 {
                    s.set(k, amp, d.phases.turns(k));
                }
            }
        }))
        .unwrap()
    }

    fn saw_to_square() -> Description {
        let mut b = saw_db();
        for (i, l) in b.iter_mut().enumerate() {
            if i % 2 == 1 {
                *l = OFF_DB;
            }
        }
        plain(saw_db(), b)
    }

    /// The level along a one-second morph, RMS per 4 periods against the quieter of the two held ends: the
    /// equal-power law stays within 0.1 dB (the dip is the linear cross-fade between neighbouring frames); the same
    /// spectra with a linear law dip 1 dB on the choir case (3 dB on the two harmonics that swap). And no click: the
    /// largest sample-to-sample step of a one-second morph and of a 10 ms one stays within 1.5 times the held waves'.
    #[test]
    fn a_morph_keeps_its_level_and_never_clicks() {
        let mut soft = choir();
        soft.phases = Phases::Soft;
        for (name, d) in [
            ("choir", choir()),
            ("saw to square", saw_to_square()),
            ("choir, soft phases", soft),
        ] {
            let t = d.table();
            let held = |pos: f32| window_rms(&sweep(&t, pos, pos, 1.0, 0.25))[2];
            let ends = held(0.0).min(held(12.0));
            let slow = sweep(&t, 0.0, 12.0, 1.0, 1.0);
            let level = |rms: &[f64]| {
                rms.iter()
                    .map(|r| 20.0 * math::log10(r / ends))
                    .fold(f64::INFINITY, f64::min)
            };
            let dip = level(&window_rms(&slow));
            let lin = linear_table(&d);
            let lin_ends = window_rms(&sweep(&lin, 0.0, 0.0, 1.0, 0.25))[2]
                .min(window_rms(&sweep(&lin, 12.0, 12.0, 1.0, 0.25))[2]);
            let lin_dip = window_rms(&sweep(&lin, 0.0, 12.0, 1.0, 1.0))
                .iter()
                .map(|r| 20.0 * math::log10(r / lin_ends))
                .fold(f64::INFINITY, f64::min);
            let fast = sweep(&t, 0.0, 12.0, 0.01, 0.1);
            let held_step = largest_step(&sweep(&t, 0.0, 0.0, 1.0, 0.05))
                .max(largest_step(&sweep(&t, 12.0, 12.0, 1.0, 0.05)));
            let (slow_step, fast_step) = (largest_step(&slow), largest_step(&fast));
            eprintln!(
                "{name}: level {dip:+.3} dB (linear law {lin_dip:+.2} dB); largest step {slow_step:.4} slow, \
                 {fast_step:.4} in 10 ms, held {held_step:.4}"
            );
            assert!(dip > -0.1, "{name}: {dip:.3} dB");
            assert!(
                slow_step < held_step * 1.5 && fast_step < held_step * 1.5,
                "{name}"
            );
            if name == "choir" {
                assert!(lin_dip < -0.9, "{lin_dip}");
            }
        }
    }

    /// The power of the description's harmonics along the morph: exactly flat with the equal-power law; a linear
    /// law dips 1.06 dB on the choir case.
    #[test]
    fn the_equal_power_law_is_flat_where_a_linear_one_dips() {
        let d = choir();
        let (a, b) = d.amplitudes();
        let power = |m: f64, law: &dyn Fn(f64, f64, f64) -> f64| -> f64 {
            (0..HARMONICS)
                .map(|k| {
                    let x = law(a[k], b[k], m);
                    x * x
                })
                .sum()
        };
        let lin = |x: f64, y: f64, m: f64| (1.0 - m) * x + m * y;
        let worst = |law: &dyn Fn(f64, f64, f64) -> f64| {
            (0..=100)
                .map(|i| 10.0 * math::log10(power(f64::from(i) / 100.0, law)))
                .fold(f64::INFINITY, f64::min)
        };
        let (worst_lin, worst_eq) = (worst(&lin), worst(&equal_power));
        eprintln!("linear law: {worst_lin:.2} dB, equal power: {worst_eq:.4} dB");
        assert!(worst_eq.abs() < 1e-9);
        assert!(worst_lin < -0.9, "{worst_lin}");
    }

    #[test]
    fn the_tables_are_band_limited_when_played() {
        const SR: f32 = 48_000.0;
        const N: usize = 32;
        let mut flat = plain([0.0; HARMONICS], [0.0; HARMONICS]);
        flat.phases = Phases::Soft;
        let mut worst = f64::NEG_INFINITY;
        for d in [plain(saw_db(), saw_db()), flat] {
            let t = d.table();
            for key in [24.0f32, 48.0, 69.0, 93.0, 105.0, 117.0] {
                let hz = f64::from(440.0 * math::powf(2.0, (key - 69.0) / 12.0));
                let dt = (hz / f64::from(SR)) as f32;
                let seg: Segment<'_, N> = Segment {
                    table: &t,
                    limit: alias_limit(SR),
                    dt: [dt, dt],
                    frame_pos: [6.0, 6.0],
                    warp: Warp::Off,
                    warp_amount: [0.0, 0.0],
                    pm: None,
                    pm_gain: [0.0, 0.0],
                    feedback: [0.0, 0.0],
                };
                let mut v = Voice::new(0.0);
                let mut x = Vec::new();
                let mut out = [0.0; N];
                for _ in 0..(FFT_LEN + 4096) / N {
                    v.render(&seg, &mut out);
                    x.extend_from_slice(&out);
                }
                let a = alias_db(&x, hz, f64::from(SR), &Measure::REPORT_02);
                worst = worst.max(a);
                assert!(a < -90.0, "key {key}: {a:.1} dB");
            }
        }
        eprintln!("worst alias {worst:.1} dB");
        // Every level the table holds exists, to the last.
        assert_eq!(level_len(LEVELS - 1), 1024);
    }

    #[test]
    fn newman_phases_wrap_into_a_turn() {
        assert_eq!(Phases::Sine.turns(7), 0.0);
        assert_eq!(Phases::Soft.turns(1), 0.0);
        for k in 1..=HARMONICS {
            let t = Phases::Soft.turns(k);
            assert!((0.0..1.0).contains(&t), "{k}: {t}");
        }
        assert!((Phases::Soft.turns(2) - 1.0 / 48.0).abs() < 1e-15);
    }
}
