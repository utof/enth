//! The `partials` module (lane SNP, 2026-12-15; a hidden kind): a bank of 16 real sine partials per voice, each with
//! its own ratio to the note, level and decay time. The parameters and their meanings are
//! `enth-patch/src/catalogue/partials.rs`; `docs/dsp/partials.md` has the measurements.
//!
//! - **Complex rotators.** Each partial is a unit phasor `z = cos φ + i·sin φ` turned by `w = e^{iω}` once per
//!   sample (four multiplies and two adds); its output is `im z`, a sine. The 16 partials of a voice run side by
//!   side in fixed-size arrays (one loop over the partials per sample, which the compiler may run in SIMD lanes:
//!   lane-wise IEEE operations give the same bits), and the 16 outputs are summed in one fixed order. After every
//!   segment `z` is pulled back to `|z| = 1` by one Newton step, `z·(1.5 − ½|z|²)`, so the level never drifts.
//! - **Pitch.** `w` comes from the segment's mean pitch (`(pitch_prev + pitch_cur)/2`, plus `semi` and `fine`) and is
//!   recomputed (`sinf`, `cosf`, pinned `libm`) only when that pitch or the bank changes; bends, glide and vibrato
//!   move it once per segment (32 samples), the phase staying continuous.
//! - **Levels and decays.** Per segment each partial's gain goes linearly from its value at the segment's start to
//!   `amp · env · fade` at its end: `amp` from the level (the bank scaled to `Σ amp² = 1`), `env` multiplied by the
//!   partial's per-segment fall `e^{−ln 1000 · SEG / (T60 · fs)}` (one multiply; the `exp` is taken when the bank
//!   changes), `fade` the alias guard, 1 below 0.40 of the sample rate falling linearly to 0 at 0.45. An envelope
//!   below −400 dB is flushed to 0, so nothing goes subnormal.
//! - **The bank** (effective ratios after `stretch` and `detune`, amplitudes, falls) is computed from the base values
//!   when any of them changes, off the per-sample path, in `f64` with pinned `libm`, and rounded to `f32` once.
//! - **Phases** per note: `free` from the render seed, `seeded` from `seed`, `reset` every partial at `phase`.
//! - **Audio routes out.** As `spectrum`: the output before the `level` ramp is copied into `pre_level`.
//!
//! No FMA (Rust never contracts `a * b + c`), no allocation after `new`, no platform maths: the same bits on `x86_64`,
//! `AArch64` and wasm32. Sources: none ported; the rotator recurrence and its renormalisation are textbook (the lane's
//! research notes, `_local/research/2026-12-14-18-additive-spectral-and-wavetable.md`, local, measure it).

#![allow(
    clippy::manual_midpoint,
    reason = "0.5·(a + b) in f32 is the kernel's rounding; f32::midpoint widens to f64 and its code differs by target"
)]

use enth_dsp::util::math::{cosf, exp, exp2, log2, midi_to_hz, sinf};
use enth_dsp::util::rng::{Rng, derive};
use enth_patch::catalogue::{
    PARTIALS, PARTIALS_HOLD_MS, PARTIALS_OFF_DB, PartialField, PartialsParam, PhaseMode,
    partial_param,
};

use crate::module::{
    Block, MAX_VOICES, PrepareCfg, RAMP, SEG, VoiceCx, VoiceProcessor, VoiceStart,
};
use crate::seed::seeded_voice_seed;

const N: usize = PARTIALS;

/// A partial sounds at its full level up to this fraction of the sample rate …
pub const FADE_LO: f32 = 0.40;
/// … and is silent from this one on.
pub const FADE_HI: f32 = 0.45;

/// `ln 1000`: an amplitude fall of 60 dB.
const LN_1000: f64 = 6.907_755_278_982_137;

/// An envelope below this (−400 dB) is silent: flushed to 0.
const ENV_FLOOR: f32 = 1e-20;

/// The random stream `detune` draws from (`derive(seed, DETUNE_STREAM)`).
const DETUNE_STREAM: u64 = 0x5041_5254_4941_4c53; // "PARTIALS"

/// The number of base values the bank depends on: 16 ratios, levels and decays, then stretch, tilt, detune, seed.
const KEY_LEN: usize = 3 * N + 4;

/// The bank as the base values describe it, shared by every voice.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bank {
    /// The bits of the values it was computed from (all zero before the first segment: no value has them all).
    key: [u32; KEY_LEN],
    /// Each partial's frequency over the note's, after `stretch` and `detune`.
    ratio: [f32; N],
    /// Each partial's amplitude at the note's start (`Σ amp² = 1`; 0 when off).
    amp: [f32; N],
    /// Each partial's envelope factor per segment (1 holds).
    fall: [f32; N],
    /// Bumped on every recompute, so a voice knows its `w` is stale.
    generation: u32,
}

impl Bank {
    const fn empty() -> Self {
        Self {
            key: [0; KEY_LEN],
            ratio: [0.0; N],
            amp: [0.0; N],
            fall: [1.0; N],
            generation: 0,
        }
    }
}

/// The inputs of a [`Bank`], in key order.
fn inputs(base: impl Fn(PartialsParam) -> f32) -> [f32; KEY_LEN] {
    let mut v = [0.0; KEY_LEN];
    for (f, field) in PartialField::ALL.into_iter().enumerate() {
        for k in 1..=N {
            v[f * N + k - 1] = base(partial_param(field, k).expect("k <= PARTIALS"));
        }
    }
    v[3 * N] = base(PartialsParam::Stretch);
    v[3 * N + 1] = base(PartialsParam::DecayTilt);
    v[3 * N + 2] = base(PartialsParam::Detune);
    v[3 * N + 3] = base(PartialsParam::Seed);
    v
}

/// The bank for `inputs` at `sample_rate` (see the module docs), in `f64`, rounded once.
fn bank(inputs: &[f32; KEY_LEN], sample_rate: f32, generation: u32) -> Bank {
    let (ratios, rest) = inputs.split_at(N);
    let (levels, rest) = rest.split_at(N);
    let (decays, globals) = rest.split_at(N);
    let stretch = f64::from(globals[0]) / 1200.0;
    let tilt = f64::from(globals[1]) / 100.0;
    let detune = f64::from(globals[2]);
    let mut rng = Rng::new(derive(u64::from(globals[3] as u32), DETUNE_STREAM));
    let mut ratio = [0.0; N];
    let mut amp64 = [0.0f64; N];
    let mut fall = [1.0; N];
    let mut power = 0.0f64;
    for k in 0..N {
        // The draw is taken for every partial, so partial k's detune does not depend on the others.
        let cents = detune * f64::from(rng.bipolar_f32());
        let r = exp2(log2(f64::from(ratios[k])) * (1.0 + stretch) + cents / 1200.0);
        ratio[k] = r as f32;
        if levels[k] > PARTIALS_OFF_DB {
            amp64[k] = exp(f64::from(levels[k]) * (core::f64::consts::LN_10 / 20.0));
            power += amp64[k] * amp64[k];
        }
        if decays[k] < PARTIALS_HOLD_MS {
            let t60_s = f64::from(decays[k]) * 0.001 * exp2(-tilt * log2(r));
            fall[k] = exp(-LN_1000 * SEG as f64 / (t60_s * f64::from(sample_rate))) as f32;
        }
    }
    let scale = if power > 0.0 { 1.0 / power.sqrt() } else { 0.0 };
    Bank {
        key: inputs.map(f32::to_bits),
        ratio,
        amp: amp64.map(|a| (a * scale) as f32),
        fall,
        generation,
    }
}

/// One voice's partials.
#[derive(Clone, Copy, Debug)]
struct VoiceState {
    /// The rotators, `re + i·im`, at the next sample.
    re: [f32; N],
    im: [f32; N],
    /// The per-sample rotation `e^{iω}` for the pitch and bank it was computed for.
    wr: [f32; N],
    wi: [f32; N],
    /// The alias fade for that pitch.
    fade: [f32; N],
    /// The decay envelope at the end of the last segment (1 at the note's start).
    env: [f32; N],
    /// The gain at the end of the last segment.
    gain: [f32; N],
    /// What `w` was computed for: the pitch's bits and the bank's generation (`None`: not yet).
    w_for: Option<(u32, u32)>,
    /// The voice has rendered no segment since it started: its gain starts at the bank's level, unramped.
    fresh: bool,
}

impl VoiceState {
    const fn silent() -> Self {
        Self {
            re: [1.0; N],
            im: [0.0; N],
            wr: [1.0; N],
            wi: [0.0; N],
            fade: [0.0; N],
            env: [1.0; N],
            gain: [0.0; N],
            w_for: None,
            fresh: true,
        }
    }

    fn has_subnormal(&self) -> bool {
        let sub = |a: &[f32; N]| a.iter().any(|x| x.is_subnormal());
        sub(&self.re) || sub(&self.im) || sub(&self.env) || sub(&self.gain)
    }
}

/// The partial bank.
#[derive(Clone, Debug)]
pub struct Partials {
    sample_rate: f32,
    bank: Bank,
    voice: Vec<VoiceState>,
}

impl Partials {
    /// Prepare a `partials` generator. The bank is computed on the first segment (nothing here is structural).
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            sample_rate: cfg.sample_rate,
            bank: Bank::empty(),
            voice: vec![VoiceState::silent(); MAX_VOICES],
        }
    }

    /// Each partial's frequency over the note's, after `stretch` and `detune`, for these values (for tests and the
    /// CLI's descriptions; the engine computes the same numbers on its first segment).
    #[must_use]
    pub fn ratios(values: &[f32]) -> [f32; N] {
        let value = |p: PartialsParam| values.get(p.index()).copied().unwrap_or(p.spec().default);
        bank(&inputs(value), 48_000.0, 0).ratio
    }
}

/// Sum 16 values in one fixed order: four lanes of four, then the lanes pairwise.
#[inline(always)]
fn sum(y: &[f32; N]) -> f32 {
    let a: [f32; 4] = core::array::from_fn(|j| (y[j] + y[j + 4]) + (y[j + 8] + y[j + 12]));
    (a[0] + a[1]) + (a[2] + a[3])
}

/// `out[i] *= g0 + (g1 − g0)·RAMP[i]`, skipped when the gain is exactly 1 throughout.
#[inline(always)]
fn apply_gain(out: &mut Block, g0: f32, g1: f32) {
    if g0 == 1.0 && g1 == 1.0 {
        return;
    }
    let step = g1 - g0;
    for (o, r) in out.iter_mut().zip(RAMP) {
        *o *= g0 + step * r;
    }
}

/// One segment of one voice: the rotators run, the gains ramp from `g0` to `g1`, the 16 outputs are summed.
#[inline(always)]
fn render(s: &mut VoiceState, g0: &[f32; N], g1: &[f32; N], out: &mut Block) {
    let (mut re, mut im) = (s.re, s.im);
    let (wr, wi) = (s.wr, s.wi);
    let dg: [f32; N] = core::array::from_fn(|k| g1[k] - g0[k]);
    for (o, &r) in out.iter_mut().zip(&RAMP) {
        let mut y = [0.0; N];
        for k in 0..N {
            y[k] = (g0[k] + dg[k] * r) * im[k];
            let (a, b) = (re[k], im[k]);
            re[k] = a * wr[k] - b * wi[k];
            im[k] = a * wi[k] + b * wr[k];
        }
        *o = sum(&y);
    }
    // One Newton step towards |z| = 1.
    for k in 0..N {
        let g = 1.5 - 0.5 * (re[k] * re[k] + im[k] * im[k]);
        re[k] *= g;
        im[k] *= g;
    }
    s.re = re;
    s.im = im;
}

impl VoiceProcessor for Partials {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        let p = &start.params;
        let mut s = VoiceState::silent();
        let turns = |rng: &mut Rng| -> [f32; N] { core::array::from_fn(|_| rng.unit_f32()) };
        let phases = match PhaseMode::from_value(p.base(PartialsParam::PhaseMode)) {
            Some(PhaseMode::Seeded) => {
                let seed = p.base(PartialsParam::Seed) as u32;
                turns(&mut Rng::new(seeded_voice_seed(
                    seed,
                    start.module_key,
                    start.note_index,
                )))
            }
            Some(PhaseMode::Reset) => {
                let t = p.base(PartialsParam::Phase) / 360.0;
                [if t >= 1.0 { t - 1.0 } else { t }; N]
            }
            Some(PhaseMode::Free) | None => turns(&mut Rng::new(start.seed)),
        };
        for (k, t) in phases.into_iter().enumerate() {
            if t != 0.0 {
                let a = core::f32::consts::TAU * t;
                s.re[k] = cosf(a);
                s.im[k] = sinf(a);
            }
        }
        self.voice[start.voice] = s;
    }

    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        let now = inputs(|q| p.base(q));
        if now.map(f32::to_bits) != self.bank.key {
            self.bank = bank(&now, self.sample_rate, self.bank.generation.wrapping_add(1));
        }
        let bank = &self.bank;
        let fs = f64::from(self.sample_rate);
        for &v in cx.voices {
            let pitch1 = cx.notes.pitch_cur[v]
                + p.cur(PartialsParam::Semi, v)
                + p.cur(PartialsParam::Fine, v) * 0.01;
            let pitch0 = cx.notes.pitch_prev[v]
                + p.prev(PartialsParam::Semi, v)
                + p.prev(PartialsParam::Fine, v) * 0.01;
            let pitch = 0.5 * (pitch0 + pitch1);
            let s = &mut self.voice[v];
            let w_for = Some((pitch.to_bits(), bank.generation));
            if s.w_for != w_for {
                let f0 = f64::from(midi_to_hz(pitch));
                for k in 0..N {
                    let rel = f0 * f64::from(bank.ratio[k]) / fs;
                    let omega = (core::f64::consts::TAU * rel) as f32;
                    s.wr[k] = cosf(omega);
                    s.wi[k] = sinf(omega);
                    s.fade[k] = ((f64::from(FADE_HI) - rel) / f64::from(FADE_HI - FADE_LO))
                        .clamp(0.0, 1.0) as f32;
                }
                s.w_for = w_for;
            }
            let g1: [f32; N] = core::array::from_fn(|k| {
                let env = s.env[k] * bank.fall[k];
                s.env[k] = if env < ENV_FLOOR { 0.0 } else { env };
                bank.amp[k] * s.env[k] * s.fade[k]
            });
            let g0 = if s.fresh {
                s.fresh = false;
                core::array::from_fn(|k| bank.amp[k] * s.fade[k])
            } else {
                s.gain
            };
            let out = &mut cx.io[v];
            render(s, &g0, &g1, out);
            s.gain = g1;
            // An audio route leaves this module (lane RTE): what travels is the output before the level ramp.
            if let Some(pre) = cx.pre_level.as_deref_mut() {
                pre[v] = *out;
            }
            apply_gain(
                out,
                p.prev(PartialsParam::Level, v) * 0.01,
                p.cur(PartialsParam::Level, v) * 0.01,
            );
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        // The phases, envelopes and gains carry over, and the bank they were computed with.
        self.voice.copy_from_slice(&other.voice);
        if self.sample_rate.to_bits() == other.sample_rate.to_bits() {
            self.bank = other.bank;
        }
    }

    fn subnormals(&self) -> usize {
        self.voice.iter().filter(|v| v.has_subnormal()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enth_patch::ModuleKind;

    fn values() -> Vec<f32> {
        ModuleKind::Partials.defaults()
    }

    fn set(values: &mut [f32], field: PartialField, list: &[f32]) {
        for (k, &x) in list.iter().enumerate() {
            values[partial_param(field, k + 1).unwrap().index()] = x;
        }
    }

    #[test]
    fn the_default_bank_is_a_held_saw_at_unit_power() {
        let b = bank(&inputs(|p| values()[p.index()]), 48_000.0, 1);
        for k in 0..N {
            assert_eq!(b.ratio[k], (k + 1) as f32, "{k}");
            assert_eq!(b.fall[k], 1.0, "{k}");
        }
        let power: f64 = b.amp.iter().map(|&a| f64::from(a) * f64::from(a)).sum();
        assert!((power - 1.0).abs() < 1e-6, "{power}");
        assert!(b.amp.windows(2).all(|w| w[0] > w[1]));
    }

    #[test]
    fn stretch_tilt_and_detune_do_what_they_say() {
        let mut v = values();
        set(&mut v, PartialField::Ratio, &[1.0, 2.0, 4.0]);
        set(&mut v, PartialField::Decay, &[1000.0, 1000.0, 1000.0]);
        v[PartialsParam::Stretch.index()] = 10.0;
        v[PartialsParam::DecayTilt.index()] = 100.0;
        let b = bank(&inputs(|p| v[p.index()]), 48_000.0, 1);
        // +10 ct per octave: 2 is 10 ct up, 4 is 20 ct up; 1 stays.
        assert_eq!(b.ratio[0], 1.0);
        let cents = |r: f32, want: f64| 1200.0 * libm::log2(f64::from(r) / want);
        assert!((cents(b.ratio[1], 2.0) - 10.0).abs() < 1e-4);
        assert!((cents(b.ratio[2], 4.0) - 20.0).abs() < 1e-4);
        // Constant Q: the octave falls in half the time, so its per-segment factor is the square of the root's.
        let t60 =
            |f: f32| -LN_1000 * SEG as f64 / (enth_dsp::util::math::log(f64::from(f)) * 48_000.0);
        assert!((t60(b.fall[0]) - 1.0).abs() < 1e-5);
        assert!((t60(b.fall[1]) * f64::from(b.ratio[1]) - 1.0).abs() < 1e-5);
        // Detune: each partial within ±detune, from the seed, independent of the others' values.
        v[PartialsParam::Stretch.index()] = 0.0;
        v[PartialsParam::Detune.index()] = 20.0;
        let d = bank(&inputs(|p| v[p.index()]), 48_000.0, 1);
        let moved: Vec<f64> = (0..3)
            .map(|k| cents(d.ratio[k], [1.0, 2.0, 4.0][k]))
            .collect();
        assert!(
            moved.iter().all(|c| c.abs() <= 20.0 && c.abs() > 0.0),
            "{moved:?}"
        );
        v[PartialsParam::Seed.index()] = 1.0;
        let e = bank(&inputs(|p| v[p.index()]), 48_000.0, 1);
        assert_ne!(e.ratio[0].to_bits(), d.ratio[0].to_bits());
    }

    #[test]
    fn off_partials_are_silent_and_an_empty_bank_is_too() {
        let mut v = values();
        set(&mut v, PartialField::Level, &[0.0, -60.0, -6.0]);
        for k in 4..=N {
            v[partial_param(PartialField::Level, k).unwrap().index()] = -60.0;
        }
        let b = bank(&inputs(|p| v[p.index()]), 48_000.0, 1);
        assert_eq!(b.amp[1], 0.0);
        assert!(b.amp[3..].iter().all(|&a| a == 0.0));
        let r = f64::from(b.amp[2]) / f64::from(b.amp[0]);
        assert!((20.0 * libm::log10(r) + 6.0).abs() < 1e-5);
        set(&mut v, PartialField::Level, &[-60.0; N]);
        let silent = bank(&inputs(|p| v[p.index()]), 48_000.0, 1);
        assert!(silent.amp.iter().all(|&a| a == 0.0));
    }

    #[test]
    fn the_sum_is_in_a_fixed_order() {
        let y: [f32; N] = core::array::from_fn(|k| 1.0 / (k + 1) as f32);
        let want = ((y[0] + y[4]) + (y[8] + y[12]) + ((y[1] + y[5]) + (y[9] + y[13])))
            + (((y[2] + y[6]) + (y[10] + y[14])) + ((y[3] + y[7]) + (y[11] + y[15])));
        assert_eq!(sum(&y).to_bits(), want.to_bits());
    }
}
