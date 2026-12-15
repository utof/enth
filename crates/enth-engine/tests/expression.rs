//! Per-note expression and MPE zones (lane MPE, `enth_engine::expression`): released notes and channel bends (Stage 0
//! question 1), the member freeze at note-off, the master adding to its zone, pressure and timbre as per-voice
//! sources, the MIDI state machine end to end, reset, block-size independence and no allocation.
#![cfg(debug_assertions)]

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use common::{SEED, bits, drive, engine, reset_saw_patch};
use enth_engine::expression::Zones;
use enth_engine::midi::{MidiState, Out};
use enth_engine::{Engine, Event, EventKind, NoteKey, SEG};
use enth_patch::Patch;
use enth_patch::model::Route;

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn key(channel: i16, key: i16, note_id: i32) -> NoteKey {
    NoteKey {
        port: 0,
        channel,
        key,
        note_id,
    }
}

fn on(k: NoteKey) -> EventKind {
    EventKind::NoteOn {
        key: k,
        velocity: 0.8,
    }
}

fn off(k: NoteKey) -> EventKind {
    EventKind::NoteOff {
        key: k,
        velocity: 0.0,
    }
}

fn bend(channel: i16, semitones: f32) -> EventKind {
    EventKind::Bend { channel, semitones }
}

fn zones(lower: u8, upper: u8) -> EventKind {
    EventKind::MpeZones {
        zones: Zones { lower, upper },
    }
}

fn segment(e: &mut Engine, events: &[EventKind]) {
    let ev: Vec<Event> = events
        .iter()
        .map(|&kind| Event { offset: 0, kind })
        .collect();
    let (mut l, mut r) = ([0.0; SEG], [0.0; SEG]);
    assert_no_alloc(|| e.process(&mut l, &mut r, &ev));
}

fn voice_of(e: &Engine, id: i32) -> usize {
    e.active_voices()
        .iter()
        .copied()
        .find(|&v| e.voices().key(v).note_id == id)
        .expect("the note plays")
}

fn pitch_of(e: &Engine, id: i32) -> f32 {
    e.notes().pitch_cur[voice_of(e, id)]
}

fn settle(e: &mut Engine) {
    for _ in 0..20 {
        segment(e, &[]);
    }
}

/// A patch with a long release, so a released note keeps sounding.
fn long_release() -> Patch {
    let mut p = reset_saw_patch();
    p.modulators[0].values[enth_patch::catalogue::AdsrParam::Release.index()] = 5000.0;
    p
}

#[test]
fn stage_0_q1_today_a_released_note_follows_later_bends_on_its_channel() {
    let mut e = engine(&long_release(), SEED);
    let a = key(2, 60, 1);
    segment(&mut e, &[on(a)]);
    segment(&mut e, &[off(a)]);
    segment(&mut e, &[bend(2, 1.0)]);
    settle(&mut e);
    assert_eq!(
        pitch_of(&e, 1),
        61.0,
        "no MPE: the release follows its channel"
    );
}

#[test]
fn under_mpe_a_member_freezes_at_note_off_and_the_master_moves_its_whole_zone() {
    let mut e = engine(&long_release(), SEED);
    let a = key(1, 60, 1);
    let b = key(2, 64, 2);
    let m = key(0, 67, 3);
    segment(&mut e, &[zones(15, 0), bend(1, 0.5), on(a), on(b), on(m)]);
    assert_eq!(
        (pitch_of(&e, 1), pitch_of(&e, 2), pitch_of(&e, 3)),
        (60.5, 64.0, 67.0),
        "a note starts from its channel's bend"
    );
    // The member bend after a note-off in the same segment no longer reaches the released note.
    segment(
        &mut e,
        &[bend(1, 0.75), off(a), bend(1, 5.0), bend(2, -1.0)],
    );
    settle(&mut e);
    assert_eq!(pitch_of(&e, 1), 60.75, "frozen at the note-off");
    assert_eq!(pitch_of(&e, 2), 63.0, "a held member follows its channel");
    // The master bends every note of the zone, the released one too, and a note on the master itself.
    segment(&mut e, &[bend(0, 2.0)]);
    settle(&mut e);
    assert_eq!(
        (pitch_of(&e, 1), pitch_of(&e, 2), pitch_of(&e, 3)),
        (62.75, 65.0, 69.0)
    );
    // A new note on member channel 1 starts from its channel's value plus the master's.
    let c = key(1, 48, 4);
    segment(&mut e, &[on(c)]);
    assert_eq!(pitch_of(&e, 4), 48.0 + 5.0 + 2.0);
    // A channel outside the zone (lower zone of 3 members) is plain: its release follows its bend again.
    let mut e = engine(&long_release(), SEED);
    let p = key(9, 60, 5);
    segment(&mut e, &[zones(3, 0), on(p)]);
    segment(&mut e, &[off(p), bend(9, 1.0), bend(0, 7.0)]);
    settle(&mut e);
    assert_eq!(
        pitch_of(&e, 5),
        61.0,
        "plain: no master, follows its channel"
    );
}

#[test]
fn pressure_and_timbre_are_per_voice_values_that_combine_like_the_bend() {
    let mut e = engine(&long_release(), SEED);
    let a = key(1, 60, 1);
    let b = key(2, 64, 2);
    segment(
        &mut e,
        &[
            zones(15, 0),
            EventKind::ChannelPressure {
                channel: 1,
                value: 0.25,
            },
            on(a),
            on(b),
        ],
    );
    let (va, vb) = (voice_of(&e, 1), voice_of(&e, 2));
    assert_eq!(
        e.notes().pressure[va],
        0.25,
        "starts at its channel's pressure"
    );
    assert_eq!(e.notes().pressure[vb], 0.0);
    segment(
        &mut e,
        &[
            EventKind::ChannelPressure {
                channel: 0,
                value: 0.5,
            },
            EventKind::ChannelTimbre {
                channel: 2,
                value: -0.5,
            },
            EventKind::NotePressure {
                key: NoteKey::note_id(2),
                value: 0.125,
            },
            EventKind::NoteTimbre {
                key: NoteKey::note_id(1),
                value: 0.25,
            },
        ],
    );
    settle(&mut e);
    assert_eq!(e.notes().pressure[va], 0.75, "master + member");
    assert_eq!(e.notes().pressure[vb], 0.625, "master + note");
    assert_eq!(e.notes().timbre[va], 0.25);
    assert_eq!(e.notes().timbre[vb], -0.5);
    // Clamped to 0..1.
    segment(
        &mut e,
        &[EventKind::ChannelPressure {
            channel: 0,
            value: 0.9,
        }],
    );
    settle(&mut e);
    assert_eq!(e.notes().pressure[va], 1.0);
    // A reset forgets them and the zones.
    e.reset();
    assert_eq!(e.zones(), Zones::OFF);
    assert!(!e.expression().pressure.is_active());
}

fn routed(src: &str) -> Patch {
    let mut p = reset_saw_patch();
    p.routes.push(Route {
        src: src.parse().unwrap(),
        dst: "voice.pan".parse().unwrap(),
        depth: 80.0,
    });
    p
}

#[test]
fn a_routed_pressure_or_timbre_moves_the_sound_and_rest_values_leave_the_bits() {
    let a = key(0, 60, 1);
    let n = 48_000;
    let base = vec![(0u64, on(a)), (40_000, off(a))];
    for src in ["pressure", "timbre"] {
        let p = routed(src);
        let (l0, r0) = drive(&mut engine(&p, SEED), &base, n, 64, |_, _, _| {});
        // Values at rest (a host centring its controllers) change nothing.
        let mut rest = base.clone();
        rest.insert(
            0,
            (
                0,
                EventKind::ChannelPressure {
                    channel: -1,
                    value: 0.0,
                },
            ),
        );
        rest.insert(
            0,
            (
                0,
                EventKind::ChannelTimbre {
                    channel: -1,
                    value: 0.0,
                },
            ),
        );
        let (l1, r1) = drive(&mut engine(&p, SEED), &rest, n, 64, |_, _, _| {});
        assert_eq!((bits(&l0), bits(&r0)), (bits(&l1), bits(&r1)), "{src}");
        // A moving value moves the pan; the same events in other block sizes give the same bits.
        let mut moving = base.clone();
        let kind = if src == "pressure" {
            EventKind::ChannelPressure {
                channel: 0,
                value: 1.0,
            }
        } else {
            EventKind::ChannelTimbre {
                channel: 0,
                value: -1.0,
            }
        };
        moving.insert(1, (10_000, kind));
        let (l2, r2) = drive(&mut engine(&p, SEED), &moving, n, 64, |_, _, _| {});
        assert_ne!(bits(&r0), bits(&r2), "{src} moves the pan");
        assert_eq!(
            bits(&l0[..10_000]),
            bits(&l2[..10_000]),
            "{src}: nothing before"
        );
        let (l3, r3) = drive(&mut engine(&p, SEED), &moving, n, 997, |_, _, _| {});
        assert_eq!((bits(&l2), bits(&r2)), (bits(&l3), bits(&r3)), "{src}");
    }
}

#[test]
fn the_midi_state_machine_drives_the_engine_end_to_end() {
    let mut e = engine(&long_release(), SEED);
    let mut midi = MidiState::new(2.0, Zones::OFF);
    let mut kinds = Vec::new();
    let mut push = |o: Out| kinds.push(o.kind(0));
    // MCM: lower zone with 15 members; member channel 2 bends fully up (±48), the master bends fully down (±2).
    for msg in [
        [0xB0, 101, 0],
        [0xB0, 100, 6],
        [0xB0, 6, 15],
        [0xE1, 0x7F, 0x7F],
        [0xE0, 0x00, 0x00],
    ] {
        midi.message(&msg, &mut push);
    }
    kinds.push(on(key(1, 60, 1)));
    segment(&mut e, &kinds);
    assert_eq!(e.zones(), Zones::LOWER_15);
    assert_eq!(pitch_of(&e, 1), 60.0 + 48.0 - 2.0);
}
