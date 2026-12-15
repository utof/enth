//! The `string` module (lane STR, 2026-12-15; a hidden kind): a plucked or struck string per voice, an extended
//! Karplus-Strong loop that the voice's own sound excites. The parameters and their meanings are
//! `enth-patch/src/catalogue/string.rs`; the loop and its design are `enth_dsp::string`; `docs/dsp/string.md` has the
//! measurements.
//!
//! Per voice and segment:
//!
//! 1. **The tuning** at the segment's end: the note's pitch after `keytrack` (from middle C) and `semi`, `decay`,
//!    `damping` and `stiffness` give the loop's delay, the Thiran coefficient, the loss pole, the stiffness
//!    coefficient and the loop gain ([`enth_dsp::string::Tuning`], in `f64`: a dozen `sin`/`cos`/`atan2`/`exp` and a
//!    six-step Newton solve). Cached per voice on the bits of the four inputs, so a held note costs no transcendental.
//! 2. **The pick comb** for `position` at that pitch (a division and a square root), the input filter for `excite`
//!    (one `exp`, cached) and `gain` (one `exp2`, cached).
//! 3. **The strike window**, as `modal`'s: the string takes the voice's signal for `strike` after each note-on (a fresh
//!    voice or a mono retrigger), then a 1 ms linear fall to nothing; at the top of the range (10 s) it takes all of
//!    it. The dry signal is never windowed.
//! 4. [`enth_dsp::string::process`] runs the 32 frames, every coefficient ramped linearly from the end of the previous
//!    segment (a fresh voice starts at its values), so bends, glide and modulation move without steps.
//!
//! Each voice has its own loop line (`fs/20` samples rounded up to a power of two: 4,096 floats at 48 kHz) and input
//! history (half that), zeroed by `start_voice`: 768 KB for all 32 voices at 48 kHz. No allocation after `new`, no
//! locks, no platform maths: transcendentals only from the pinned `libm` at the coefficient updates, no FMA.

use enth_dsp::string::{self, Pick, Segment, State, Tuning};
use enth_dsp::util::math::{db_to_gain, midi_to_hz};
use enth_patch::catalogue::{STRING_EXCITE_OPEN_HZ, STRING_OPEN_MS, StringParam};

use crate::module::{MAX_VOICES, PrepareCfg, RAMP, SEG, VoiceCx, VoiceProcessor, VoiceStart};

/// The strike window's fall after `strike`, in seconds (`modal`'s).
const STRIKE_FALL_S: f64 = 0.001;

/// What a voice's tuning was computed from: the pitch, `decay`, `damping` and `stiffness`, as bits.
type Key = [u32; 4];

/// One voice's loop besides its lines.
#[derive(Clone, Copy, Debug)]
struct VoiceState {
    state: State,
    /// The coefficients at the end of the last segment.
    tuning: Tuning,
    pick: Pick,
    excite: f32,
    gain: f32,
    /// What `tuning` was computed for (`None`: not yet).
    key: Option<Key>,
    /// The bits `excite` and `gain` were computed from, with their values.
    excite_for: Option<(u32, f32)>,
    gain_for: Option<(u32, f32)>,
    /// Samples since the last note-on landed on this voice (saturating).
    since: u32,
    /// The voice has rendered no segment since it started: its coefficients start at their values, unramped.
    fresh: bool,
}

impl VoiceState {
    const fn silent() -> Self {
        Self {
            state: State::ZERO,
            tuning: Tuning {
                delay: 100.0,
                eta_fix: 0.0,
                gain: 0.0,
                loss: 1.0,
                stiff: 0.0,
            },
            pick: Pick::OFF,
            excite: 1.0,
            gain: 0.0,
            key: None,
            excite_for: None,
            gain_for: None,
            since: 0,
            fresh: true,
        }
    }
}

/// The plucked string (`StringLoop`, so the type does not shadow `String`).
#[derive(Clone, Debug)]
pub struct StringLoop {
    sample_rate: f32,
    /// The strike window's fall, in samples.
    fall: u32,
    /// One loop line per voice slot, `line_len` floats each, back to back.
    lines: Vec<f32>,
    line_len: usize,
    /// One input history per voice slot, `hist_len` floats each.
    hists: Vec<f32>,
    hist_len: usize,
    voice: Vec<VoiceState>,
    /// The voice has been started at least once, so its lines may hold signal (and a plan swap must copy them).
    used: [bool; MAX_VOICES],
}

impl StringLoop {
    /// Prepare a string: allocates the lines, sized from the sample rate only (nothing here is structural).
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        let line_len = string::line_len(cfg.sample_rate);
        let hist_len = string::hist_len(cfg.sample_rate);
        Self {
            sample_rate: cfg.sample_rate,
            fall: ((STRIKE_FALL_S * f64::from(cfg.sample_rate)).round() as u32).max(1),
            lines: vec![0.0; MAX_VOICES * line_len],
            line_len,
            hists: vec![0.0; MAX_VOICES * hist_len],
            hist_len,
            voice: vec![VoiceState::silent(); MAX_VOICES],
            used: [false; MAX_VOICES],
        }
    }

    /// The loop's design for these values at the MIDI pitch `pitch` (for tests and descriptions; the engine computes
    /// the same numbers).
    #[must_use]
    pub fn design(values: &[f32], pitch: f32, sample_rate: f32) -> string::Design {
        let value = |p: StringParam| values.get(p.index()).copied().unwrap_or(0.0);
        let keytrack = value(StringParam::Keytrack) * 0.01;
        let key = if keytrack == 1.0 {
            pitch
        } else {
            60.0 + keytrack * (pitch - 60.0)
        };
        string::design(
            midi_to_hz(key + value(StringParam::Semi)),
            value(StringParam::Decay) * 0.001,
            value(StringParam::Damping) * 0.01,
            string::inharmonicity(value(StringParam::Stiffness) * 0.01),
            sample_rate,
        )
    }
}

/// The strike window over one segment starting `since` samples after the note-on: `drive = io · w`, `w` 1 before
/// `open`, then falling linearly over `fall` samples to 0 (`modal`'s window).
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

impl VoiceProcessor for StringLoop {
    fn start_voice(&mut self, start: &VoiceStart<'_>) {
        let v = start.voice;
        self.lines[v * self.line_len..(v + 1) * self.line_len].fill(0.0);
        self.hists[v * self.hist_len..(v + 1) * self.hist_len].fill(0.0);
        self.voice[v] = VoiceState::silent();
        self.used[v] = true;
    }

    fn process(&mut self, cx: &mut VoiceCx<'_>) {
        let p = cx.params;
        let fs = self.sample_rate;
        let keytrack = p.base(StringParam::Keytrack) * 0.01;
        let strike_ms = p.base(StringParam::Strike);
        let open = (f64::from(strike_ms) * 0.001 * f64::from(fs)).round() as u32;
        for &v in cx.voices {
            let s = &mut self.voice[v];
            if cx.notes.trigger[v] {
                s.since = 0;
            }
            // 1. The tuning at the segment's end.
            let note = cx.notes.pitch_cur[v];
            let key = if keytrack == 1.0 {
                note
            } else {
                60.0 + keytrack * (note - 60.0)
            };
            let pitch = key + p.cur(StringParam::Semi, v);
            let decay = p.cur(StringParam::Decay, v);
            let damping = p.cur(StringParam::Damping, v);
            let stiffness = p.cur(StringParam::Stiffness, v);
            let inputs = Some([pitch, decay, damping, stiffness].map(f32::to_bits));
            let freq = midi_to_hz(pitch);
            let to = if s.key == inputs {
                s.tuning
            } else {
                s.key = inputs;
                Tuning::new(
                    freq,
                    decay * 0.001,
                    damping * 0.01,
                    string::inharmonicity(stiffness * 0.01),
                    fs,
                )
            };
            // 2. The pick comb, the input filter and the gain.
            let pick = Pick::new(p.cur(StringParam::Position, v) * 0.01, freq, fs);
            let excite_hz = p.cur(StringParam::Excite, v);
            let excite = match s.excite_for {
                Some((bits, k)) if bits == excite_hz.to_bits() => k,
                _ => {
                    let k = string::excite_step(excite_hz, STRING_EXCITE_OPEN_HZ, fs);
                    s.excite_for = Some((excite_hz.to_bits(), k));
                    k
                }
            };
            let gain_db = p.cur(StringParam::Gain, v);
            let gain = match s.gain_for {
                Some((bits, g)) if bits == gain_db.to_bits() => g,
                _ => {
                    let g = db_to_gain(gain_db);
                    s.gain_for = Some((gain_db.to_bits(), g));
                    g
                }
            };
            let from = if s.fresh {
                s.fresh = false;
                (to, pick, excite, gain)
            } else {
                (s.tuning, s.pick, s.excite, s.gain)
            };
            let seg = Segment {
                tuning: [from.0, to],
                pick: [from.1, pick],
                excite: [from.2, excite],
                gain: [from.3, gain],
                mix: [
                    p.prev(StringParam::Mix, v) * 0.01,
                    p.cur(StringParam::Mix, v) * 0.01,
                ],
            };
            // 3. The strike window.
            let io = &mut cx.io[v];
            let mut drive = [0.0f32; SEG];
            if strike_ms >= STRING_OPEN_MS {
                drive = *io;
            } else {
                strike(io, &mut drive, s.since, open, self.fall);
            }
            s.since = s.since.saturating_add(SEG as u32);
            // 4. The loop.
            let line = &mut self.lines[v * self.line_len..(v + 1) * self.line_len];
            let hist = &mut self.hists[v * self.hist_len..(v + 1) * self.hist_len];
            string::process(line, hist, &mut s.state, &seg, &RAMP, &drive, io);
            s.tuning = to;
            s.pick = pick;
            s.excite = excite;
            s.gain = gain;
        }
    }

    fn copy_state_from(&mut self, other: &Self) {
        // Another rate: every line and coefficient is stale, so the voices start again silent.
        if self.sample_rate.to_bits() != other.sample_rate.to_bits() {
            return;
        }
        self.voice.copy_from_slice(&other.voice);
        self.used = other.used;
        // A voice that never started has zero lines in both; a voice is read only after `start_voice` zeroes them.
        for v in 0..MAX_VOICES {
            if other.used[v] {
                let lines = v * self.line_len..(v + 1) * self.line_len;
                self.lines[lines.clone()].copy_from_slice(&other.lines[lines]);
                let hists = v * self.hist_len..(v + 1) * self.hist_len;
                self.hists[hists.clone()].copy_from_slice(&other.hists[hists]);
            }
        }
    }

    fn subnormals(&self) -> usize {
        (0..MAX_VOICES)
            .filter(|&v| {
                self.voice[v].state.has_subnormal()
                    || self.lines[v * self.line_len..(v + 1) * self.line_len]
                        .iter()
                        .chain(&self.hists[v * self.hist_len..(v + 1) * self.hist_len])
                        .any(|x| x.is_subnormal())
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strike_window_is_modals() {
        let io = [1.0f32; SEG];
        let mut d = [0.0f32; SEG];
        strike(&io, &mut d, 224, 240, 48);
        assert_eq!(&d[..17], &[1.0; 17]);
        assert_eq!(d[17], 47.0 / 48.0);
        strike(&io, &mut d, 288, 240, 48);
        assert_eq!(d, [0.0; SEG]);
    }
}
