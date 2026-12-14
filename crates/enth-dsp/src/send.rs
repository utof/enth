//! The pieces of lane WID's ducked, pre-delayed returns (`docs/dsp/send.md`): a stereo pre-delay for the wet path and a
//! ducker keyed from the dry signal. The time effects themselves are the existing cores
//! ([`crate::reverb::Reverb::process_send`], [`crate::delay::Delay::process_send`]), which take the pre-delayed signal
//! as their input, the dry signal as their dry path and the ducker's gains on their wet output.
//!
//! ```text
//! dry ──┬─────────────────────────────────────────────── dry path (never delayed) ──┐
//!       ├─ PreDelay (0 … 500 ms) ─▶ reverb or delay network ─▶ wet × g ────────────┴─▶ out
//!       └─ Ducker: peak of |dry| ─▶ level re threshold ─▶ g (dB, attack / release) ─┘
//! ```
//!
//! **No look-ahead.** The wet path is late by the pre-delay and by the effect itself, so a ducker that reacts within a
//! few milliseconds of the dry onset already holds the wet down when its first energy arrives: zero added latency.
//!
//! Determinism: integer read positions, `+ − × ÷`, one pinned-`libm` `exp2` per 32-frame block for the gain. No
//! allocation after [`PreDelay::new`].

use crate::compressor::one_pole_gain;
use crate::util::flush::flush;
use crate::util::math;

/// The longest pre-delay the ring holds, in milliseconds. The catalogue's free pre-delay reaches 250 ms; a synced
/// one is clamped here (a sixteenth note below 30 BPM).
pub const MAX_PRE_DELAY_MS: f64 = 500.0;

/// A change of the pre-delay crossfades its read position over this long (seconds), like the delay core's time.
pub const PRE_FADE_S: f64 = 0.020;

/// The ducker's detector: an instant-attack peak follower that falls back with this time constant (ms). Long enough
/// not to ripple on a 30 Hz bass, short enough that the duck starts to let go within a few tens of milliseconds of
/// the dry signal stopping; the user's release then sets how fast the return blooms.
pub const DETECTOR_RELEASE_MS: f32 = 50.0;

/// The deepest duck, in dB.
pub const MAX_DUCK_DB: f32 = 48.0;

/// Input beyond this magnitude (+120 dBFS) is clamped; NaN becomes 0.
const INPUT_LIMIT: f32 = 1.0e6;

/// The gain smoother snaps to its target, and to exactly 0 dB (a gain of exactly 1), within this distance: a step of
/// 1e-4 dB is a change of 1.2e-5 in the gain, 100 dB under the signal.
const SETTLED_DB: f32 = 1.0e-4;

/// NaN becomes 0 and anything beyond ±[`INPUT_LIMIT`] is clamped.
#[inline(always)]
#[must_use]
pub fn sanitize(x: f32) -> f32 {
    if x.abs() <= INPUT_LIMIT {
        x
    } else if x.is_nan() {
        0.0
    } else {
        x.clamp(-INPUT_LIMIT, INPUT_LIMIT)
    }
}

/// A pre-delay of `ms` milliseconds in whole samples, `round(ms·sr/1000)` in `f64`, clamped into `0..=max` (NaN is 0).
#[must_use]
pub fn pre_delay_for_ms(ms: f32, sample_rate: f32, max: usize) -> usize {
    let d = (f64::from(ms) * f64::from(sample_rate) / 1000.0).round();
    if d.is_nan() || d <= 0.0 {
        0
    } else if d >= max as f64 {
        max
    } else {
        d as usize
    }
}

/// Everything but the ring: a `Copy` record, so a state copy cannot forget a field.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PreState {
    /// The next frame to write.
    w: usize,
    /// The delay being heard (the outgoing one during a fade).
    delay: usize,
    /// The incoming delay (meaningful while `fading`).
    fade_to: usize,
    fade_pos: u32,
    fading: bool,
    /// Consecutive frames written as exact zeros.
    zero_run: usize,
}

impl PreState {
    const FRESH: Self = Self {
        w: 0,
        delay: 0,
        fade_to: 0,
        fade_pos: 0,
        fading: false,
        zero_run: usize::MAX,
    };
}

/// A stereo delay line with a whole-sample delay of 0 … [`MAX_PRE_DELAY_MS`] and a crossfade on every change of it.
/// A delay of 0 passes its input through bit for bit (NaN and infinity too: the effect it feeds sanitises).
#[derive(Clone, Debug)]
pub struct PreDelay {
    sample_rate: f32,
    /// Frames per ring: the longest delay plus one.
    len: usize,
    fade_len: u32,
    /// `2·len` samples, left and right interleaved.
    ring: Box<[f32]>,
    s: PreState,
}

impl PreDelay {
    /// A pre-delay for `sample_rate`: allocates `2·(round(500 ms·sr) + 1)` samples (192 KB at 48 kHz). Clear.
    #[must_use]
    pub fn new(sample_rate: f32) -> Self {
        let max = (MAX_PRE_DELAY_MS * 0.001 * f64::from(sample_rate)).round() as usize;
        let len = max + 1;
        let mut ring = vec![0.0f32; 2 * len].into_boxed_slice();
        // Touch every page here, on the thread that compiles the plan (see the delay core's `new`).
        for page in ring.chunks_mut(1_024) {
            page[0] = core::hint::black_box(0.0);
        }
        Self {
            sample_rate,
            len,
            fade_len: ((PRE_FADE_S * f64::from(sample_rate)).round() as u32).max(2),
            ring,
            s: PreState::FRESH,
        }
    }

    /// The longest delay in samples.
    #[must_use]
    pub fn max_delay(&self) -> usize {
        self.len - 1
    }

    /// The sample rate it was built for.
    #[must_use]
    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// The delay being heard, in samples (the outgoing one during a fade).
    #[must_use]
    pub fn current_delay(&self) -> usize {
        self.s.delay
    }

    /// The bytes the ring holds.
    #[must_use]
    pub fn allocated_bytes(&self) -> usize {
        self.ring.len() * core::mem::size_of::<f32>()
    }

    /// Every slot of the ring holds an exact zero, so the line outputs zeros until it is fed something.
    #[must_use]
    pub fn is_clear(&self) -> bool {
        self.s.zero_run >= self.len
    }

    /// Nothing still to come out: every frame the current delay (and a fade's target) will read before the next
    /// write is an exact zero. Older frames may still hold sound, which only a longer delay could reach.
    #[must_use]
    pub fn is_drained(&self) -> bool {
        let reach = if self.s.fading {
            self.s.delay.max(self.s.fade_to)
        } else {
            self.s.delay
        };
        self.s.zero_run >= reach
    }

    /// Empty the ring (skipped when it already is) and stop any fade; the delay is kept.
    pub fn clear(&mut self) {
        if !self.is_clear() {
            self.ring.fill(0.0);
        }
        let delay = if self.s.fading {
            self.s.fade_to
        } else {
            self.s.delay
        };
        self.s = PreState {
            delay,
            fade_to: delay,
            ..PreState::FRESH
        };
    }

    /// Delay one block: `input` (left, right) in, `out` (left, right) written, the delay moving to `target` samples
    /// (clamped to [`max_delay`](Self::max_delay)). A clear line with silent input does nothing at all; a clear line
    /// takes a new delay at once (there is nothing to fade), a running one crossfades its read position over 20 ms
    /// (`w = s²(3 − 2s)`), one fade at a time, each to the latest target.
    pub fn process<const N: usize>(
        &mut self,
        target: usize,
        input: (&[f32; N], &[f32; N]),
        out: (&mut [f32; N], &mut [f32; N]),
    ) {
        let target = target.min(self.len - 1);
        let (in_l, in_r) = input;
        let (out_l, out_r) = out;
        if self.is_clear() {
            if in_l.iter().all(|x| *x == 0.0) && in_r.iter().all(|x| *x == 0.0) {
                out_l.fill(0.0);
                out_r.fill(0.0);
                return;
            }
            self.s.delay = target;
            self.s.fade_to = target;
            self.s.fading = false;
            self.s.fade_pos = 0;
        }
        let n = self.len;
        let mut s = self.s;
        if !s.fading && target != s.delay {
            s.fading = true;
            s.fade_to = target;
            s.fade_pos = 0;
        }
        let fade_len = self.fade_len;
        let ring = &mut self.ring[..];
        let mut w = s.w;
        let mut nz = 0u32;
        for i in 0..N {
            // Neither sanitised nor flushed: a delay of 0 passes its input through bit for bit, NaN included (the
            // line is not recursive, so nothing tiny grows into subnormal arithmetic; the effect behind it sanitises
            // what it is fed).
            let (xl, xr) = (in_l[i], in_r[i]);
            nz |= xl.to_bits() | xr.to_bits();
            ring[w * 2] = xl;
            ring[w * 2 + 1] = xr;
            let a = read_pos(w, s.delay, n) * 2;
            let (mut yl, mut yr) = (ring[a], ring[a + 1]);
            if s.fading {
                let b = read_pos(w, s.fade_to, n) * 2;
                let x = (s.fade_pos + 1) as f32 / fade_len as f32;
                let wb = x * x * (3.0 - 2.0 * x);
                let wa = 1.0 - wb;
                yl = wa * yl + wb * ring[b];
                yr = wa * yr + wb * ring[b + 1];
                s.fade_pos += 1;
                if s.fade_pos >= fade_len {
                    s.delay = s.fade_to;
                    s.fading = false;
                }
            }
            out_l[i] = yl;
            out_r[i] = yr;
            w += 1;
            if w == n {
                w = 0;
            }
        }
        s.w = w;
        s.zero_run = if nz == 0 {
            s.zero_run.saturating_add(N)
        } else {
            0
        };
        self.s = s;
    }

    /// Copy all state from `other` (a crossfading plan swap). `false`, changing nothing, for another sample rate.
    pub fn copy_state_from(&mut self, other: &Self) -> bool {
        if self.len != other.len || self.fade_len != other.fade_len {
            return false;
        }
        if other.is_clear() {
            if !self.is_clear() {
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
        if self.len != other.len || self.fade_len != other.fade_len {
            return false;
        }
        core::mem::swap(&mut self.ring, &mut other.ring);
        self.s = other.s;
        true
    }

    /// Subnormal values in the ring (test support).
    #[must_use]
    pub fn count_subnormals(&self) -> usize {
        self.ring.iter().filter(|x| x.is_subnormal()).count()
    }
}

/// The frame `d` behind the newest one, `w` (`0 ≤ d < n`; 0 is the sample just written).
#[inline(always)]
fn read_pos(w: usize, d: usize, n: usize) -> usize {
    if d <= w { w - d } else { w + n - d }
}

/// The ducker's settings for one block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuckParams {
    /// How far the wet path goes down while the dry signal is at or above the threshold, dB (0 = no ducking).
    pub depth_db: f32,
    /// The dry level, in dBFS, at which the full depth applies; below it the duck fades out in proportion to the
    /// level (half the depth 6 dB under it, a tenth 20 dB under it).
    pub threshold_db: f32,
    /// How fast the wet path goes down when the dry signal rises: the 63 % time of the gain in dB, ms.
    pub attack_ms: f32,
    /// How fast it comes back when the dry signal falls: the 63 % time, ms.
    pub release_ms: f32,
}

impl DuckParams {
    /// No ducking.
    pub const OFF: Self = Self {
        depth_db: 0.0,
        threshold_db: -30.0,
        attack_ms: 5.0,
        release_ms: 300.0,
    };
}

/// The ducker's state: a `Copy` record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ducker {
    sample_rate: f32,
    /// The detector's peak follower (linear amplitude).
    env: f32,
    /// The smoothed gain, dB (≤ 0).
    gain_db: f32,
    /// The linear gain at the end of the last block (the next block ramps from it).
    gain: f32,
    /// The one-pole gains for the detector, the attack and the release (cached per setting).
    k_detector: f32,
    k_attack: f32,
    k_release: f32,
    attack_ms: f32,
    release_ms: f32,
}

impl Ducker {
    /// A ducker at rest (gain exactly 1).
    #[must_use]
    pub fn new(sample_rate: f32) -> Self {
        let off = DuckParams::OFF;
        Self {
            sample_rate,
            env: 0.0,
            gain_db: 0.0,
            gain: 1.0,
            k_detector: one_pole_gain(DETECTOR_RELEASE_MS, sample_rate),
            k_attack: one_pole_gain(off.attack_ms, sample_rate),
            k_release: one_pole_gain(off.release_ms, sample_rate),
            attack_ms: off.attack_ms,
            release_ms: off.release_ms,
        }
    }

    /// Back to rest: no level detected, gain exactly 1.
    pub fn reset(&mut self) {
        self.env = 0.0;
        self.gain_db = 0.0;
        self.gain = 1.0;
    }

    /// At rest: silent dry input leaves the gain at exactly 1 and changes nothing.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.env == 0.0 && self.gain_db == 0.0 && self.gain == 1.0
    }

    /// The gain at the end of the last block (linear).
    #[must_use]
    pub fn gain(&self) -> f32 {
        self.gain
    }

    /// The gain reduction at the end of the last block, dB (≤ 0).
    #[must_use]
    pub fn gain_db(&self) -> f32 {
        self.gain_db
    }

    /// Follow one block of the dry signal and write the wet path's gain per sample into `gains`: the gain at the
    /// block's end ramps linearly from the last block's, so a block whose gain stays at 1 writes exactly 1.
    pub fn process<const N: usize>(
        &mut self,
        p: &DuckParams,
        dry: (&[f32; N], &[f32; N]),
        gains: &mut [f32; N],
    ) {
        let depth = if p.depth_db.is_nan() {
            0.0
        } else {
            p.depth_db.clamp(0.0, MAX_DUCK_DB)
        };
        let threshold = math::db_to_gain(if p.threshold_db.is_nan() {
            -30.0
        } else {
            p.threshold_db.clamp(-120.0, 24.0)
        });
        if p.attack_ms.to_bits() != self.attack_ms.to_bits() {
            self.attack_ms = p.attack_ms;
            self.k_attack = one_pole_gain(p.attack_ms, self.sample_rate);
        }
        if p.release_ms.to_bits() != self.release_ms.to_bits() {
            self.release_ms = p.release_ms;
            self.k_release = one_pole_gain(p.release_ms, self.sample_rate);
        }
        let inv_threshold = 1.0 / threshold;
        let (mut env, mut g_db) = (self.env, self.gain_db);
        let (dl, dr) = dry;
        for i in 0..N {
            let peak = sanitize(dl[i]).abs().max(sanitize(dr[i]).abs());
            env = if peak > env {
                peak
            } else {
                env + self.k_detector * (peak - env)
            };
            env = flush(env);
            let target = if depth == 0.0 {
                0.0
            } else {
                -depth * (env * inv_threshold).min(1.0)
            };
            let k = if target < g_db {
                self.k_attack
            } else {
                self.k_release
            };
            g_db += k * (target - g_db);
            if (g_db - target).abs() < SETTLED_DB {
                g_db = target;
            }
            if g_db.abs() < SETTLED_DB {
                g_db = 0.0;
            }
        }
        self.env = env;
        self.gain_db = g_db;
        let g0 = self.gain;
        let g1 = if g_db == 0.0 {
            1.0
        } else {
            math::exp2(f64::from(g_db) * math::DB_TO_LOG2) as f32
        };
        if g0 == g1 {
            gains.fill(g1);
        } else {
            let d = g1 - g0;
            for (i, g) in gains.iter_mut().enumerate() {
                *g = g0 + d * ((i + 1) as f32 / N as f32);
            }
        }
        self.gain = g1;
    }
}

#[cfg(test)]
mod tests;
