//! Notes: the host's note events as engine events with CLAP's note tuple, `NOTE_END` reports, and polyphonic
//! modulation keyed by the host's voice ids (lane SK for the translation; lane PL completes voice info, poly-mod
//! policy and VST3 parity). Allocation-free: runs inside `process()`.
//!
//! - A note's key is `NoteKey { port: 0, channel, key, note_id: VoiceID::id() or −1 }`. Read `VoiceID::id()`, never
//!   `id_or_fallback` (it ignores the host's id). In a note-off or choke a wildcard field is −1 (the engine's
//!   wildcard); a note-on needs a key (a wildcard key is dropped) and takes channel 0 for a wildcard channel.
//! - Host notes are on port 0, so a host note-off never releases an editor audition note
//!   ([`enth_session::AUDITION_PORT`]), and audition notes' `NOTE_END`s are not reported to the host.
//! - `PolyModulation` becomes `EventKind::MacroVoice` for that voice id; `MonoAutomation` is ignored (`process()`
//!   reads the parameters' modulated values directly, so applying it too would count it twice). A `PolyModulation`
//!   for a voice id that no playing note carries changes nothing (the engine matches by note id), and a note-on
//!   starts its voice's offsets at 0, so a host that modulates before the note starts (CLAP allows it) loses that
//!   offset until it sends the next one.
//! - **MIDI controllers through the shared state machine (lane MPE).** MIDI pitch bend, control changes and channel
//!   pressure go through [`MidiState`] (`enth_engine::midi`), the very code `enth perf from-midi` and `from-reaper`
//!   run, so the plugin and the CLI read a MIDI stream the same way ([`engine_events`]). nice-plug delivers them only
//!   with `MidiConfig::MidiCCs` (docs/plugin.md, the `MidiCCs` decision); its values come back to the 7- and 14-bit
//!   values they were (`cc / 127`, `raw / 16383`). What the state machine does:
//!   - CC 1 (the mod wheel's MSB) becomes `EventKind::ModWheel` with nice-plug's value, on any channel but an MPE
//!     member channel (MPE section 2.3.1).
//!   - **Pitch (lane PB).** Pitch bend on channel `c` becomes `EventKind::Bend { channel: c }` through
//!     [`bend_semitones`](enth_engine::bend_semitones) with that channel's range: the instance's bend range (whole
//!     semitones, saved in the instance state; `enth_session::MidiState`), or one an RPN 0 (CC 101/100 = 0/0, then
//!     CC 6 semitones and CC 38 cents) set on that channel, or MPE's (48 on member channels, 2 on a master); the
//!     mapping `enth render` uses for a performance's `bend`.
//!   - **Pressure and timbre (lane MPE).** Channel pressure becomes `EventKind::ChannelPressure` (`raw / 127`), CC 74
//!     `EventKind::ChannelTimbre` (64 is 0, 127 is +1, 0 is −1).
//!   - CC 121 (reset all controllers) centres its channel's bend, pressure and CC 74 and closes its RPN; CC 123 (all
//!     notes off) leaves them (the MIDI rule: it only ends notes) and is otherwise ignored outside MPE (the engine
//!     ends notes by their note-offs).
//!   - **MPE (lane MPE).** An MPE Configuration Message (RPN 6 on channel 1 or 16) or the instance's saved MPE mode
//!     sets the zones ([`MidiState::sync`]); a layout change ends the notes on the channels it changes and resets their
//!     values. On a zone's master channel CC 121, 120 and 123 act on the whole zone; on a member channel they and CC 1
//!     are ignored.
//!   - Other CCs, CC 33 (the wheel's LSB) and NRPNs change nothing.
//! - **Note expressions.** CLAP note expression tuning (`PolyTuning`, semitones) becomes `EventKind::NotePitch` for
//!   the note tuple it names (port 0, wildcards kept), the path a performance's per-note `cents` and `pitch` take.
//!   Pressure (`PolyPressure`: CLAP's pressure expression or MIDI polyphonic key pressure) becomes
//!   `EventKind::NotePressure` and brightness (`PolyBrightness`, 0 to 1) `EventKind::NoteTimbre` (`2 b − 1`), the
//!   path a performance's per-note `pressure` and `timbre` take (lane MPE).

use enth_engine::midi::{MidiState, Out, unit_raw};
use enth_engine::{Event, EventKind, NoteEnd, NoteKey};
use enth_patch::model::MACROS;
use enth_session::AUDITION_PORT;
use nice_plug::midi::{Channel, Key, NoteEvent, VoiceID};

/// The port of every host note (CLAP has one note input port).
pub const HOST_PORT: i16 = 0;

fn channel_of(channel: Channel) -> i16 {
    channel.number().map_or(-1, i16::from)
}

fn key_of(key: Key) -> i16 {
    key.number().map_or(-1, i16::from)
}

fn id_of(voice_id: VoiceID) -> i32 {
    voice_id.id().unwrap_or(-1)
}

/// nice-plug's pitch-bend value (`raw / 16383`, 0–1) as the 14-bit value it came from; `None` for NaN.
fn bend_raw(value: f32) -> Option<u16> {
    (!value.is_nan()).then(|| (value.clamp(0.0, 1.0) * 16_383.0).round() as u16)
}

/// Every engine event for a host note event, in order, through `emit`: MIDI pitch bend, control changes and channel
/// pressure through the instance's MIDI state machine `midi` (none, one or several events: an MPE Configuration
/// Message ends notes and resets values), every other kind through [`engine_event`]. At most
/// [`MAX_OUT`](enth_engine::midi::MAX_OUT) events. Never allocates.
pub fn engine_events<S>(event: &NoteEvent<S>, midi: &mut MidiState, emit: &mut impl FnMut(Event)) {
    let offset = event.timing();
    let mut out = |o: Out| {
        emit(Event {
            offset,
            kind: o.kind(HOST_PORT),
        });
    };
    match *event {
        NoteEvent::MidiCC {
            channel, cc, value, ..
        } => midi.control(channel, cc, value, &mut out),
        NoteEvent::MidiPitchBend { channel, value, .. } => {
            if let Some(raw) = bend_raw(value) {
                midi.pitch_bend(channel, raw, &mut out);
            }
        }
        NoteEvent::MidiChannelPressure {
            channel, pressure, ..
        } => {
            if !pressure.is_nan() {
                midi.channel_pressure(channel, unit_raw(pressure), &mut out);
            }
        }
        _ => {
            if let Some(e) = engine_event(event) {
                emit(e);
            }
        }
    }
}

/// The engine event for a host note event that maps to one (notes, chokes, poly modulation, note expressions), or
/// `None` for the kinds the engine does not take and for the MIDI controllers ([`engine_events`] reads those).
pub fn engine_event<S>(event: &NoteEvent<S>) -> Option<Event> {
    let (offset, kind) = match *event {
        NoteEvent::NoteOn {
            timing,
            voice_id,
            channel,
            key,
            velocity,
        } => {
            let key = key.number()?;
            (
                timing,
                EventKind::NoteOn {
                    key: NoteKey {
                        port: HOST_PORT,
                        channel: channel.number().map_or(0, i16::from),
                        key: i16::from(key),
                        note_id: id_of(voice_id),
                    },
                    velocity,
                },
            )
        }
        NoteEvent::NoteOff {
            timing,
            voice_id,
            channel,
            key,
            velocity,
        } => (
            timing,
            EventKind::NoteOff {
                key: NoteKey {
                    port: HOST_PORT,
                    channel: channel_of(channel),
                    key: key_of(key),
                    note_id: id_of(voice_id),
                },
                velocity,
            },
        ),
        NoteEvent::Choke {
            timing,
            voice_id,
            channel,
            key,
        } => (
            timing,
            EventKind::Choke {
                key: NoteKey {
                    port: HOST_PORT,
                    channel: channel_of(channel),
                    key: key_of(key),
                    note_id: id_of(voice_id),
                },
            },
        ),
        NoteEvent::PolyModulation {
            timing,
            voice_id,
            poly_modulation_id,
            normalized_offset,
        } => {
            let index = u8::try_from(poly_modulation_id)
                .ok()
                .filter(|&i| usize::from(i) < MACROS)?;
            // nice-plug sends poly-mod only for a real note id; −1 would be the engine's wildcard (every voice).
            if voice_id < 0 {
                return None;
            }
            (
                timing,
                EventKind::MacroVoice {
                    key: NoteKey::note_id(voice_id),
                    index,
                    offset: normalized_offset,
                },
            )
        }
        NoteEvent::PolyPressure {
            timing,
            voice_id,
            channel,
            key,
            pressure,
        } => (
            timing,
            EventKind::NotePressure {
                key: NoteKey {
                    port: HOST_PORT,
                    channel: channel_of(channel),
                    key: key_of(key),
                    note_id: id_of(voice_id),
                },
                value: pressure,
            },
        ),
        NoteEvent::PolyBrightness {
            timing,
            voice_id,
            channel,
            key,
            brightness,
        } => (
            timing,
            EventKind::NoteTimbre {
                key: NoteKey {
                    port: HOST_PORT,
                    channel: channel_of(channel),
                    key: key_of(key),
                    note_id: id_of(voice_id),
                },
                value: 2.0 * brightness - 1.0,
            },
        ),
        NoteEvent::PolyTuning {
            timing,
            voice_id,
            channel,
            key,
            tuning,
        } => (
            timing,
            EventKind::NotePitch {
                key: NoteKey {
                    port: HOST_PORT,
                    channel: channel_of(channel),
                    key: key_of(key),
                    note_id: id_of(voice_id),
                },
                semitones: tuning,
            },
        ),
        _ => return None,
    };
    Some(Event { offset, kind })
}

/// The host's `NOTE_END` for a voice that ended: the note's own tuple (as the host gave it), at `timing`. `None`
/// for an editor audition note.
pub fn note_end<S>(key: NoteKey, timing: u32) -> Option<NoteEvent<S>> {
    if key.port == AUDITION_PORT {
        return None;
    }
    Some(NoteEvent::VoiceTerminated {
        timing,
        voice_id: if key.note_id >= 0 {
            VoiceID::ID(key.note_id)
        } else {
            VoiceID::Wildcard
        },
        channel: u8::try_from(key.channel).map_or(Channel::Wildcard, Channel::Number),
        key: u8::try_from(key.key).map_or(Key::Wildcard, Key::Number),
    })
}

/// [`note_end`] for an engine report, at its offset inside the block (`NoteEnd::offset`, already clamped).
pub fn reported_end<S>(end: &NoteEnd) -> Option<NoteEvent<S>> {
    note_end(end.key, end.offset)
}

#[cfg(test)]
mod tests {
    use super::*;
    use enth_engine::bend_semitones;
    use enth_engine::expression::Zones;

    type Ev = NoteEvent<()>;

    /// The engine events for `e` from a fresh state machine with the instance's bend range `range` and no MPE.
    fn events(e: &Ev, range: u8) -> Vec<Event> {
        let mut midi = MidiState::new(f32::from(range), Zones::OFF);
        let mut out = Vec::new();
        engine_events(e, &mut midi, &mut |e| out.push(e));
        out
    }

    /// The one engine event for `e`, if it gives exactly one.
    fn one(e: &Ev, range: u8) -> Option<Event> {
        match events(e, range).as_slice() {
            [e] => Some(*e),
            [] => None,
            more => panic!("{more:?}"),
        }
    }

    #[test]
    fn note_ons_carry_the_hosts_voice_id_never_a_fallback() {
        let on: Ev = NoteEvent::NoteOn {
            timing: 17,
            voice_id: VoiceID::ID(1234),
            channel: Channel::Number(2),
            key: Key::Number(60),
            velocity: 0.5,
        };
        let e = engine_event(&on).unwrap();
        assert_eq!(e.offset, 17);
        assert_eq!(
            e.kind,
            EventKind::NoteOn {
                key: NoteKey {
                    port: 0,
                    channel: 2,
                    key: 60,
                    note_id: 1234
                },
                velocity: 0.5
            }
        );
        let anonymous: Ev = NoteEvent::NoteOn {
            timing: 0,
            voice_id: VoiceID::Wildcard,
            channel: Channel::Wildcard,
            key: Key::Number(61),
            velocity: 1.0,
        };
        let EventKind::NoteOn { key, .. } = engine_event(&anonymous).unwrap().kind else {
            panic!()
        };
        assert_eq!((key.channel, key.note_id), (0, -1));
        let keyless: Ev = NoteEvent::NoteOn {
            timing: 0,
            voice_id: VoiceID::ID(1),
            channel: Channel::Number(0),
            key: Key::Wildcard,
            velocity: 1.0,
        };
        assert_eq!(engine_event(&keyless), None);
    }

    #[test]
    fn note_offs_keep_wildcards_on_the_host_port() {
        let off: Ev = NoteEvent::NoteOff {
            timing: 3,
            voice_id: VoiceID::Wildcard,
            channel: Channel::Wildcard,
            key: Key::Wildcard,
            velocity: 0.0,
        };
        let EventKind::NoteOff { key, .. } = engine_event(&off).unwrap().kind else {
            panic!()
        };
        assert_eq!(
            key,
            NoteKey {
                port: 0,
                channel: -1,
                key: -1,
                note_id: -1
            }
        );
        // Port 0, not the wildcard: a host note-off never releases an audition note.
        let audition = NoteKey {
            port: AUDITION_PORT,
            channel: 0,
            key: 60,
            note_id: 0,
        };
        assert!(!key.matches(&audition));
        let choke: Ev = NoteEvent::Choke {
            timing: 0,
            voice_id: VoiceID::ID(9),
            channel: Channel::Number(1),
            key: Key::Number(64),
        };
        assert!(matches!(
            engine_event(&choke).unwrap().kind,
            EventKind::Choke { .. }
        ));
    }

    #[test]
    fn poly_modulation_addresses_the_voice_id_and_mono_automation_is_ignored() {
        let poly: Ev = NoteEvent::PolyModulation {
            timing: 5,
            voice_id: 77,
            poly_modulation_id: 2,
            normalized_offset: -0.25,
        };
        assert_eq!(
            engine_event(&poly).unwrap().kind,
            EventKind::MacroVoice {
                key: NoteKey::note_id(77),
                index: 2,
                offset: -0.25
            }
        );
        let other: Ev = NoteEvent::PolyModulation {
            timing: 5,
            voice_id: 77,
            poly_modulation_id: 8,
            normalized_offset: 0.5,
        };
        assert_eq!(engine_event(&other), None);
        let wildcard: Ev = NoteEvent::PolyModulation {
            timing: 5,
            voice_id: -1,
            poly_modulation_id: 0,
            normalized_offset: 0.5,
        };
        assert_eq!(engine_event(&wildcard), None, "never every voice");
        let mono: Ev = NoteEvent::MonoAutomation {
            timing: 0,
            poly_modulation_id: 0,
            normalized_value: 0.5,
        };
        assert_eq!(engine_event(&mono), None);
    }

    #[test]
    fn the_mod_wheel_comes_from_midi_cc_1_on_any_channel_and_other_ccs_are_ignored() {
        let cc = |channel, cc, value| -> Ev {
            NoteEvent::MidiCC {
                timing: 9,
                channel,
                cc,
                value,
            }
        };
        assert_eq!(
            one(&cc(0, 1, 1.0), 2),
            Some(Event {
                offset: 9,
                kind: EventKind::ModWheel { value: 1.0 }
            })
        );
        assert_eq!(
            one(&cc(15, 1, 64.0 / 127.0), 2).map(|e| e.kind),
            Some(EventKind::ModWheel {
                value: 64.0 / 127.0
            })
        );
        assert_eq!(one(&cc(0, 33, 0.5), 2), None, "the wheel's LSB");
        assert_eq!(one(&cc(0, 7, 0.5), 2), None);
        assert_eq!(
            one(&cc(0, 123, 0.0), 2),
            None,
            "all notes off leaves the bend"
        );
    }

    #[test]
    fn pitch_bend_is_14_bit_with_the_instances_range_and_cc_121_centres_it() {
        let bend = |channel, raw: u16| -> Ev {
            NoteEvent::MidiPitchBend {
                timing: 4,
                channel,
                value: f32::from(raw) / 16_383.0,
            }
        };
        let semitones = |e: &Ev, range| match one(e, range).map(|e| e.kind) {
            Some(EventKind::Bend { semitones, .. }) => semitones,
            other => panic!("{other:?}"),
        };
        // Every 14-bit value comes back exactly through nice-plug's float.
        for raw in 0..=16_383 {
            assert_eq!(
                semitones(&bend(0, raw), 2),
                bend_semitones(raw, 2.0),
                "{raw}"
            );
        }
        assert_eq!(semitones(&bend(0, 0), 2), -2.0);
        assert_eq!(semitones(&bend(0, 8192), 2), 0.0);
        assert_eq!(semitones(&bend(0, 16_383), 2), 2.0);
        assert_eq!(semitones(&bend(0, 16_383), 48), 48.0);
        assert_eq!(semitones(&bend(0, 0), 0), 0.0, "range 0 ignores the bend");
        assert_eq!(
            one(&bend(9, 12_288), 12),
            Some(Event {
                offset: 4,
                kind: EventKind::Bend {
                    channel: 9,
                    semitones: 4096.0 / 8191.0 * 12.0
                }
            })
        );
        let nan: Ev = NoteEvent::MidiPitchBend {
            timing: 0,
            channel: 0,
            value: f32::NAN,
        };
        assert_eq!(one(&nan, 2), None);
        let reset: Ev = NoteEvent::MidiCC {
            timing: 2,
            channel: 5,
            cc: 121,
            value: 0.0,
        };
        // CC 121 centres the channel's bend, pressure and CC 74 (lane MPE: the last two at rest change nothing on a
        // lane that never moved).
        let kinds: Vec<EventKind> = events(&reset, 2).into_iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            [
                EventKind::Bend {
                    channel: 5,
                    semitones: 0.0
                },
                EventKind::ChannelPressure {
                    channel: 5,
                    value: 0.0
                },
                EventKind::ChannelTimbre {
                    channel: 5,
                    value: 0.0
                }
            ]
        );
    }

    #[test]
    fn note_expression_tuning_moves_the_note_it_names() {
        let tuning: Ev = NoteEvent::PolyTuning {
            timing: 6,
            voice_id: VoiceID::ID(31),
            channel: Channel::Number(1),
            key: Key::Number(67),
            tuning: 0.387,
        };
        assert_eq!(
            engine_event(&tuning),
            Some(Event {
                offset: 6,
                kind: EventKind::NotePitch {
                    key: NoteKey {
                        port: 0,
                        channel: 1,
                        key: 67,
                        note_id: 31
                    },
                    semitones: 0.387
                }
            })
        );
        let by_key: Ev = NoteEvent::PolyTuning {
            timing: 0,
            voice_id: VoiceID::Wildcard,
            channel: Channel::Wildcard,
            key: Key::Number(60),
            tuning: -1.0,
        };
        let Some(EventKind::NotePitch { key, .. }) = engine_event(&by_key).map(|e| e.kind) else {
            panic!()
        };
        assert_eq!(
            (key.port, key.channel, key.key, key.note_id),
            (0, -1, 60, -1)
        );
    }

    #[test]
    fn pressure_and_timbre_reach_the_engine_per_channel_and_per_note() {
        let at = |channel, pressure| -> Ev {
            NoteEvent::MidiChannelPressure {
                timing: 3,
                channel,
                pressure,
            }
        };
        assert_eq!(
            one(&at(4, 64.0 / 127.0), 2).map(|e| e.kind),
            Some(EventKind::ChannelPressure {
                channel: 4,
                value: 64.0 / 127.0
            })
        );
        assert_eq!(one(&at(4, f32::NAN), 2), None);
        let cc74 = |raw: u8| -> Ev {
            NoteEvent::MidiCC {
                timing: 0,
                channel: 2,
                cc: 74,
                value: f32::from(raw) / 127.0,
            }
        };
        let timbre = |raw| match one(&cc74(raw), 2).map(|e| e.kind) {
            Some(EventKind::ChannelTimbre { channel: 2, value }) => value,
            other => panic!("{other:?}"),
        };
        assert_eq!((timbre(0), timbre(64), timbre(127)), (-1.0, 0.0, 1.0));
        // Note expressions (CLAP) and MIDI polyphonic key pressure: the note tuple as given.
        let poly: Ev = NoteEvent::PolyPressure {
            timing: 8,
            voice_id: VoiceID::ID(7),
            channel: Channel::Number(1),
            key: Key::Number(60),
            pressure: 0.25,
        };
        assert_eq!(
            one(&poly, 2),
            Some(Event {
                offset: 8,
                kind: EventKind::NotePressure {
                    key: NoteKey {
                        port: 0,
                        channel: 1,
                        key: 60,
                        note_id: 7
                    },
                    value: 0.25
                }
            })
        );
        let bright: Ev = NoteEvent::PolyBrightness {
            timing: 0,
            voice_id: VoiceID::Wildcard,
            channel: Channel::Number(1),
            key: Key::Number(60),
            brightness: 0.75,
        };
        assert!(matches!(
            one(&bright, 2).map(|e| e.kind),
            Some(EventKind::NoteTimbre { value: 0.5, key }) if key.note_id == -1
        ));
    }

    #[test]
    fn rpn_0_and_the_mpe_configuration_message_change_how_bends_read() {
        let mut midi = MidiState::new(2.0, Zones::OFF);
        let mut feed = |e: Ev| {
            let mut out = Vec::new();
            engine_events(&e, &mut midi, &mut |e| out.push(e.kind));
            out
        };
        let cc = |channel, cc, raw: u8| -> Ev {
            NoteEvent::MidiCC {
                timing: 0,
                channel,
                cc,
                value: f32::from(raw) / 127.0,
            }
        };
        let top = |channel| -> Ev {
            NoteEvent::MidiPitchBend {
                timing: 0,
                channel,
                value: 1.0,
            }
        };
        // RPN 0 on channel 3: 12 semitones (CC 101 0, CC 100 0, CC 6 12), then the RPN null.
        for e in [
            cc(3, 101, 0),
            cc(3, 100, 0),
            cc(3, 6, 12),
            cc(3, 101, 127),
            cc(3, 100, 127),
        ] {
            assert_eq!(feed(e), []);
        }
        assert_eq!(
            feed(top(3)),
            [EventKind::Bend {
                channel: 3,
                semitones: 12.0
            }]
        );
        assert_eq!(
            feed(top(4)),
            [EventKind::Bend {
                channel: 4,
                semitones: 2.0
            }],
            "the other channels keep the instance's range"
        );
        // The MCM on channel 1 (RPN 6, 15 members): the layout reaches the engine; members bend 48, the master 2.
        assert_eq!(feed(cc(0, 101, 0)), []);
        assert_eq!(feed(cc(0, 100, 6)), []);
        let set = feed(cc(0, 6, 15));
        assert!(
            set.contains(&EventKind::MpeZones {
                zones: Zones {
                    lower: 15,
                    upper: 0
                }
            }),
            "{set:?}"
        );
        assert_eq!(
            feed(top(5)),
            [EventKind::Bend {
                channel: 5,
                semitones: 48.0
            }]
        );
        assert_eq!(
            feed(top(0)),
            [EventKind::Bend {
                channel: 0,
                semitones: 2.0
            }]
        );
        // On a member channel the mod wheel is ignored (MPE section 2.3.1); on the master it is the zone's.
        assert_eq!(feed(cc(5, 1, 127)), []);
        assert_eq!(feed(cc(0, 1, 127)), [EventKind::ModWheel { value: 1.0 }]);
    }

    #[test]
    fn note_ends_report_the_hosts_tuple_and_skip_auditions() {
        let end: Ev = note_end(
            NoteKey {
                port: 0,
                channel: 3,
                key: 62,
                note_id: 41,
            },
            12,
        )
        .unwrap();
        assert_eq!(
            end,
            NoteEvent::VoiceTerminated {
                timing: 12,
                voice_id: VoiceID::ID(41),
                channel: Channel::Number(3),
                key: Key::Number(62)
            }
        );
        let anonymous: Ev = note_end(
            NoteKey {
                port: 0,
                channel: 0,
                key: 62,
                note_id: -1,
            },
            0,
        )
        .unwrap();
        assert!(matches!(
            anonymous,
            NoteEvent::VoiceTerminated {
                voice_id: VoiceID::Wildcard,
                ..
            }
        ));
        let audition = NoteKey {
            port: AUDITION_PORT,
            channel: 0,
            key: 60,
            note_id: 3,
        };
        assert_eq!(note_end::<()>(audition, 0), None);
    }
}
