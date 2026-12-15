//! `partials` end to end (lane SNP, a hidden kind): what the bank plays measured against its description (each
//! partial's frequency from the phase advance between two windows, its level and its decay from a Blackman-Harris
//! DTFT at its own frequency), pitch bends and glide moving every partial, the alias fade near the Nyquist limit,
//! the level held over a long note, and the module contract (the same bits for any host block, per-note phases).
//! `docs/dsp/partials.md` records the numbers (`cargo test -p enth-engine --test partials -- --nocapture`).
#![allow(
    clippy::print_stderr,
    reason = "the measurements print what docs/dsp/partials.md records"
)]

mod common;

use common::{SEED, SR, bits, drive, engine, events, id, note, render};
use enth_dsp::util::math;
use enth_engine::EventKind;
use enth_engine::modules::Partials;
use enth_patch::catalogue::{
    AdsrParam, GlideMode, PartialField, PartialsParam, PhaseMode, VoiceMode, VoiceParam,
    partial_param,
};
use enth_patch::{ModuleInstance, ModuleKind, Patch};

const SRATE: f64 = SR as f64;
/// The analysis window: 8192 frames (171 ms), Blackman-Harris (side lobes at −92 dB, main lobe ±4 bins = ±23 Hz).
const WIN: usize = 8_192;

/// The wine glass's modes (Csound manual, Appendix E, "Modal Frequency Ratios").
const GLASS: [f32; 5] = [1.0, 2.32, 4.25, 6.63, 9.38];

/// `Patch::init()` with its oscillator replaced by `partials1`, under a gate envelope (sustain 100 %, no attack, decay
/// or release), every partial starting in sine phase.
fn rig(edit: impl FnOnce(&mut ModuleInstance)) -> Patch {
    let mut p = Patch::init();
    p.generators.clear();
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 0.0;
    let mut m = ModuleInstance::new(id("partials1"), ModuleKind::Partials);
    m.values[PartialsParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    edit(&mut m);
    p.generators.push(m);
    p
}

/// Set one field of partials 1.. from `list`; the partials after it take their rest value (off, hold, `k`).
fn set(m: &mut ModuleInstance, field: PartialField, list: &[f32]) {
    for k in 1..=16 {
        let rest = match field {
            PartialField::Ratio => k as f32,
            PartialField::Level => -60.0,
            PartialField::Decay => 60_000.0,
        };
        m.values[partial_param(field, k).unwrap().index()] =
            list.get(k - 1).copied().unwrap_or(rest);
    }
}

/// The glass: five modes, levels 0 to −20 dB, decays from 6 s down to 0.8 s.
fn glass(m: &mut ModuleInstance) {
    held_glass(m);
    set(
        m,
        PartialField::Decay,
        &[6000.0, 3500.0, 2000.0, 1200.0, 800.0],
    );
}

/// The glass's modes and levels, held (no decay).
fn held_glass(m: &mut ModuleInstance) {
    set(m, PartialField::Ratio, &GLASS);
    set(m, PartialField::Level, &[0.0, -4.0, -9.0, -14.0, -20.0]);
}

fn blackman_harris(n: usize) -> Vec<f64> {
    let a = [0.358_75, 0.488_29, 0.141_28, 0.011_68];
    (0..n)
        .map(|i| {
            let x = core::f64::consts::TAU * i as f64 / n as f64;
            a[0] - a[1] * math::cos(x) + a[2] * math::cos(2.0 * x) - a[3] * math::cos(3.0 * x)
        })
        .collect()
}

/// The windowed DTFT of `x[start..start + WIN]` at `f` Hz: (amplitude of a sine there, phase at the window's start).
fn tone(x: &[f32], start: usize, f: f64) -> (f64, f64) {
    tone_n(x, start, f, WIN)
}

/// [`tone`] with a window of `n` frames.
fn tone_n(x: &[f32], start: usize, f: f64, n: usize) -> (f64, f64) {
    let w = blackman_harris(n);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, (&s, &wi)) in x[start..start + n].iter().zip(&w).enumerate() {
        let a = -core::f64::consts::TAU * f * i as f64 / SRATE;
        re += f64::from(s) * wi * math::cos(a);
        im += f64::from(s) * wi * math::sin(a);
    }
    let sum: f64 = w.iter().sum();
    (2.0 * libm::hypot(re, im) / sum, libm::atan2(im, re))
}

/// A partial measured at `f` (Hz, the expected frequency) from two windows `gap` frames apart starting at `start`:
/// its frequency (from the phase advance), its level at the first window (dB), its T60 (s; infinite when it holds).
fn measure(x: &[f32], start: usize, gap: usize, f: f64) -> (f64, f64, f64) {
    measure_n(x, start, gap, f, WIN)
}

/// [`measure`] with windows of `n` frames.
fn measure_n(x: &[f32], start: usize, gap: usize, f: f64, n: usize) -> (f64, f64, f64) {
    let (a1, p1) = tone_n(x, start, f, n);
    let (a2, p2) = tone_n(x, start + gap, f, n);
    let dt = gap as f64 / SRATE;
    let mut d = p2 - p1 - core::f64::consts::TAU * f * dt;
    d = d - core::f64::consts::TAU * libm::round(d / core::f64::consts::TAU);
    let hz = f + d / (core::f64::consts::TAU * dt);
    let fall_db = 20.0 * math::log10(a1 / a2);
    let t60 = if fall_db > 1e-4 {
        60.0 * dt / fall_db
    } else {
        f64::INFINITY
    };
    (hz, 20.0 * math::log10(a1), t60)
}

fn cents(got: f64, want: f64) -> f64 {
    1200.0 * math::log2(got / want)
}

#[test]
fn the_partials_are_the_description() {
    // The glass at A4 (440 Hz), then the same with stretch +10 ct/oct, decay tilt 100 % and detune 15 ct: each
    // partial's frequency within 0.01 ct of the module's own ratios and its T60 within 0.5 % (tilted: the
    // description's times `r^(-1)`); held (no decay), its level relative to the first within 0.02 dB of the
    // description.
    for (stretch, tilt, detune) in [(0.0f32, 0.0f32, 0.0f32), (10.0, 100.0, 15.0)] {
        let globals = |m: &mut ModuleInstance| {
            m.values[PartialsParam::Stretch.index()] = stretch;
            m.values[PartialsParam::DecayTilt.index()] = tilt;
            m.values[PartialsParam::Detune.index()] = detune;
        };
        let p = rig(|m| {
            glass(m);
            globals(m);
        });
        let held = rig(|m| {
            held_glass(m);
            globals(m);
        });
        let ratios = Partials::ratios(&p.generators[0].values);
        let (l, _, _) = render(&p, &[note(69, 0, 120_000)], 120_000, 512, SEED);
        let (h, _, _) = render(&held, &[note(69, 0, 24_000)], 24_000, 512, SEED);
        let levels = [0.0, -4.0, -9.0, -14.0, -20.0];
        let decays = [6.0, 3.5, 2.0, 1.2, 0.8];
        let mut first = 0.0;
        let mut worst = (0.0f64, 0.0f64, 0.0f64);
        for k in 0..5 {
            let f = 440.0 * f64::from(ratios[k]);
            let want_t60 = decays[k] * libm::pow(f64::from(ratios[k]), -f64::from(tilt) / 100.0);
            // Two windows 10 dB of decay apart (at most 0.5 s), on whole segments, each short enough that the partial
            // falls by at most 15 dB inside it (2048 frames at least: the partials are 580 Hz apart or more).
            let gap = ((want_t60 * SRATE / 6.0) as usize).clamp(2_400, 24_000) / 32 * 32;
            let n = ((want_t60 * SRATE / 4.0) as usize).clamp(2_048, WIN);
            let (hz, _, t60) = measure_n(&l, 960, gap, f, n);
            let (_, db, _) = measure(&h, 4_800, 4_800, f);
            if k == 0 {
                first = db;
            }
            let (e_ct, e_db, e_t) = (cents(hz, f), (db - first) - levels[k], t60 / want_t60 - 1.0);
            eprintln!(
                "stretch {stretch} tilt {tilt} detune {detune}: partial {} at {hz:.3} Hz (ratio {:.5}, {e_ct:+.5} ct), \
                 {:+.3} dB ({e_db:+.4}), T60 {t60:.4} s (want {want_t60:.4}, {:+.3} %)",
                k + 1,
                hz / 440.0,
                db - first,
                100.0 * e_t
            );
            worst = (
                worst.0.max(e_ct.abs()),
                worst.1.max(e_db.abs()),
                worst.2.max(e_t.abs()),
            );
        }
        assert!(worst.0 < 0.01, "{worst:?}");
        assert!(worst.1 < 0.02, "{worst:?}");
        assert!(worst.2 < 0.005, "{worst:?}");
        if stretch == 0.0 {
            for k in 0..5 {
                assert_eq!(ratios[k], GLASS[k]);
            }
        } else {
            let moved = cents(f64::from(ratios[1]), 2.32) - 10.0 * math::log2(2.32);
            assert!(moved.abs() <= 15.0 + 1e-3, "{moved}");
        }
    }
}

#[test]
fn bends_and_glide_move_every_partial() {
    // A bend of +2 semitones at 0.5 s (the engine ramps it over at most 10 ms): after it every partial sits 200 ct
    // up. Then a legato glide from A3 to A4 over 100 ms: the first partial's frequency at the end is A4's, and no
    // sample-to-sample step during the glide is larger than the steady tone's largest at A4 (no click).
    let p = rig(held_glass);
    let mut ev = events(&[note(69, 0, 72_000)]);
    ev.push((
        24_000,
        EventKind::Bend {
            channel: -1,
            semitones: 2.0,
        },
    ));
    ev.sort_by_key(|e| e.0);
    let mut e = engine(&p, SEED);
    let (l, _) = drive(&mut e, &ev, 72_000, 512, |_, _, _| {});
    let up = libm::pow(2.0, 2.0 / 12.0);
    let mut worst = 0.0f64;
    for (k, r) in GLASS.iter().enumerate() {
        let f = 440.0 * f64::from(*r) * up;
        let (hz, _, _) = measure(&l, 36_000, 12_000, f);
        worst = worst.max(cents(hz, f).abs());
        eprintln!(
            "bent: partial {} at {hz:.3} Hz ({:+.5} ct)",
            k + 1,
            cents(hz, f)
        );
    }
    assert!(worst < 0.01, "{worst}");

    let mut p = rig(held_glass);
    p.voice.values[VoiceParam::Mode.index()] = VoiceMode::Legato.index() as f32;
    p.voice.values[VoiceParam::Glide.index()] = 100.0;
    p.voice.values[VoiceParam::GlideMode.index()] = GlideMode::Legato.index() as f32;
    let notes = [note(57, 0, 96_000), note(69, 24_000, 96_000)];
    let (l, _, _) = render(&p, &notes, 96_000, 512, SEED);
    let (hz, _, _) = measure(&l, 60_000, 12_000, 440.0);
    eprintln!(
        "after the glide: partial 1 at {hz:.4} Hz ({:+.5} ct)",
        cents(hz, 440.0)
    );
    assert!(cents(hz, 440.0).abs() < 0.01);
    let step = |a: &[f32]| {
        a.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    let (gliding, steady) = (step(&l[24_000..30_000]), step(&l[60_000..72_000]));
    eprintln!("largest step: {gliding:.5} gliding, {steady:.5} steady at A4");
    assert!(gliding <= steady * 1.01, "{gliding} vs {steady}");
}

#[test]
fn partials_fade_out_before_the_nyquist_limit() {
    // One partial on E7 (2637.0 Hz) at ratios that put it at 0.38, 0.425 and 0.46 of the sample rate: full level
    // (a full-scale sine, −3.01 dB on the left channel by the pan law), half (−6.02 dB below), silent.
    let f0 = 440.0 * libm::pow(2.0, (100.0 - 69.0) / 12.0);
    let at = |share: f64| -> f64 {
        let p = rig(|m| {
            set(m, PartialField::Ratio, &[(share * SRATE / f0) as f32]);
            set(m, PartialField::Level, &[0.0]);
        });
        let (l, _, _) = render(&p, &[note(100, 0, 24_000)], 24_000, 512, SEED);
        tone(&l, 4_800, share * SRATE).0
    };
    let full = at(0.38);
    let half = at(0.425);
    let gone = at(0.46);
    eprintln!(
        "alias fade: {:.4} dB at 0.38 fs, {:.4} dB at 0.425 fs, {:.1} dB at 0.46 fs",
        20.0 * math::log10(full),
        20.0 * math::log10(half),
        20.0 * math::log10(gone.max(1e-30))
    );
    // The voice sits in the centre of the constant-power pan law: −3.01 dB on each channel.
    assert!((20.0 * math::log10(full) + 3.0103).abs() < 0.01, "{full}");
    assert!(
        (20.0 * math::log10(half / full) + 6.0206).abs() < 0.01,
        "{half}"
    );
    assert!(gone < 1e-6, "{gone}");
    // Gliding up through the fade, the level falls smoothly: per 512-frame block the RMS never rises, and never
    // falls by more than the fade's slope allows (no step).
    let mut p = rig(|m| {
        set(m, PartialField::Ratio, &[1.0]);
        set(m, PartialField::Level, &[0.0]);
    });
    p.voice.values[VoiceParam::Mode.index()] = VoiceMode::Legato.index() as f32;
    p.voice.values[VoiceParam::Glide.index()] = 2_000.0;
    p.voice.values[VoiceParam::GlideMode.index()] = GlideMode::Legato.index() as f32;
    // Keys 112 and 127 an octave up (semi +12): from 10548 Hz (0.22 fs) to 25088 Hz, through the fade (0.40 to 0.45
    // fs, 19200 to 21600 Hz).
    p.generators[0].values[PartialsParam::Semi.index()] = 12.0;
    let notes = [note(112, 0, 144_000), note(127, 24_000, 144_000)];
    let (l, _, _) = render(&p, &notes, 144_000, 512, SEED);
    let rms: Vec<f64> = l[24_000..120_000]
        .chunks(512)
        .map(|c| {
            (c.iter().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>() / c.len() as f64).sqrt()
        })
        .collect();
    let rise = rms.windows(2).map(|w| w[1] - w[0]).fold(f64::MIN, f64::max);
    let fall = rms.windows(2).map(|w| w[0] - w[1]).fold(f64::MIN, f64::max);
    eprintln!(
        "gliding through the fade: largest rise {rise:.6}, largest fall {fall:.6} per 512 frames (RMS)"
    );
    assert!(rise < 0.01, "{rise}");
    assert!(fall < 0.05, "{fall}");
    assert!(
        rms[0] > 0.45 && *rms.last().unwrap() < 1e-6,
        "{} .. {}",
        rms[0],
        rms.last().unwrap()
    );
}

#[test]
fn a_held_partial_keeps_its_level() {
    // One partial at 1 kHz held for 20 s: the renormalisation keeps the amplitude (0.0000 dB drift) and the
    // frequency.
    let p = rig(|m| {
        set(m, PartialField::Ratio, &[1000.0 / 440.0]);
        set(m, PartialField::Level, &[0.0]);
    });
    let n = 20 * SR as usize;
    let (l, _, _) = render(&p, &[note(69, 0, n as u64)], n, 512, SEED);
    let (f1, d1, _) = measure(&l, 4_800, 4_800, 1000.0);
    let (f2, d2, _) = measure(&l, n - 20_000, 4_800, 1000.0);
    eprintln!("held 20 s: {:+.6} dB, {:+.6} ct", d2 - d1, cents(f2, f1));
    assert!((d2 - d1).abs() < 1e-3);
    assert!(cents(f2, f1).abs() < 1e-3);
    eprintln!("a single partial at level 0 dB: {d1:+.4} dBFS");
}

#[test]
fn the_same_bits_for_any_host_block_and_phases_per_mode() {
    let mut p = rig(glass);
    p.generators[0].values[PartialsParam::Detune.index()] = 10.0;
    let notes = [
        note(60, 0, 30_000),
        note(64, 9_000, 30_000),
        note(67, 18_000, 40_000),
    ];
    let (a, _, _) = render(&p, &notes, 48_000, 512, SEED);
    for block in [1, 37, 4_096] {
        let (b, _, _) = render(&p, &notes, 48_000, block, SEED);
        assert_eq!(bits(&a), bits(&b), "block {block}");
    }
    // Reset: every partial starts in sine phase, so the note starts from 0 and the render seed changes nothing.
    assert_eq!(a[0], 0.0);
    let (other, _, _) = render(&p, &notes, 48_000, 512, SEED + 1);
    assert_eq!(bits(&a), bits(&other));
    // Free: the render seed moves the phases; seeded: the module's seed does, not the render seed.
    p.generators[0].values[PartialsParam::PhaseMode.index()] = PhaseMode::Free.index() as f32;
    let (f1, _, _) = render(&p, &notes, 9_000, 512, SEED);
    let (f2, _, _) = render(&p, &notes, 9_000, 512, SEED + 1);
    assert_ne!(bits(&f1), bits(&f2));
    p.generators[0].values[PartialsParam::PhaseMode.index()] = PhaseMode::Seeded.index() as f32;
    let (s1, _, _) = render(&p, &notes, 9_000, 512, SEED);
    let (s2, _, _) = render(&p, &notes, 9_000, 512, SEED + 1);
    assert_eq!(bits(&s1), bits(&s2));
    p.generators[0].values[PartialsParam::Seed.index()] = 3.0;
    let (s3, _, _) = render(&p, &notes, 9_000, 512, SEED);
    assert_ne!(bits(&s1), bits(&s3));
}

#[test]
fn a_fast_decay_ends_in_true_silence() {
    // A 10 ms decay (the shortest) on a 3 s note: the partial falls below −400 dB within a few hundred milliseconds
    // and is flushed to 0, so the output is exactly 0 and nothing is left subnormal.
    let p = rig(|m| {
        set(m, PartialField::Level, &[0.0]);
        set(m, PartialField::Decay, &[10.0]);
    });
    let mut e = engine(&p, SEED);
    let (l, _) = drive(
        &mut e,
        &events(&[note(57, 0, 144_000)]),
        144_000,
        512,
        |_, _, _| {},
    );
    assert!(l[48_000..].iter().all(|&s| s == 0.0));
    assert_eq!(e.subnormals(), 0);
}
