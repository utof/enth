//! Lane CRO: the create objective's pitch guard (`enth_solver::create::guard`). The clip's own patch pays nothing,
//! the same patch an octave up pays what `sound/1`'s guard would count (48 units of 25 ct), a candidate without a
//! pitch pays the missing charge, an unpitched clip switches the term off, the lean pitch reading equals the full
//! one, and the guarded workers add exactly the penalty to their distance.
//! The measurements behind it are in docs/s2a-templates.md ("Why the objective overshoots").

mod create_support;

use create_support::{SR, init, set};
use enth_analysis::descriptors::NoteTiming;
use enth_analysis::test_signals::white_noise;
use enth_patch::Patch;
use enth_render::{DEFAULT_SEED, Note, Performance, RenderSpec, render};
use enth_solver::create::guard::{ClipGuard, GuardCfg};
use enth_solver::create::{Target, TargetPerf};
use enth_solver::robust::RobustMetricTarget;

const ON_S: f64 = 128.0 / SR as f64;
const HOLD_S: f64 = 0.6;
const LEN_S: f64 = 0.9;

fn perf() -> Performance {
    Performance {
        notes: vec![Note::new(57, 0.8, ON_S, ON_S + HOLD_S)],
        duration_s: LEN_S,
        ..Performance::default()
    }
}

fn mid(p: &Patch) -> Vec<f32> {
    render(p, &perf(), &RenderSpec::new(SR, DEFAULT_SEED))
        .unwrap()
        .mid()
}

fn timing() -> NoteTiming {
    NoteTiming {
        on_s: ON_S,
        off_s: Some(ON_S + HOLD_S),
    }
}

/// A saw held at full level: a clear pitch and a clear odd share.
fn saw() -> Patch {
    let mut p = init();
    set(&mut p, "env1.sustain", 100.0);
    p
}

fn target_of(audio: Vec<f32>) -> Target {
    let duration_s = audio.len() as f64 / f64::from(SR);
    Target {
        audio,
        sample_rate: SR,
        render_seed: DEFAULT_SEED,
        perf: TargetPerf {
            key: 57,
            velocity: 0.8,
            on_s: ON_S,
            hold_s: HOLD_S,
            duration_s,
            f0_hz: None,
        },
        bandwidth_hz: None,
        noise_floor_dbfs: None,
    }
}

#[test]
fn the_clips_own_patch_pays_nothing_and_an_octave_pays_its_cents() {
    let p = saw();
    let clip = mid(&p);
    let guard = ClipGuard::from_audio(&clip, timing(), f64::from(SR), GuardCfg::default());
    assert!(guard.target().pitch_ct.is_some(), "a saw has a pitch");
    let mut w = guard.worker();
    assert_eq!(guard.penalty(&mut w, &clip), 0.0);

    let mut up = p.clone();
    set(&mut up, "osc1.semi", 12.0);
    let r = w.read(&mid(&up), timing(), true);
    let (pitch, _) = guard.terms(&r);
    // 1200 ct in units of 25 ct.
    assert!((pitch - 48.0).abs() < 1.0, "pitch term {pitch}");
    let cfg = GuardCfg::default();
    let penalty = guard.penalty(&mut w, &mid(&up));
    assert!(
        penalty >= cfg.weight * 47.0_f64.min(cfg.cap),
        "penalty {penalty}"
    );

    // A few cents of detune stay inside the free band.
    let mut near = p.clone();
    set(&mut near, "osc1.fine", 3.0);
    let (pitch, _) = guard.terms(&w.read(&mid(&near), timing(), true));
    assert!(pitch < 0.2, "3 ct read as {pitch} units");
}

#[test]
fn an_unpitched_clip_has_no_pitch_term() {
    let noise = white_noise(f64::from(SR), 0.2, LEN_S, 7);
    let guard = ClipGuard::from_audio(&noise, timing(), f64::from(SR), GuardCfg::default());
    assert_eq!(guard.target().pitch_ct, None);
    let mut w = guard.worker();
    assert_eq!(guard.penalty(&mut w, &mid(&saw())), 0.0);
}

#[test]
fn a_candidate_without_a_pitch_pays_the_missing_charge() {
    let cfg = GuardCfg::default();
    let guard = ClipGuard::from_audio(&mid(&saw()), timing(), f64::from(SR), cfg);
    let mut w = guard.worker();
    let noise = white_noise(f64::from(SR), 0.2, LEN_S, 7);
    assert_eq!(w.read(&noise, timing(), false).pitch_ct, None);
    assert_eq!(
        guard.penalty(&mut w, &noise),
        cfg.weight * cfg.pitch_missing
    );
    // `sound/1`'s rule (both readings or nothing) is the setting 0.
    let plain = ClipGuard::from_audio(
        &mid(&saw()),
        timing(),
        f64::from(SR),
        GuardCfg {
            pitch_missing: 0.0,
            ..cfg
        },
    );
    assert_eq!(plain.penalty(&mut w, &noise), 0.0);
}

#[test]
fn the_lean_pitch_reading_equals_the_full_one() {
    let guard = ClipGuard::from_audio(&mid(&saw()), timing(), f64::from(SR), GuardCfg::default());
    let mut w = guard.worker();
    let mut clips = vec![mid(&saw()), white_noise(f64::from(SR), 0.2, LEN_S, 3)];
    for (addr, v) in [
        ("osc1.semi", -12.0),
        ("osc1.semi", 7.0),
        ("osc1.fine", 31.0),
    ] {
        let mut p = saw();
        set(&mut p, addr, v);
        clips.push(mid(&p));
    }
    let mut sine = saw();
    set(&mut sine, "osc1.wave", 0.0);
    clips.push(mid(&sine));
    for clip in &clips {
        let lean = w.read(clip, timing(), false);
        let full = w.read(clip, timing(), true);
        assert_eq!(lean.pitch_ct, full.pitch_ct);
        assert_eq!(lean.odd_share, None);
    }
}

#[test]
fn the_guarded_workers_add_the_penalty_to_their_distance() {
    let p = saw();
    let target = target_of(mid(&p));
    let guard = ClipGuard::from_target(&target, GuardCfg::default());
    let mut up = p.clone();
    set(&mut up, "osc1.semi", 12.0);
    let mut gw = guard.worker();
    let penalty = guard.penalty(&mut gw, &mid(&up));
    assert!(penalty > 0.0);

    let metric = target.metric_target();
    let plain = metric.worker().distance(&up);
    let guarded = metric.guarded_worker(&guard).distance(&up);
    assert_eq!(guarded, plain + penalty);
    assert_eq!(
        metric.guarded_worker(&guard).distance(&p),
        metric.worker().distance(&p)
    );

    let robust = RobustMetricTarget::from_target(&target);
    let plain = robust.worker().distance(&up);
    let guarded = robust.guarded_worker(&guard).distance(&up);
    assert_eq!(guarded, plain + penalty);
    assert_eq!(
        robust.guarded_worker(&guard).distance(&p),
        robust.worker().distance(&p)
    );
    // The same patch, twice: a pure function of the candidate.
    assert_eq!(guarded, robust.guarded_worker(&guard).distance(&up));
}
