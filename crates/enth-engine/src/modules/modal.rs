//! The `modal` module (lane RES, 2026-12-15; a hidden kind): a bank of 16 ringing modes per voice that the voice's own
//! sound excites. The parameters and their meanings are `enth-patch/src/catalogue/modal.rs`; the kernel and Rings'
//! shaping laws are `enth_dsp::modal`; `docs/dsp/modal.md` has the measurements.
//!
//! Per voice and segment:
//!
//! 1. **The bank** (shared by every voice): the list values give each mode's base ratio, its amplitude (the levels
//!    scaled to `Σ amp² = 1`, −60 dB off) and its T60. Recomputed, in `f64`, only when one of the 48 values changes
//!    (bits compared).
//! 2. **The shape** (per voice, as `structure`, `brightness`, `damping` and `position` are modulatable): each mode's
//!    ratio times Rings' stretch, its T60 times the damping factor and Rings' Q loss (so its radius, one `exp`), and
//!    its amplitude times Rings' strike-position weight. Recomputed only when one of the four or the bank changed.
//! 3. **The poles** from the segment's mean pitch (`(pitch_prev + pitch_cur) / 2` after `keytrack` and `semi`): each
//!    mode's `ω` and so its pole `r·e^{iω} − 1` (`sin`, `cos`) and alias fade, only when the pitch or the shape
//!    changed. Bends, glide and vibrato move every mode once per segment; the ringing's level does not jump.
//! 4. **The gains**: amplitude × fade × `gain`, ramped linearly from the previous segment's end; `mix` likewise.
//! 5. **The strike window**: the bank takes the voice's signal for `strike` after each note-on (a fresh voice or a mono
//!    retrigger), then a 1 ms linear fall to nothing; at the top of the range (10 s) it takes all of it. The dry
//!    signal is never windowed.
//! 6. [`enth_dsp::modal::process`] runs the 32 frames.
//!
//! No allocation after `new` (one `Vec` of voice states), no locks, no platform maths: transcendentals only from the
//! pinned `libm` at the coefficient updates, no FMA, a fixed summing order. Ported laws: Rings (MIT), see the kernel's
//! docs and `THIRD_PARTY_NOTICES.md`.

use enth_dsp::modal::{self, MODES, Poles, State};
use enth_dsp::util::math::{db_to_gain, exp, midi_to_hz};
use enth_patch::catalogue::{
    MODAL_OPEN_MS, ModalParam, PARTIALS_OFF_DB, PartialField, partial_param,
};

use crate::module::{MAX_VOICES, PrepareCfg, RAMP, SEG, VoiceCx, VoiceProcessor, VoiceStart};

/// The list values the bank depends on: 16 ratios, levels and decays.
const KEY_LEN: usize = 3 * MODES;

/// The strike window's fall after `strike`, in seconds.
const STRIKE_FALL_S: f64 = 0.001;

/// The bank as the lists describe it, shared by every voice.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bank {
    /// The bits of the values it was computed from (all zero before the first segment: no value has them all).
    key: [u32; KEY_LEN],
    /// Each mode's ratio as listed.
    ratio: [f64; MODES],
    /// Each mode's amplitude after a click (`Σ amp² = 1`; 0 when off).
    amp: [f64; MODES],
    /// Each mode's T60 as listed, seconds.
    t60_s: [f64; MODES],
    /// Bumped on every recompute, so a voice knows its shape is stale.
    generation: u32,
}

impl Bank {
    const fn empty() -> Self {
        Self {
            key: [0; KEY_LEN],
            ratio: [1.0; MODES],
            amp: [0.0; MODES],
            t60_s: [1.0; MODES],
            generation: 0,
        }
    }
}

/// The parameter of mode `k` (1-based) for `field`: `partials`' index, which is `modal`'s too.
fn list_index(field: PartialField, k: usize) -> usize {
    partial_param(field, k).expect("k <= MODES").index()
}

/// The list values in key order.
fn inputs(base: impl Fn(usize) -> f32) -> [f32; KEY_LEN] {
    let mut v = [0.0; KEY_LEN];
    for (f, field) in PartialField::ALL.into_iter().enumerate() {
        for k in 1..=MODES {
            v[f * MODES + k - 1] = base(list_index(field, k));
        }
    }
    v
}

/// The bank for `inputs`, in `f64`.
fn bank(inputs: &[f32; KEY_LEN], generation: u32) -> Bank {
    let (ratios, rest) = inputs.split_at(MODES);
    let (levels, decays) = rest.split_at(MODES);
    let mut amp = [0.0f64; MODES];
    let mut power = 0.0;
    for k in 0..MODES {
        if levels[k] > PARTIALS_OFF_DB {
            amp[k] = exp(f64::from(levels[k]) * (core::f64::consts::LN_10 / 20.0));
            power += amp[k] * amp[k];
        }
    }
    let scale = if power > 0.0 { 1.0 / power.sqrt() } else { 0.0 };
    Bank {
        key: inputs.map(f32::to_bits),
        ratio: core::array::from_fn(|k| f64::from(ratios[k])),
        amp: amp.map(|a| a * scale),
        t60_s: core::array::from_fn(|k| f64::from(decays[k]) * 0.001),
        generation,
    }
}

/// The four modulatable shapers a voice's shape was computed from, as bits, and the bank's generation.
type ShapeKey = ([u32; 4], u32);

/// One voice's bank.
#[derive(Clone, Copy, Debug)]
struct VoiceState {
    state: State,
    poles: Poles,
    /// Each mode's ratio after `structure`.
    ratio: [f64; MODES],
    /// Each mode's radius per sample after `damping` and `brightness`.
    radius: [f64; MODES],
    /// Each mode's amplitude after `position`.
    weight: [f64; MODES],
    /// The alias fade for the current poles.
    fade: [f64; MODES],
    /// The gains at the end of the last segment.
    gain: [f32; MODES],
    /// What the shape was computed for (`None`: not yet).
    shape_for: Option<ShapeKey>,
    /// Bumped on every shape recompute, so the poles know they are stale.
    shape_generation: u32,
    /// What the poles were computed for: the pitch's bits and the shape's generation (`None`: not yet).
    poles_for: Option<(u32, u32)>,
    /// Samples since the last note-on landed on this voice (saturating).
    since: u32,
    /// The voice has rendered no segment since it started: its gains start at their value, unramped.
    fresh: bool,
}

impl VoiceState {
    const fn silent() -> Self {
        Self {
            state: State::ZERO,
            poles: Poles::ONE,
            ratio: [1.0; MODES],
            radius: [0.0; MODES],
            weight: [0.0; MODES],
            fade: [0.0; MODES],
            gain: [0.0; MODES],
            shape_for: None,
            shape_generation: 0,
            poles_for: None,
            since: 0,
            fresh: true,
        }
    }
}

/// The modal resonator.
#[derive(Clone, Debug)]
pub struct Modal {
    sample_rate: f32,
    /// The strike window's fall, in samples.
    fall: u32,
    bank: Bank,
    voice: Vec<VoiceState>,
}

impl Modal {
    /// Prepare a `modal` resonator. The bank is computed on the first segment (nothing here is structural).
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            sample_rate: cfg.sample_rate,
            fall: ((STRIKE_FALL_S * f64::from(cfg.sample_rate)).round() as u32).max(1),
            bank: Bank::empty(),
            voice: vec![VoiceState::silent(); MAX_VOICES],
        }
    }

    /// Each mode's frequency over the note's after `structure`, for these values (for tests and descriptions; the
    /// engine computes the same numbers).
    #[must_use]
    pub fn ratios(values: &[f32]) -> [f64; MODES] {
        let value = |i: usize| values.get(i).copied().unwrap_or(0.0);
        let b = bank(&inputs(value), 0);
        let stretch = modal::stretch(modal::stiffness(value(ModalParam::Structure.index())));
        core::array::from_fn(|k| b.ratio[k] * stretch[k])
    }

    /// Each mode's T60 in seconds after `damping` and `brightness`, for these values (as [`Modal::ratios`]).
    #[must_use]
    pub fn decays(values: &[f32]) -> [f64; MODES] {
        let value = |i: usize| values.get(i).copied().unwrap_or(0.0);
        let b = bank(&inputs(value), 0);
        let loss = modal::q_loss(
            value(ModalParam::Brightness.index()),
            value(ModalParam::Structure.index()),
        );
        let damp = modal::damping_factor(value(ModalParam::Damping.index()));
        core::array::from_fn(|k| b.t60_s[k] * damp * loss[k])
    }
}

/// The strike window over one segment starting `since` samples after the note-on: `drive = io · w`, `w` 1 before
/// `open`, then falling linearly over `fall` samples to 0.
fn strike(io: &[f32; SEG], drive: &mut [f32; SEG], since: u32, open: u32, fall: u32) {
    let end = open.saturating_add(fall);
    if since.saturating_add(SEG as u32) <= open {
        *drive = *io;
    } else if since >= end {
        *drive = [0.0; SEG];
    } else {
        for (i, (d, &x)) in drive.iter_mut().zip(io).enumerate() {
            let n = since.saturating_add(i as u32);
            let w = if n < open {
                1.0
            } else if n >= end {
                0.0
            } else {
                (end - n) as f32 / fall as f32
            };
            *d = x * w;
        }
    }
}

impl VoiceProcessor for Modal {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        self.voice[start.voice] = VoiceState::silent();
    }

    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        let now = inputs(|i| p.base(i));
        if now.map(f32::to_bits) != self.bank.key {
            self.bank = bank(&now, self.bank.generation.wrapping_add(1));
        }
        let bank = &self.bank;
        let fs = f64::from(self.sample_rate);
        let keytrack = p.base(ModalParam::Keytrack) * 0.01;
        let strike_ms = p.base(ModalParam::Strike);
        let open = (f64::from(strike_ms) * 0.001 * fs).round() as u32;
        for &v in cx.voices {
            let s = &mut self.voice[v];
            if cx.notes.trigger[v] {
                s.since = 0;
            }
            // 2. The shape.
            let shapers = [
                p.cur(ModalParam::Structure, v),
                p.cur(ModalParam::Brightness, v),
                p.cur(ModalParam::Damping, v),
                p.cur(ModalParam::Position, v),
            ];
            let shape_for = Some((shapers.map(f32::to_bits), bank.generation));
            if s.shape_for != shape_for {
                let [structure, brightness, damping, position] = shapers;
                let stretch = modal::stretch(modal::stiffness(structure));
                let loss = modal::q_loss(brightness, structure);
                let damp = modal::damping_factor(damping);
                for k in 0..MODES {
                    s.ratio[k] = bank.ratio[k] * stretch[k];
                    s.radius[k] = modal::radius(bank.t60_s[k] * damp * loss[k] * fs);
                    s.weight[k] = bank.amp[k] * modal::position_weight(position, k);
                }
                s.shape_for = shape_for;
                s.shape_generation = s.shape_generation.wrapping_add(1);
            }
            // 3. The poles, from the segment's mean pitch.
            let tracked = |pitch: f32, semi: f32| {
                let key = if keytrack == 1.0 {
                    pitch
                } else {
                    60.0 + keytrack * (pitch - 60.0)
                };
                key + semi
            };
            let pitch1 = tracked(cx.notes.pitch_cur[v], p.cur(ModalParam::Semi, v));
            let pitch0 = tracked(cx.notes.pitch_prev[v], p.prev(ModalParam::Semi, v));
            let pitch = f32::midpoint(pitch0, pitch1);
            let poles_for = Some((pitch.to_bits(), s.shape_generation));
            if s.poles_for != poles_for {
                let f0 = f64::from(midi_to_hz(pitch));
                for k in 0..MODES {
                    let rel = f0 * s.ratio[k] / fs;
                    let (dr, di) = modal::pole(core::f64::consts::TAU * rel, s.radius[k]);
                    s.poles.dr[k] = dr;
                    s.poles.di[k] = di;
                    s.fade[k] = modal::fade(rel);
                }
                s.poles_for = poles_for;
            }
            // 4. The gains and the mix.
            let gain = f64::from(db_to_gain(p.cur(ModalParam::Gain, v)));
            let g1: [f32; MODES] =
                core::array::from_fn(|k| (s.weight[k] * s.fade[k] * gain) as f32);
            let g0 = if s.fresh {
                s.fresh = false;
                g1
            } else {
                s.gain
            };
            let mix = [
                p.prev(ModalParam::Mix, v) * 0.01,
                p.cur(ModalParam::Mix, v) * 0.01,
            ];
            // 5. The strike window.
            let io = &mut cx.io[v];
            let mut drive = [0.0f32; SEG];
            if strike_ms >= MODAL_OPEN_MS {
                drive = *io;
            } else {
                strike(io, &mut drive, s.since, open, self.fall);
            }
            s.since = s.since.saturating_add(SEG as u32);
            // 6. The bank.
            modal::process(&mut s.state, &s.poles, &g0, &g1, mix, &RAMP, &drive, io);
            s.gain = g1;
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        // The rings carry over, with the bank and the shapes they were computed for.
        self.voice.copy_from_slice(&other.voice);
        if self.sample_rate.to_bits() == other.sample_rate.to_bits() {
            self.bank = other.bank;
        } else {
            // Another rate: every cached coefficient is stale.
            for s in &mut self.voice {
                s.shape_for = None;
                s.poles_for = None;
            }
        }
    }

    fn subnormals(&self) -> usize {
        self.voice
            .iter()
            .filter(|v| v.state.has_subnormal())
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enth_patch::ModuleKind;

    #[test]
    fn the_default_bank_is_a_harmonic_series_with_saw_levels_at_unit_power() {
        let values = ModuleKind::Modal.defaults();
        let b = bank(&inputs(|i| values[i]), 1);
        let power: f64 = b.amp.iter().map(|a| a * a).sum();
        assert!((power - 1.0).abs() < 1e-12, "{power}");
        for k in 0..MODES {
            assert_eq!(b.ratio[k], (k + 1) as f64);
            assert!((b.t60_s[k] - 2.0 / (k + 1) as f64).abs() < 0.0006, "{k}");
        }
        assert_eq!(Modal::ratios(&values), b.ratio);
    }

    #[test]
    fn the_strike_window_holds_then_falls_in_a_millisecond() {
        let io = [1.0f32; SEG];
        let mut d = [0.0f32; SEG];
        // Inside the strike: the input itself.
        strike(&io, &mut d, 0, 240, 48);
        assert_eq!(d, io);
        // Across the fall: 1 until `open`, then down by 1/48 a sample.
        strike(&io, &mut d, 224, 240, 48);
        assert_eq!(&d[..16], &[1.0; 16]);
        assert_eq!(d[16], 1.0);
        assert_eq!(d[17], 47.0 / 48.0);
        // After it: nothing.
        strike(&io, &mut d, 288, 240, 48);
        assert_eq!(d, [0.0; SEG]);
        // A strike of 0 samples still has its fall.
        strike(&io, &mut d, 0, 0, 48);
        assert_eq!(d[0], 1.0);
        assert_eq!(d[31], 17.0 / 48.0);
    }
}
