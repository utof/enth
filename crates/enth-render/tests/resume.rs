//! Snapshot and resume (lane HOK): a render in pieces is the whole render, from any frame, any number of times, and a
//! continuation that changes the past is refused. The golden cases check every module kind
//! (`tests/golden/tests/resume.rs`); this file checks the split frames, the block sizes and the errors on one patch
//! that plays everything a performance can carry.

use enth_patch::catalogue::{AdsrParam, LfoParam, LfoScope, OscParam};
use enth_patch::model::Route;
use enth_patch::{MacroIndex, ModuleId, ModuleInstance, ModuleKind, Patch};
use enth_render::{
    Automation, Bend, ChannelExpression, Control, Controller, Note, NoteExpression, NotePitch,
    Performance, RenderError, RenderOutput, RenderSpec, Renderer, StereoMode, render_with_stereo,
};

fn id(s: &str) -> ModuleId {
    ModuleId::new(s).unwrap()
}

fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}

/// Two saws, noise, a filter, both LFO scopes, a compressor and a reverb; macro 1 and the pressure and timbre sources
/// routed.
fn patch() -> Patch {
    let mut p = Patch::init();
    let mut osc2 = ModuleInstance::new(id("osc2"), ModuleKind::Osc);
    osc2.values[OscParam::Fine.index()] = 3.0;
    p.generators.push(osc2);
    p.generators
        .push(ModuleInstance::new(id("noise1"), ModuleKind::Noise));
    p.voice_fx
        .push(ModuleInstance::new(id("filter1"), ModuleKind::Svf));
    p.modulators[0].values[AdsrParam::Release.index()] = 200.0;
    p.modulators
        .push(ModuleInstance::new(id("lfo1"), ModuleKind::Lfo));
    let mut lfo2 = ModuleInstance::new(id("lfo2"), ModuleKind::Lfo);
    lfo2.values[LfoParam::Scope.index()] = LfoScope::Global.index() as f32;
    p.modulators.push(lfo2);
    p.fx.push(ModuleInstance::new(id("comp1"), ModuleKind::Comp));
    p.fx.push(ModuleInstance::new(id("reverb1"), ModuleKind::Reverb));
    for (src, dst, depth) in [
        ("macro1", "filter1.cutoff", 50.0),
        ("lfo1", "osc2.pw", 30.0),
        ("lfo2", "voice.pan", 20.0),
        ("pressure", "noise1.level", 40.0),
        ("timbre", "filter1.resonance", 30.0),
    ] {
        p.routes.push(Route {
            src: src.parse().unwrap(),
            dst: dst.parse().unwrap(),
            depth,
        });
    }
    p
}

/// Two notes, bends, a note's own pitch, pressure and timbre, macro and mod-wheel moves and automation.
fn perf() -> Performance {
    let m1 = Controller::Macro(MacroIndex::new(0).unwrap());
    Performance {
        notes: vec![Note::new(48, 0.8, 0.0, 0.5), Note::new(55, 0.7, 0.21, 0.7)],
        automation: vec![Automation {
            time_s: 0.3,
            addr: "filter1.resonance".parse().unwrap(),
            value: 40.0,
        }],
        controls: vec![
            Control {
                time_s: 0.05,
                controller: m1,
                value: 0.8,
            },
            Control {
                time_s: 0.4,
                controller: Controller::ModWheel,
                value: 0.5,
            },
        ],
        bends: vec![
            Bend {
                time_s: 0.1,
                semitones: 2.0,
            },
            Bend {
                time_s: 0.25,
                semitones: -1.0,
            },
        ],
        note_pitch: vec![NotePitch {
            time_s: 0.3,
            note: 1,
            semitones: 0.5,
        }],
        pressure: vec![ChannelExpression {
            time_s: 0.15,
            value: 0.6,
        }],
        timbre: vec![ChannelExpression {
            time_s: 0.35,
            value: -0.4,
        }],
        note_pressure: vec![NoteExpression {
            time_s: 0.25,
            note: 1,
            value: 0.3,
        }],
        note_timbre: vec![NoteExpression {
            time_s: 0.45,
            note: 0,
            value: 0.5,
        }],
        duration_s: 0.9,
        ..Performance::default()
    }
}

fn joined(parts: &[RenderOutput]) -> (Vec<u32>, Vec<u32>) {
    let mut l = Vec::new();
    let mut r = Vec::new();
    for p in parts {
        l.extend(bits(&p.left));
        r.extend(bits(&p.right));
    }
    (l, r)
}

#[test]
fn a_render_in_pieces_is_the_whole_render_at_any_split_and_block() {
    let (p, perf, spec) = (patch(), perf(), RenderSpec::default());
    let frames = 43_200;
    for mode in [StereoMode::Auto, StereoMode::Forced] {
        for block in [512, 100, 4096] {
            let whole = render_with_stereo(&p, &perf, &spec, block, mode).unwrap();
            assert_eq!(whole.frames(), frames);
            // Frame 0, one frame, the segment grid and around it, the block grid and around it, events' frames, the
            // last frame and the end.
            for at in [
                0, 1, 31, 32, 33, 511, 512, 513, 2_400, 4_800, 10_080, 20_000, 43_199, 43_200,
            ] {
                let mut run = Renderer::with_stereo(&p, &spec, block, mode).unwrap();
                let head = run.play_until(&perf, at).unwrap();
                assert_eq!(head.frames(), at);
                let tail = run.play(&perf).unwrap();
                let (l, r) = joined(&[head, tail.clone()]);
                assert_eq!(l, bits(&whole.left), "{mode:?} block {block} split {at}");
                assert_eq!(r, bits(&whole.right), "{mode:?} block {block} split {at}");
                assert_eq!(tail.stats, whole.stats);
                assert_eq!(run.frame(), frames);
            }
        }
    }
}

#[test]
fn a_snapshot_resumes_any_number_of_times_and_in_a_chain() {
    let (p, perf, spec) = (patch(), perf(), RenderSpec::default());
    let whole = render_with_stereo(&p, &perf, &spec, 512, StereoMode::Auto).unwrap();
    let mut run = Renderer::new(&p, &spec).unwrap();
    let mut parts = Vec::new();
    let mut snaps = Vec::new();
    for at in [700, 9_001, 9_001, 15_360, 30_000] {
        parts.push(run.play_until(&perf, at).unwrap());
        snaps.push(run.snapshot());
    }
    parts.push(run.play(&perf).unwrap());
    let (l, _) = joined(&parts);
    assert_eq!(l, bits(&whole.left));
    // Each snapshot, after the original went on, more than once; and a copy of a copy.
    for s in &snaps {
        let at = s.frame();
        for _ in 0..2 {
            let again = s.clone().play(&perf).unwrap();
            assert_eq!(bits(&again.left), bits(&whole.left[at..]), "from {at}");
            assert_eq!(bits(&again.right), bits(&whole.right[at..]), "from {at}");
        }
        let mut copy = s.snapshot();
        let mid = copy.play_until(&perf, at + 3_333).unwrap();
        let rest = copy.snapshot().play(&perf).unwrap();
        let (l, _) = joined(&[mid, rest]);
        assert_eq!(l, bits(&whole.left[at..]), "copy of a copy from {at}");
    }
}

#[test]
fn a_change_from_the_split_on_is_the_whole_render_with_that_change() {
    let (p, perf, spec) = (patch(), perf(), RenderSpec::default());
    let at = 14_401;
    let mut run = Renderer::new(&p, &spec).unwrap();
    run.play_until(&perf, at).unwrap();
    let t = at as f64 / 48_000.0;
    for (what, moved) in [
        (
            "a parameter",
            Performance {
                automation: [
                    perf.automation.clone(),
                    vec![Automation {
                        time_s: t,
                        addr: "filter1.cutoff".parse().unwrap(),
                        value: 900.0,
                    }],
                ]
                .concat(),
                ..perf.clone()
            },
        ),
        (
            "a macro",
            Performance {
                controls: [
                    perf.controls.clone(),
                    vec![Control {
                        time_s: t,
                        controller: Controller::Macro(MacroIndex::new(0).unwrap()),
                        value: 0.1,
                    }],
                ]
                .concat(),
                ..perf.clone()
            },
        ),
        (
            "a note and a bend later",
            Performance {
                notes: [perf.notes.clone(), vec![Note::new(60, 0.9, 0.5, 0.8)]].concat(),
                bends: [
                    perf.bends.clone(),
                    vec![Bend {
                        time_s: 0.6,
                        semitones: 7.0,
                    }],
                ]
                .concat(),
                ..perf.clone()
            },
        ),
    ] {
        let whole = render_with_stereo(&p, &moved, &spec, 512, StereoMode::Auto).unwrap();
        let resumed = run.snapshot().play(&moved).unwrap();
        assert_eq!(bits(&resumed.left), bits(&whole.left[at..]), "{what}");
        assert_eq!(bits(&resumed.right), bits(&whole.right[at..]), "{what}");
        assert_eq!(resumed.stats, whole.stats, "{what}");
    }
    // The unchanged continuation is still there.
    let plain = render_with_stereo(&p, &perf, &spec, 512, StereoMode::Auto).unwrap();
    assert_eq!(
        bits(&run.play(&perf).unwrap().left),
        bits(&plain.left[at..])
    );
}

#[test]
fn a_continuation_that_changes_the_past_or_ends_before_the_frame_is_refused() {
    let (p, perf, spec) = (patch(), perf(), RenderSpec::default());
    let mut run = Renderer::new(&p, &spec).unwrap();
    run.play_until(&perf, 20_000).unwrap();
    let refused = |e: RenderError| matches!(e, RenderError::BadPerformance(_));
    // A move before the frame (the first bend at 0.1 s), a value changed by one bit, a note added before it.
    let mut earlier = perf.clone();
    earlier.bends[0].semitones = 2.5;
    let mut one_bit = perf.clone();
    one_bit.controls[0].value = f32::from_bits(0.8f32.to_bits() + 1);
    let mut note = perf.clone();
    note.notes.push(Note::new(70, 0.5, 0.2, 0.3));
    for bad in [earlier, one_bit, note] {
        assert!(refused(run.snapshot().play(&bad).unwrap_err()));
    }
    // Too short.
    let short = Performance {
        duration_s: 0.3,
        ..perf.clone()
    };
    assert!(refused(run.snapshot().play(&short).unwrap_err()));
    // A bad performance is the error `render` gives; nothing moved.
    let mut nan = perf.clone();
    nan.automation[0].value = f32::NAN;
    assert!(refused(run.play(&nan).unwrap_err()));
    assert_eq!(run.frame(), 20_000);
    // A change at the frame itself is the future: accepted. Moves at the frame, or later, of anything.
    let mut at = perf.clone();
    at.controls.push(Control {
        time_s: 20_000.0 / 48_000.0,
        controller: Controller::ModWheel,
        value: 1.0,
    });
    assert!(run.snapshot().play(&at).is_ok());
    // Stopping before the frame renders nothing and moves nothing.
    let none = run.play_until(&perf, 10).unwrap();
    assert_eq!((none.frames(), run.frame()), (0, 20_000));
    // A patch that does not compile and a bad spec are the errors of `render`.
    assert!(matches!(
        Renderer::new(&p, &RenderSpec::new(1_000, 1)).unwrap_err(),
        RenderError::BadSpec(_)
    ));
}
