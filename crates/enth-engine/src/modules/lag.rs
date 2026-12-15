//! The `lag` module: a slew (lag) modulator, per voice or global (lane LAG, 2026-12-15; hidden; ADR-0010,
//! `docs/dsp/lag.md`).
//!
//! One type serves both roles, as `lfo` and `mseg` do: a voice-scope lag is a `VoiceModulator` (one follower per voice
//! slot, restarted by each fresh voice), a global-scope one a `GlobalModulator` (one follower, restarted at the render
//! start); `ModuleImpl::new` picks the role from the structural `scope` parameter.
//!
//! Once per 32-frame segment each follower reads this segment's `input` (its modulated value, 0–100 % as 0–1), `rise`
//! and `fall`, and moves its state `y` (f64, 0..1) one step toward the input:
//!
//! | `shape` | rising (`x > y`; falling the same with `fall`) | what the time means |
//! | --- | --- | --- |
//! | `linear` | `y ← min(x, y + Δ)`, `Δ = 32 · 1000 / (rise_ms · fs)` | the time a full-range move (0 → 1) takes |
//! | `exponential` | `y ← x + (y − x) · a`, `a = exp(−32 · 1000 · ln 1000 / (rise_ms · fs))` | the time any step takes to come within 0.1 % (60 dB) |
//!
//! An exponential follower within 10⁻⁶ of its input (−120 dB) snaps to it, so a settled lag holds the input's exact
//! value. The output is the state at the segment's end, `y` (unipolar) or `2y − 1` (bipolar); the engine ramps every
//! destination linearly inside the segment. Nothing here depends on the host's block size: the state changes once
//! per segment, from the segment's parameters and the sample rate only.
//!
//! **Start** (`start`, read at a follower's first segment): `input` sets `y` to the input (nothing moves until the
//! input does); `zero` sets it to an output of 0 (`y = 0` unipolar, `0.5` bipolar) and then takes the first step.
//! Only a fresh voice (and, for a global lag, the render start or a fresh module in a new plan) restarts a follower:
//! a mono or legato retrigger leaves it moving.

use enth_dsp::util::math;
use enth_patch::catalogue::{LAG_LN_1000, LagParam, LagShape, LagStart, Polarity};

use crate::module::{
    GlobalModCx, GlobalModulator, GlobalParams, GlobalStart, MAX_VOICES, PrepareCfg, SEG, VoiceIdx,
    VoiceModCx, VoiceModulator, VoiceParams, VoiceStart, count_subnormals_f64,
};

/// Within this of its input (−120 dB of the full range) an exponential follower snaps to it.
const SNAP: f64 = 1e-6;

/// A linear step that ends within this of its input lands on it: a time that is a whole number of segments arrives
/// at that segment, whatever the rounding of the summed steps.
const LINEAR_SNAP: f64 = 1e-12;

/// A cached exponential coefficient: the time it was computed for (`f32` bits) and `a`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Coef {
    bits: u32,
    a: f64,
}

impl Coef {
    /// No time yet (no valid time has these bits: they are a NaN).
    const NONE: Coef = Coef {
        bits: u32::MAX,
        a: 0.0,
    };

    /// `a` for `ms`, computed only when `ms` changed.
    fn get(&mut self, ms: f32, seg_ms: f64) -> f64 {
        if ms.to_bits() != self.bits {
            self.bits = ms.to_bits();
            self.a = math::exp(-seg_ms * LAG_LN_1000 / f64::from(ms));
        }
        self.a
    }
}

/// One follower: its state and its cached coefficients.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Follower {
    /// The state, 0..1 (the output is `y`, or `2y − 1` bipolar).
    y: f64,
    /// Not yet ticked since it (re)started: the next tick applies `start`.
    fresh: bool,
    rise: Coef,
    fall: Coef,
}

impl Follower {
    const IDLE: Follower = Follower {
        y: 0.0,
        fresh: true,
        rise: Coef::NONE,
        fall: Coef::NONE,
    };

    /// A fresh start: keep the caches (they depend on the times only).
    fn restart(&mut self) {
        self.y = 0.0;
        self.fresh = true;
    }

    /// One segment toward `x` (0..1) and the output. `settings` holds what the module reads once per segment.
    fn tick(&mut self, x: f64, rise_ms: f32, fall_ms: f32, s: Settings) -> f32 {
        let x = x.clamp(0.0, 1.0);
        if self.fresh {
            self.fresh = false;
            match s.start {
                LagStart::Input => {
                    self.y = x;
                    return s.output(self.y);
                }
                LagStart::Zero => self.y = if s.bipolar { 0.5 } else { 0.0 },
            }
        }
        let y = self.y;
        self.y = if x > y {
            match s.shape {
                LagShape::Linear => up_to(y + s.seg_ms / f64::from(rise_ms), x),
                LagShape::Exponential => approach(y, x, self.rise.get(rise_ms, s.seg_ms)),
            }
        } else if x < y {
            match s.shape {
                LagShape::Linear => down_to(y - s.seg_ms / f64::from(fall_ms), x),
                LagShape::Exponential => approach(y, x, self.fall.get(fall_ms, s.seg_ms)),
            }
        } else {
            y
        };
        s.output(self.y)
    }
}

/// The end of a linear step up to `x`: `x` once `next` reaches it (or comes within [`LINEAR_SNAP`] of it).
fn up_to(next: f64, x: f64) -> f64 {
    if next >= x - LINEAR_SNAP { x } else { next }
}

/// The end of a linear step down to `x`, as [`up_to`].
fn down_to(next: f64, x: f64) -> f64 {
    if next <= x + LINEAR_SNAP { x } else { next }
}

/// One exponential step from `y` toward `x` with coefficient `a`, snapped to `x` within [`SNAP`].
fn approach(y: f64, x: f64, a: f64) -> f64 {
    let next = x + (y - x) * a;
    if (next - x).abs() < SNAP { x } else { next }
}

/// What a tick reads once per segment for every follower.
#[derive(Clone, Copy, Debug)]
struct Settings {
    shape: LagShape,
    start: LagStart,
    bipolar: bool,
    /// One segment in ms at this sample rate.
    seg_ms: f64,
}

impl Settings {
    fn new(shape: f32, start: f32, polarity: f32, seg_ms: f64) -> Self {
        Self {
            shape: LagShape::from_value(shape).unwrap_or(LagShape::Linear),
            start: LagStart::from_value(start).unwrap_or(LagStart::Input),
            bipolar: Polarity::from_value(polarity) == Some(Polarity::Bipolar),
            seg_ms,
        }
    }

    fn output(self, y: f64) -> f32 {
        if self.bipolar {
            (2.0 * y - 1.0) as f32
        } else {
            y as f32
        }
    }
}

/// The lag.
#[derive(Clone, Debug)]
pub struct Lag {
    /// One segment in ms at the prepared sample rate.
    seg_ms: f64,
    /// One per voice slot (voice scope).
    voices: [Follower; MAX_VOICES],
    /// The one global follower (global scope).
    global: Follower,
}

impl Lag {
    /// Prepare a lag.
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            seg_ms: SEG as f64 * 1000.0 / f64::from(cfg.sample_rate),
            voices: [Follower::IDLE; MAX_VOICES],
            global: Follower::IDLE,
        }
    }

    fn voice_settings(&self, p: VoiceParams<'_>) -> Settings {
        Settings::new(
            p.base(LagParam::Shape),
            p.base(LagParam::Start),
            p.base(LagParam::Polarity),
            self.seg_ms,
        )
    }
}

impl VoiceModulator for Lag {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        self.voices[start.voice].restart();
    }

    fn tick(&mut self, cx: &mut VoiceModCx<'_>) {
        let p = cx.params;
        let s = self.voice_settings(p);
        for &v in cx.voices {
            let x = f64::from(p.cur(LagParam::Input, v)) / 100.0;
            cx.out[v] =
                self.voices[v].tick(x, p.cur(LagParam::Rise, v), p.cur(LagParam::Fall, v), s);
        }
    }

    fn voice_finished(&self, _v: VoiceIdx) -> bool {
        false
    }

    fn copy_state_from(&mut self, other: &Self) {
        self.voices = other.voices;
        self.global = other.global;
    }

    fn subnormals(&self) -> usize {
        let ys: [f64; MAX_VOICES] = core::array::from_fn(|v| self.voices[v].y);
        count_subnormals_f64(&ys) + usize::from(self.global.y.is_subnormal())
    }
}

impl GlobalModulator for Lag {
    fn reset(&mut self, _start: &GlobalStart<'_>) {
        self.global.restart();
    }

    fn tick(&mut self, cx: &mut GlobalModCx<'_>) -> f32 {
        let p: GlobalParams<'_> = cx.params;
        let s = Settings::new(
            p.base(LagParam::Shape),
            p.base(LagParam::Start),
            p.base(LagParam::Polarity),
            self.seg_ms,
        );
        let x = f64::from(p.cur(LagParam::Input)) / 100.0;
        self.global
            .tick(x, p.cur(LagParam::Rise), p.cur(LagParam::Fall), s)
    }

    fn copy_state_from(&mut self, other: &Self) {
        self.voices = other.voices;
        self.global = other.global;
    }

    fn subnormals(&self) -> usize {
        VoiceModulator::subnormals(self)
    }
}

#[cfg(test)]
mod tests;
