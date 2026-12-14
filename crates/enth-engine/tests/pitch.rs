//! Pitch bends and per-note pitch (lane PB, `enth_engine::pitch`): addressing, the sounding pitch modules read,
//! composition with glide and the voice modes, reset, block-size independence, and no allocation.
#![cfg(debug_assertions)]

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use common::{SEED, drive, engine, every_kind_patch, reset_saw_patch};
use enth_engine::{Engine, Event, EventKind, NoteKey, SEG};
use enth_patch::catalogue::{GlideMode, VoiceMode, VoiceParam};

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

fn note_pitch(k: NoteKey, semitones: f32) -> EventKind {
    EventKind::NotePitch { key: k, semitones }
}

/// Run one segment per call with `events` at offset 0, under `assert_no_alloc`.
fn segment(e: &mut Engine, events: &[EventKind]) {
    let ev: Vec<Event> = events
        .iter()
        .map(|&kind| Event { offset: 0, kind })
        .collect();
    let (mut l, mut r) = ([0.0; SEG], [0.0; SEG]);
    assert_no_alloc(|| e.process(&mut l, &mut r, &ev));
}

/// The sounding pitch of the voice playing note id `id`.
fn pitch_of(e: &Engine, id: i32) -> f32 {
    let v = e
        .active_voices()
        .iter()
        .copied()
        .find(|&v| e.voices().key(v).note_id == id)
        .expect("the note plays");
    e.notes().pitch_cur[v]
}

fn settle(e: &mut Engine) {
    for _ in 0..20 {
        segment(e, &[]);
    }
}

#[test]
fn a_channel_bend_moves_every_note_on_its_channel_playing_or_started_later() {
    let mut e = engine(&reset_saw_patch(), SEED);
    let a = key(0, 60, 1);
    let b = key(0, 64, 2);
    let c = key(3, 67, 3);
    segment(&mut e, &[on(a), on(b), on(c), bend(0, 1.5)]);
    assert_eq!(
        (pitch_of(&e, 1), pitch_of(&e, 2), pitch_of(&e, 3)),
        (61.5, 65.5, 67.0),
        "a bend at the note-on's boundary starts the notes bent"
    );
    let d = key(0, 48, 4);
    segment(&mut e, &[on(d)]);
    assert_eq!(pitch_of(&e, 4), 49.5, "a later note on the channel");
    segment(&mut e, &[bend(-1, -2.0)]);
    settle(&mut e);
    for (id, k) in [(1, 60.0), (2, 64.0), (3, 67.0), (4, 48.0)] {
        assert_eq!(pitch_of(&e, id), k - 2.0, "channel -1 bends every channel");
    }
}

#[test]
fn a_note_offset_moves_one_note_id_and_the_next_note_on_its_voice_starts_unbent() {
    let mut e = engine(&reset_saw_patch(), SEED);
    let held = key(0, 60, 10);
    let moving = key(0, 67, 11);
    segment(&mut e, &[on(held), on(moving)]);
    // 1200/31 cents: one step of 31-tone equal temperament.
    let step = 12.0f32 / 31.0;
    segment(&mut e, &[note_pitch(NoteKey::note_id(11), step)]);
    settle(&mut e);
    assert_eq!(pitch_of(&e, 10), 60.0, "the held note does not move");
    assert_eq!(pitch_of(&e, 11), 67.0 + step);
    // The moving note ends; a following note takes its voice and starts unbent.
    segment(&mut e, &[off(moving)]);
    for _ in 0..4000 {
        segment(&mut e, &[]);
        if e.active_voices().len() == 1 {
            break;
        }
    }
    let next = key(0, 67, 12);
    segment(&mut e, &[on(next)]);
    assert_eq!(pitch_of(&e, 12), 67.0);
}

#[test]
fn a_released_note_keeps_its_bend_while_a_new_note_on_another_channel_is_unbent() {
    let mut patch = reset_saw_patch();
    patch.modulators[0].values[enth_patch::catalogue::AdsrParam::Release.index()] = 500.0;
    let mut e = engine(&patch, SEED);
    let a = key(1, 60, 1);
    segment(&mut e, &[on(a), bend(1, 0.5)]);
    segment(&mut e, &[off(a)]);
    let b = key(2, 64, 2);
    segment(&mut e, &[on(b)]);
    settle(&mut e);
    assert_eq!(pitch_of(&e, 1), 60.5, "the release keeps channel 1's bend");
    assert_eq!(pitch_of(&e, 2), 64.0, "channel 2 is not bent");
    // A note offset on the released note still reaches it (it plays its tail).
    segment(&mut e, &[note_pitch(NoteKey::note_id(1), 1.0)]);
    settle(&mut e);
    assert_eq!(pitch_of(&e, 1), 61.5);
    assert_eq!(pitch_of(&e, 2), 64.0);
}

#[test]
fn a_bend_adds_to_a_glide_and_both_land_exactly() {
    let mut patch = reset_saw_patch();
    patch.voice.values[VoiceParam::Mode.index()] = VoiceMode::Legato.index() as f32;
    patch.voice.values[VoiceParam::Glide.index()] = 20.0; // 30 segments at 48 kHz
    patch.voice.values[VoiceParam::GlideMode.index()] = GlideMode::Always.index() as f32;
    let mut e = engine(&patch, SEED);
    let a = key(0, 60, 1);
    segment(&mut e, &[on(a), bend(0, 1.0)]);
    assert_eq!(pitch_of(&e, 1), 61.0);
    // A legato note on the same channel glides from 60 to 72; the bend rides on top.
    let b = key(0, 72, 2);
    segment(&mut e, &[on(b)]);
    let first = pitch_of(&e, 2);
    assert!(
        first > 61.0 && first < 62.0,
        "{first}: one step of the glide"
    );
    for _ in 0..40 {
        segment(&mut e, &[]);
    }
    assert_eq!(pitch_of(&e, 2), 73.0);
    // Releasing the top key returns to the held one (a landing): the bend stays, no note offset.
    segment(&mut e, &[note_pitch(NoteKey::note_id(2), 0.5)]);
    settle(&mut e);
    assert_eq!(pitch_of(&e, 2), 73.5);
    segment(&mut e, &[off(b)]);
    for _ in 0..40 {
        segment(&mut e, &[]);
    }
    assert_eq!(pitch_of(&e, 1), 61.0);
}

#[test]
fn reset_returns_every_bend_and_offset_to_zero() {
    let mut e = engine(&reset_saw_patch(), SEED);
    segment(&mut e, &[on(key(0, 60, 1)), bend(-1, 2.0)]);
    segment(&mut e, &[note_pitch(NoteKey::note_id(1), 1.0)]);
    settle(&mut e);
    assert_eq!(pitch_of(&e, 1), 63.0);
    assert_no_alloc(|| e.reset());
    assert!(!e.pitch().is_active());
    segment(&mut e, &[on(key(0, 60, 2))]);
    assert_eq!(pitch_of(&e, 2), 60.0, "a note after a reset is unbent");
    assert_eq!(e.pitch().bend(0), 0.0);
}

#[test]
fn a_note_started_two_semitones_up_sounds_like_the_key_two_semitones_up_bit_for_bit() {
    let patch = every_kind_patch(200.0);
    let frames = 24_000;
    let bent = vec![
        (0, bend(0, 2.0)),
        (0, on(NoteKey::new(60, 0))),
        (12_000, off(NoteKey::new(60, 0))),
    ];
    let plain = vec![
        (0, on(NoteKey::new(62, 0))),
        (12_000, off(NoteKey::new(62, 0))),
    ];
    let a = drive(&mut engine(&patch, SEED), &bent, frames, 512, |_, _, _| {});
    let b = drive(&mut engine(&patch, SEED), &plain, frames, 512, |_, _, _| {});
    assert!(a.0.iter().any(|x| *x != 0.0));
    assert_eq!(a, b);
    // And a bend of 0 changes nothing at all.
    let zero = vec![
        (0, on(NoteKey::new(62, 0))),
        (6_000, bend(0, 0.0)),
        (9_000, note_pitch(NoteKey::new(62, 0), 0.0)),
        (12_000, off(NoteKey::new(62, 0))),
    ];
    let c = drive(&mut engine(&patch, SEED), &zero, frames, 512, |_, _, _| {});
    assert_eq!(c, b);
}

#[test]
fn bends_render_the_same_bits_at_every_host_block_size() {
    let patch = every_kind_patch(200.0);
    let frames = 30_000;
    let mut ev = vec![
        (0, on(key(0, 60, 0))),
        (100, on(key(1, 67, 1))),
        (20_000, off(key(0, 60, 0))),
        (21_000, off(key(1, 67, 1))),
    ];
    // A 14-bit-like stream on channel 1 every 7 ms, and a note offset curve on note 0 every segment.
    for k in 0..200u64 {
        ev.push((
            200 + k * 336,
            bend(1, enth_engine::bend_semitones((8192 + k * 20) as u16, 2.0)),
        ));
    }
    for k in 0..300u64 {
        ev.push((
            300 + k * 32,
            note_pitch(NoteKey::note_id(0), k as f32 * 0.001),
        ));
    }
    ev.sort_by_key(|(f, _)| *f);
    let reference = drive(&mut engine(&patch, SEED), &ev, frames, 512, |_, _, _| {});
    for block in [1, 64, 100, 4096] {
        let got = drive(&mut engine(&patch, SEED), &ev, frames, block, |_, _, _| {});
        assert!(got == reference, "block {block}");
    }
}

#[test]
fn pitch_events_never_allocate_even_in_a_flood() {
    let mut e = engine(&every_kind_patch(100.0), SEED);
    let mut events = vec![on(key(0, 60, 0)), on(key(5, 64, 1))];
    for k in 0..2000 {
        events.push(bend((k % 17) as i16 - 1, k as f32 * 0.01));
        events.push(note_pitch(NoteKey::note_id(k % 3), f32::NAN));
        events.push(note_pitch(key(-1, -1, -1), 300.0));
    }
    segment(&mut e, &events);
    settle(&mut e);
    for &v in e.active_voices() {
        let p = e.notes().pitch_cur[v];
        assert!(p.is_finite());
        assert!(p <= 64.0 + 96.0, "offsets are clamped to 96 semitones: {p}");
    }
}
