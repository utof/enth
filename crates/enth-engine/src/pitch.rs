//! Pitch offsets (lane PB): what moves a sounding note's pitch besides its key and glide.
//!
//! Two sources, in semitones, added to the key pitch after glide:
//!
//! - **The channel bend** ([`EventKind::Bend`](crate::EventKind::Bend)): MIDI pitch bend, one value per MIDI channel
//!   (0–15). It is channel state: it moves every note on the channel, playing or started later, until the next bend
//!   on that channel or [`Engine::reset`](crate::Engine::reset). One channel bends a whole chord; a host that puts each
//!   note on its own channel (MPE-style channel-per-note, what REAPER does for an MPE item) bends notes independently.
//!   Every note port shares the 16 channels.
//! - **The note offset** ([`EventKind::NotePitch`](crate::EventKind::NotePitch)): the own offset of the playing notes
//!   a [`NoteKey`](crate::NoteKey) matches (wildcards allowed): CLAP note expression tuning by note id, or one note of
//!   an offline performance. It starts at 0 whenever a note lands on a voice (a fresh voice, a mono retrigger, a
//!   legato change, a mono return to a held key) and is forgotten when the voice ends, so a following note is never
//!   bent by its predecessor's offset.
//!
//! **The sounding pitch** of a voice is `key pitch (after glide) + offset`, where the offset follows
//! `clamp(bend[channel] + note offset, ±96)`. It is what [`NoteState`]'s `pitch_prev` and `pitch_cur` hold, so every
//! module that reads the note's pitch follows the bend exactly as it follows glide: `osc` and `wt` (their frequency),
//! the filters' key tracking (`svf`, `ladder`: `keytrack`), the `comb`'s teeth (`keytrack`) and the `key`
//! modulation source. Nothing in the engine reads the unbent key (the `formant` module has fixed formants and reads no
//! pitch). Velocity, the note index and the seeds do not depend on pitch.
//!
//! **Smoothing.** A changed target is reached by a linear ramp (in semitones) from where the offset is, over the time
//! since that voice's previous change, at least one segment and at most [`RAMP_MS`] (10 ms, 15 segments at 48 kHz).
//! A stream of values one segment apart (an offline curve) is followed exactly, one segment behind; a host's MIDI
//! bend every 5–15 ms is joined by straight lines (linear interpolation, one event behind), so its 14-bit steps and
//! the host's event spacing add no steps to the pitch; a single jump becomes a 10 ms slide. Within a segment the
//! oscillators ramp from `pitch_prev` to `pitch_cur` per sample. When a note lands on a voice the offset jumps to the
//! target at once (no slide from the previous note's offset): a bend sent before a note-on (or at its frame) starts
//! the note bent.
//!
//! **No pitch event, same bits.** Until the first non-zero pitch event after construction or reset, the engine copies
//! the key pitch through untouched, so a render without pitch events (or with bends of 0 only, which a host sends to
//! centre the wheel) is bit for bit what it was before this module existed. A note that has sounded unbent until then
//! ramps to its first offset like any change.
//!
//! Fixed-size state; nothing allocates.

use crate::event::NoteKey;
use crate::module::{MAX_VOICES, NoteState, SEG, VoiceIdx};
use crate::voice::{KeyPitch, VoiceManager, VoiceState};

/// MIDI channels the bend is kept for.
pub const CHANNELS: usize = 16;

/// The largest offset, in semitones, of each source and of their sum (CLAP's note tuning range is ±120; MPE's
/// per-note bend convention is ±48, plus the master channel's ±2 to ±48).
pub const MAX_OFFSET: f32 = 96.0;

/// The longest ramp to a new offset, in milliseconds (the macros' and the mod wheel's smoothing time).
pub const RAMP_MS: f32 = 10.0;

/// The centre of a 14-bit MIDI pitch bend (no bend).
pub const BEND_CENTRE: u16 = 8192;

/// The largest 14-bit MIDI pitch bend value.
pub const BEND_MAX: u16 = 16_383;

/// A 14-bit MIDI pitch bend `value` (0–16,383, clamped; 8,192 is no bend) as semitones for a bend range of `range`
/// semitones: `(value − 8192) / 8192 · range` below the centre and `(value − 8192) / 8191 · range` above it, so 0 is
/// exactly `−range`, 8,192 exactly 0 and 16,383 exactly `+range` (JUCE's MPE convention). The plugin and the offline
/// renderer both convert through this function, so a bend gives the same bits in both. A NaN or negative range gives
/// no bend.
#[must_use]
pub fn bend_semitones(value: u16, range: f32) -> f32 {
    if range.is_nan() || range <= 0.0 {
        return 0.0;
    }
    let v = value.min(BEND_MAX);
    let d = f32::from(v) - f32::from(BEND_CENTRE);
    if v < BEND_CENTRE {
        d / f32::from(BEND_CENTRE) * range
    } else {
        d / f32::from(BEND_MAX - BEND_CENTRE) * range
    }
}

/// The 14-bit MIDI pitch bend value nearest to `semitones` for a bend range of `range` (the inverse of
/// [`bend_semitones`], rounded to the nearest step; values beyond the range clamp to 0 or 16,383).
#[must_use]
pub fn bend_value(semitones: f64, range: f64) -> u16 {
    if !(range.is_finite() && range > 0.0) || semitones.is_nan() {
        return BEND_CENTRE;
    }
    let x = (semitones / range).clamp(-1.0, 1.0);
    let steps = if x < 0.0 {
        f64::from(BEND_CENTRE)
    } else {
        f64::from(BEND_MAX - BEND_CENTRE)
    };
    let v = f64::from(BEND_CENTRE) + (x * steps).round();
    v.clamp(0.0, f64::from(BEND_MAX)) as u16
}

/// A value event's offset: clamped to ±[`MAX_OFFSET`]; `None` for NaN.
fn sanitize(semitones: f32) -> Option<f32> {
    (!semitones.is_nan()).then(|| semitones.clamp(-MAX_OFFSET, MAX_OFFSET))
}

/// The engine's pitch offsets: the channel bends, each voice's note offset and the ramps (see the module docs).
#[derive(Clone, Debug)]
pub struct PitchOffsets {
    /// The bend of each MIDI channel, semitones.
    bend: [f32; CHANNELS],
    /// Each voice's note offset, semitones.
    note: [f32; MAX_VOICES],
    /// The target each voice's ramp aims at (bend + note offset, clamped).
    target: [f32; MAX_VOICES],
    /// The offset at the start of this segment.
    prev: [f32; MAX_VOICES],
    /// The offset at the end of this segment.
    cur: [f32; MAX_VOICES],
    step: [f32; MAX_VOICES],
    /// Segments of ramp left.
    left: [u32; MAX_VOICES],
    /// The frame of the voice's last target change or landing.
    since: [u64; MAX_VOICES],
    /// A note landed on the voice at this segment's start: jump to the target.
    landed: [bool; MAX_VOICES],
    /// The longest ramp, in segments.
    max_segments: u32,
    /// A pitch event arrived since construction or reset. Until then the key pitch goes through untouched.
    active: bool,
}

impl PitchOffsets {
    /// No offsets, for a plan at `sample_rate`.
    #[must_use]
    pub fn new(sample_rate: f32) -> Self {
        let n = f64::from(RAMP_MS) * f64::from(sample_rate) / 1000.0 / SEG as f64;
        Self {
            bend: [0.0; CHANNELS],
            note: [0.0; MAX_VOICES],
            target: [0.0; MAX_VOICES],
            prev: [0.0; MAX_VOICES],
            cur: [0.0; MAX_VOICES],
            step: [0.0; MAX_VOICES],
            left: [0; MAX_VOICES],
            since: [0; MAX_VOICES],
            landed: [false; MAX_VOICES],
            max_segments: n.round().clamp(1.0, 1e6) as u32,
            active: false,
        }
    }

    /// Whether any pitch event has arrived since construction or reset.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The longest ramp, in segments.
    #[must_use]
    pub fn max_segments(&self) -> u32 {
        self.max_segments
    }

    /// The bend of MIDI channel `channel` (0–15), semitones; 0 for any other channel.
    #[must_use]
    pub fn bend(&self, channel: usize) -> f32 {
        self.bend.get(channel).copied().unwrap_or(0.0)
    }

    /// Voice `v`'s offset at the end of the last segment, semitones.
    #[must_use]
    pub fn offset(&self, v: VoiceIdx) -> f32 {
        self.cur.get(v).copied().unwrap_or(0.0)
    }

    /// Voice `v`'s note offset (without the bend), semitones.
    #[must_use]
    pub fn note_offset(&self, v: VoiceIdx) -> f32 {
        self.note.get(v).copied().unwrap_or(0.0)
    }

    /// [`EventKind::Bend`](crate::EventKind::Bend) in the segment starting at `frame`: channel `channel` (0–15, or
    /// −1 for all) bends to `semitones` (clamped to ±96; NaN and other channels are ignored). A bend of 0 before any
    /// pitch event changes nothing (every offset is 0 already), so it does not wake the offsets either: a host that
    /// centres the bend at every start renders the same bits as one that sends nothing.
    pub fn set_bend(&mut self, channel: i16, semitones: f32, frame: u64) {
        let Some(s) = sanitize(semitones) else { return };
        if !(0..=15).contains(&channel) && channel != -1 {
            return;
        }
        if !self.wake(s, frame) {
            return;
        }
        match channel {
            -1 => self.bend = [s; CHANNELS],
            _ => self.bend[channel as usize] = s,
        }
    }

    /// [`EventKind::NotePitch`](crate::EventKind::NotePitch) in the segment starting at `frame`: every playing voice
    /// whose note `key` matches gets the note offset `semitones` (clamped to ±96; NaN is ignored; 0 before any pitch
    /// event changes nothing, as for [`PitchOffsets::set_bend`]).
    pub fn set_note(&mut self, key: NoteKey, semitones: f32, voices: &VoiceManager, frame: u64) {
        let Some(s) = sanitize(semitones) else { return };
        if !self.wake(s, frame) {
            return;
        }
        for &v in voices.active() {
            if voices.state(v) != VoiceState::Free && key.matches(&voices.key(v)) {
                self.note[v] = s;
            }
        }
    }

    /// Before an offset `s` is set in the segment starting at `frame`: `false` when it changes nothing (0 while
    /// asleep). The first non-zero offset wakes the offsets. A voice that landed before this segment has been
    /// sounding unbent, so it ramps to its new target like any change; one that landed in this segment still starts
    /// at its target.
    fn wake(&mut self, s: f32, frame: u64) -> bool {
        if self.active {
            return true;
        }
        if s == 0.0 {
            return false;
        }
        self.active = true;
        for v in 0..MAX_VOICES {
            if self.since[v] != frame {
                self.landed[v] = false;
            }
        }
        true
    }

    /// A note landed on voice `v` at the segment starting at `frame`: its note offset returns to 0 and the offset
    /// jumps to the target at this segment's start.
    pub fn land(&mut self, v: VoiceIdx, frame: u64) {
        if v < MAX_VOICES {
            self.note[v] = 0.0;
            self.landed[v] = true;
            self.since[v] = frame;
        }
    }

    /// Advance every active voice's offset by the segment starting at `frame` (after the segment's events).
    pub fn advance(&mut self, frame: u64, active: &[VoiceIdx], voices: &VoiceManager) {
        if !self.active {
            return;
        }
        for &v in active {
            let channel = usize::try_from(voices.key(v).channel).unwrap_or(usize::MAX);
            let target = (self.bend(channel) + self.note[v]).clamp(-MAX_OFFSET, MAX_OFFSET);
            if self.landed[v] {
                self.landed[v] = false;
                self.target[v] = target;
                self.prev[v] = target;
                self.cur[v] = target;
                self.left[v] = 0;
                continue;
            }
            self.prev[v] = self.cur[v];
            if target.to_bits() != self.target[v].to_bits() {
                let elapsed = frame.saturating_sub(self.since[v]) / SEG as u64;
                let n = elapsed.clamp(1, u64::from(self.max_segments)) as u32;
                self.since[v] = frame;
                self.target[v] = target;
                self.left[v] = n;
                self.step[v] = (target - self.cur[v]) / n as f32;
            }
            if self.left[v] > 0 {
                self.left[v] -= 1;
                self.cur[v] = if self.left[v] == 0 {
                    self.target[v]
                } else {
                    self.cur[v] + self.step[v]
                };
            }
        }
    }

    /// Write the sounding pitch: `notes.pitch_prev`/`pitch_cur` = the key pitch plus each voice's offset at the
    /// segment's start and end. Before any pitch event, the key pitch itself, bit for bit.
    pub fn compose(&self, key: &KeyPitch, notes: &mut NoteState) {
        if !self.active {
            notes.pitch_prev = key.prev;
            notes.pitch_cur = key.cur;
            return;
        }
        for v in 0..MAX_VOICES {
            notes.pitch_prev[v] = key.prev[v] + self.prev[v];
            notes.pitch_cur[v] = key.cur[v] + self.cur[v];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_14_bit_bend_maps_its_ends_and_centre_exactly() {
        assert_eq!(bend_semitones(0, 2.0), -2.0);
        assert_eq!(bend_semitones(8192, 2.0), 0.0);
        assert_eq!(bend_semitones(16_383, 2.0), 2.0);
        assert_eq!(bend_semitones(16_383, 48.0), 48.0);
        assert_eq!(bend_semitones(4096, 2.0), -1.0);
        assert_eq!(bend_semitones(20_000, 2.0), 2.0, "clamped");
        assert_eq!(bend_semitones(0, 0.0), 0.0);
        assert_eq!(bend_semitones(0, f32::NAN), 0.0);
        // Round trips on the grid.
        for v in [0u16, 1, 4096, 8191, 8192, 8193, 12_288, 16_382, 16_383] {
            let s = bend_semitones(v, 2.0);
            assert_eq!(bend_value(f64::from(s), 2.0), v, "{v}");
        }
        assert_eq!(bend_value(5.0, 2.0), 16_383);
        assert_eq!(bend_value(-5.0, 2.0), 0);
        assert_eq!(bend_value(f64::NAN, 2.0), 8192);
        assert_eq!(bend_value(1.0, 0.0), 8192);
    }

    fn manager_with(keys: &[NoteKey]) -> VoiceManager {
        let mut m = VoiceManager::new(16);
        for &k in keys {
            m.note_on(k, 0);
        }
        m
    }

    #[test]
    fn nothing_moves_and_the_key_pitch_goes_through_until_a_pitch_event() {
        let m = manager_with(&[NoteKey::new(60, 0)]);
        let mut p = PitchOffsets::new(48_000.0);
        let mut key = KeyPitch::new();
        key.prev[0] = 60.0;
        key.cur[0] = 60.0;
        p.advance(0, m.active(), &m);
        let mut notes = NoteState::new();
        p.compose(&key, &mut notes);
        assert!(!p.is_active());
        assert_eq!((notes.pitch_prev[0], notes.pitch_cur[0]), (60.0, 60.0));
        // NaN and channels out of range are ignored and do not wake it.
        p.set_bend(0, f32::NAN, 0);
        p.set_bend(16, 1.0, 0);
        p.set_bend(-1, 0.0, 0);
        p.set_note(NoteKey::new(60, 0), -0.0, &m, 0);
        assert!(
            !p.is_active(),
            "a zero offset changes nothing and does not wake it"
        );
    }

    #[test]
    fn a_bend_ramps_over_the_time_since_the_last_change_capped_at_10_ms() {
        let a = NoteKey::new(60, 0);
        let m = manager_with(&[a]);
        let mut p = PitchOffsets::new(48_000.0);
        assert_eq!(p.max_segments(), 15);
        p.land(0, 0);
        p.set_bend(0, 0.0, 0);
        p.advance(0, m.active(), &m);
        assert_eq!(p.offset(0), 0.0);
        // Four segments later, the first bend: the note has sounded unbent since it landed, so it ramps, over four
        // segments.
        p.set_bend(0, 1.0, 4 * SEG as u64);
        p.advance(4 * SEG as u64, m.active(), &m);
        assert_eq!(p.offset(0), 0.25);
        for (k, want) in [(5, 0.5), (6, 0.75), (7, 1.0), (8, 1.0)] {
            p.advance(k * SEG as u64, m.active(), &m);
            assert_eq!(p.offset(0), want, "segment {k}");
        }
        // A long pause: the ramp is capped at 15 segments.
        p.set_bend(0, -2.0, 1000 * SEG as u64);
        p.advance(1000 * SEG as u64, m.active(), &m);
        assert_eq!(p.offset(0), 1.0 + (-3.0 / 15.0));
        for k in 1..15 {
            p.advance((1000 + k) * SEG as u64, m.active(), &m);
        }
        assert_eq!(p.offset(0), -2.0, "lands exactly");
    }

    #[test]
    fn a_landing_jumps_to_the_target_and_forgets_the_note_offset() {
        let a = NoteKey::new(60, 7);
        let m = manager_with(&[a]);
        let mut p = PitchOffsets::new(48_000.0);
        p.set_bend(0, 0.5, 0);
        p.land(0, 0);
        p.set_note(NoteKey::note_id(7), 0.25, &m, 0);
        p.advance(0, m.active(), &m);
        assert_eq!((p.prev[0], p.offset(0)), (0.75, 0.75), "starts bent");
        p.land(0, 64);
        p.advance(64, m.active(), &m);
        assert_eq!(
            p.offset(0),
            0.5,
            "a new note keeps the bend, not the note offset"
        );
        assert_eq!(p.note_offset(0), 0.0);
    }

    #[test]
    fn channels_and_note_ids_address_their_own_voices() {
        let on = |channel, key, id| NoteKey {
            port: 0,
            channel,
            key,
            note_id: id,
        };
        let m = manager_with(&[on(0, 60, 1), on(1, 64, 2), on(1, 67, 3)]);
        let mut p = PitchOffsets::new(48_000.0);
        for v in 0..3 {
            p.land(v, 0);
        }
        p.set_bend(1, 1.0, 0);
        p.set_note(NoteKey::note_id(3), 0.5, &m, 0);
        p.set_note(NoteKey::note_id(99), 9.0, &m, 0);
        p.advance(0, m.active(), &m);
        assert_eq!([p.offset(0), p.offset(1), p.offset(2)], [0.0, 1.0, 1.5]);
        p.set_bend(-1, 200.0, 32 * SEG as u64);
        p.advance(32 * SEG as u64, m.active(), &m);
        for _ in 0..20 {
            p.advance(64 * SEG as u64, m.active(), &m);
        }
        assert_eq!(p.offset(0), 96.0, "clamped");
        assert_eq!(p.offset(2), 96.0, "the sum is clamped too");
    }
}
