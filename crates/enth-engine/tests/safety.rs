//! The `safety` stage through the engine (lane SAF, `docs/dsp/safety.md`): it runs after `master.level` wherever it
//! sits in `fx`, keeps every output sample at or under its ceiling on hot sweeps and self-oscillating filters, is the
//! identity bit for bit below its knee, keeps the stereo image, reports what it did, carries its state across a plan
//! swap and never allocates in `process`.
#![cfg(debug_assertions)]

mod common;

#[path = "common/modfx.rs"]
mod modfx;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use common::{SEED, drive, engine, events, id, note};
use enth_dsp::util::math;
use enth_engine::{Engine, EventKind, PrepareCfg, compile};
use enth_patch::catalogue::{
    AdsrParam, CompParam, LadderParam, MasterParam, OscParam, SafetyParam, VoiceParam, Wave,
};
use enth_patch::{ModuleInstance, ModuleKind, Patch};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const FRAMES: usize = 96_000;

fn safety(ceiling_db: f32) -> ModuleInstance {
    let mut m = ModuleInstance::new(id("safety1"), ModuleKind::Safety);
    m.values[SafetyParam::Ceiling.index()] = ceiling_db;
    m
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

/// The highest inter-sample peak of a 4× band-limited reading (64-point windowed sinc), linear.
fn true_peak(x: &[f32]) -> f64 {
    let mut m = 0.0f64;
    for i in 0..x.len() {
        m = m.max(f64::from(x[i].abs()));
        for q in 1..4 {
            m = m.max(modfx::sinc_at(x, i as f64 + f64::from(q) / 4.0).abs());
        }
    }
    m
}

/// Eight sines held over 2 s while the channel bend sweeps them from −48 to +48 semitones, at the master's +12 dB:
/// about 20 dB over a −1 dBFS ceiling.
fn sweep_patch() -> Patch {
    let mut p = Patch::init();
    p.generators[0].values[OscParam::Wave.index()] = Wave::Sine.index() as f32;
    p.voice.values[VoiceParam::Polyphony.index()] = 8.0;
    p.modulators[0].values[AdsrParam::Sustain.index()] = 100.0;
    p.master[MasterParam::Level.index()] = 12.0;
    p
}

fn sweep_events() -> Vec<(u64, EventKind)> {
    let keys = [48, 55, 60, 64, 67, 72, 76, 79];
    let notes: Vec<_> = keys.iter().map(|&k| note(k, 0, FRAMES as u64)).collect();
    let mut ev = events(&notes);
    for step in 0..=96u64 {
        ev.push((
            step * 960,
            EventKind::Bend {
                channel: 0,
                semitones: step as f32 - 48.0,
            },
        ));
    }
    ev.sort_by_key(|(f, _)| *f);
    ev
}

/// Sixteen voices of a saw into a `ladder` at `resonance` 100 % (it rings at its cutoff on its own), at +12 dB.
fn ringing_patch() -> Patch {
    let mut p = Patch::init();
    p.voice.values[VoiceParam::Polyphony.index()] = 16.0;
    p.modulators[0].values[AdsrParam::Sustain.index()] = 100.0;
    let mut l = ModuleInstance::new(id("ladder1"), ModuleKind::Ladder);
    l.values[LadderParam::Resonance.index()] = 100.0;
    l.values[LadderParam::Cutoff.index()] = 700.0;
    p.voice_fx.push(l);
    p.master[MasterParam::Level.index()] = 12.0;
    p
}

fn chord16() -> Vec<(u64, EventKind)> {
    let notes: Vec<_> = (0..16u8)
        .map(|i| {
            note(
                36 + (i * 5) % 60,
                u64::from(i) * 480,
                FRAMES as u64 - 24_000,
            )
        })
        .collect();
    events(&notes)
}

fn run(patch: &Patch, ev: &[(u64, EventKind)]) -> (Vec<f32>, Vec<f32>, Engine) {
    let mut e = engine(patch, SEED);
    let (l, r) = drive(&mut e, ev, FRAMES, 333, |_, _, _| {});
    (l, r, e)
}

#[test]
fn a_hot_sweep_and_a_ringing_filter_stay_under_the_ceiling() {
    for (name, mut patch, ev) in [
        ("sweep", sweep_patch(), sweep_events()),
        ("ringing ladder", ringing_patch(), chord16()),
    ] {
        let (l0, r0, _) = run(&patch, &ev);
        let hot = math::gain_to_db(peak(&l0).max(peak(&r0)));
        assert!(hot > 12.0, "{name}: the patch alone peaks at {hot} dBFS");
        for ceiling in [-1.0f32, -6.0] {
            patch.fx = vec![safety(ceiling)];
            let (l, r, e) = run(&patch, &ev);
            let c = math::db_to_gain(ceiling);
            assert!(peak(&l) <= c && peak(&r) <= c, "{name} at {ceiling} dB");
            let s = e.safety().expect("the plan has a safety stage");
            assert_eq!(s.ceiling_db, ceiling);
            assert!(
                s.reading.max_reduction_db() > hot - ceiling - 1.0,
                "{name}: {s:?}"
            );
            assert!(
                s.reading.reduced_frames > (FRAMES / 2) as u64,
                "{name}: {s:?}"
            );
            assert_eq!(s.reading.non_finite, 0);
            assert_eq!(e.stats().non_finite_samples, 0);
        }
    }
}

#[test]
fn it_runs_after_the_master_level_and_the_other_effects_wherever_it_sits() {
    // The stage first in `fx`, then a compressor with 24 dB of make-up gain, then the master's +12 dB.
    let mut p = ringing_patch();
    let mut comp = ModuleInstance::new(id("comp1"), ModuleKind::Comp);
    comp.values[CompParam::Makeup.index()] = 24.0;
    comp.values[CompParam::Ratio.index()] = 1.0;
    p.fx = vec![safety(-1.0), comp.clone()];
    let (l, r, _) = run(&p, &chord16());
    assert!(peak(&l).max(peak(&r)) <= math::db_to_gain(-1.0));
    // The same bits as with the stage written last.
    p.fx = vec![comp, safety(-1.0)];
    let (l2, r2, _) = run(&p, &chord16());
    assert!(l.iter().zip(&l2).all(|(a, b)| a.to_bits() == b.to_bits()));
    assert!(r.iter().zip(&r2).all(|(a, b)| a.to_bits() == b.to_bits()));
}

#[test]
fn below_its_knee_the_stage_changes_no_bit() {
    // A quiet chord (the master at -24 dB) with a reverb: peaks well under -4 dBFS, the default knee's start.
    let mut p = common::every_kind_patch(300.0);
    p.master[MasterParam::Level.index()] = -24.0;
    let ev = chord16();
    let (l0, r0, _) = run(&p, &ev);
    assert!(peak(&l0).max(peak(&r0)) < math::db_to_gain(-4.0));
    p.fx.push(safety(-1.0));
    let (l, r, e) = run(&p, &ev);
    assert!(l.iter().zip(&l0).all(|(a, b)| a.to_bits() == b.to_bits()));
    assert!(r.iter().zip(&r0).all(|(a, b)| a.to_bits() == b.to_bits()));
    let s = e.safety().unwrap();
    assert_eq!(s.reading.reduced_frames, 0);
    assert_eq!(s.reading.max_reduction_db(), 0.0);
}

#[test]
fn the_gain_is_linked_so_the_image_holds() {
    // Panned right of centre: the channels differ in level, and the stage turns both down by the same gain.
    let mut p = ringing_patch();
    p.voice.values[VoiceParam::Pan.index()] = 0.6;
    let ev = chord16();
    let (l0, r0, _) = run(&p, &ev);
    p.fx = vec![safety(-1.0)];
    let (l, r, _) = run(&p, &ev);
    let mut checked = 0;
    for i in 0..FRAMES {
        if l0[i].abs() > 0.05 && r0[i].abs() > 0.05 {
            let (gl, gr) = (l[i] / l0[i], r[i] / r0[i]);
            assert!((gl - gr).abs() <= 1e-5, "frame {i}: {gl} against {gr}");
            checked += 1;
        }
    }
    assert!(checked > FRAMES / 2, "{checked}");
}

#[test]
fn a_plan_without_the_stage_reads_none() {
    let (_, _, e) = run(&ringing_patch(), &chord16());
    assert_eq!(e.safety(), None);
}

#[test]
fn the_stage_never_allocates() {
    let mut p = ringing_patch();
    p.fx = vec![safety(-3.0)];
    let mut e = engine(&p, SEED);
    let ev = chord16();
    let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    let mut chunk = Vec::with_capacity(64);
    for b in 0..(FRAMES / 512) as u64 {
        chunk.clear();
        chunk.extend(
            ev.iter()
                .filter(|(f, _)| (b * 512..(b + 1) * 512).contains(f))
                .map(|&(f, kind)| enth_engine::Event {
                    offset: (f - b * 512) as u32,
                    kind,
                }),
        );
        assert_no_alloc(|| e.process(&mut l, &mut r, &chunk));
    }
    assert!(e.safety().unwrap().reading.reduced_frames > 0);
}

#[test]
fn a_plan_swap_carries_the_stage() {
    // A recompile of the same patch (an instant swap) half-way through, while the stage is acting, gives the bits of
    // no swap at all: the envelope, the hold and the reading carry.
    let mut p = ringing_patch();
    p.fx = vec![safety(-1.0)];
    let ev = chord16();
    let (l0, r0, e0) = run(&p, &ev);
    let cfg = PrepareCfg::new(common::SR);
    let (plan, _) = compile(&p, &cfg).unwrap();
    let (mut e, mut link) = Engine::with_link(plan, SEED, enth_engine::LinkCapacity::default());
    let (mut l, mut r) = (vec![0.0f32; FRAMES], vec![0.0f32; FRAMES]);
    let mut chunk = Vec::new();
    let block = 333;
    let mut start = 0;
    while start < FRAMES {
        let end = (start + block).min(FRAMES);
        if start <= FRAMES / 2 && FRAMES / 2 < end {
            link.send_plan(compile(&p, &cfg).unwrap().0)
                .expect("room for a plan");
        }
        chunk.clear();
        chunk.extend(
            ev.iter()
                .filter(|(f, _)| (start as u64..end as u64).contains(f))
                .map(|&(f, kind)| enth_engine::Event {
                    offset: (f - start as u64) as u32,
                    kind,
                }),
        );
        e.process(&mut l[start..end], &mut r[start..end], &chunk);
        start = end;
    }
    assert_eq!(e.stats().swaps, 1);
    assert!(l.iter().zip(&l0).all(|(a, b)| a.to_bits() == b.to_bits()));
    assert!(r.iter().zip(&r0).all(|(a, b)| a.to_bits() == b.to_bits()));
    assert_eq!(e.safety(), e0.safety());
}

/// A sine 1 Hz above a quarter of the sample rate at +12 dB: its samples slide through every phase of the cycle once a
/// second, so at one moment they straddle the peaks at ±45° and read 3 dB under the true peak. The worst case of a
/// pure tone for a sample-peak limiter.
fn quarter_rate_patch() -> Patch {
    let mut p = Patch::init();
    p.generators[0].values[OscParam::Wave.index()] = Wave::Sine.index() as f32;
    // Key 126 is 11,839.8 Hz; +23.4 cents is 12,001 Hz.
    p.generators[0].values[OscParam::Fine.index()] = 23.4;
    p.modulators[0].values[AdsrParam::Sustain.index()] = 100.0;
    p.master[MasterParam::Level.index()] = 12.0;
    p
}

/// The inter-sample overshoot of the hard cases at a −1 dBFS ceiling, printed for `docs/dsp/safety.md` (run with
/// `--nocapture`), and bounded: a 4× reading of the output stays within 3.1 dB of the ceiling (a pure tone's worst
/// case is 3.01 dB, at a quarter of the sample rate).
#[test]
fn inter_sample_peaks_of_the_hard_cases() {
    for (name, mut patch, ev) in [
        ("sweep", sweep_patch(), sweep_events()),
        ("ringing ladder", ringing_patch(), chord16()),
        (
            "quarter-rate tone",
            quarter_rate_patch(),
            events(&[note(126, 0, FRAMES as u64)]),
        ),
    ] {
        patch.fx = vec![safety(-1.0)];
        let (l, r, _) = run(&patch, &ev);
        let tp = true_peak(&l).max(true_peak(&r));
        let over = 20.0 * math::log10(tp) + 1.0;
        println!(
            "{name}: sample peak {:.3} dBFS, 4x true peak {:.3} dBTP ({over:+.3} dB over the ceiling)",
            math::gain_to_db(peak(&l).max(peak(&r))),
            20.0 * math::log10(tp)
        );
        assert!(over < 3.1, "{name}: {over}");
    }
}
