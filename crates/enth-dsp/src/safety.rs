//! The master safety stage (lane SAF, 2026-12-14): a zero-latency stereo peak limiter with a soft knee and a hard
//! clamp at the ceiling, for ears and speakers. `docs/dsp/safety.md` is the design and its measurements.
//!
//! # The signal path, per frame
//!
//! 1. **Sanitise.** A non-finite sample (NaN, ±∞) becomes `0.0` and is counted ([`SafetyReading::non_finite`]).
//! 2. **Detect.** `p = max(|L|, |R|)`: one detector for both channels, so the gain is linked and the stereo image is
//!    kept. Magnitudes above [`DETECT_MAX`] are read as `DETECT_MAX`, which keeps every gain a normal `f32`.
//! 3. **Envelope** `e`: instant attack (`e = p` whenever `p ≥ e`, so the current sample is always covered), then a
//!    hold of `hold` ms, re-armed by every peak within [`HOLD_REARM_DB`] of `e` (a steady low note keeps it held,
//!    so the gain does not ripple between its peaks), then an exponential fall at a constant rate in dB.
//! 4. **Gain.** Below the knee start `K = ceiling − knee` the envelope is reset to exactly 0 and the frame passes
//!    untouched: **the stage is the identity, bit for bit, while every sample stays at or below `K`**. Above it
//!    the gain is `curve(e) / e`, where `curve` is the soft knee: with `w = C − K` and `u = (e − K) / w`,
//!    `curve = K + w·(u − u²/4)` for `u < 2` and `C` beyond, so it leaves `K` with slope 1 and meets the ceiling
//!    `C` with slope 0 (C1 at both ends). `curve(e)/e` falls as `e` rises, so `|x·g| ≤ curve(e) ≤ C` for every
//!    `|x| ≤ e`. On the first sample of a transient `e = |x|`, so the output there is exactly the soft clip
//!    `sign(x)·curve(|x|)`: the "soft clip at the ceiling" and the limiter are one curve.
//! 5. **Clamp.** The product is clamped to `±C`, which only rounding (or a sample beyond `DETECT_MAX`) can reach.
//!    So **no output sample is ever above the ceiling**.
//!
//! **Release** is the time a 20 dB reduction takes to recover completely (to the identity) once the hold is over:
//! the envelope falls `20 + knee` dB in `release` ms (it must fall from 20 dB over `C` to `K`).
//!
//! Zero latency (no look-ahead, so no delay line); deterministic (`+ − × ÷`, comparisons, and `libm` only when a
//! parameter changes); no heap memory; no recursion below `K` (the envelope is exactly 0 there, so nothing decays
//! into subnormals). Written from the design in Signalsmith's "Designing a straightforward limiter" (2022, the
//! required gain and an exponential release) and the soft-knee idea of Giannoulis et al. (JAES 2012); no code was
//! ported. Signalsmith's look-ahead smoothing (`basics/limiter.h`) is not used: it delays the audio, and enth's
//! effects have zero latency (ADR-0006).

use crate::util::math;

/// The largest detector value, linear (+600 dB): a louder sample is clamped by step 5 instead.
pub const DETECT_MAX: f32 = 1e30;

/// A peak within this many dB of the envelope re-arms the hold.
pub const HOLD_REARM_DB: f32 = 1.0;

/// Settings in real units (the catalogue's `safety` parameters, `enth-patch`'s `SafetyParam`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafetyParams {
    /// The ceiling, dBFS: no output sample is above it.
    pub ceiling_db: f32,
    /// The knee width, dB: the stage starts to act `knee` below the ceiling (0 = a hard limiter).
    pub knee_db: f32,
    /// How long the envelope holds a peak before it falls, ms.
    pub hold_ms: f32,
    /// How long a 20 dB reduction takes to recover completely after the hold, ms.
    pub release_ms: f32,
}

impl SafetyParams {
    /// The catalogue defaults: −1 dBFS ceiling, 3 dB knee, 20 ms hold, 200 ms release.
    pub const DEFAULT: Self = Self {
        ceiling_db: -1.0,
        knee_db: 3.0,
        hold_ms: 20.0,
        release_ms: 200.0,
    };
}

/// What the stage did since it was created or reset (cumulative; a plan swap carries it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafetyReading {
    /// The smallest gain applied, linear (1 = never acted).
    pub min_gain: f32,
    /// Frames during which the gain was below 1.
    pub reduced_frames: u64,
    /// Non-finite input samples replaced by 0 (each channel counts).
    pub non_finite: u64,
}

impl SafetyReading {
    /// A stage that has not acted.
    pub const NONE: Self = Self {
        min_gain: 1.0,
        reduced_frames: 0,
        non_finite: 0,
    };

    /// The deepest gain reduction, dB (0 = none, positive = turned down).
    #[must_use]
    pub fn max_reduction_db(&self) -> f32 {
        if self.min_gain >= 1.0 {
            0.0
        } else {
            -math::gain_to_db(self.min_gain)
        }
    }

    /// Two stages' readings as one: the deepest reduction and the longest time.
    #[must_use]
    pub fn merge(self, other: Self) -> Self {
        Self {
            min_gain: self.min_gain.min(other.min_gain),
            reduced_frames: self.reduced_frames.max(other.reduced_frames),
            non_finite: self.non_finite + other.non_finite,
        }
    }
}

/// The safety stage. [`Safety::new`] prepares it for a sample rate; [`Safety::process_in_place`] runs it.
#[derive(Clone, Debug)]
pub struct Safety {
    sample_rate: f32,
    params: SafetyParams,
    /// The ceiling `C`, linear.
    ceiling: f32,
    /// The knee start `K = C − knee`, linear.
    knee_lo: f32,
    /// `w = C − K`, linear (0 for a hard knee).
    knee_w: f32,
    /// `1 / w` (unused when `w` is 0).
    inv_w: f32,
    hold_frames: u32,
    /// The envelope's factor per frame while it falls.
    decay: f32,
    /// `10^(−HOLD_REARM_DB/20)`.
    rearm: f32,
    // State.
    env: f32,
    hold: u32,
    // Meters.
    reading: SafetyReading,
}

impl Safety {
    /// A stage at `sample_rate` Hz with `params`, at rest.
    #[must_use]
    pub fn new(sample_rate: f32, params: &SafetyParams) -> Self {
        let mut s = Self {
            sample_rate,
            params: *params,
            ceiling: 1.0,
            knee_lo: 1.0,
            knee_w: 0.0,
            inv_w: 0.0,
            hold_frames: 0,
            decay: 0.0,
            rearm: math::db_to_gain(-HOLD_REARM_DB),
            env: 0.0,
            hold: 0,
            reading: SafetyReading::NONE,
        };
        s.derive();
        s
    }

    /// Change the settings (cheap when nothing changed; a few `libm` calls when something did). The state carries:
    /// a lower ceiling acts from the next frame on.
    pub fn set_params(&mut self, params: &SafetyParams) {
        if *params != self.params {
            self.params = *params;
            self.derive();
        }
    }

    /// The settings in use.
    #[must_use]
    pub fn params(&self) -> &SafetyParams {
        &self.params
    }

    fn derive(&mut self) {
        let p = self.params;
        let knee = p.knee_db.max(0.0);
        self.ceiling = math::db_to_gain(p.ceiling_db);
        self.knee_lo = if knee > 0.0 {
            math::db_to_gain(p.ceiling_db - knee).min(self.ceiling)
        } else {
            self.ceiling
        };
        self.knee_w = self.ceiling - self.knee_lo;
        self.inv_w = if self.knee_w > 0.0 {
            1.0 / self.knee_w
        } else {
            0.0
        };
        let sr = f64::from(self.sample_rate);
        self.hold_frames = (f64::from(p.hold_ms.max(0.0)) * sr / 1000.0).round() as u32;
        // Fall (20 + knee) dB in `release` ms: a factor 10^(−(20 + knee)/20) over that many frames.
        let frames = (f64::from(p.release_ms) * sr / 1000.0).max(1.0);
        let db_per_frame = (20.0 + f64::from(knee)) / frames;
        self.decay = math::exp(-db_per_frame * core::f64::consts::LN_10 / 20.0) as f32;
    }

    /// Back to rest: the envelope, the hold and the meters cleared; the settings kept.
    pub fn reset(&mut self) {
        self.env = 0.0;
        self.hold = 0;
        self.reading = SafetyReading::NONE;
    }

    /// `true` at rest (the envelope exactly 0): a frame of zeros then gives zeros and changes nothing.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.env == 0.0
    }

    /// What the stage has done since it was created or reset.
    #[must_use]
    pub fn reading(&self) -> SafetyReading {
        self.reading
    }

    /// The gain this stage applies at envelope `e` (`e > K`): `curve(e) / e`.
    #[inline]
    fn gain(&self, e: f32) -> f32 {
        let out = if self.knee_w > 0.0 {
            let u = (e - self.knee_lo) * self.inv_w;
            if u < 2.0 {
                self.knee_lo + self.knee_w * (u - 0.25 * u * u)
            } else {
                self.ceiling
            }
        } else {
            self.ceiling
        };
        out / e
    }

    /// Process a stereo block in place (equal lengths; the shorter one sets the count). Never allocates.
    pub fn process_in_place(&mut self, left: &mut [f32], right: &mut [f32]) {
        let c = self.ceiling;
        let k = self.knee_lo;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let mut la = l.abs();
            let mut ra = r.abs();
            // `!(x <= MAX)` is true for NaN and ±∞.
            if !(la <= f32::MAX) {
                *l = 0.0;
                la = 0.0;
                self.reading.non_finite += 1;
            }
            if !(ra <= f32::MAX) {
                *r = 0.0;
                ra = 0.0;
                self.reading.non_finite += 1;
            }
            let p = la.max(ra);
            if self.env == 0.0 && p <= k {
                continue; // At rest and below the knee: the identity.
            }
            let p = p.min(DETECT_MAX);
            if self.hold > 0 {
                self.hold -= 1;
            } else {
                self.env *= self.decay;
            }
            if p >= self.env {
                self.env = p;
                self.hold = self.hold_frames;
            } else if p >= self.env * self.rearm {
                self.hold = self.hold_frames;
            }
            if self.env <= k {
                self.env = 0.0;
                self.hold = 0;
                continue;
            }
            let g = self.gain(self.env);
            *l = (*l * g).clamp(-c, c);
            *r = (*r * g).clamp(-c, c);
            self.reading.reduced_frames += 1;
            if g < self.reading.min_gain {
                self.reading.min_gain = g;
            }
        }
    }

    /// Subnormal values in the state (always 0: the envelope is 0 or above the knee start).
    #[must_use]
    pub fn count_subnormals(&self) -> usize {
        usize::from(self.env.is_subnormal()) + usize::from(self.reading.min_gain.is_subnormal())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn sine(freq: f32, amp: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| amp * math::sinf(2.0 * core::f32::consts::PI * freq * i as f32 / SR))
            .collect()
    }

    fn run(s: &mut Safety, x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let mut l = x.to_vec();
        let mut r = x.to_vec();
        for (cl, cr) in l.chunks_mut(32).zip(r.chunks_mut(32)) {
            s.process_in_place(cl, cr);
        }
        (l, r)
    }

    fn peak(x: &[f32]) -> f32 {
        x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    }

    #[test]
    fn below_the_knee_it_is_the_identity_bit_for_bit() {
        let mut s = Safety::new(SR, &SafetyParams::DEFAULT);
        let k = math::db_to_gain(-4.0);
        let x = sine(997.0, k, 48_000);
        let (l, r) = run(&mut s, &x);
        assert!(l.iter().zip(&x).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert!(r.iter().zip(&x).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert!(s.is_idle());
        assert_eq!(s.reading(), SafetyReading::NONE);
        // −0.0 and subnormals pass untouched too.
        let mut l = [-0.0, 1e-40, -1e-40, 0.5];
        let mut r = [0.0, -0.0, 3e-39, -0.5];
        let (l0, r0) = (l, r);
        s.process_in_place(&mut l, &mut r);
        assert_eq!(l.map(f32::to_bits), l0.map(f32::to_bits));
        assert_eq!(r.map(f32::to_bits), r0.map(f32::to_bits));
    }

    #[test]
    fn no_sample_is_above_the_ceiling() {
        for ceiling_db in [-12.0, -1.0, 0.0] {
            for knee_db in [0.0, 3.0, 12.0] {
                let p = SafetyParams {
                    ceiling_db,
                    knee_db,
                    ..SafetyParams::DEFAULT
                };
                let c = math::db_to_gain(ceiling_db);
                let mut s = Safety::new(SR, &p);
                for amp in [0.5, 1.0, 10.0, 1e4, 1e20, f32::MAX] {
                    let (l, r) = run(&mut s, &sine(55.0, amp, 4_800));
                    assert!(
                        peak(&l) <= c && peak(&r) <= c,
                        "{ceiling_db} {knee_db} {amp}"
                    );
                }
            }
        }
    }

    #[test]
    fn non_finite_samples_become_zero_and_are_counted() {
        let mut s = Safety::new(SR, &SafetyParams::DEFAULT);
        let mut l = [f32::NAN, 0.1, f32::INFINITY, f32::NEG_INFINITY];
        let mut r = [0.2, f32::NAN, 0.0, 0.3];
        s.process_in_place(&mut l, &mut r);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        assert_eq!(l, [0.0, 0.1, 0.0, 0.0]);
        assert_eq!(r, [0.2, 0.0, 0.0, 0.3]);
        assert_eq!(s.reading().non_finite, 4);
    }

    #[test]
    fn the_first_sample_of_a_transient_is_the_soft_clip() {
        let mut s = Safety::new(SR, &SafetyParams::DEFAULT);
        let c = math::db_to_gain(-1.0);
        let k = math::db_to_gain(-4.0);
        let w = c - k;
        for x in [k + 0.1 * w, k + w, k + 1.9 * w, 2.0, 100.0] {
            s.reset();
            let (mut l, mut r) = ([x], [-x]);
            s.process_in_place(&mut l, &mut r);
            let u = (x - k) / w;
            let want = if u < 2.0 {
                k + w * (u - 0.25 * u * u)
            } else {
                c
            };
            assert!(
                (l[0] - want).abs() <= 4.0 * f32::EPSILON,
                "{x}: {} {want}",
                l[0]
            );
            assert_eq!(r[0], -l[0], "linked and symmetric");
        }
    }

    #[test]
    fn a_20_db_overshoot_recovers_within_hold_plus_release() {
        let p = SafetyParams::DEFAULT;
        let mut s = Safety::new(SR, &p);
        let c = math::db_to_gain(p.ceiling_db);
        // 100 ms at 20 dB over the ceiling (a DC step: the peak is exact), then -20 dBFS.
        let mut x = vec![c * 10.0; 4_800];
        x.extend(std::iter::repeat_n(0.1, 24_000));
        let (l, _) = run(&mut s, &x);
        let gains: Vec<f32> = l.iter().zip(&x).map(|(y, x)| y / x).collect();
        assert!(
            (gains[4_799] - 0.1).abs() < 1e-6,
            "20 dB of reduction: {}",
            gains[4_799]
        );
        let hold = (p.hold_ms * SR / 1000.0) as usize;
        let release = (p.release_ms * SR / 1000.0) as usize;
        let back = gains.iter().rposition(|g| *g != 1.0).expect("it acted") + 1 - 4_800;
        assert!(back <= hold + release + 2, "recovered after {back} frames");
        assert!(
            back + 480 >= hold + release,
            "not much sooner either: {back}"
        );
        assert!(
            l[4_800 + back..]
                .iter()
                .all(|y| y.to_bits() == 0.1f32.to_bits())
        );
    }

    #[test]
    fn the_release_is_smooth() {
        // The largest per-frame gain change in the release is the constant fall rate, about 0.0024 dB at 48 kHz.
        let p = SafetyParams::DEFAULT;
        let mut s = Safety::new(SR, &p);
        let mut x = vec![10.0f32; 2_400];
        x.extend(std::iter::repeat_n(0.1, 24_000));
        let (l, _) = run(&mut s, &x);
        let gains: Vec<f32> = l[2_400..].iter().map(|y| y / 0.1).collect();
        let step_db = gains
            .windows(2)
            .map(|w| (math::gain_to_db(w[1]) - math::gain_to_db(w[0])).abs())
            .fold(0.0f32, f32::max);
        let rate = (20.0 + p.knee_db) / (p.release_ms * SR / 1000.0);
        assert!(step_db <= rate * 1.01, "{step_db} dB per frame");
        assert!(
            gains.windows(2).all(|w| w[1] >= w[0] - 1e-7),
            "the gain only rises"
        );
    }

    #[test]
    fn the_hold_keeps_a_steady_bass_note_from_rippling() {
        // A 40 Hz sine 6 dB over the ceiling: once settled, the gain is constant (no modulation between peaks).
        let mut s = Safety::new(SR, &SafetyParams::DEFAULT);
        let x = sine(40.0, 2.0 * math::db_to_gain(-1.0), 48_000);
        let (l, _) = run(&mut s, &x);
        let gains: Vec<f32> = l[24_000..]
            .iter()
            .zip(&x[24_000..])
            .filter(|(_, x)| x.abs() > 0.1)
            .map(|(y, x)| y / x)
            .collect();
        let (lo, hi) = gains
            .iter()
            .fold((f32::MAX, 0.0f32), |(lo, hi), g| (lo.min(*g), hi.max(*g)));
        assert!(
            math::gain_to_db(hi / lo) < 0.01,
            "ripple {} dB",
            math::gain_to_db(hi / lo)
        );
    }

    #[test]
    fn the_gain_is_linked() {
        let mut s = Safety::new(SR, &SafetyParams::DEFAULT);
        let loud = sine(220.0, 4.0, 4_800);
        let quiet: Vec<f32> = loud.iter().map(|v| 0.25 * v).collect();
        let (mut l, mut r) = (loud.clone(), quiet.clone());
        s.process_in_place(&mut l, &mut r);
        for i in 0..4_800 {
            if loud[i].abs() > 1e-3 {
                let (gl, gr) = (l[i] / loud[i], r[i] / quiet[i]);
                assert!(
                    (gl - gr).abs() <= 1e-6 * gl.abs().max(1e-3),
                    "{i}: {gl} {gr}"
                );
            }
        }
    }

    #[test]
    fn at_rest_a_silent_block_changes_nothing() {
        let mut s = Safety::new(SR, &SafetyParams::DEFAULT);
        run(&mut s, &sine(100.0, 3.0, 960));
        run(&mut s, &vec![0.0; 48_000]);
        assert!(s.is_idle());
        let before = s.clone();
        let (l, r) = run(&mut s, &[0.0; 64]);
        assert!(l.iter().chain(&r).all(|x| x.to_bits() == 0));
        assert_eq!(s.env.to_bits(), before.env.to_bits());
        assert_eq!(s.hold, before.hold);
        assert_eq!(s.reading(), before.reading());
        assert_eq!(s.count_subnormals(), 0);
    }

    #[test]
    fn the_reading_says_how_deep_and_how_long() {
        let mut s = Safety::new(SR, &SafetyParams::DEFAULT);
        let c = math::db_to_gain(-1.0);
        let mut x = vec![c * 10.0; 4_800];
        x.extend(std::iter::repeat_n(0.0, 48_000));
        run(&mut s, &x);
        let r = s.reading();
        assert!(
            (r.max_reduction_db() - 20.0).abs() < 0.01,
            "{}",
            r.max_reduction_db()
        );
        // 4,800 frames over, then the hold and the release on silence.
        let p = SafetyParams::DEFAULT;
        let tail = ((p.hold_ms + p.release_ms) * SR / 1000.0) as u64;
        assert!(r.reduced_frames >= 4_800 + tail - 480 && r.reduced_frames <= 4_800 + tail + 2);
    }
}
