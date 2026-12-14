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
//! - MIDI CC 1 (the mod wheel's MSB), on any channel, becomes `EventKind::ModWheel` with nice-plug's value
//!   (`cc / 127`). nice-plug delivers CCs only with `MidiConfig::MidiCCs` (docs/plugin.md, the `MidiCCs` decision);
//!   other CCs (except 121, below), CC 33 (the wheel's LSB) and pressure are ignored: the engine has no input for
//!   them.
//! - **Pitch (lane PB).** MIDI pitch bend on channel `c` becomes `EventKind::Bend { channel: c }`: nice-plug's value
//!   (`raw / 16383`) back to the 14-bit `raw`, then [`bend_semitones`] with the instance's bend range (whole
//!   semitones, saved in the instance state; `enth_session::MidiState`), the mapping `enth render` uses for a
//!   performance's `bend`. CC 121 (reset all controllers) centres its channel's bend; CC 123 (all notes off) does not
//!   (the MIDI rule: it only ends notes). CLAP note expression tuning (`PolyTuning`, semitones) becomes
//!   `EventKind::NotePitch` for the note tuple it names (port 0, wildcards kept), the path a performance's per-note
//!   `cents` and `pitch` take.

use enth_engine::{Event, EventKind, NoteEnd, NoteKey, bend_semitones};
use enth_patch::model::MACROS;
use enth_session::AUDITION_PORT;
use nice_plug::midi::{Channel, Key, NoteEvent, VoiceID, control_change};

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

/// The engine event for a host note event, or `None` for the kinds the engine does not take. `bend_range` is what
/// a full MIDI pitch bend means, in semitones (the instance's; 0 ignores bends).
pub fn engine_event<S>(event: &NoteEvent<S>, bend_range: u8) -> Option<Event> {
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
        NoteEvent::MidiCC {
            timing,
            cc: control_change::MODULATION_MSB,
            value,
            ..
        } => (timing, EventKind::ModWheel { value }),
        NoteEvent::MidiCC {
            timing,
            channel,
            cc: control_change::RESET_ALL_CONTROLLERS,
            ..
        } => (
            timing,
            EventKind::Bend {
                channel: i16::from(channel),
                semitones: 0.0,
            },
        ),
        NoteEvent::MidiPitchBend {
            timing,
            channel,
            value,
        } => (
            timing,
            EventKind::Bend {
                channel: i16::from(channel),
                semitones: bend_semitones(bend_raw(value)?, f32::from(bend_range)),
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

    type Ev = NoteEvent<()>;

    #[test]
    fn note_ons_carry_the_hosts_voice_id_never_a_fallback() {
        let on: Ev = NoteEvent::NoteOn {
            timing: 17,
            voice_id: VoiceID::ID(1234),
            channel: Channel::Number(2),
            key: Key::Number(60),
            velocity: 0.5,
        };
        let e = engine_event(&on, 2).unwrap();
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
        let EventKind::NoteOn { key, .. } = engine_event(&anonymous, 2).unwrap().kind else {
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
        assert_eq!(engine_event(&keyless, 2), None);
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
        let EventKind::NoteOff { key, .. } = engine_event(&off, 2).unwrap().kind else {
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
            engine_event(&choke, 2).unwrap().kind,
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
            engine_event(&poly, 2).unwrap().kind,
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
        assert_eq!(engine_event(&other, 2), None);
        let wildcard: Ev = NoteEvent::PolyModulation {
            timing: 5,
            voice_id: -1,
            poly_modulation_id: 0,
            normalized_offset: 0.5,
        };
        assert_eq!(engine_event(&wildcard, 2), None, "never every voice");
        let mono: Ev = NoteEvent::MonoAutomation {
            timing: 0,
            poly_modulation_id: 0,
            normalized_value: 0.5,
        };
        assert_eq!(engine_event(&mono, 2), None);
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
            engine_event(&cc(0, 1, 1.0), 2),
            Some(Event {
                offset: 9,
                kind: EventKind::ModWheel { value: 1.0 }
            })
        );
        assert_eq!(
            engine_event(&cc(15, 1, 64.0 / 127.0), 2).map(|e| e.kind),
            Some(EventKind::ModWheel {
                value: 64.0 / 127.0
            })
        );
        assert_eq!(engine_event(&cc(0, 33, 0.5), 2), None, "the wheel's LSB");
        assert_eq!(engine_event(&cc(0, 7, 0.5), 2), None);
        assert_eq!(
            engine_event(&cc(0, 123, 0.0), 2),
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
        let semitones = |e: &Ev, range| match engine_event(e, range).map(|e| e.kind) {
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
            engine_event(&bend(9, 12_288), 12),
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
        assert_eq!(engine_event(&nan, 2), None);
        let reset: Ev = NoteEvent::MidiCC {
            timing: 2,
            channel: 5,
            cc: 121,
            value: 0.0,
        };
        assert_eq!(
            engine_event(&reset, 2).map(|e| e.kind),
            Some(EventKind::Bend {
                channel: 5,
                semitones: 0.0
            })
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
            engine_event(&tuning, 2),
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
        let Some(EventKind::NotePitch { key, .. }) = engine_event(&by_key, 2).map(|e| e.kind)
        else {
            panic!()
        };
        assert_eq!(
            (key.port, key.channel, key.key, key.note_id),
            (0, -1, 60, -1)
        );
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
