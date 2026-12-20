//! The `harmonics` module (lane MRF, 2026-12-20; a hidden kind): a morph between two editable harmonic spectra, A and
//! B, played as 12 real sine partials per voice, each harmonic with its own small detune and decay. The parameters
//! and their meanings are `enth-patch/src/catalogue/harmonics.rs`; `docs/dsp/harmonics.md` has the design.
//!
//! The kernel is `partials`' (`super::partials`, lane SNP), at 12 harmonic partials:
//!
//! - **Complex rotators.** Each harmonic is a unit phasor `z = cos φ + i·sin φ` turned by `w = e^{iω}` once per
//!   sample; its output is `im z`. The 12 run side by side in fixed-size arrays and are summed in one fixed order;
//!   after every segment `z` is pulled back to `|z| = 1` by one Newton step, `z·(1.5 − ½|z|²)`.
//! - **Pitch.** `w` comes from the segment's mean pitch (`(pitch_prev + pitch_cur)/2`, plus `semi` and `fine`) times
//!   the harmonic's ratio `k · 2^(t_k/1200)`, recomputed (`sinf`, `cosf`, pinned `libm`) only when that pitch or the
//!   bank changes.
//! - **The morph.** Each spectrum is scaled to unit power on its own (`Σ A_k² = Σ B_k² = 1`), and harmonic `k` plays
//!   `√((1 − m)·A_k² + m·B_k²)` at the voice's `morph` `m` (its value at the segment's end, smoothed and modulated),
//!   so the power is `(1 − m) + m = 1` at every position. One `f64` square root per harmonic, taken only when the
//!   voice's morph or the bank changes. A morph moves amplitudes only: the phases run on through it.
//! - **Levels and decays.** Per segment each harmonic's gain goes linearly from its value at the segment's start to
//!   `amp · env · fade` at its end: `amp` from the morph, `env` multiplied by the harmonic's per-segment fall
//!   `e^{−ln 1000 · SEG / (T60 · fs)}` (one multiply), `fade` the alias guard (1 below 0.40 of the sample rate,
//!   falling linearly to 0 at 0.45). An envelope below −400 dB is flushed to 0, so nothing goes subnormal.
//! - **The bank** (ratios, the squared amplitudes of A and B, falls) is computed from the 48 per-harmonic values when
//!   any of them changes, off the per-sample path, in `f64` with pinned `libm`.
//! - **Phases** per note: `free` from the render seed, `seeded` from `seed`, `reset` every harmonic at `phase`.
//! - **Audio routes out.** As `partials`: the output before the `level` ramp is copied into `pre_level`.
//!
//! No FMA (Rust never contracts `a * b + c`), no allocation after `new`, no platform maths: the same bits on
//! `x86_64`, `AArch64` and wasm32. Sources: none ported; the kernel is lane SNP's (textbook recurrences), the morph law
//! lane SPC's (`spectrum`).

#![allow(
    clippy::manual_midpoint,
    reason = "0.5·(a + b) in f32 is the kernel's rounding; f32::midpoint widens to f64 and its code differs by target"
)]

use enth_dsp::util::math::{cosf, exp, exp2, midi_to_hz, sinf};
use enth_dsp::util::rng::Rng;
use enth_patch::catalogue::{
    HARMONICS, HARMONICS_HOLD_MS, HARMONICS_OFF_DB, HarmonicField, HarmonicsParam, PhaseMode,
    harmonic_param,
};

use super::partials::{FADE_HI, FADE_LO};
use crate::module::{
    Block, MAX_VOICES, PrepareCfg, RAMP, SEG, VoiceCx, VoiceProcessor, VoiceStart,
};
use crate::seed::seeded_voice_seed;

const N: usize = HARMONICS;

/// `ln 1000`: an amplitude fall of 60 dB.
const LN_1000: f64 = 6.907_755_278_982_137;

/// An envelope below this (−400 dB) is silent: flushed to 0.
const ENV_FLOOR: f32 = 1e-20;

/// The number of base values the bank depends on: the 12 A levels, B levels, detunes and decays.
const KEY_LEN: usize = 4 * N;

/// The bank as the base values describe it, shared by every voice.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bank {
    /// The bits of the values it was computed from (all zero before the first segment: no value has them all).
    key: [u32; KEY_LEN],
    /// Each harmonic's frequency over the note's, `k · 2^(t_k/1200)`.
    ratio: [f32; N],
    /// Each harmonic's squared amplitude in spectrum A, scaled so that they sum to 1 (all 0 when A is silent).
    a2: [f64; N],
    /// The same for spectrum B.
    b2: [f64; N],
    /// Each harmonic's envelope factor per segment (1 holds).
    fall: [f32; N],
    /// Bumped on every recompute, so a voice knows its `w` and its amplitudes are stale.
    generation: u32,
}

impl Bank {
    const fn empty() -> Self {
        Self {
            key: [0; KEY_LEN],
            ratio: [0.0; N],
            a2: [0.0; N],
            b2: [0.0; N],
            fall: [1.0; N],
            generation: 0,
        }
    }
}

/// The inputs of a [`Bank`], in key order (A, B, detunes, decays; harmonic 1 first).
fn inputs(base: impl Fn(HarmonicsParam) -> f32) -> [f32; KEY_LEN] {
    let mut v = [0.0; KEY_LEN];
    for (f, field) in HarmonicField::ALL.into_iter().enumerate() {
        for k in 1..=N {
            v[f * N + k - 1] = base(harmonic_param(field, k).expect("k <= HARMONICS"));
        }
    }
    v
}

/// The squared amplitudes of one spectrum's levels (dB, off at the bottom), scaled to sum to 1 (all 0 when every
/// harmonic is off).
fn powers(levels: &[f32]) -> [f64; N] {
    let mut p = [0.0f64; N];
    let mut total = 0.0f64;
    for (k, &db) in levels.iter().enumerate().take(N) {
        if db > HARMONICS_OFF_DB {
            // 10^(dB/10): the power of a level in dB.
            p[k] = exp(f64::from(db) * (core::f64::consts::LN_10 / 10.0));
            total += p[k];
        }
    }
    if total > 0.0 {
        for x in &mut p {
            *x /= total;
        }
    }
    p
}

/// The bank for `inputs` at `sample_rate` (see the module docs), in `f64`.
fn bank(inputs: &[f32; KEY_LEN], sample_rate: f32, generation: u32) -> Bank {
    let (a, rest) = inputs.split_at(N);
    let (b, rest) = rest.split_at(N);
    let (detunes, decays) = rest.split_at(N);
    let mut ratio = [0.0; N];
    let mut fall = [1.0; N];
    for k in 0..N {
        let r = (k + 1) as f64 * exp2(f64::from(detunes[k]) / 1200.0);
        ratio[k] = r as f32;
        if decays[k] < HARMONICS_HOLD_MS {
            let t60_s = f64::from(decays[k]) * 0.001;
            fall[k] = exp(-LN_1000 * SEG as f64 / (t60_s * f64::from(sample_rate))) as f32;
        }
    }
    Bank {
        key: inputs.map(f32::to_bits),
        ratio,
        a2: powers(a),
        b2: powers(b),
        fall,
        generation,
    }
}

/// Harmonic `k`'s amplitude at morph `m` (0 … 1): `√((1 − m)·A_k² + m·B_k²)`, in `f64`, rounded once.
#[inline]
fn morphed(bank: &Bank, m: f32) -> [f32; N] {
    let m = f64::from(m);
    core::array::from_fn(|k| ((1.0 - m) * bank.a2[k] + m * bank.b2[k]).sqrt() as f32)
}

/// One voice's harmonics.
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
    /// The morphed amplitudes for the morph and bank they were computed for.
    amp: [f32; N],
    /// The decay envelope at the end of the last segment (1 at the note's start).
    env: [f32; N],
    /// The gain at the end of the last segment.
    gain: [f32; N],
    /// What `w` was computed for: the pitch's bits and the bank's generation (`None`: not yet).
    w_for: Option<(u32, u32)>,
    /// What `amp` was computed for: the morph's bits and the bank's generation (`None`: not yet).
    amp_for: Option<(u32, u32)>,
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
            amp: [0.0; N],
            env: [1.0; N],
            gain: [0.0; N],
            w_for: None,
            amp_for: None,
            fresh: true,
        }
    }

    fn has_subnormal(&self) -> bool {
        let sub = |a: &[f32; N]| a.iter().any(|x| x.is_subnormal());
        sub(&self.re) || sub(&self.im) || sub(&self.env) || sub(&self.gain) || sub(&self.amp)
    }
}

/// The harmonic morph.
#[derive(Clone, Debug)]
pub struct Harmonics {
    sample_rate: f32,
    bank: Bank,
    voice: Vec<VoiceState>,
}

impl Harmonics {
    /// Prepare a `harmonics` generator. The bank is computed on the first segment (nothing here is structural).
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            sample_rate: cfg.sample_rate,
            bank: Bank::empty(),
            voice: vec![VoiceState::silent(); MAX_VOICES],
        }
    }

    /// Each harmonic's frequency over the note's, after its detune, for these values (for tests and the CLI's
    /// descriptions; the engine computes the same numbers on its first segment).
    #[must_use]
    pub fn ratios(values: &[f32]) -> [f32; N] {
        bank(&inputs(value_of(values)), 48_000.0, 0).ratio
    }

    /// Each harmonic's amplitude at `morph` (percent, clamped to 0 … 100) before its decay and the alias guard, for
    /// these values: the numbers the engine plays at the note's start (`Σ amp²` is 1 unless both spectra are off).
    #[must_use]
    pub fn amplitudes(values: &[f32], morph: f32) -> [f32; N] {
        let b = bank(&inputs(value_of(values)), 48_000.0, 0);
        morphed(&b, (morph * 0.01).clamp(0.0, 1.0))
    }
}

/// A value of `values` by parameter, its default when missing.
fn value_of(values: &[f32]) -> impl Fn(HarmonicsParam) -> f32 + '_ {
    move |p: HarmonicsParam| values.get(p.index()).copied().unwrap_or(p.spec().default)
}

/// Sum 12 values in one fixed order: four lanes of three, then the lanes pairwise.
#[inline(always)]
fn sum(y: &[f32; N]) -> f32 {
    let a: [f32; 4] = core::array::from_fn(|j| (y[j] + y[j + 4]) + y[j + 8]);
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

/// One segment of one voice: the rotators run, the gains ramp from `g0` to `g1`, the 12 outputs are summed.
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

impl VoiceProcessor for Harmonics {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        let p = &start.params;
        let mut s = VoiceState::silent();
        let turns = |rng: &mut Rng| -> [f32; N] { core::array::from_fn(|_| rng.unit_f32()) };
        let phases = match PhaseMode::from_value(p.base(HarmonicsParam::PhaseMode)) {
            Some(PhaseMode::Seeded) => {
                let seed = p.base(HarmonicsParam::Seed) as u32;
                turns(&mut Rng::new(seeded_voice_seed(
                    seed,
                    start.module_key,
                    start.note_index,
                )))
            }
            Some(PhaseMode::Reset) => {
                let t = p.base(HarmonicsParam::Phase) / 360.0;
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
                + p.cur(HarmonicsParam::Semi, v)
                + p.cur(HarmonicsParam::Fine, v) * 0.01;
            let pitch0 = cx.notes.pitch_prev[v]
                + p.prev(HarmonicsParam::Semi, v)
                + p.prev(HarmonicsParam::Fine, v) * 0.01;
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
            // The morph at the segment's end (smoothed, then modulated), as a fraction.
            let m = (p.cur(HarmonicsParam::Morph, v) * 0.01).clamp(0.0, 1.0);
            let amp_for = Some((m.to_bits(), bank.generation));
            if s.amp_for != amp_for {
                s.amp = morphed(bank, m);
                s.amp_for = amp_for;
            }
            let g1: [f32; N] = core::array::from_fn(|k| {
                let env = s.env[k] * bank.fall[k];
                s.env[k] = if env < ENV_FLOOR { 0.0 } else { env };
                s.amp[k] * s.env[k] * s.fade[k]
            });
            let g0 = if s.fresh {
                s.fresh = false;
                core::array::from_fn(|k| s.amp[k] * s.fade[k])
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
                p.prev(HarmonicsParam::Level, v) * 0.01,
                p.cur(HarmonicsParam::Level, v) * 0.01,
            );
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        // The phases, envelopes, amplitudes and gains carry over, and the bank they were computed with.
        self.voice.copy_from_slice(&other.voice);
        if self.sample_rate.to_bits() == other.sample_rate.to_bits() {
            self.bank = other.bank;
        } else {
            // Another rate: this bank starts again at generation 1, which the other's may share, so the voices'
            // rotations (and, to be plain, their amplitudes) are marked stale rather than matched by generation.
            for s in &mut self.voice {
                s.w_for = None;
                s.amp_for = None;
            }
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
        ModuleKind::Harmonics.defaults()
    }

    fn set(values: &mut [f32], field: HarmonicField, list: &[f32]) {
        for (k, &x) in list.iter().enumerate() {
            values[harmonic_param(field, k + 1).unwrap().index()] = x;
        }
    }

    fn bank_of(v: &[f32]) -> Bank {
        bank(&inputs(|p| v[p.index()]), 48_000.0, 1)
    }

    fn power(a: &[f32; N]) -> f64 {
        a.iter().map(|&x| f64::from(x) * f64::from(x)).sum()
    }

    #[test]
    fn the_defaults_are_a_held_saw_and_square_at_unit_power() {
        let b = bank_of(&values());
        for k in 0..N {
            assert_eq!(b.ratio[k], (k + 1) as f32, "{k}");
            assert_eq!(b.fall[k], 1.0, "{k}");
        }
        assert!((b.a2.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        assert!((b.b2.iter().sum::<f64>() - 1.0).abs() < 1e-12);
        // B is a square: the even harmonics are off, the odd ones keep A's balance.
        for k in (1..N).step_by(2) {
            assert_eq!(b.b2[k], 0.0, "harmonic {}", k + 1);
        }
        let a = morphed(&b, 0.0);
        assert!(a.windows(2).all(|w| w[0] > w[1]), "{a:?}");
        // Harmonic 3 against the fundamental: −9.5 dB in both spectra.
        for amps in [a, morphed(&b, 1.0)] {
            let db = 20.0 * libm::log10(f64::from(amps[2]) / f64::from(amps[0]));
            assert!((db + 9.5).abs() < 1e-4, "{db}");
        }
    }

    /// The equal-power law: the power is 1 at every morph, and a harmonic handed to another crosses at −3 dB each.
    #[test]
    fn the_morph_keeps_the_power_and_crosses_at_minus_3_db() {
        let mut v = values();
        // The choir case: H1, H2 at 0 / −6 dB; H3 0 dB → off while H4 off → 0 dB.
        set(&mut v, HarmonicField::A, &[0.0, -6.0, 0.0, -60.0]);
        set(&mut v, HarmonicField::B, &[0.0, -6.0, -60.0, 0.0]);
        for field in [HarmonicField::A, HarmonicField::B] {
            for k in 5..=N {
                v[harmonic_param(field, k).unwrap().index()] = -60.0;
            }
        }
        let b = bank_of(&v);
        let start = morphed(&b, 0.0);
        for i in 0..=20 {
            let m = i as f32 / 20.0;
            let a = morphed(&b, m);
            assert!((power(&a) - 1.0).abs() < 1e-6, "m {m}: {}", power(&a));
            // Harmonics 1 and 2 do not move (within the f32 rounding of the law).
            for (k, (x, y)) in a.iter().zip(&start).take(2).enumerate() {
                assert!((x / y - 1.0).abs() < 1e-6, "m {m}, harmonic {}", k + 1);
            }
        }
        let half = morphed(&b, 0.5);
        let db = |x: f32, y: f32| 20.0 * libm::log10(f64::from(x) / f64::from(y));
        assert!((db(half[2], start[2]) + 3.0103).abs() < 1e-3);
        assert!((db(half[3], start[2]) + 3.0103).abs() < 1e-3);
        assert_eq!(morphed(&b, 0.0)[3], 0.0);
        assert_eq!(morphed(&b, 1.0)[2], 0.0);
    }

    /// A silent spectrum fades in along the same law: power `m`, the other spectrum's balance.
    #[test]
    fn a_silent_spectrum_morphs_in_from_silence() {
        let mut v = values();
        set(&mut v, HarmonicField::A, &[-60.0; N]);
        let b = bank_of(&v);
        assert!(b.a2.iter().all(|&x| x == 0.0));
        assert!(morphed(&b, 0.0).iter().all(|&x| x == 0.0));
        let q = morphed(&b, 0.25);
        assert!((power(&q) - 0.25).abs() < 1e-6, "{}", power(&q));
        set(&mut v, HarmonicField::B, &[-60.0; N]);
        let silent = bank_of(&v);
        assert!(morphed(&silent, 0.7).iter().all(|&x| x == 0.0));
    }

    #[test]
    fn detunes_move_their_harmonic_only_and_decays_fall_per_segment() {
        let mut v = values();
        set(&mut v, HarmonicField::Detune, &[0.0, 3.0, -4.0, 50.0]);
        set(&mut v, HarmonicField::Decay, &[60_000.0, 1_000.0]);
        let b = bank_of(&v);
        let cents = |r: f32, want: f64| 1200.0 * libm::log2(f64::from(r) / want);
        assert_eq!(b.ratio[0], 1.0);
        assert!((cents(b.ratio[1], 2.0) - 3.0).abs() < 1e-4);
        assert!((cents(b.ratio[2], 3.0) + 4.0).abs() < 1e-4);
        assert!((cents(b.ratio[3], 4.0) - 50.0).abs() < 1e-4);
        assert_eq!(b.ratio[4], 5.0);
        // T60 = 1 s: after 1 s of segments the envelope is 60 dB down.
        assert_eq!(b.fall[0], 1.0);
        let segments = 48_000.0 / SEG as f64;
        let db = 20.0 * libm::log10(f64::from(b.fall[1])) * segments;
        assert!((db + 60.0).abs() < 2e-3, "{db}");
        assert!(b.fall[2..].iter().all(|&f| f == 1.0));
        // The detunes and decays leave the levels alone.
        assert_eq!(b.a2, bank_of(&values()).a2);
    }

    #[test]
    fn the_public_readings_match_the_bank() {
        let v = values();
        assert_eq!(Harmonics::ratios(&v), bank_of(&v).ratio);
        assert_eq!(
            Harmonics::amplitudes(&v, 50.0).map(f32::to_bits),
            morphed(&bank_of(&v), 0.5).map(f32::to_bits)
        );
        assert_eq!(
            Harmonics::amplitudes(&v, 140.0).map(f32::to_bits),
            morphed(&bank_of(&v), 1.0).map(f32::to_bits)
        );
        // Missing values read as their defaults.
        assert_eq!(Harmonics::ratios(&[]), Harmonics::ratios(&v));
    }

    #[test]
    fn the_sum_is_in_a_fixed_order() {
        let y: [f32; N] = core::array::from_fn(|k| 1.0 / (k + 1) as f32);
        let want = (((y[0] + y[4]) + y[8]) + ((y[1] + y[5]) + y[9]))
            + (((y[2] + y[6]) + y[10]) + ((y[3] + y[7]) + y[11]));
        assert_eq!(sum(&y).to_bits(), want.to_bits());
    }
}
