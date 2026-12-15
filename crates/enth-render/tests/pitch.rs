//! Pitch in a performance (lane PB): bends, per-note pitch moves and curves.

use enth_patch::Patch;
use enth_patch::catalogue::{OscParam, PhaseMode};
use enth_render::{
    Bend, Note, NotePitch, Performance, PitchPoint, RenderSpec, curve_at, curve_moves, render,
};

fn reset_saw() -> Patch {
    let mut p = Patch::init();
    p.generators[0].values[OscParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    p
}

fn one(key: u8) -> Performance {
    Performance {
        notes: vec![Note::new(key, 0.8, 0.1, 0.6)],
        duration_s: 0.8,
        ..Performance::default()
    }
}

#[test]
fn a_bend_at_the_note_on_and_a_note_move_at_the_note_on_start_the_note_there() {
    let spec = RenderSpec::default();
    let up = render(&reset_saw(), &one(62), &spec).unwrap();
    let bent = Performance {
        bends: vec![Bend {
            time_s: 0.1,
            semitones: 1.5,
        }],
        note_pitch: vec![NotePitch {
            time_s: 0.1,
            note: 0,
            semitones: 0.5,
        }],
        ..one(60)
    };
    assert_eq!(render(&reset_saw(), &bent, &spec).unwrap(), up);
    // A bend before the note, then a return to 0 later: the note starts bent.
    let early = Performance {
        bends: vec![Bend {
            time_s: 0.0,
            semitones: 2.0,
        }],
        ..one(60)
    };
    assert_eq!(render(&reset_saw(), &early, &spec).unwrap(), up);
}

#[test]
fn bad_pitch_moves_are_refused() {
    let spec = RenderSpec::default();
    let bad = |p: Performance| render(&reset_saw(), &p, &spec).unwrap_err().code();
    let bend = |time_s, semitones| Performance {
        bends: vec![Bend { time_s, semitones }],
        ..one(60)
    };
    let note = |time_s, note, semitones| Performance {
        note_pitch: vec![NotePitch {
            time_s,
            note,
            semitones,
        }],
        ..one(60)
    };
    assert_eq!(bad(bend(-1.0, 0.0)), "bad_performance");
    assert_eq!(bad(bend(0.0, 97.0)), "bad_performance");
    assert_eq!(bad(bend(0.0, f32::NAN)), "bad_performance");
    assert_eq!(bad(note(0.2, 1, 1.0)), "bad_performance", "no note 1");
    assert_eq!(
        bad(note(0.05, 0, 1.0)),
        "bad_performance",
        "before the note-on"
    );
    assert_eq!(bad(note(0.2, 0, -96.5)), "bad_performance");
    assert!(
        render(&reset_saw(), &note(0.7, 0, 96.0), &spec).is_ok(),
        "in the release"
    );
}

#[test]
fn a_curve_is_linear_in_cents_and_holds_its_ends() {
    let pts = [
        PitchPoint {
            time_s: 1.0,
            cents: 0.0,
        },
        PitchPoint {
            time_s: 2.0,
            cents: 100.0,
        },
        PitchPoint {
            time_s: 2.0,
            cents: -50.0,
        },
        PitchPoint {
            time_s: 3.0,
            cents: 50.0,
        },
    ];
    assert_eq!(curve_at(&pts, 0.0), 0.0);
    assert_eq!(curve_at(&pts, 1.5), 50.0);
    assert!((curve_at(&pts, 1.999) - 99.9).abs() < 1e-9);
    assert_eq!(
        curve_at(&pts, 2.0),
        -50.0,
        "two points at one time make a step"
    );
    assert_eq!(curve_at(&pts, 2.5), 0.0);
    assert_eq!(curve_at(&pts, 9.0), 50.0);
    assert_eq!(curve_at(&[], 1.0), 0.0);
}

#[test]
fn curve_moves_sample_every_segment_boundary_and_skip_repeats() {
    let pts = [
        PitchPoint {
            time_s: 0.0,
            cents: 0.0,
        },
        PitchPoint {
            time_s: 0.01,
            cents: 100.0,
        },
    ];
    let moves = curve_moves(&pts, 0.0, 0.0, 1.0, 48_000, |s| s as f32);
    // 0 at 0 s is no move; then one per 32 frames until the boundary at or after 10 ms (480 frames = 15 segments).
    assert_eq!(moves.len(), 15);
    assert_eq!(moves[0].0, 32.0 / 48_000.0);
    assert_eq!(moves.last().unwrap(), &(480.0 / 48_000.0, 1.0));
    // A fixed offset alone is one move at the start.
    let fixed = curve_moves(&[], 25.0, 0.3, 1.0, 48_000, |s| s as f32);
    assert_eq!(fixed, vec![(0.3, 0.25)]);
    // Nothing at or after the end of the render.
    assert_eq!(curve_moves(&[], 25.0, 1.0, 1.0, 48_000, |s| s as f32), []);
    // A quantizer that rounds to a grid repeats values, and repeats give no move.
    let coarse = curve_moves(&pts, 0.0, 0.0, 1.0, 48_000, |s| {
        (s * 4.0).round() as f32 / 4.0
    });
    let values: Vec<f32> = coarse.iter().map(|m| m.1).collect();
    assert_eq!(values, [0.25, 0.5, 0.75, 1.0]);
}
