//! `spectrum` end to end (lane SPC, a hidden kind): what the oscillator plays measured against its description
//! (each harmonic's level by a Blackman-Harris spectrum), the morph through the engine's own smoothing and routes
//! (a jump of the value is a 10 ms ramp, never a click; an LFO on `morph` keeps the level), aliasing at high keys,
//! the structural levels recompiling the table, and the module contract (no allocation in `process`, separate
//! state per module, host-block independence). `docs/dsp/spectrum.md` records the numbers
//! (`cargo test -p enth-engine --test spectrum -- --nocapture`).
#![allow(
    clippy::print_stderr,
    reason = "the measurements print what docs/dsp/spectrum.md records"
)]

mod common;

use common::{SEED, SR, bits, drive, engine, events, id, note, render};
use enth_dsp::alias::{FFT_LEN, Measure, alias_db, midi_hz, power_spectrum};
use enth_dsp::util::math;
use enth_engine::{EventKind, PrepareCfg, compile};
use enth_patch::catalogue::{
    AdsrParam, LfoParam, PhaseMode, SpectrumParam, SpectrumPhases, spectrum_level_param,
};
use enth_patch::{ModuleInstance, ModuleKind, ParamAddr, Patch, Route};

const SRATE: f64 = SR as f64;
const FRAMES: usize = FFT_LEN + 8_192;
/// Four periods at 187.5 Hz: the RMS window of the morph's level.
const PERIOD: usize = 1_024;

/// `Patch::init()` with its oscillator replaced by `spectrum1`, under a gate envelope (sustain 100 %, no attack,
/// decay or release), the phase reset so every render starts the same.
fn rig(edit: impl FnOnce(&mut ModuleInstance)) -> Patch {
    let mut p = Patch::init();
    p.generators.clear();
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 0.0;
    let mut m = ModuleInstance::new(id("spectrum1"), ModuleKind::Spectrum);
    m.values[SpectrumParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    edit(&mut m);
    p.generators.push(m);
    p
}

fn set_levels(m: &mut ModuleInstance, b: bool, levels: &[f32]) {
    for k in 1..=24 {
        let v = levels.get(k - 1).copied().unwrap_or(-60.0);
        m.values[spectrum_level_param(b, k).unwrap().index()] = v;
    }
}

/// The choir case: harmonic 3 at 0 dB in A and off in B, harmonic 4 the other way round; 1, 2 and 5 the same.
fn choir(m: &mut ModuleInstance) {
    set_levels(m, false, &[0.0, -6.0, 0.0, -60.0, -12.0]);
    set_levels(m, true, &[0.0, -6.0, -60.0, 0.0, -12.0]);
}

/// The amplitude of each harmonic 1..=n of the left channel after the first 8,192 frames (Blackman-Harris, ±6 bins).
fn harmonics(x: &[f32], f0: f64, n: usize) -> Vec<f64> {
    let spec = power_spectrum(&x[8_192..8_192 + FFT_LEN]);
    let bin = |f: f64| (f * FFT_LEN as f64 / SRATE).round() as usize;
    (1..=n)
        .map(|k| {
            let c = bin(f0 * k as f64);
            spec[c.saturating_sub(6)..=c + 6].iter().sum::<f64>().sqrt()
        })
        .collect()
}

fn db(x: f64) -> f64 {
    20.0 * math::log10(x)
}

#[test]
fn the_harmonics_are_the_description() {
    // A at morph 0 and B at morph 100, with every macro on: each harmonic's level relative to the fundamental is
    // the description's (levels, tilt, the formant bump, odd/even), within 0.05 dB.
    for (morph, b) in [(0.0f32, false), (100.0, true)] {
        let p = rig(|m| {
            choir(m);
            m.values[SpectrumParam::Morph.index()] = morph;
            m.values[SpectrumParam::Tilt.index()] = -3.0;
            m.values[SpectrumParam::Formant.index()] = 4.0;
            m.values[SpectrumParam::FormantGain.index()] = 6.0;
            m.values[SpectrumParam::OddEven.index()] = -25.0;
        });
        let (x, _, _) = render(&p, &[note(57, 0, FRAMES as u64)], FRAMES, 512, SEED);
        let f0 = midi_hz(57.0);
        let got = harmonics(&x, f0, 6);
        let m = &p.generators[0].values;
        let d = enth_engine::modules::spectrum::description(m);
        let levels = if b { d.b_db } else { d.a_db };
        let want_db = |k: usize| -> Option<f64> {
            let l = f64::from(levels[k - 1]);
            if l <= -60.0 {
                return None;
            }
            let x = math::log2(k as f64 / 4.0) / 0.5;
            let mut v = l - 3.0 * math::log2(k as f64) + 6.0 * math::exp(-0.5 * x * x);
            if k.is_multiple_of(2) {
                v += db(0.75);
            }
            Some(v)
        };
        for k in 2..=6 {
            match want_db(k) {
                Some(w) => {
                    let rel = db(got[k - 1] / got[0]) - (w - want_db(1).unwrap());
                    eprintln!("morph {morph}: harmonic {k} off by {rel:+.4} dB");
                    assert!(rel.abs() < 0.05, "morph {morph} k {k}: {rel:+.3} dB");
                }
                None => assert!(
                    db(got[k - 1] / got[0]) < -90.0,
                    "morph {morph} k {k} is off"
                ),
            }
        }
    }
}

/// The morph's level in the engine, RMS per 4 periods (the note tuned to 187.5 Hz, so 4 periods are exactly 1,024
/// samples) against the held ends: `morph` jumping from 0 to 100 % by one value event (the engine's 10 ms smoothing
/// makes it a ramp, so the largest sample-to-sample step stays that of the held waves) and an LFO on `morph`.
#[test]
fn morphing_keeps_the_level_and_never_clicks() {
    // F#3 (184.997 Hz) + 23.2731 ct = 187.5 Hz: a period of 256 samples.
    let key = 54u8;
    let tuned = |m: &mut ModuleInstance| {
        choir(m);
        m.values[SpectrumParam::Fine.index()] = 23.2731;
    };
    let held = |morph: f32| {
        let p = rig(|m| {
            tuned(m);
            m.values[SpectrumParam::Morph.index()] = morph;
        });
        render(&p, &[note(key, 0, 48_000)], 24_000, 512, SEED).0
    };
    let (a, b) = (held(0.0), held(100.0));
    let rms = |x: &[f32]| {
        (x.iter().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>() / x.len() as f64).sqrt()
    };
    let ends = rms(&a[4_800..4_800 + 4 * PERIOD]).min(rms(&b[4_800..4_800 + 4 * PERIOD]));
    let step = |x: &[f32]| {
        x.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    let held_step = step(&a[480..]).max(step(&b[480..]));

    // A jump by one value event at 0.25 s.
    let p = rig(tuned);
    let (_, map) = compile(&p, &PrepareCfg::new(SR)).unwrap();
    let morph = map
        .get(&"spectrum1.morph".parse::<ParamAddr>().unwrap())
        .unwrap();
    let mut ev = events(&[note(key, 0, 48_000)]);
    ev.push((
        12_000,
        EventKind::Param {
            id: morph,
            value: 100.0,
        },
    ));
    ev.sort_by_key(|(f, _)| *f);
    let mut e = engine(&p, SEED);
    let (jump, _) = drive(&mut e, &ev, 24_000, 512, |_, _, _| {});
    let jump_step = step(&jump[480..]);
    let jump_level = jump[11_000..14_000]
        .as_chunks::<PERIOD>()
        .0
        .iter()
        .map(|c| db(rms(c) / ends))
        .fold(f64::INFINITY, f64::min);

    // An LFO (1 Hz sine, bipolar, full depth) on morph from 50 %: every position, both ways, held a moment at each end.
    let mut p = rig(|m| {
        tuned(m);
        m.values[SpectrumParam::Morph.index()] = 50.0;
    });
    let mut lfo = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 1.0;
    p.modulators.push(lfo);
    p.routes.push(Route {
        src: "lfo1".parse().unwrap(),
        dst: "spectrum1.morph".parse().unwrap(),
        depth: 100.0,
    });
    let (swept, _, _) = render(&p, &[note(key, 0, 96_000)], 96_000, 512, SEED);
    let swept_level = swept[4_800..]
        .as_chunks::<PERIOD>()
        .0
        .iter()
        .map(|c| db(rms(c) / ends))
        .fold(f64::INFINITY, f64::min);
    let swept_step = step(&swept[480..]);
    eprintln!(
        "held step {held_step:.4}; jump: step {jump_step:.4}, level {jump_level:+.3} dB; LFO: step {swept_step:.4}, level {swept_level:+.3} dB"
    );
    assert!(jump_step < held_step * 1.5, "{jump_step} vs {held_step}");
    assert!(swept_step < held_step * 1.5, "{swept_step} vs {held_step}");
    assert!(
        jump_level > -0.15 && swept_level > -0.15,
        "{jump_level} {swept_level}"
    );
}

/// An edit of the rig's `spectrum1`.
type Edit = fn(&mut ModuleInstance);

/// Aliasing at high keys (report 02's measure, 48 kHz): the default saw-like A, a flat spectrum with soft phases and
/// the choir case, halfway through the morph, at keys up to 117 (6.6 kHz, where only harmonics 1 to 3 fit).
#[test]
fn spectrum_tables_are_band_limited() {
    let mut worst = f64::NEG_INFINITY;
    let cases: [(&str, Edit); 3] = [
        ("saw", |_| {}),
        ("flat, soft phases", |m| {
            set_levels(m, false, &[0.0; 24]);
            set_levels(m, true, &[0.0; 24]);
            m.values[SpectrumParam::Phases.index()] = SpectrumPhases::Soft.index() as f32;
        }),
        ("choir", choir),
    ];
    for (name, edit) in cases {
        let p = rig(|m| {
            edit(m);
            m.values[SpectrumParam::Morph.index()] = 50.0;
        });
        for key in [33u8, 57, 81, 93, 105, 117] {
            let (x, _, _) = render(&p, &[note(key, 0, FRAMES as u64)], FRAMES, 512, SEED);
            let a = alias_db(
                &x[8_192..],
                midi_hz(f64::from(key)),
                SRATE,
                &Measure::REPORT_02,
            );
            eprintln!("{name} key {key}: {a:.1} dB");
            worst = worst.max(a);
            assert!(a < -90.0, "{name} key {key}: {a:.1} dB");
        }
    }
    eprintln!("worst alias {worst:.1} dB");
}

/// The harmonic levels are structural: a patch with other levels compiles another table, and the default render
/// is a saw at morph 0 (harmonic k at -20·log10 k dB).
#[test]
fn levels_recompile_the_table() {
    let p = rig(|_| {});
    let (x, _, _) = render(&p, &[note(57, 0, FRAMES as u64)], FRAMES, 512, SEED);
    let got = harmonics(&x, midi_hz(57.0), 8);
    for k in 2..=8 {
        let want = (-20.0 * math::log10(k as f64) * 10.0).round() / 10.0;
        let rel = db(got[k - 1] / got[0]) - want;
        assert!(rel.abs() < 0.05, "k {k}: {rel:+.3} dB");
    }
    let q = rig(|m| set_levels(m, false, &[0.0, -60.0, -3.0]));
    let (y, _, _) = render(&q, &[note(57, 0, FRAMES as u64)], FRAMES, 512, SEED);
    let got = harmonics(&y, midi_hz(57.0), 4);
    assert!(db(got[1] / got[0]) < -90.0);
    assert!((db(got[2] / got[0]) + 3.0).abs() < 0.05);
    assert!(db(got[3] / got[0]) < -90.0);
}

/// Two `spectrum` modules keep their own tables and phases, and the render does not depend on the host block size.
#[test]
fn modules_are_separate_and_blocks_do_not_matter() {
    let mut p = rig(choir);
    let mut second = ModuleInstance::new(id("spectrum2"), ModuleKind::Spectrum);
    second.values[SpectrumParam::Semi.index()] = 7.0;
    second.values[SpectrumParam::Morph.index()] = 100.0;
    p.generators.push(second);
    let notes = [note(48, 0, 20_000), note(55, 5_000, 30_000)];
    let (a, _, _) = render(&p, &notes, 40_000, 512, SEED);
    let (b, _, _) = render(&p, &notes, 40_000, 37, SEED);
    assert_eq!(bits(&a), bits(&b));
    assert!(a.iter().all(|x| x.is_finite()));
    // The second module alone is not the pair.
    let mut only = rig(|_| {});
    only.generators[0] = p.generators[1].clone();
    let (c, _, _) = render(&only, &notes, 40_000, 512, SEED);
    assert_ne!(bits(&a), bits(&c));
}
