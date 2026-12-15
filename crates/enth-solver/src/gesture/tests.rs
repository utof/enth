use super::*;
use enth_patch::wire;
use enth_render::{Control as Move, Controller, Note, render};

/// The init patch with a low-pass `filter1` whose cutoff macro 1 sweeps, and a held sustain.
fn swept() -> Patch {
    let mut p = Patch::init();
    let ops = wire::resolve_str(
        &p,
        r#"[{"add": "svf", "id": "filter1", "params": {"cutoff": 300, "resonance": 10}},
            {"set": "env1.sustain", "to": 100},
            {"route": "macro1 -> filter1.cutoff", "depth": "60%"}]"#,
    )
    .unwrap();
    apply_all(&mut p, &ops).unwrap();
    p
}

fn note(dur: f64) -> Performance {
    Performance {
        notes: vec![Note::new(48, 0.8, 0.0, dur)],
        duration_s: dur,
        ..Performance::default()
    }
}

/// Macro 1 ramped from `a` at `t0` to `b` at `t1`, one move per 32-frame segment.
fn ramp(perf: &mut Performance, a: f64, b: f64, t0: f64, t1: f64) {
    let seg = 32.0 / 48_000.0;
    let mut t = 0.0;
    while t < perf.duration_s {
        let r = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
        perf.controls.push(Move {
            time_s: t,
            controller: Controller::Macro(MacroIndex::new(0).unwrap()),
            value: (a + (b - a) * r) as f32,
        });
        t += seg;
    }
}

fn cfg() -> GestureCfg {
    GestureCfg {
        window_s: 0.1,
        hop_s: 0.1,
        moment_budget: 24,
        frame_budget: 8,
        seed: 1,
        fit: FitMode::Held,
        sweeps: 2,
    }
}

#[test]
fn frames_merge_into_anchors_and_pins_and_fill_the_span() {
    let patch = swept();
    let perf = note(1.0);
    let target = vec![0.0f32; 48_000];
    let controls = [Control::Macro(MacroIndex::new(0).unwrap())];
    let moments = [Moment {
        time_s: 0.3,
        label: Some("open".to_owned()),
    }];
    let pins = [Pin {
        control: 0,
        time_s: 0.5,
        value: 0.25,
    }];
    let cfg = GestureCfg {
        hop_s: 0.2,
        ..cfg()
    };
    let job = Job {
        patch: &patch,
        perf: &perf,
        spec: RenderSpec::default(),
        target: &target,
        controls: &controls,
        moments: &moments,
        pins: &pins,
        span: (0.1, 0.9),
        cfg: &cfg,
    };
    let f = frames(&job).unwrap();
    let times: Vec<f64> = f.iter().map(|f| f.time_s).collect();
    assert_eq!(times.len(), 5, "{times:?}");
    for (t, want) in times.iter().zip([0.1, 0.3, 0.5, 0.7, 0.9]) {
        assert!((t - want).abs() < 1e-9, "{times:?}");
    }
    assert_eq!(f[1].moment, Some(0));
    assert_eq!(f[2].pins, vec![0]);
    // A window near the end stays inside the render.
    assert!(f[4].target.span.end <= 48_000);
    // Moments and pins only.
    let only = GestureCfg { hop_s: 0.0, ..cfg };
    let job = Job { cfg: &only, ..job };
    assert_eq!(frames(&job).unwrap().len(), 2);
}

#[test]
fn a_swept_macro_is_recovered_and_the_fit_is_deterministic() {
    let patch = swept();
    let mut target_perf = note(0.8);
    ramp(&mut target_perf, 0.15, 0.85, 0.15, 0.65);
    let spec = RenderSpec::default();
    let target = render(&patch, &target_perf, &spec).unwrap().mid();
    let perf = note(0.8);
    let controls = [Control::Macro(MacroIndex::new(0).unwrap())];
    let moments = [
        Moment {
            time_s: 0.2,
            label: None,
        },
        Moment {
            time_s: 0.6,
            label: None,
        },
    ];
    let cfg = cfg();
    let job = Job {
        patch: &patch,
        perf: &perf,
        spec,
        target: &target,
        controls: &controls,
        moments: &moments,
        pins: &[],
        span: (0.1, 0.7),
        cfg: &cfg,
    };
    let fit_a = fit(&job, &mut FrameWorker::new(48_000)).unwrap();
    let truth = |t: f64| 0.15 + 0.7 * ((t - 0.15) / 0.5).clamp(0.0, 1.0);
    for f in &fit_a.fits {
        let err = (f.values[0] - truth(f.time_s)).abs();
        assert!(
            err < 0.06,
            "at {} s: fitted {} for {} (distance {})",
            f.time_s,
            f.values[0],
            truth(f.time_s),
            f.distance
        );
        assert!(f.distance <= f.start_distance);
    }
    assert_eq!(
        fit_a.renders,
        fit_a.fits.iter().map(|f| f.renders).sum::<usize>()
    );
    let fit_b = fit(&job, &mut FrameWorker::new(48_000)).unwrap();
    assert_eq!(fit_a.fits, fit_b.fits);
}

#[test]
fn a_pin_holds_its_value_and_the_other_control_fits_around_it() {
    let mut patch = swept();
    let ops = wire::resolve_str(
        &patch,
        r#"[{"route": "macro2 -> osc1.level", "depth": "-50%"}]"#,
    )
    .unwrap();
    apply_all(&mut patch, &ops).unwrap();
    let mut target_perf = note(0.5);
    ramp(&mut target_perf, 0.6, 0.6, 0.0, 0.5);
    let spec = RenderSpec::default();
    let target = render(&patch, &target_perf, &spec).unwrap().mid();
    let perf = note(0.5);
    let controls = [
        Control::Macro(MacroIndex::new(0).unwrap()),
        Control::Macro(MacroIndex::new(1).unwrap()),
    ];
    let pins = [Pin {
        control: 1,
        time_s: 0.25,
        value: 0.0,
    }];
    let cfg = GestureCfg {
        hop_s: 0.0,
        ..cfg()
    };
    let job = Job {
        patch: &patch,
        perf: &perf,
        spec,
        target: &target,
        controls: &controls,
        moments: &[],
        pins: &pins,
        span: (0.25, 0.25),
        cfg: &cfg,
    };
    let f = fit(&job, &mut FrameWorker::new(48_000)).unwrap();
    assert_eq!(f.fits.len(), 1);
    assert_eq!(f.fits[0].values[1], 0.0);
    assert!((f.fits[0].values[0] - 0.6).abs() < 0.06, "{:?}", f.fits[0]);
}

#[test]
fn bad_controls_and_settings_are_refused() {
    let patch = swept();
    let perf = note(0.5);
    let target = vec![0.0f32; 24_000];
    let cfg = cfg();
    let wave = [Control::Param("osc1.wave".parse().unwrap())];
    let job = Job {
        patch: &patch,
        perf: &perf,
        spec: RenderSpec::default(),
        target: &target,
        controls: &wave,
        moments: &[],
        pins: &[],
        span: (0.1, 0.4),
        cfg: &cfg,
    };
    let mut w = FrameWorker::new(48_000);
    assert_eq!(fit(&job, &mut w).unwrap_err().code(), "not_continuous");
    let job = Job {
        controls: &[],
        ..job
    };
    assert_eq!(fit(&job, &mut w).unwrap_err().code(), "no_controls");
    let short = GestureCfg {
        window_s: 0.01,
        ..cfg.clone()
    };
    let cut = [Control::Param("filter1.cutoff".parse().unwrap())];
    let job = Job {
        controls: &cut,
        cfg: &short,
        ..job
    };
    assert_eq!(fit(&job, &mut w).unwrap_err().code(), "bad_gesture_cfg");
}

#[test]
fn note_pitch_follows_the_held_note_and_its_bend() {
    let mut perf = note(1.0);
    assert!((note_f0(&perf, 0.5).unwrap() - 130.8128).abs() < 1e-3);
    perf.bends.push(enth_render::Bend {
        time_s: 0.4,
        semitones: 12.0,
    });
    assert!((note_f0(&perf, 0.5).unwrap() - 261.6256).abs() < 1e-3);
    perf.notes.push(Note::new(60, 0.8, 0.2, 0.6));
    assert_eq!(note_f0(&perf, 0.5), None);
    assert!(note_f0(&perf, 0.7).is_some());
}

#[test]
fn a_curve_that_repeats_per_note_becomes_an_mseg_and_a_parameter_gets_a_carrier() {
    let patch = swept();
    let mut perf = note(2.0);
    perf.notes = vec![Note::new(48, 0.8, 0.0, 1.0), Note::new(48, 0.8, 1.0, 2.0)];
    let times: Vec<f64> = (0..=20).map(|k| f64::from(k) * 0.1).collect();
    let m1 = Control::Macro(MacroIndex::new(0).unwrap());
    // The same rise in each note.
    let rise: Vec<f64> = times
        .iter()
        .map(|t| 0.2 + 0.6 * f64::from((t * 10.0).round() as i32 % 10) / 10.0)
        .collect();
    let p = forms::mseg(
        &patch,
        core::slice::from_ref(&m1),
        &times,
        core::slice::from_ref(&rise),
        &[None],
        &perf,
        0.02,
    );
    assert!(
        matches!(p.repeats, forms::Repeats::Yes { notes: 2, .. }),
        "{:?}",
        p.repeats
    );
    assert_eq!(p.shapes.len(), 1);
    assert_eq!(p.shapes[0].points[0].0, 0.0);
    let mut with = patch.clone();
    apply_all(&mut with, &p.ops).unwrap();
    let id = p.shapes[0].id.clone();
    let route = with
        .routes
        .iter()
        .find(|r| r.src == enth_patch::ModSource::Module(id.clone()))
        .unwrap();
    assert_eq!(route.dst.to_string(), "filter1.cutoff");
    assert_eq!(route.depth, 60.0);
    assert_eq!(with.macros[0].value, 0.0);
    // A curve that does not repeat.
    let drift: Vec<f64> = times.iter().map(|t| t / 2.0).collect();
    let q = forms::mseg(&patch, &[m1], &times, &[drift], &[None], &perf, 0.02);
    assert!(
        matches!(q.repeats, forms::Repeats::No { .. }),
        "{:?}",
        q.repeats
    );
    // A parameter's curve gets a carrier on the first macro nothing routes from.
    let cut = Control::Param("filter1.cutoff".parse().unwrap());
    let f = forms::param_forms(&patch, &[cut], &[vec![0.3, 0.5, 0.4]], &[]);
    let Some(forms::ParamForm::Carrier { index, lo, hi, ops }) = &f[0] else {
        panic!("{f:?}");
    };
    assert_eq!((index.one_based(), *lo, *hi), (2, 0.3, 0.5));
    assert!((f[0].as_ref().unwrap().knob(0.4).unwrap() - 0.5).abs() < 1e-12);
    let mut carried = patch.clone();
    apply_all(&mut carried, ops).unwrap();
    assert_eq!(carried.routes.len(), patch.routes.len() + 1);
    assert_eq!(carried.routes[..patch.routes.len()], patch.routes[..]);
    // Macro 2 busy in the performance: the carrier takes macro 3.
    let f = forms::param_forms(
        &patch,
        &[Control::Param("filter1.cutoff".parse().unwrap())],
        &[vec![0.3, 0.5]],
        &[MacroIndex::new(1).unwrap()],
    );
    assert!(
        matches!(&f[0], Some(forms::ParamForm::Carrier { index, .. }) if index.one_based() == 3)
    );
}

#[test]
fn a_render_cut_at_a_window_is_the_prefix_of_the_whole() {
    // Every candidate renders the performance only up to its window's end: that must be the same samples as the
    // whole render's start (moves after the cut, a note-off after it, a held note).
    let patch = swept();
    let mut whole = note(1.0);
    whole.notes[0].off_s = 0.8;
    ramp(&mut whole, 0.2, 0.9, 0.1, 0.9);
    let spec = RenderSpec::default();
    let full = render(&patch, &whole, &spec).unwrap().mid();
    let mut cut = whole.clone();
    cut.duration_s = 0.437;
    let part = render(&patch, &cut, &spec).unwrap().mid();
    assert_eq!(part.len(), 20_976);
    assert_eq!(part[..], full[..part.len()]);
}

/// `FrameWorker` without its resumable form: every candidate renders from frame 0, as before lane HOK.
struct FromZero(FrameWorker);

impl FrameObjective for FromZero {
    fn distances(&mut self, frame: &FrameTarget, candidates: &[Patch]) -> Vec<f64> {
        self.0.distances(frame, candidates)
    }
}

/// `FrameWorker` counting the candidates that came with a kept render.
struct Counting(FrameWorker, usize, usize);

impl FrameObjective for Counting {
    fn distances(&mut self, frame: &FrameTarget, candidates: &[Patch]) -> Vec<f64> {
        self.0.distances(frame, candidates)
    }

    fn resumed(
        &mut self,
        frame: &FrameTarget,
        candidates: &[Patch],
        from: Vec<Option<window::Paused>>,
        keep: usize,
    ) -> Vec<(f64, Option<window::Paused>)> {
        self.1 += candidates.len();
        self.2 += from.iter().filter(|f| f.is_some()).count();
        self.0.resumed(frame, candidates, from, keep)
    }
}

#[test]
fn resuming_kept_renders_changes_no_fit() {
    // Lane HOK: the fit resumes a candidate's own earlier render (or reads its kept signal) instead of rendering from
    // frame 0. The fits must be the same bits: values, distances, renders. Two controls, a pin, anchors and a grid.
    let mut patch = swept();
    let ops = wire::resolve_str(
        &patch,
        r#"[{"route": "macro2 -> osc1.level", "depth": "-50%"}]"#,
    )
    .unwrap();
    apply_all(&mut patch, &ops).unwrap();
    let mut target_perf = note(0.9);
    ramp(&mut target_perf, 0.2, 0.8, 0.1, 0.8);
    let spec = RenderSpec::default();
    let target = render(&patch, &target_perf, &spec).unwrap().mid();
    let perf = note(0.9);
    let controls = [
        Control::Macro(MacroIndex::new(0).unwrap()),
        Control::Macro(MacroIndex::new(1).unwrap()),
    ];
    let moments = [
        Moment {
            time_s: 0.3,
            label: None,
        },
        Moment {
            time_s: 0.7,
            label: None,
        },
    ];
    let pins = [Pin {
        control: 1,
        time_s: 0.5,
        value: 0.2,
    }];
    let cfg = GestureCfg {
        hop_s: 0.05,
        ..cfg()
    };
    let job = Job {
        patch: &patch,
        perf: &perf,
        spec,
        target: &target,
        controls: &controls,
        moments: &moments,
        pins: &pins,
        span: (0.05, 0.85),
        cfg: &cfg,
    };
    let from_zero = fit(&job, &mut FromZero(FrameWorker::new(48_000))).unwrap();
    let mut counting = Counting(FrameWorker::new(48_000), 0, 0);
    let resumed = fit(&job, &mut counting).unwrap();
    assert_eq!(resumed.fits, from_zero.fits);
    assert_eq!(resumed.renders, from_zero.renders);
    assert_eq!(counting.1, resumed.renders);
    // Reuse happened: the warm starts, the anchors' settings and the neighbours' in propagation.
    assert!(
        counting.2 * 5 > counting.1,
        "{} of {} candidates came with a kept render",
        counting.2,
        counting.1
    );
}

// ---------------------------------------------------------------------------------------------------------------
// The causal fit (lane GFT)
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn steps_jump_at_zero_then_ramp_on_the_segment_grid() {
    let sr = 48_000;
    let grid = |v: f64| v as f32;
    // One point: a jump at 0 and nothing else (its ramp from 0 to itself is flat).
    assert_eq!(
        causal::steps(&[(0.3, 0.5)], 1.0, sr, &grid),
        vec![(0.0, 0.5)]
    );
    // Two points: the ramp steps at every 32-frame boundary after the first point's frame, then lands on the second.
    let s = causal::steps(&[(0.1, 0.0), (0.2, 1.0)], 1.0, sr, &grid);
    assert_eq!(s[0], (0.0, 0.0));
    let first = (0.1f64 * 48_000.0).round() as u64;
    let b = (first / 32 + 1) * 32;
    assert!((s[1].0 - b as f64 / 48_000.0).abs() < 1e-12, "{s:?}");
    assert!(
        s[1..]
            .windows(2)
            .all(|w| w[1].0 > w[0].0 && w[1].1 > w[0].1)
    );
    assert_eq!(*s.last().unwrap(), (0.2, 1.0));
    // Nothing at or after the cut.
    let cut = causal::steps(&[(0.1, 0.0), (0.2, 1.0)], 0.15, sr, &grid);
    assert!(cut.iter().all(|(t, _)| *t < 0.15) && cut.len() < s.len());
    // A flat stretch adds no step.
    let flat = causal::steps(&[(0.1, 0.4), (0.2, 0.4), (0.3, 0.4)], 1.0, sr, &grid);
    assert_eq!(flat, vec![(0.0, 0.4)]);
}

/// `FrameWorker` without its continued form: every causal candidate renders from frame 0.
struct ZeroCausal(FrameWorker);

impl FrameObjective for ZeroCausal {
    fn distances(&mut self, frame: &FrameTarget, candidates: &[Patch]) -> Vec<f64> {
        self.0.distances(frame, candidates)
    }
}

#[test]
fn the_causal_fit_recovers_a_sweep_and_continuing_changes_nothing() {
    // The swept macro of the held fit's test, a second control and a pin: the causal fit follows the drawn ramp, the
    // pin holds, and continuing the paused render gives exactly the fit that renders every candidate from frame 0.
    let mut patch = swept();
    let ops = wire::resolve_str(
        &patch,
        r#"[{"route": "macro2 -> osc1.level", "depth": "-50%"}]"#,
    )
    .unwrap();
    apply_all(&mut patch, &ops).unwrap();
    let mut target_perf = note(0.9);
    ramp(&mut target_perf, 0.15, 0.85, 0.15, 0.65);
    let spec = RenderSpec::default();
    let target = render(&patch, &target_perf, &spec).unwrap().mid();
    let perf = note(0.9);
    let controls = [
        Control::Macro(MacroIndex::new(0).unwrap()),
        Control::Macro(MacroIndex::new(1).unwrap()),
    ];
    let moments = [Moment {
        time_s: 0.4,
        label: None,
    }];
    let pins = [Pin {
        control: 1,
        time_s: 0.5,
        value: 0.0,
    }];
    let cfg = GestureCfg {
        hop_s: 0.05,
        fit: FitMode::Causal,
        ..cfg()
    };
    let job = Job {
        patch: &patch,
        perf: &perf,
        spec,
        target: &target,
        controls: &controls,
        moments: &moments,
        pins: &pins,
        span: (0.1, 0.75),
        cfg: &cfg,
    };
    let mut w = FrameWorker::new(48_000);
    let a = fit(&job, &mut w).unwrap();
    let truth = |t: f64| 0.15 + 0.7 * ((t - 0.15) / 0.5).clamp(0.0, 1.0);
    let mut errs: Vec<f64> = a
        .fits
        .iter()
        .map(|f| (f.values[0] - truth(f.time_s)).abs())
        .collect();
    errs.sort_by(f64::total_cmp);
    assert!(errs[errs.len() / 2] < 0.04, "median error {errs:?}");
    assert!(
        a.fits
            .iter()
            .filter(|f| !f.pins.is_empty())
            .all(|f| f.values[1] == 0.0)
    );
    assert_eq!(a.renders, a.fits.iter().map(|f| f.renders).sum::<usize>());
    // The candidates rendered a hop and half a window each, the carried render one pass over the span per sweep.
    let last = a.fits.last().unwrap().time_s;
    assert_eq!(cfg.sweeps, 2);
    assert!(a.path_frames > 0 && a.path_frames <= 2 * ((last * 48_000.0) as u64 + 2));
    assert!(
        w.rendered_frames() < (a.renders as u64) * 48_000 / 4,
        "{}",
        w.rendered_frames()
    );
    // Every candidate from frame 0: the same fit, bit for bit.
    let b = fit(&job, &mut ZeroCausal(FrameWorker::new(48_000))).unwrap();
    assert_eq!(a.fits, b.fits);
    assert_eq!(a.renders, b.renders);
    // And again: deterministic.
    let c = fit(&job, &mut FrameWorker::new(48_000)).unwrap();
    assert_eq!(a.fits, c.fits);
    // One sweep: fewer renders, and its frames hold after their time (another fit).
    let one = GestureCfg { sweeps: 1, ..cfg };
    let d = fit(&Job { cfg: &one, ..job }, &mut FrameWorker::new(48_000)).unwrap();
    assert!(d.renders < a.renders && d.fits != a.fits);
    assert!(d.path_frames <= (last * 48_000.0) as u64 + 2);
}

#[test]
fn the_held_fit_is_the_same_bits_as_before_the_causal_one() {
    // Lane GFT moved the frame search behind an evaluator and added the causal fit. The held fit of the resuming
    // test's job (two controls, a pin, two anchors, a 50 ms grid) must be the same bits as before: the digest of its
    // times, values, distances and renders was taken on main 11c2d095 before the change.
    let mut patch = swept();
    let ops = wire::resolve_str(
        &patch,
        r#"[{"route": "macro2 -> osc1.level", "depth": "-50%"}]"#,
    )
    .unwrap();
    apply_all(&mut patch, &ops).unwrap();
    let mut target_perf = note(0.9);
    ramp(&mut target_perf, 0.2, 0.8, 0.1, 0.8);
    let spec = RenderSpec::default();
    let target = render(&patch, &target_perf, &spec).unwrap().mid();
    let perf = note(0.9);
    let controls = [
        Control::Macro(MacroIndex::new(0).unwrap()),
        Control::Macro(MacroIndex::new(1).unwrap()),
    ];
    let moments = [
        Moment {
            time_s: 0.3,
            label: None,
        },
        Moment {
            time_s: 0.7,
            label: None,
        },
    ];
    let pins = [Pin {
        control: 1,
        time_s: 0.5,
        value: 0.2,
    }];
    let cfg = GestureCfg {
        hop_s: 0.05,
        ..cfg()
    };
    let job = Job {
        patch: &patch,
        perf: &perf,
        spec,
        target: &target,
        controls: &controls,
        moments: &moments,
        pins: &pins,
        span: (0.05, 0.85),
        cfg: &cfg,
    };
    let f = fit(&job, &mut FrameWorker::new(48_000)).unwrap();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |w: u64| {
        for b in w.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for ff in &f.fits {
        eat(ff.time_s.to_bits());
        for v in &ff.values {
            eat(v.to_bits());
        }
        eat(ff.distance.to_bits());
        eat(ff.start_distance.to_bits());
        eat(ff.renders as u64);
    }
    eat(f.renders as u64);
    assert_eq!((f.fits.len(), f.renders), (17, 244));
    assert_eq!(format!("{h:016x}"), "6538f21e1da03f3c");
    assert_eq!(f.path_frames, 0);
}
