//! Pressure and timbre in a performance (lane MPE): channel and per-note moves, their order and their checks.

use enth_patch::Patch;
use enth_patch::catalogue::{OscParam, PhaseMode};
use enth_patch::model::Route;
use enth_render::{
    ChannelExpression, Note, NoteExpression, Performance, RenderSpec, pressure_value, render,
    timbre_value,
};

/// A reset-phase saw whose pan follows `src`.
fn routed(src: &str) -> Patch {
    let mut p = Patch::init();
    p.generators[0].values[OscParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    p.routes.push(Route {
        src: src.parse().unwrap(),
        dst: "voice.pan".parse().unwrap(),
        depth: 60.0,
    });
    p
}

fn two() -> Performance {
    Performance {
        notes: vec![Note::new(60, 0.8, 0.1, 0.5), Note::new(64, 0.8, 0.1, 0.5)],
        duration_s: 0.8,
        ..Performance::default()
    }
}

fn chan(time_s: f64, value: f32) -> ChannelExpression {
    ChannelExpression { time_s, value }
}

fn note(time_s: f64, note: usize, value: f32) -> NoteExpression {
    NoteExpression {
        time_s,
        note,
        value,
    }
}

#[test]
fn a_channel_value_and_the_same_value_on_every_note_render_the_same_bits() {
    let spec = RenderSpec::default();
    for src in ["pressure", "timbre"] {
        let p = routed(src);
        let v = if src == "pressure" {
            pressure_value(100)
        } else {
            timbre_value(20)
        };
        let base = render(&p, &two(), &spec).unwrap();
        let (by_channel, by_note) = if src == "pressure" {
            (
                Performance {
                    pressure: vec![chan(0.1, v)],
                    ..two()
                },
                Performance {
                    note_pressure: vec![note(0.1, 0, v), note(0.1, 1, v)],
                    ..two()
                },
            )
        } else {
            (
                Performance {
                    timbre: vec![chan(0.1, v)],
                    ..two()
                },
                Performance {
                    note_timbre: vec![note(0.1, 0, v), note(0.1, 1, v)],
                    ..two()
                },
            )
        };
        let a = render(&p, &by_channel, &spec).unwrap();
        let b = render(&p, &by_note, &spec).unwrap();
        assert_eq!(
            a, b,
            "{src}: a value at the note-on reaches the note either way"
        );
        assert_ne!(a, base, "{src} moves the pan");
        // Values at rest leave the bits alone.
        let rest = Performance {
            pressure: vec![chan(0.0, 0.0)],
            timbre: vec![chan(0.0, 0.0)],
            ..two()
        };
        assert_eq!(render(&p, &rest, &spec).unwrap(), base, "{src}");
    }
}

#[test]
fn bad_expression_moves_are_refused() {
    let spec = RenderSpec::default();
    let p = routed("pressure");
    let bad = |perf: Performance| render(&p, &perf, &spec).unwrap_err().code();
    let pressure = |time_s, value| Performance {
        pressure: vec![chan(time_s, value)],
        ..two()
    };
    let timbre = |time_s, value| Performance {
        timbre: vec![chan(time_s, value)],
        ..two()
    };
    assert_eq!(bad(pressure(-1.0, 0.5)), "bad_performance");
    assert_eq!(bad(pressure(0.0, -0.1)), "bad_performance");
    assert_eq!(bad(pressure(0.0, 1.1)), "bad_performance");
    assert_eq!(bad(timbre(0.0, -1.1)), "bad_performance");
    assert_eq!(bad(timbre(0.0, f32::NAN)), "bad_performance");
    assert!(render(&p, &timbre(0.0, -1.0), &spec).is_ok());
    let on_note = |time_s, n, value| Performance {
        note_timbre: vec![note(time_s, n, value)],
        ..two()
    };
    assert_eq!(bad(on_note(0.2, 2, 0.0)), "bad_performance", "no note 2");
    assert_eq!(
        bad(on_note(0.05, 0, 0.5)),
        "bad_performance",
        "before the note-on"
    );
    assert!(
        render(&p, &on_note(0.7, 0, 0.5), &spec).is_ok(),
        "in the release"
    );
    let pressed = Performance {
        note_pressure: vec![note(0.2, 1, 2.0)],
        ..two()
    };
    assert_eq!(bad(pressed), "bad_performance");
}
