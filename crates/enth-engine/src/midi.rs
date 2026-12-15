//! What a MIDI 1.0 stream's expression messages mean (lane MPE): one state machine shared by the plugin (live host
//! MIDI) and `enth perf from-midi` / `from-reaper` (a MIDI file or a REAPER item), so both turn the same bytes into
//! the same engine events. It reads controllers, bends and pressure only; notes go straight to the engine.
//!
//! - **Bend range, RPN 0** (on every channel): CC 101 = 0 and CC 100 = 0 select it, then CC 6 sets the range in
//!   semitones (the cents to 0) and CC 38 the cents (0–99). It wins over the instance's saved range on that channel
//!   until a reset; the saved range stays the default. Ranges clamp to 0–96 semitones. CC 101/100 = 127/127 (RPN
//!   null) closes the selection; an NRPN selection (CC 99/98) makes CC 6/38 ignored until an RPN is selected again;
//!   other RPNs are ignored. CC 96/97 (data increment/decrement) are ignored. A range change re-sends the channel's
//!   bend when it is not centred, so a note already bent moves to the new range's pitch.
//! - **MPE** ([MPE v1.0](https://midimpe.neocities.org/rp53spec.pdf)), off by default. The MPE Configuration
//!   Message (RPN 6, CC 101/100 = 0/6 then CC 6 = number of member channels) on channel 1 sets the lower zone
//!   (members from channel 2 up), on channel 16 the upper zone (members from channel 15 down); 0 members switches the
//!   zone off; on other channels it is ignored (§2.1.1). The newest message wins: a zone that would overlap shrinks,
//!   or switches off. Every channel whose role changes has its notes stopped and its controllers reset (§2.1.4); the
//!   configured zone's master range becomes 2 and its members' 48 (§2.4), and RPN 0 on any member channel sets the
//!   range of every member of its zone. The instance's saved MPE setting gives the layout at reset (the saved
//!   setting is a layout like an MCM's; a live MCM is not saved). Under MPE: CC 1, CC 121 (reset all controllers),
//!   CC 120 and CC 123 (all sound / notes off) received on a member channel are ignored (§2.3.1, Table 1); on the
//!   master, CC 121 resets and CC 120/123 stop the notes of the whole zone.
//! - **Outside MPE** CC 121 resets its own channel (bend, pressure, timbre, the RPN selection) and CC 120/123 are
//!   ignored, as before lane MPE.
//! - **Pressure** is channel pressure (`Dn`) and polyphonic key pressure (`An`), `raw / 127`; **timbre** is CC 74,
//!   64 being 0 ([`timbre_value`]). Both reach the engine as [`EventKind::ChannelPressure`] /
//!   [`EventKind::ChannelTimbre`] / [`EventKind::NotePressure`]; how a zone's master and member values combine is the
//!   engine's ([`crate::expression`]).
//!
//! The state machine emits [`Out`]s through a callback; one input never emits more than [`MAX_OUT`]. Fixed-size
//! state; nothing allocates.

use crate::event::{EventKind, NoteKey};
use crate::expression::{CHANNELS, Role, Zones};
use crate::pitch::{BEND_CENTRE, BEND_MAX, MAX_OFFSET, bend_semitones};

/// A zone master channel's bend range after an MPE Configuration Message, semitones (MPE §2.4).
pub const MASTER_RANGE: f32 = 2.0;

/// A zone member channel's bend range after an MPE Configuration Message, semitones (MPE §2.4).
pub const MEMBER_RANGE: f32 = 48.0;

/// CC 74 at rest (MPE's "Initial-64", §3.3.5): timbre 0.
pub const TIMBRE_REST: u8 = 64;

/// The most [`Out`]s one call of [`MidiState`] emits (a layout change: every channel's notes off, its bend,
/// pressure and timbre reset, the zones, and the re-sent bends of a range change).
pub const MAX_OUT: usize = 6 * CHANNELS;

/// The bend-range RPN (RPN 0).
const RPN_BEND_RANGE: [u8; 2] = [0, 0];
/// The MPE Configuration Message RPN (RPN 6).
const RPN_MPE: [u8; 2] = [0, 6];
/// RPN null: no parameter selected.
const RPN_NULL: [u8; 2] = [127, 127];

/// Controller numbers.
mod cc {
    pub const MOD_WHEEL: u8 = 1;
    pub const DATA_MSB: u8 = 6;
    pub const DATA_LSB: u8 = 38;
    pub const TIMBRE: u8 = 74;
    pub const NRPN_LSB: u8 = 98;
    pub const NRPN_MSB: u8 = 99;
    pub const RPN_LSB: u8 = 100;
    pub const RPN_MSB: u8 = 101;
    pub const ALL_SOUND_OFF: u8 = 120;
    pub const RESET_ALL: u8 = 121;
    pub const ALL_NOTES_OFF: u8 = 123;
}

/// A 7-bit pressure (channel or key pressure) as the engine's 0–1: `raw / 127` (nice-plug's own float for it).
#[must_use]
pub fn pressure_value(raw: u8) -> f32 {
    f32::from(raw.min(127)) / 127.0
}

/// A 7-bit CC 74 as the engine's timbre: 64 is 0, 0 is exactly −1 and 127 exactly +1 (`(raw − 64) / 64` below the
/// centre, `(raw − 64) / 63` above it, like a pitch bend).
#[must_use]
pub fn timbre_value(raw: u8) -> f32 {
    let r = raw.min(127);
    if r >= TIMBRE_REST {
        f32::from(r - TIMBRE_REST) / 63.0
    } else {
        (f32::from(r) - 64.0) / 64.0
    }
}

/// The 7-bit pressure nearest to `value` (0–1, clamped; NaN is 0): the inverse of [`pressure_value`].
#[must_use]
pub fn pressure_raw(value: f64) -> u8 {
    if value.is_nan() {
        return 0;
    }
    (value.clamp(0.0, 1.0) * 127.0).round() as u8
}

/// The 7-bit CC 74 nearest to the timbre `value` (−1..1, clamped; NaN is 64): the inverse of [`timbre_value`].
#[must_use]
pub fn timbre_raw(value: f64) -> u8 {
    if value.is_nan() {
        return TIMBRE_REST;
    }
    let v = value.clamp(-1.0, 1.0);
    let steps = if v < 0.0 { 64.0 } else { 63.0 };
    (64.0 + (v * steps).round()).clamp(0.0, 127.0) as u8
}

/// A 0–1 controller value (nice-plug's `cc / 127`) as the 7-bit value it came from (NaN is 0).
#[must_use]
pub fn unit_raw(value: f32) -> u8 {
    if value.is_nan() {
        return 0;
    }
    (value.clamp(0.0, 1.0) * 127.0).round() as u8
}

/// One thing the state machine tells the engine (see [`Out::kind`]). Channels are 0–15, or −1 for every channel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Out {
    /// A channel's bend: the 14-bit value and the channel's range in semitones.
    Bend {
        /// MIDI channel 0–15, or −1.
        channel: i16,
        /// 14-bit bend, 8,192 at rest.
        raw: u16,
        /// The channel's range, semitones.
        range: f32,
    },
    /// A channel's pressure.
    Pressure {
        /// MIDI channel 0–15, or −1.
        channel: i16,
        /// 7-bit pressure.
        raw: u8,
    },
    /// A channel's CC 74.
    Timbre {
        /// MIDI channel 0–15, or −1.
        channel: i16,
        /// 7-bit CC 74, 64 at rest.
        raw: u8,
    },
    /// Polyphonic key pressure on one key.
    KeyPressure {
        /// MIDI channel 0–15.
        channel: i16,
        /// MIDI key.
        key: i16,
        /// 7-bit pressure.
        raw: u8,
    },
    /// The mod wheel (CC 1), as given.
    ModWheel {
        /// 0–1.
        value: f32,
    },
    /// Release every note on a channel.
    NotesOff {
        /// MIDI channel 0–15.
        channel: i16,
    },
    /// A new MPE zone layout.
    Zones(Zones),
}

impl Out {
    /// The engine event, with notes on `port`.
    #[must_use]
    pub fn kind(self, port: i16) -> EventKind {
        match self {
            Out::Bend {
                channel,
                raw,
                range,
            } => EventKind::Bend {
                channel,
                semitones: bend_semitones(raw, range),
            },
            Out::Pressure { channel, raw } => EventKind::ChannelPressure {
                channel,
                value: pressure_value(raw),
            },
            Out::Timbre { channel, raw } => EventKind::ChannelTimbre {
                channel,
                value: timbre_value(raw),
            },
            Out::KeyPressure { channel, key, raw } => EventKind::NotePressure {
                key: NoteKey {
                    port,
                    channel,
                    key,
                    note_id: -1,
                },
                value: pressure_value(raw),
            },
            Out::ModWheel { value } => EventKind::ModWheel { value },
            Out::NotesOff { channel } => EventKind::NoteOff {
                key: NoteKey {
                    port,
                    channel,
                    key: -1,
                    note_id: -1,
                },
                velocity: 0.0,
            },
            Out::Zones(zones) => EventKind::MpeZones { zones },
        }
    }
}

/// The MIDI expression state of one instance or one imported stream (see the module docs).
#[derive(Clone, Debug)]
pub struct MidiState {
    /// The instance's saved bend range, semitones (plain channels without an RPN 0 of their own).
    default_range: f32,
    /// The instance's saved MPE layout (the layout at reset).
    saved: Zones,
    /// The layout in force.
    zones: Zones,
    /// The layout the engine was last told.
    told: Zones,
    /// Each channel's bend range, semitones.
    range: [f32; CHANNELS],
    /// The channel's range came from an RPN 0 (it outlives a change of the saved default).
    own_range: [bool; CHANNELS],
    /// The selected RPN (MSB, LSB).
    rpn: [[u8; 2]; CHANNELS],
    /// An NRPN is selected: data entry is not ours.
    nrpn: [bool; CHANNELS],
    /// Each channel's 14-bit bend.
    bend: [u16; CHANNELS],
    /// Each channel's pressure.
    pressure: [u8; CHANNELS],
    /// Each channel's CC 74.
    timbre: [u8; CHANNELS],
}

/// A channel number that is a MIDI channel.
fn index(channel: u8) -> Option<usize> {
    let c = usize::from(channel);
    (c < CHANNELS).then_some(c)
}

impl MidiState {
    /// At reset, for an instance whose saved bend range is `default_range` semitones and saved MPE layout `saved`
    /// ([`Zones::OFF`]: no MPE). The engine is assumed reset too: the next [`MidiState::sync`] tells it the layout.
    #[must_use]
    pub fn new(default_range: f32, saved: Zones) -> Self {
        let mut s = Self {
            default_range,
            saved,
            zones: saved,
            told: Zones::OFF,
            range: [0.0; CHANNELS],
            own_range: [false; CHANNELS],
            rpn: [RPN_NULL; CHANNELS],
            nrpn: [false; CHANNELS],
            bend: [BEND_CENTRE; CHANNELS],
            pressure: [0; CHANNELS],
            timbre: [TIMBRE_REST; CHANNELS],
        };
        for c in 0..CHANNELS {
            s.range[c] = s.role_range(saved.role(c));
        }
        s
    }

    /// Back to the saved settings (the engine was reset: no notes, every value at rest, no zones).
    pub fn reset(&mut self) {
        *self = Self::new(self.default_range, self.saved);
    }

    /// The layout in force.
    #[must_use]
    pub fn zones(&self) -> Zones {
        self.zones
    }

    /// Channel `channel`'s bend range, semitones (0 for a channel out of range).
    #[must_use]
    pub fn range(&self, channel: usize) -> f32 {
        self.range.get(channel).copied().unwrap_or(0.0)
    }

    /// The range a channel of role `role` starts with.
    fn role_range(&self, role: Role) -> f32 {
        match role {
            Role::Plain => self.default_range.clamp(0.0, MAX_OFFSET),
            Role::Master => MASTER_RANGE,
            Role::Member { .. } => MEMBER_RANGE,
        }
    }

    /// Follow the instance's saved settings (call before each block's host events, and once after a reset): a new
    /// saved range reaches the plain channels without an RPN 0 of their own; a new saved layout applies as an MCM for
    /// both zones would; and a reset engine hears the layout again.
    pub fn sync(&mut self, default_range: f32, saved: Zones, emit: &mut impl FnMut(Out)) {
        if saved != self.saved {
            self.saved = saved;
            self.apply_zones(saved, [true, true], emit);
        }
        if default_range.to_bits() != self.default_range.to_bits() {
            self.default_range = default_range;
            for c in 0..CHANNELS {
                if self.zones.role(c) == Role::Plain && !self.own_range[c] {
                    self.set_range(c, self.role_range(Role::Plain), emit);
                }
            }
        }
        if self.told != self.zones {
            self.told = self.zones;
            emit(Out::Zones(self.zones));
        }
    }

    /// The host's transport started: every channel's bend, pressure and timbre return to rest (a value left where
    /// playback stopped never moves the first notes; one the host chases at the start still wins).
    pub fn transport_start(&mut self, emit: &mut impl FnMut(Out)) {
        self.bend = [BEND_CENTRE; CHANNELS];
        self.pressure = [0; CHANNELS];
        self.timbre = [TIMBRE_REST; CHANNELS];
        emit(Out::Bend {
            channel: -1,
            raw: BEND_CENTRE,
            range: self.default_range,
        });
        emit(Out::Pressure {
            channel: -1,
            raw: 0,
        });
        emit(Out::Timbre {
            channel: -1,
            raw: TIMBRE_REST,
        });
    }

    /// A 3-byte (or 2-byte) MIDI channel message: control change, pitch bend, channel pressure and polyphonic key
    /// pressure are read; anything else (notes, program change, system messages) is ignored.
    pub fn message(&mut self, bytes: &[u8], emit: &mut impl FnMut(Out)) {
        let [status, d1, rest @ ..] = bytes else {
            return;
        };
        let d2 = rest.first().copied().unwrap_or(0) & 0x7f;
        let d1 = d1 & 0x7f;
        let channel = status & 0x0f;
        match status & 0xf0 {
            0xa0 => self.key_pressure(channel, d1, d2, emit),
            0xb0 => self.control(channel, d1, f32::from(d2) / 127.0, emit),
            0xd0 => self.channel_pressure(channel, d1, emit),
            0xe0 => self.pitch_bend(channel, u16::from(d1) | (u16::from(d2) << 7), emit),
            _ => {}
        }
    }

    /// MIDI pitch bend: `raw` 0–16,383 (8,192 at rest).
    pub fn pitch_bend(&mut self, channel: u8, raw: u16, emit: &mut impl FnMut(Out)) {
        let Some(c) = index(channel) else { return };
        let raw = raw.min(BEND_MAX);
        self.bend[c] = raw;
        emit(Out::Bend {
            channel: i16::from(channel),
            raw,
            range: self.range[c],
        });
    }

    /// MIDI channel pressure, 7-bit.
    pub fn channel_pressure(&mut self, channel: u8, raw: u8, emit: &mut impl FnMut(Out)) {
        let Some(c) = index(channel) else { return };
        self.pressure[c] = raw.min(127);
        emit(Out::Pressure {
            channel: i16::from(channel),
            raw: self.pressure[c],
        });
    }

    /// MIDI polyphonic key pressure, 7-bit.
    pub fn key_pressure(&mut self, channel: u8, key: u8, raw: u8, emit: &mut impl FnMut(Out)) {
        if index(channel).is_none() {
            return;
        }
        emit(Out::KeyPressure {
            channel: i16::from(channel),
            key: i16::from(key.min(127)),
            raw: raw.min(127),
        });
    }

    /// A control change; `value` is 0–1 (`cc / 127`, as nice-plug gives it). The mod wheel keeps the value as given;
    /// every other controller is read as its 7-bit value.
    pub fn control(&mut self, channel: u8, number: u8, value: f32, emit: &mut impl FnMut(Out)) {
        let Some(c) = index(channel) else { return };
        let raw = unit_raw(value);
        let role = self.zones.role(c);
        let member = matches!(role, Role::Member { .. });
        match number {
            cc::MOD_WHEEL => {
                if !member {
                    emit(Out::ModWheel { value });
                }
            }
            cc::TIMBRE => {
                self.timbre[c] = raw;
                emit(Out::Timbre {
                    channel: i16::from(channel),
                    raw,
                });
            }
            cc::RPN_MSB => {
                self.rpn[c][0] = raw;
                self.nrpn[c] = false;
            }
            cc::RPN_LSB => {
                self.rpn[c][1] = raw;
                self.nrpn[c] = false;
            }
            cc::NRPN_MSB | cc::NRPN_LSB => self.nrpn[c] = true,
            cc::DATA_MSB => self.data(c, Some(raw), None, emit),
            cc::DATA_LSB => self.data(c, None, Some(raw), emit),
            cc::RESET_ALL => match role {
                Role::Member { .. } => {}
                Role::Plain => self.reset_controllers(c, emit),
                Role::Master => {
                    for z in 0..CHANNELS {
                        if self.in_zone(z, c) {
                            self.reset_controllers(z, emit);
                        }
                    }
                }
            },
            cc::ALL_NOTES_OFF | cc::ALL_SOUND_OFF if role == Role::Master => {
                for z in 0..CHANNELS {
                    if self.in_zone(z, c) {
                        emit(Out::NotesOff { channel: z as i16 });
                    }
                }
            }
            _ => {}
        }
    }

    /// Channel `c` belongs to the zone whose master is `master` (the master itself included).
    fn in_zone(&self, c: usize, master: usize) -> bool {
        c == master
            || self.zones.role(c)
                == Role::Member {
                    master: master as u8,
                }
    }

    /// CC 121 on channel `c`: bend, pressure and timbre to rest, the RPN selection to null (RP-015). The values are
    /// sent even when already at rest (the MIDI message says so; a value at rest changes nothing in the engine).
    fn reset_controllers(&mut self, c: usize, emit: &mut impl FnMut(Out)) {
        let channel = c as i16;
        self.bend[c] = BEND_CENTRE;
        self.pressure[c] = 0;
        self.timbre[c] = TIMBRE_REST;
        self.rpn[c] = RPN_NULL;
        self.nrpn[c] = false;
        emit(Out::Bend {
            channel,
            raw: BEND_CENTRE,
            range: self.range[c],
        });
        emit(Out::Pressure { channel, raw: 0 });
        emit(Out::Timbre {
            channel,
            raw: TIMBRE_REST,
        });
    }

    /// Data entry (CC 6 = `msb`, CC 38 = `lsb`) for the RPN selected on channel `c`.
    fn data(&mut self, c: usize, msb: Option<u8>, lsb: Option<u8>, emit: &mut impl FnMut(Out)) {
        if self.nrpn[c] {
            return;
        }
        match self.rpn[c] {
            RPN_BEND_RANGE => {
                let range = match (msb, lsb) {
                    (Some(semitones), _) => f32::from(semitones),
                    (None, Some(cents)) => {
                        // Truncation of a value that is whole semitones plus hundredths: the semitones.
                        self.range[c].trunc() + f32::from(cents.min(99)) / 100.0
                    }
                    (None, None) => return,
                }
                .min(MAX_OFFSET);
                match self.zones.role(c) {
                    Role::Member { master } => {
                        for z in 0..CHANNELS {
                            if self.zones.role(z) == (Role::Member { master }) {
                                self.own_range[z] = true;
                                self.set_range(z, range, emit);
                            }
                        }
                    }
                    Role::Plain | Role::Master => {
                        self.own_range[c] = true;
                        self.set_range(c, range, emit);
                    }
                }
            }
            RPN_MPE => {
                if let Some(members) = msb {
                    self.configure(c, members, emit);
                }
            }
            _ => {}
        }
    }

    /// Channel `c`'s range becomes `range`; its bend is re-sent when it is not centred.
    fn set_range(&mut self, c: usize, range: f32, emit: &mut impl FnMut(Out)) {
        if self.range[c].to_bits() == range.to_bits() {
            return;
        }
        self.range[c] = range;
        if self.bend[c] != BEND_CENTRE {
            emit(Out::Bend {
                channel: c as i16,
                raw: self.bend[c],
                range,
            });
        }
    }

    /// An MPE Configuration Message on channel `c` for `members` member channels (§2.1.1): only channels 1 and 16
    /// (indices 0 and 15) configure a zone. The newest zone wins: the other one shrinks to fit, or switches off.
    fn configure(&mut self, c: usize, members: u8, emit: &mut impl FnMut(Out)) {
        let m = members.min(15);
        let mut z = self.zones;
        let which = match c {
            0 => {
                z.lower = m;
                if z.lower + z.upper > 14 {
                    z.upper = 14u8.saturating_sub(z.lower);
                }
                [true, false]
            }
            15 => {
                z.upper = m;
                if z.lower + z.upper > 14 {
                    z.lower = 14u8.saturating_sub(z.upper);
                }
                [false, true]
            }
            _ => return,
        };
        self.apply_zones(z, which, emit);
    }

    /// The layout becomes `new`. Every channel whose role changes has its notes stopped and its controllers reset
    /// (§2.1.4) and starts from its new role's range; the zones flagged in `fresh` (lower, upper) take the MCM ranges
    /// (§2.4) on every channel.
    fn apply_zones(&mut self, new: Zones, fresh: [bool; 2], emit: &mut impl FnMut(Out)) {
        let old = self.zones;
        for c in 0..CHANNELS {
            if old.role(c) != new.role(c) {
                emit(Out::NotesOff { channel: c as i16 });
            }
        }
        self.zones = new;
        if self.told != new {
            self.told = new;
            emit(Out::Zones(new));
        }
        for c in 0..CHANNELS {
            let role = new.role(c);
            let zone_fresh = match role {
                Role::Plain => false,
                Role::Master => fresh[usize::from(c == 15)],
                Role::Member { master } => fresh[usize::from(master == 15)],
            };
            if old.role(c) != role {
                let channel = c as i16;
                if self.bend[c] != BEND_CENTRE {
                    self.bend[c] = BEND_CENTRE;
                    emit(Out::Bend {
                        channel,
                        raw: BEND_CENTRE,
                        range: self.range[c],
                    });
                }
                if self.pressure[c] != 0 {
                    self.pressure[c] = 0;
                    emit(Out::Pressure { channel, raw: 0 });
                }
                if self.timbre[c] != TIMBRE_REST {
                    self.timbre[c] = TIMBRE_REST;
                    emit(Out::Timbre {
                        channel,
                        raw: TIMBRE_REST,
                    });
                }
            }
            if old.role(c) != role || zone_fresh {
                self.own_range[c] = false;
                self.set_range(c, self.role_range(role), emit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feed `bytes` (whole MIDI messages, running status not used) and collect the outputs.
    fn feed(s: &mut MidiState, bytes: &[u8]) -> Vec<Out> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let len = match bytes[i] & 0xf0 {
                0xc0 | 0xd0 => 2,
                _ => 3,
            };
            let msg = &bytes[i..(i + len).min(bytes.len())];
            let mut n = 0;
            s.message(msg, &mut |o| {
                n += 1;
                out.push(o);
            });
            assert!(n <= MAX_OUT, "{n} outputs for {msg:02x?}");
            i += len;
        }
        out
    }

    fn bends(out: &[Out]) -> Vec<(i16, f32)> {
        out.iter()
            .filter_map(|o| match *o {
                Out::Bend {
                    channel,
                    raw,
                    range,
                } => Some((channel, bend_semitones(raw, range))),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn values_map_onto_the_engine_and_back() {
        assert_eq!(pressure_value(0), 0.0);
        assert_eq!(pressure_value(127), 1.0);
        assert_eq!(timbre_value(0), -1.0);
        assert_eq!(timbre_value(64), 0.0);
        assert_eq!(timbre_value(127), 1.0);
        for raw in 0..=127u8 {
            // nice-plug's float for a CC is `raw as f32 / 127.0`.
            assert_eq!(pressure_value(raw), f32::from(raw) / 127.0);
            assert_eq!(unit_raw(f32::from(raw) / 127.0), raw);
            assert_eq!(pressure_raw(f64::from(pressure_value(raw))), raw);
            assert_eq!(timbre_raw(f64::from(timbre_value(raw))), raw, "{raw}");
        }
        assert_eq!(timbre_raw(f64::NAN), 64);
        assert_eq!(pressure_raw(2.0), 127);
    }

    #[test]
    fn rpn_0_sets_the_channels_range_in_semitones_and_cents() {
        let mut s = MidiState::new(2.0, Zones::OFF);
        // Bend channel 3 fully up at range 2.
        assert_eq!(bends(&feed(&mut s, &[0xE3, 0x7F, 0x7F])), [(3, 2.0)]);
        // RPN 0 = 12 semitones on channel 3: the held bend is re-sent at the new range.
        let out = feed(&mut s, &[0xB3, 101, 0, 0xB3, 100, 0, 0xB3, 6, 12]);
        assert_eq!(bends(&out), [(3, 12.0)]);
        assert_eq!(s.range(3), 12.0);
        // CC 38 = 50 cents.
        assert_eq!(bends(&feed(&mut s, &[0xB3, 38, 50])), [(3, 12.5)]);
        // Other channels keep the saved range.
        assert_eq!(s.range(4), 2.0);
        // RPN null closes the selection: data entry no longer changes the range.
        assert_eq!(
            feed(&mut s, &[0xB3, 101, 127, 0xB3, 100, 127, 0xB3, 6, 24]),
            []
        );
        assert_eq!(s.range(3), 12.5);
        // An NRPN selection: data entry is not ours.
        feed(&mut s, &[0xB3, 99, 0, 0xB3, 98, 0, 0xB3, 6, 24]);
        assert_eq!(s.range(3), 12.5);
        // Ranges clamp at 96.
        feed(&mut s, &[0xB3, 101, 0, 0xB3, 100, 0, 0xB3, 6, 127]);
        assert_eq!(s.range(3), 96.0);
        // A new saved range moves the plain channels without an RPN 0 of their own.
        let mut out = Vec::new();
        feed(&mut s, &[0xE5, 0x00, 0x00]);
        s.sync(12.0, Zones::OFF, &mut |o| out.push(o));
        assert_eq!(bends(&out), [(5, -12.0)]);
        assert_eq!((s.range(3), s.range(5)), (96.0, 12.0));
        // A reset returns to the saved range.
        s.reset();
        assert_eq!(s.range(3), 12.0);
    }

    #[test]
    fn the_mcm_sets_zones_ranges_and_stops_notes_on_channels_that_change_role() {
        let mut s = MidiState::new(2.0, Zones::OFF);
        feed(&mut s, &[0xE1, 0x00, 0x60]); // channel 2 bent
        // Lower zone with 15 members, the MCM the spec recommends at power-on.
        let out = feed(&mut s, &[0xB0, 101, 0, 0xB0, 100, 6, 0xB0, 6, 15]);
        assert_eq!(s.zones(), Zones::LOWER_15);
        let offs: Vec<i16> = out
            .iter()
            .filter_map(|o| match o {
                Out::NotesOff { channel } => Some(*channel),
                _ => None,
            })
            .collect();
        assert_eq!(offs, (0..16).collect::<Vec<_>>());
        assert!(out.contains(&Out::Zones(Zones::LOWER_15)));
        assert!(out.contains(&Out::Bend {
            channel: 1,
            raw: BEND_CENTRE,
            range: 2.0
        }));
        assert_eq!((s.range(0), s.range(1), s.range(15)), (2.0, 48.0, 48.0));
        // RPN 0 on a member sets every member's range; on the master only the master's.
        feed(&mut s, &[0xB4, 101, 0, 0xB4, 100, 0, 0xB4, 6, 24]);
        assert_eq!((s.range(0), s.range(1), s.range(15)), (2.0, 24.0, 24.0));
        feed(&mut s, &[0xB0, 101, 0, 0xB0, 100, 0, 0xB0, 6, 12]);
        assert_eq!((s.range(0), s.range(1)), (12.0, 24.0));
        // A repeated MCM resets the ranges (§2.4) but stops no note.
        let out = feed(&mut s, &[0xB0, 101, 0, 0xB0, 100, 6, 0xB0, 6, 15]);
        assert!(!out.iter().any(|o| matches!(o, Out::NotesOff { .. })));
        assert_eq!((s.range(0), s.range(1)), (2.0, 48.0));
        // The upper zone with 3 members takes channels 13–16 from the lower zone, which shrinks to 11 members.
        let out = feed(&mut s, &[0xBF, 101, 0, 0xBF, 100, 6, 0xBF, 6, 3]);
        assert_eq!(
            s.zones(),
            Zones {
                lower: 11,
                upper: 3
            }
        );
        let offs: Vec<i16> = out
            .iter()
            .filter_map(|o| match o {
                Out::NotesOff { channel } => Some(*channel),
                _ => None,
            })
            .collect();
        assert_eq!(offs, [12, 13, 14, 15]);
        // An MCM on any other channel is ignored; 0 members switches the zone off.
        assert_eq!(feed(&mut s, &[0xB5, 101, 0, 0xB5, 100, 6, 0xB5, 6, 0]), []);
        feed(&mut s, &[0xBF, 101, 0, 0xBF, 100, 6, 0xBF, 6, 0]);
        assert_eq!(
            s.zones(),
            Zones {
                lower: 11,
                upper: 0
            }
        );
        assert_eq!(s.range(15), 2.0, "plain again: the saved range");
    }

    #[test]
    fn zone_messages_on_members_are_ignored_and_act_on_the_whole_zone_from_the_master() {
        let mut s = MidiState::new(2.0, Zones { lower: 3, upper: 0 });
        let mut out = Vec::new();
        s.sync(2.0, Zones { lower: 3, upper: 0 }, &mut |o| out.push(o));
        assert_eq!(out, [Out::Zones(Zones { lower: 3, upper: 0 })]);
        // CC 1, 121 and 123 on a member: nothing.
        assert_eq!(feed(&mut s, &[0xB1, 1, 64, 0xB1, 121, 0, 0xB1, 123, 0]), []);
        // CC 123 on the master: the zone's four channels.
        let out = feed(&mut s, &[0xB0, 123, 0]);
        assert_eq!(out.len(), 4);
        // CC 121 on the master: bend, pressure and timbre of the four channels.
        let out = feed(&mut s, &[0xB0, 121, 0]);
        assert_eq!(out.len(), 12);
        // Outside the zone, CC 121 resets its own channel and CC 123 does nothing (as before lane MPE).
        assert_eq!(feed(&mut s, &[0xB8, 121, 0]).len(), 3);
        assert_eq!(feed(&mut s, &[0xB8, 123, 0]), []);
        // Pressure, CC 74 and key pressure pass on any channel.
        assert_eq!(
            feed(&mut s, &[0xD2, 100, 0xB2, 74, 0, 0xA2, 60, 5]),
            [
                Out::Pressure {
                    channel: 2,
                    raw: 100
                },
                Out::Timbre { channel: 2, raw: 0 },
                Out::KeyPressure {
                    channel: 2,
                    key: 60,
                    raw: 5
                }
            ]
        );
    }

    #[test]
    fn a_saved_layout_change_is_an_mcm_for_both_zones_and_never_exceeds_max_out() {
        let mut s = MidiState::new(2.0, Zones::OFF);
        for c in 0..16u8 {
            feed(&mut s, &[0xE0 | c, 0, 0, 0xD0 | c, 9, 0xB0 | c, 74, 1]);
        }
        let mut n = 0;
        s.sync(7.0, Zones::LOWER_15, &mut |_| n += 1);
        assert!(n <= MAX_OUT, "{n}");
        assert_eq!(s.zones(), Zones::LOWER_15);
        assert_eq!(
            n,
            16 + 1 + 3 * 16,
            "every channel: notes off, its three values; the zones"
        );
        let mut n = 0;
        s.sync(9.0, Zones { lower: 7, upper: 7 }, &mut |_| n += 1);
        assert!(n <= MAX_OUT, "{n}");
    }
}
