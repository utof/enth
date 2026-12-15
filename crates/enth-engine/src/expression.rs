//! Per-note expression (lane MPE): the note's pressure and timbre, and the MPE zones that decide how a MIDI channel's
//! values reach the notes on it. The pitch offsets ([`crate::pitch`]) run on the same [`Lane`].
//!
//! **A lane** holds one value per MIDI channel (channel state: it moves every note on the channel, playing or started
//! later, until the next value on that channel or [`Engine::reset`](crate::Engine::reset)) and one per voice (the
//! note's own value: CLAP note expressions, MIDI polyphonic key pressure, one note of an offline performance; it
//! starts at 0 whenever a note lands on a voice and is forgotten when the voice ends). What a voice hears is their
//! sum, clamped to the lane's range, reached by the same ramp as the pitch (a straight line over the time since the
//! voice's previous change, at least one segment and at most 10 ms; a note that lands jumps to its value).
//!
//! **Zones** ([`Zones`], set by [`EventKind::MpeZones`](crate::EventKind::MpeZones)). With no zone (the default, and
//! after a reset) every channel is a plain channel: a voice hears `channel + note`, in its release too: exactly the
//! engine before lane MPE. Inside an MPE zone ([MPE v1.0](https://midimpe.neocities.org/rp53spec.pdf) §2.1) a
//! voice on a **member** channel hears `master + (member + note)`: the zone's master channel moves every note of
//! the zone, released ones included (§3.3.3), and the member channel's own value is **frozen at the note-off**
//! (§3.3: "the note will cease to be affected by Pitch Bend messages on its Channel after the Note Off message", and
//! "Channel Pressure and all other per-note control messages work this way too"). A note that starts on a member
//! channel starts from that channel's current value and the master's. A note on the master channel itself hears the
//! master as a plain channel. The engine only applies the layout it is given; what a MIDI stream means (RPN 6, the
//! ranges, which zone wins) is [`crate::midi`]'s.
//!
//! **Pressure** runs 0–1 (0 at rest) and **timbre** −1..1 (0 at rest: MIDI CC 74 = 64, MPE's "Initial-64",
//! §3.3.5); both are per-voice modulation sources (`pressure`, `timbre`) read once per segment, at the end of the
//! segment's ramp. **Same bits without them:** a lane sleeps until its first non-zero value after construction or
//! reset, and a sleeping lane writes nothing, so a render without expression events (or with values at rest only,
//! as a host sends to centre a controller) is what it was before this module existed.
//!
//! Fixed-size state; nothing allocates.

use crate::event::NoteKey;
use crate::module::{MAX_VOICES, NoteState, SEG, VoiceIdx};
use crate::voice::{VoiceManager, VoiceState};

/// MIDI channels.
pub const CHANNELS: usize = 16;

/// The longest ramp to a new value, in milliseconds (the macros' and the mod wheel's smoothing time).
pub const RAMP_MS: f32 = 10.0;

/// The MPE zone layout: how many member channels the lower zone (master channel 1, index 0; members from channel 2
/// up) and the upper zone (master channel 16, index 15; members from channel 15 down) have. 0 switches a zone off;
/// both 0 (the default) is no MPE. A channel claimed by both zones (a layout [`crate::midi`] never sends) belongs to
/// the lower one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Zones {
    /// Member channels of the lower zone, 0–15.
    pub lower: u8,
    /// Member channels of the upper zone, 0–15.
    pub upper: u8,
}

/// What a MIDI channel is under a [`Zones`] layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Outside every zone (every channel when MPE is off).
    Plain,
    /// A zone's master channel (index 0 or 15).
    Master,
    /// A member channel of the zone whose master is channel index `master`.
    Member {
        /// The master channel's index (0 or 15).
        master: u8,
    },
}

impl Zones {
    /// No MPE.
    pub const OFF: Zones = Zones { lower: 0, upper: 0 };

    /// The MPE specification's power-on recommendation: the lower zone with 15 member channels (2–16).
    pub const LOWER_15: Zones = Zones {
        lower: 15,
        upper: 0,
    };

    /// No zone is active.
    #[must_use]
    pub const fn is_off(self) -> bool {
        self.lower == 0 && self.upper == 0
    }

    /// What channel index `channel` (0–15) is; [`Role::Plain`] for any other.
    #[must_use]
    pub const fn role(self, channel: usize) -> Role {
        let lower = if self.lower > 15 { 15 } else { self.lower } as usize;
        let upper = if self.upper > 15 { 15 } else { self.upper } as usize;
        if lower > 0 {
            if channel == 0 {
                return Role::Master;
            }
            if channel >= 1 && channel <= lower {
                return Role::Member { master: 0 };
            }
        }
        if upper > 0 {
            if channel == 15 {
                return Role::Master;
            }
            if channel >= 15 - upper && channel <= 14 {
                return Role::Member { master: 15 };
            }
        }
        Role::Plain
    }
}

/// A value event's value: clamped to `lo..=hi`; `None` for NaN.
fn sanitize(value: f32, lo: f32, hi: f32) -> Option<f32> {
    (!value.is_nan()).then(|| value.clamp(lo, hi))
}

/// One expression dimension (pitch offset, pressure or timbre): channel values, note values, the member values frozen
/// at a note-off, and each voice's ramp (see the module docs).
#[derive(Clone, Debug)]
pub struct Lane {
    /// Each MIDI channel's value.
    chan: [f32; CHANNELS],
    /// Each voice's own value.
    pub(crate) note: [f32; MAX_VOICES],
    /// Each voice's member-channel value: its channel's while the key is held, then frozen (MPE members only).
    member: [f32; MAX_VOICES],
    /// The target each voice's ramp aims at.
    target: [f32; MAX_VOICES],
    /// The value at the start of this segment.
    pub(crate) prev: [f32; MAX_VOICES],
    /// The value at the end of this segment.
    pub(crate) cur: [f32; MAX_VOICES],
    step: [f32; MAX_VOICES],
    /// Segments of ramp left.
    left: [u32; MAX_VOICES],
    /// The frame of the voice's last target change or landing.
    since: [u64; MAX_VOICES],
    /// A note landed on the voice at this segment's start: jump to the target.
    landed: [bool; MAX_VOICES],
    /// The longest ramp, in segments.
    max_segments: u32,
    /// A non-zero value arrived since construction or reset.
    active: bool,
    lo: f32,
    hi: f32,
}

impl Lane {
    /// A lane at rest (every value 0) whose values and sums are clamped to `lo..=hi`, for a plan at `sample_rate`.
    #[must_use]
    pub fn new(sample_rate: f32, lo: f32, hi: f32) -> Self {
        let n = f64::from(RAMP_MS) * f64::from(sample_rate) / 1000.0 / SEG as f64;
        Self {
            chan: [0.0; CHANNELS],
            note: [0.0; MAX_VOICES],
            member: [0.0; MAX_VOICES],
            target: [0.0; MAX_VOICES],
            prev: [0.0; MAX_VOICES],
            cur: [0.0; MAX_VOICES],
            step: [0.0; MAX_VOICES],
            left: [0; MAX_VOICES],
            since: [0; MAX_VOICES],
            landed: [false; MAX_VOICES],
            max_segments: n.round().clamp(1.0, 1e6) as u32,
            active: false,
            lo,
            hi,
        }
    }

    /// Whether a non-zero value has arrived since construction or reset.
    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The longest ramp, in segments.
    #[must_use]
    pub fn max_segments(&self) -> u32 {
        self.max_segments
    }

    /// MIDI channel `channel`'s value (0–15); 0 for any other channel.
    #[must_use]
    pub fn channel(&self, channel: usize) -> f32 {
        self.chan.get(channel).copied().unwrap_or(0.0)
    }

    /// Voice `v`'s value at the end of the last segment.
    #[must_use]
    pub fn value(&self, v: VoiceIdx) -> f32 {
        self.cur.get(v).copied().unwrap_or(0.0)
    }

    /// Voice `v`'s own (note) value.
    #[must_use]
    pub fn note_value(&self, v: VoiceIdx) -> f32 {
        self.note.get(v).copied().unwrap_or(0.0)
    }

    /// Channel `channel` (0–15, or −1 for all) takes `value` in the segment starting at `frame` (clamped; NaN and
    /// other channels are ignored). A value of 0 on a sleeping lane changes nothing and does not wake it.
    pub fn set_channel(&mut self, channel: i16, value: f32, frame: u64) {
        let Some(s) = sanitize(value, self.lo, self.hi) else {
            return;
        };
        if !(0..=15).contains(&channel) && channel != -1 {
            return;
        }
        if !self.wake(s, frame) {
            return;
        }
        match channel {
            -1 => self.chan = [s; CHANNELS],
            _ => self.chan[channel as usize] = s,
        }
    }

    /// Every playing voice whose note `key` matches takes the own value `value` in the segment starting at `frame`
    /// (clamped; NaN is ignored; 0 on a sleeping lane changes nothing).
    pub fn set_note(&mut self, key: NoteKey, value: f32, voices: &VoiceManager, frame: u64) {
        let Some(s) = sanitize(value, self.lo, self.hi) else {
            return;
        };
        if !self.wake(s, frame) {
            return;
        }
        for &v in voices.active() {
            if voices.state(v) != VoiceState::Free && key.matches(&voices.key(v)) {
                self.note[v] = s;
            }
        }
    }

    /// Before a value `s` is set in the segment starting at `frame`: `false` when it changes nothing (0 while
    /// asleep). The first non-zero value wakes the lane. A voice that landed before this segment has been sounding at
    /// rest, so it ramps to its new target like any change; one that landed in this segment still starts at its
    /// target.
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

    /// A note landed on voice `v` at the segment starting at `frame`: its own value returns to 0 and the voice jumps
    /// to its target at this segment's start.
    pub fn land(&mut self, v: VoiceIdx, frame: u64) {
        if v < MAX_VOICES {
            self.note[v] = 0.0;
            self.landed[v] = true;
            self.since[v] = frame;
        }
    }

    /// Voice `v`'s key went up while it played on MIDI channel `channel`: its member value freezes at the channel's
    /// value now (used only while the channel is an MPE member channel).
    pub fn release(&mut self, v: VoiceIdx, channel: i16) {
        if v < MAX_VOICES {
            self.member[v] = self.channel(usize::try_from(channel).unwrap_or(usize::MAX));
        }
    }

    /// Advance every active voice's value by the segment starting at `frame` (after the segment's events), under the
    /// zone layout `zones`.
    pub fn advance(
        &mut self,
        frame: u64,
        active: &[VoiceIdx],
        voices: &VoiceManager,
        zones: Zones,
    ) {
        if !self.active {
            return;
        }
        for &v in active {
            let channel = usize::try_from(voices.key(v).channel).unwrap_or(usize::MAX);
            let target = match zones.role(channel) {
                Role::Member { master } => {
                    if voices.state(v) == VoiceState::Held {
                        self.member[v] = self.channel(channel);
                    }
                    (self.channel(usize::from(master)) + (self.member[v] + self.note[v]))
                        .clamp(self.lo, self.hi)
                }
                Role::Plain | Role::Master => {
                    (self.channel(channel) + self.note[v]).clamp(self.lo, self.hi)
                }
            };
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
}

/// The largest pressure (a note pressed fully).
pub const MAX_PRESSURE: f32 = 1.0;

/// The engine's pressure and timbre lanes (see the module docs).
#[derive(Clone, Debug)]
pub struct Expression {
    /// Pressure, 0–1.
    pub pressure: Lane,
    /// Timbre, −1..1.
    pub timbre: Lane,
}

impl Expression {
    /// Both lanes at rest, for a plan at `sample_rate`.
    #[must_use]
    pub fn new(sample_rate: f32) -> Self {
        Self {
            pressure: Lane::new(sample_rate, 0.0, MAX_PRESSURE),
            timbre: Lane::new(sample_rate, -1.0, 1.0),
        }
    }

    /// A note landed on voice `v` at `frame`.
    pub fn land(&mut self, v: VoiceIdx, frame: u64) {
        self.pressure.land(v, frame);
        self.timbre.land(v, frame);
    }

    /// Voice `v`'s key went up on `channel`.
    pub fn release(&mut self, v: VoiceIdx, channel: i16) {
        self.pressure.release(v, channel);
        self.timbre.release(v, channel);
    }

    /// Advance both lanes by the segment starting at `frame`.
    pub fn advance(
        &mut self,
        frame: u64,
        active: &[VoiceIdx],
        voices: &VoiceManager,
        zones: Zones,
    ) {
        self.pressure.advance(frame, active, voices, zones);
        self.timbre.advance(frame, active, voices, zones);
    }

    /// Write each voice's values at the end of this segment into `notes` (the `pressure` and `timbre` sources). A
    /// sleeping lane writes nothing (its values are 0).
    pub fn write(&self, notes: &mut NoteState) {
        if self.pressure.active {
            notes.pressure = self.pressure.cur;
        }
        if self.timbre.active {
            notes.timbre = self.timbre.cur;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::VoiceManager;

    fn on(channel: i16, key: i16, id: i32) -> NoteKey {
        NoteKey {
            port: 0,
            channel,
            key,
            note_id: id,
        }
    }

    #[test]
    fn zones_name_masters_and_members() {
        let z = Zones::LOWER_15;
        assert_eq!(z.role(0), Role::Master);
        assert_eq!(z.role(1), Role::Member { master: 0 });
        assert_eq!(z.role(15), Role::Member { master: 0 });
        assert_eq!(z.role(16), Role::Plain);
        let two = Zones { lower: 7, upper: 7 };
        assert_eq!(two.role(7), Role::Member { master: 0 });
        assert_eq!(two.role(8), Role::Member { master: 15 });
        assert_eq!(two.role(14), Role::Member { master: 15 });
        assert_eq!(two.role(15), Role::Master);
        let lower3 = Zones { lower: 3, upper: 0 };
        assert_eq!(lower3.role(4), Role::Plain);
        assert_eq!(lower3.role(15), Role::Plain);
        for c in 0..16 {
            assert_eq!(Zones::OFF.role(c), Role::Plain);
        }
    }

    fn manager(keys: &[NoteKey]) -> VoiceManager {
        let mut m = VoiceManager::new(16);
        for &k in keys {
            m.note_on(k, 0);
        }
        m
    }

    #[test]
    fn a_member_freezes_at_its_note_off_and_the_master_keeps_moving_it() {
        let a = on(1, 60, 1);
        let mut m = manager(&[a]);
        let mut lane = Lane::new(48_000.0, -96.0, 96.0);
        let z = Zones::LOWER_15;
        lane.land(0, 0);
        lane.set_channel(1, 1.0, 0);
        lane.advance(0, m.active(), &m, z);
        assert_eq!(lane.value(0), 1.0, "starts on its channel's value");
        // Note-off: the member value freezes at 1.0 even though a later member bend arrives in the same segment.
        lane.release(0, 1);
        let _ = m.note_off(a, |_| {});
        lane.set_channel(1, 5.0, 64);
        lane.set_channel(0, 0.5, 64);
        for k in 2..40u64 {
            lane.advance(k * SEG as u64, m.active(), &m, z);
        }
        assert_eq!(lane.value(0), 1.5, "member frozen at 1, master 0.5 added");
        // Without zones, the same voice follows its channel in its release (the engine before lane MPE).
        let mut plain = lane.clone();
        for k in 40..80u64 {
            plain.advance(k * SEG as u64, m.active(), &m, Zones::OFF);
        }
        assert_eq!(plain.value(0), 5.0);
    }

    #[test]
    fn a_sleeping_lane_writes_nothing_and_values_are_clamped() {
        let m = manager(&[on(0, 60, 0)]);
        let mut e = Expression::new(48_000.0);
        e.pressure.set_channel(0, 0.0, 0);
        e.timbre.set_channel(-1, 0.0, 0);
        assert!(!e.pressure.is_active() && !e.timbre.is_active());
        e.pressure.set_channel(0, 7.0, 0);
        e.timbre.set_channel(0, -9.0, 0);
        e.land(0, 0);
        e.advance(0, m.active(), &m, Zones::OFF);
        let mut notes = NoteState::new();
        e.write(&mut notes);
        assert_eq!((notes.pressure[0], notes.timbre[0]), (1.0, -1.0));
        e.pressure.set_note(on(0, 60, -1), 0.5, &m, 0);
        assert_eq!(e.pressure.note_value(0), 0.5);
        e.pressure.set_channel(0, f32::NAN, 0);
        assert_eq!(e.pressure.channel(0), 1.0, "NaN ignored");
    }
}
