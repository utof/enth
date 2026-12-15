//! The `lag` modulator in the engine (lane LAG, 2026-12-15; ADR-0010, `docs/dsp/lag.md`): a macro that jumps reaches
//! an oscillator's level through `lag1` as a ramp of the lag's time, and without it as a jump (the macro's own 10 ms
//! smoothing); an exponential lag follows its closed form at 44.1, 48 and 96 kHz; the render is the same bits for host
//! blocks of 1, 64, 100 and 4096 frames; a mono retrigger keeps a voice's lag moving while a fresh voice starts its
//! own; a global lag starts at the render start and moves an effect. Every `process` call runs under
//! `assert_no_alloc`.
#![cfg(debug_assertions)]

mod common;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use common::{SEED, bits, events, id, note};
use enth_engine::{Engine, Event, EventKind, PrepareCfg, SEG, compile};
use enth_patch::catalogue::{
    AdsrParam, LagParam, LagScope, LagShape, LagStart, OscParam, PhaseMode, Polarity, VoiceMode,
    VoiceParam, Wave,
};
use enth_patch::{ModuleInstance, ModuleKind, Patch, Route};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];

fn route(p: &mut Patch, src: &str, dst: &str, depth: f32) {
    p.routes.push(Route {
        src: src.parse().unwrap(),
        dst: dst.parse().unwrap(),
        depth,
    });
}

/// A sine with a reset phase and the envelope at full sustain from the start, its level 0 until a route moves it.
fn sine() -> Patch {
    let mut p = Patch::init();
    let osc = &mut p.generators[0].values;
    osc[OscParam::Wave.index()] = Wave::Sine.index() as f32;
    osc[OscParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    osc[OscParam::Level.index()] = 0.0;
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    p
}

/// `lag1` after the envelope, with these times and shape, the other parameters at their defaults.
fn add_lag(p: &mut Patch, rise: f32, fall: f32, shape: LagShape) -> &mut [f32] {
    let mut lag = ModuleInstance::new(id("lag1"), ModuleKind::Lag);
    lag.values[LagParam::Rise.index()] = rise;
    lag.values[LagParam::Fall.index()] = fall;
    lag.values[LagParam::Shape.index()] = shape.index() as f32;
    p.modulators.push(lag);
    &mut p.modulators.last_mut().unwrap().values
}

/// The frame of the segment boundary nearest `t` seconds.
fn aligned(t: f64, sr: f32) -> u64 {
    (t * f64::from(sr) / SEG as f64).round() as u64 * SEG as u64
}

/// One segment in ms.
fn seg_ms(sr: f32) -> f64 {
    SEG as f64 * 1000.0 / f64::from(sr)
}

/// Drive `engine` for `frames` frames in host blocks of `block`, each `process` call under `assert_no_alloc`, `probe`
/// after every block; the left channel.
fn drive(
    engine: &mut Engine,
    events: &[(u64, EventKind)],
    frames: usize,
    block: usize,
    mut probe: impl FnMut(&Engine),
) -> Vec<f32> {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    let mut chunk: Vec<Event> = Vec::with_capacity(events.len());
    let (mut next, mut start) = (0, 0);
    while start < frames {
        let end = (start + block).min(frames);
        chunk.clear();
        while let Some(&(f, kind)) = events.get(next) {
            if f >= end as u64 {
                break;
            }
            chunk.push(Event {
                offset: (f - start as u64) as u32,
                kind,
            });
            next += 1;
        }
        assert_no_alloc(|| engine.process(&mut left[start..end], &mut right[start..end], &chunk));
        probe(engine);
        start = end;
    }
    left
}

/// `addr`'s value as the modules saw it in every segment (rendered one segment per call), on the first sounding voice.
fn trace(
    patch: &Patch,
    sr: f32,
    events: &[(u64, EventKind)],
    frames: usize,
    addr: &str,
) -> Vec<f32> {
    let (plan, map) = compile(patch, &PrepareCfg::new(sr)).expect("the patch compiles");
    let param = map.get(&addr.parse().unwrap()).expect("the address");
    let mut engine = Engine::new(plan, SEED);
    let mut out = Vec::new();
    drive(&mut engine, events, frames, SEG, |e| {
        let v = e.active_voices().first().copied().unwrap_or(0);
        out.push(e.value(param, v).unwrap());
    });
    out
}

/// The time from the boundary of segment `from` to the end of segment `k`, in ms.
fn after(k: usize, from: usize, sr: f32) -> f64 {
    (k + 1 - from) as f64 * seg_ms(sr)
}

/// The first segment from `from` on whose value passes `level` (upward when `up`).
fn first(t: &[f32], from: usize, level: f32, up: bool) -> usize {
    (from..t.len())
        .find(|&k| if up { t[k] >= level } else { t[k] <= level })
        .unwrap_or_else(|| panic!("never passes {level}"))
}

/// A held note, macro 1 jumping 0 → 1 at 0.2 s and 1 → 0 at 0.6 s; the two boundaries.
fn jump(sr: f32, frames: usize) -> (Vec<(u64, EventKind)>, usize, usize) {
    let (up, down) = (aligned(0.2, sr), aligned(0.6, sr));
    let mut ev = events(&[note(60, 0, frames as u64)]);
    ev.push((
        up,
        EventKind::Macro {
            index: 0,
            value: 1.0,
        },
    ));
    ev.push((
        down,
        EventKind::Macro {
            index: 0,
            value: 0.0,
        },
    ));
    ev.sort_by_key(|(f, _)| *f);
    (ev, up as usize / SEG, down as usize / SEG)
}

#[test]
fn a_macro_jump_through_a_lag_is_a_ramp_of_its_times_and_without_one_a_jump() {
    let (rise, fall) = (200.0f64, 100.0f64);
    for sr in RATES {
        let frames = aligned(1.0, sr) as usize;
        let (ev, up, down) = jump(sr, frames);
        let mut direct = sine();
        route(&mut direct, "macro1", "osc1.level", 100.0);
        let mut lagged = sine();
        add_lag(&mut lagged, rise as f32, fall as f32, LagShape::Linear);
        route(&mut lagged, "macro1", "lag1.input", 100.0);
        route(&mut lagged, "lag1", "osc1.level", 100.0);
        let d = trace(&direct, sr, &ev, frames, "osc1.level");
        let l = trace(&lagged, sr, &ev, frames, "osc1.level");
        let seg = seg_ms(sr);
        assert_eq!((d[up - 1], l[up - 1]), (0.0, 0.0), "{sr}: still before");

        // Without the lag the level jumps: it is there within the macro's 10 ms smoothing.
        let t = after(first(&d, up, 100.0 - 1e-3, true), up, sr);
        assert!(t <= 10.0 + seg, "{sr}: direct rise {t} ms");
        let t = after(first(&d, down, 1e-3, false), down, sr);
        assert!(t <= 10.0 + seg, "{sr}: direct fall {t} ms");

        // Through the lag: a straight line, a step of 100 · seg / rise per segment, arriving within one segment of
        // `rise`; halfway at half of it.
        let top = first(&l, up, 100.0 - 1e-3, true);
        let t = after(top, up, sr);
        assert!(t > rise - seg && t < rise + seg, "{sr}: lag rise {t} ms");
        let half = after(first(&l, up, 50.0, true), up, sr);
        assert!(
            (half - rise / 2.0).abs() < seg + 1e-9,
            "{sr}: halfway {half} ms"
        );
        let step = 100.0 * seg / rise;
        for k in up + 2..top {
            let dy = f64::from(l[k] - l[k - 1]);
            assert!(
                (dy - step).abs() < 1e-3,
                "{sr}: segment {k}: {dy} vs {step}"
            );
        }
        assert!(
            l[top..down].iter().all(|v| (v - 100.0).abs() < 1e-3),
            "{sr}: holds"
        );
        // Falling: `fall`.
        let bottom = first(&l, down, 1e-3, false);
        let t = after(bottom, down, sr);
        assert!(t > fall - seg && t < fall + seg, "{sr}: lag fall {t} ms");
        let step = 100.0 * seg / fall;
        for k in down + 2..bottom {
            let dy = f64::from(l[k - 1] - l[k]);
            assert!(
                (dy - step).abs() < 1e-3,
                "{sr}: segment {k}: {dy} vs {step}"
            );
        }
        assert!(l[bottom..].iter().all(|v| *v == 0.0), "{sr}: rests at 0");
    }
}

#[test]
fn an_exponential_lag_follows_its_closed_form_at_every_rate() {
    let (rise, fall) = (50.0f64, 300.0f64);
    for sr in RATES {
        let frames = aligned(1.5, sr) as usize;
        let mut p = sine();
        add_lag(&mut p, rise as f32, fall as f32, LagShape::Exponential);
        route(&mut p, "lag1", "osc1.level", 100.0);
        // A stepped automation point on `lag1.input` (no smoothing): it steps at its segment boundary.
        let (_, map) = compile(&p, &PrepareCfg::new(sr)).unwrap();
        let input = map.get(&"lag1.input".parse().unwrap()).unwrap();
        let (up, down) = (aligned(0.1, sr), aligned(0.4, sr));
        let mut ev = events(&[note(60, 0, frames as u64)]);
        ev.push((
            up,
            EventKind::Param {
                id: input,
                value: 100.0,
            },
        ));
        ev.push((
            down,
            EventKind::Param {
                id: input,
                value: 0.0,
            },
        ));
        ev.sort_by_key(|(f, _)| *f);
        let l = trace(&p, sr, &ev, frames, "osc1.level");
        let seg = seg_ms(sr);
        let (up, down) = (up as usize / SEG, down as usize / SEG);
        for (from, time, rising) in [(up, rise, true), (down, fall, false)] {
            let a = libm::pow(1000.0, -seg / time);
            let n60 = (time / seg - 1e-9).ceil() as usize;
            for n in 1..=n60 {
                let gone = 100.0 * libm::pow(a, n as f64);
                let want = if rising { 100.0 - gone } else { gone };
                let got = f64::from(l[from + n - 1]);
                assert!(
                    (got - want).abs() < 1e-3,
                    "{sr} {time}: segment {n}: {got} vs {want}"
                );
            }
            // Within 60 dB (0.1 %) of the step at `time`, and on it exactly once settled.
            let left = f64::from(l[from + n60 - 1]);
            let off = if rising { 100.0 - left } else { left };
            assert!(off <= 0.1 + 1e-4, "{sr} {time}: {off} left at {time} ms");
            let settled = l[from + 3 * n60 - 1];
            assert_eq!(settled, if rising { 100.0 } else { 0.0 }, "{sr} {time}");
        }
    }
}

#[test]
fn the_render_is_the_same_bits_for_every_host_block() {
    for shape in [LagShape::Linear, LagShape::Exponential] {
        let mut p = sine();
        add_lag(&mut p, 40.0, 120.0, shape);
        route(&mut p, "macro1", "lag1.input", 100.0);
        route(&mut p, "macro2", "lag1.rise", -30.0);
        route(&mut p, "lag1", "osc1.level", 80.0);
        route(&mut p, "lag1", "osc1.fine", 20.0);
        let frames = 48_000;
        // Events off the segment grid.
        let mut ev = events(&[note(57, 1_000, 40_000), note(64, 9_001, 30_000)]);
        ev.push((
            10_007,
            EventKind::Macro {
                index: 0,
                value: 0.9,
            },
        ));
        ev.push((
            17_771,
            EventKind::Macro {
                index: 1,
                value: 1.0,
            },
        ));
        ev.push((
            29_999,
            EventKind::Macro {
                index: 0,
                value: 0.1,
            },
        ));
        ev.sort_by_key(|(f, _)| *f);
        let render = |block: usize| {
            let (plan, _) = compile(&p, &PrepareCfg::new(48_000.0)).unwrap();
            let mut e = Engine::new(plan, SEED);
            bits(&drive(&mut e, &ev, frames, block, |_| {}))
        };
        let reference = render(SEG);
        assert!(reference.iter().any(|&b| b != 0), "{shape:?}: it sounds");
        for block in [1, 64, 100, 4096] {
            assert_eq!(render(block), reference, "{shape:?}: block {block}");
        }
    }
}

#[test]
fn a_retrigger_keeps_the_lag_moving_and_a_fresh_voice_starts_its_own() {
    let sr = 48_000.0;
    let rise = 200.0f64;
    let frames = aligned(0.5, sr) as usize;
    let second = aligned(0.1, sr);
    for mode in [VoiceMode::Mono, VoiceMode::Poly] {
        let mut p = sine();
        p.voice.values[VoiceParam::Mode.index()] = mode.index() as f32;
        // Input at 100 % with no route: each fresh voice glides in from 0 at `rise`.
        let lag = add_lag(&mut p, rise as f32, rise as f32, LagShape::Linear);
        lag[LagParam::Input.index()] = 100.0;
        lag[LagParam::Start.index()] = LagStart::Zero.index() as f32;
        route(&mut p, "lag1", "osc1.level", 100.0);
        let ev = events(&[note(57, 0, frames as u64), note(64, second, frames as u64)]);
        let (plan, map) = compile(&p, &PrepareCfg::new(sr)).unwrap();
        let level = map.get(&"osc1.level".parse().unwrap()).unwrap();
        let mut e = Engine::new(plan, SEED);
        let mut seen: Vec<Vec<f32>> = Vec::new();
        drive(&mut e, &ev, frames, SEG, |e| {
            seen.push(
                e.active_voices()
                    .iter()
                    .map(|&v| e.value(level, v).unwrap())
                    .collect(),
            );
        });
        let k = second as usize / SEG;
        let step = (100.0 * seg_ms(sr) / rise) as f32;
        let before = seen[k - 1][0];
        assert!(
            (before - k as f32 * step).abs() < 1e-3,
            "{mode:?}: {before}"
        );
        if mode == VoiceMode::Mono {
            // One voice, retriggered: its lag goes on from where it was.
            assert_eq!(seen[k].len(), 1);
            assert!((seen[k][0] - before - step).abs() < 1e-3, "{:?}", seen[k]);
        } else {
            // Two voices: the first goes on, the fresh one starts from 0.
            assert_eq!(seen[k].len(), 2);
            let (lo, hi) = (seen[k][0].min(seen[k][1]), seen[k][0].max(seen[k][1]));
            assert!((hi - before - step).abs() < 1e-3, "{:?}", seen[k]);
            assert!((lo - step).abs() < 1e-3, "{:?}", seen[k]);
        }
    }
}

#[test]
fn a_global_lag_starts_at_the_render_start_and_moves_an_effect() {
    let sr = 48_000.0;
    let mut p = sine();
    p.generators[0].values[OscParam::Level.index()] = 50.0;
    p.fx.push(ModuleInstance::new(id("delay1"), ModuleKind::Delay));
    // Bipolar, from zero (the middle): the mix starts at its own 100 % and moves to 50 % in half the rise.
    let lag = add_lag(&mut p, 100.0, 100.0, LagShape::Linear);
    lag[LagParam::Scope.index()] = LagScope::Global.index() as f32;
    lag[LagParam::Start.index()] = LagStart::Zero.index() as f32;
    lag[LagParam::Polarity.index()] = Polarity::Bipolar.index() as f32;
    lag[LagParam::Input.index()] = 100.0;
    route(&mut p, "lag1", "delay1.mix", -50.0);
    let frames = aligned(0.4, sr) as usize;
    let ev = events(&[note(57, aligned(0.2, sr), aligned(0.3, sr))]);
    let mix = trace(&p, sr, &ev, frames, "delay1.mix");
    let seg = seg_ms(sr);
    let k = first(&mix, 0, 50.0 + 1e-3, false);
    let t = after(k, 0, sr);
    assert!(t > 50.0 - seg && t < 50.0 + seg, "{t} ms");
    assert!(
        (mix[0] - (100.0 - 50.0 * (seg / 50.0) as f32)).abs() < 1e-3,
        "{}",
        mix[0]
    );
    // A note does not restart it.
    assert!(mix[k..].iter().all(|v| (v - 50.0).abs() < 1e-3));
}
