//! `modal` end to end (lane RES, a hidden voice effect): what the bank rings measured against its description (each
//! mode's frequency from the phase advance between two windows, its T60 from the level fall between them), a click
//! ringing exactly as a `partials` bank with the same lists plays, bends and glide moving every mode, the alias fade,
//! Rings' shapers, the strike window, the level at the defaults, a fast sweep of pitch and damping staying bounded, and
//! the module contract (the same bits for any host block, a dry pass at mix 0, true silence).
//! `docs/dsp/modal.md` records the numbers (`cargo test -p enth-engine --test modal -- --nocapture`).
#![allow(
    clippy::print_stderr,
    reason = "the measurements print what docs/dsp/modal.md records"
)]

mod common;

use common::{SEED, SR, bits, drive, engine, events, id, note, render};
use enth_dsp::util::math;
use enth_engine::EventKind;
use enth_engine::module::{
    MAX_VOICES, NoteState, PrepareCfg, SEG, VoiceBus, VoiceCx, VoiceProcessor, VoiceStart,
};
use enth_engine::modules::{Modal, Partials};
use enth_engine::params::VoiceParams;
use enth_patch::catalogue::{
    AdsrParam, GlideMode, LfoParam, ModalParam, NoiseParam, PartialField, PartialsParam, PhaseMode,
    VoiceMode, VoiceParam, partial_param,
};
use enth_patch::{ModuleInstance, ModuleKind, Patch, Route};

const SRATE: f64 = SR as f64;
/// The analysis window: 8192 frames (171 ms), Blackman-Harris.
const WIN: usize = 8_192;

/// A free-free uniform bar's first four modes (1, 2.756, 5.404 from Rochester PHY103 "Bars and Bells", via the
/// research note; 8.933 the Euler-Bernoulli beam's next root ratio), with levels and decays chosen here.
const BAR: [f32; 4] = [1.0, 2.756, 5.404, 8.933];
const BAR_DB: [f32; 4] = [0.0, -6.0, -10.0, -14.0];
const BAR_MS: [f32; 4] = [3000.0, 1500.0, 800.0, 400.0];

/// Set one field of modes 1.. from `list` in `values` (a `modal` or a `partials` module: the same indices); the modes
/// after it take their rest value (ratio `k`, off, 60 s).
fn set(values: &mut [f32], field: PartialField, list: &[f32]) {
    for k in 1..=16 {
        let rest = match field {
            PartialField::Ratio => k as f32,
            PartialField::Level => -60.0,
            PartialField::Decay => 60_000.0,
        };
        values[partial_param(field, k).unwrap().index()] = list.get(k - 1).copied().unwrap_or(rest);
    }
}

fn bar(values: &mut [f32]) {
    set(values, PartialField::Ratio, &BAR);
    set(values, PartialField::Level, &BAR_DB);
    set(values, PartialField::Decay, &BAR_MS);
}

fn route(src: &str, dst: &str, depth: f32) -> Route {
    Route {
        src: src.parse().expect("route source"),
        dst: dst.parse().expect("route destination"),
        depth,
    }
}

/// `Patch::init()` with its oscillator replaced by white noise at full level, a gate envelope (no attack, decay or
/// release, sustain 100 %) and `modal1` struck for 2 ms (then a 1 ms fall) at −24 dB, then `edit`.
fn rig(edit: impl FnOnce(&mut ModuleInstance)) -> Patch {
    let mut p = Patch::init();
    p.generators.clear();
    p.generators
        .push(ModuleInstance::new(id("noise1"), ModuleKind::Noise));
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 0.0;
    let mut m = ModuleInstance::new(id("modal1"), ModuleKind::Modal);
    m.values[ModalParam::Strike.index()] = 2.0;
    m.values[ModalParam::Gain.index()] = -24.0;
    edit(&mut m);
    p.voice_fx.push(m);
    p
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

/// The windowed DTFT of `x[start..start + n]` at `f` Hz: (amplitude of a sine there, phase at the window's start).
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

/// A mode measured near `f` Hz from two windows of `n` frames, `gap` frames apart, from `start`: its frequency (from the
/// phase advance), its level at the first window (dB) and its T60 (s).
fn measure_n(x: &[f32], start: usize, gap: usize, f: f64, n: usize) -> (f64, f64, f64) {
    let (a1, p1) = tone_n(x, start, f, n);
    let (a2, p2) = tone_n(x, start + gap, f, n);
    let dt = gap as f64 / SRATE;
    let mut d = p2 - p1 - core::f64::consts::TAU * f * dt;
    d -= core::f64::consts::TAU * libm::round(d / core::f64::consts::TAU);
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

fn peak(x: &[f32]) -> f64 {
    x.iter().map(|v| f64::from(v.abs())).fold(0.0, f64::max)
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>() / x.len() as f64).sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * math::log10(x.max(1e-30))
}

// ---------------------------------------------------------------------------------------------------------------
// A voice module driven directly: one voice, the parameters settled (cur == prev == base).
// ---------------------------------------------------------------------------------------------------------------

struct Rig<M> {
    values: Vec<f32>,
    cur: Vec<[f32; MAX_VOICES]>,
    notes: NoteState,
    io: Box<VoiceBus>,
    m: M,
}

impl<M: VoiceProcessor> Rig<M> {
    fn new(values: Vec<f32>, key: f32, m: M) -> Self {
        let cur: Vec<[f32; MAX_VOICES]> = values.iter().map(|&v| [v; MAX_VOICES]).collect();
        let mut notes = NoteState::new();
        notes.gate[0] = true;
        notes.trigger[0] = true;
        notes.fresh[0] = true;
        notes.pitch_cur[0] = key;
        notes.pitch_prev[0] = key;
        let mut rig = Self {
            values,
            cur,
            notes,
            io: Box::new([[0.0; SEG]; MAX_VOICES]),
            m,
        };
        let params = VoiceParams::from_slices(&rig.values, &rig.cur, &rig.cur);
        rig.m.start_voice(&VoiceStart {
            voice: 0,
            seed: 0,
            module_key: 0,
            note_index: 0,
            notes: &rig.notes,
            params,
        });
        rig
    }

    /// One segment from `input` (the pitch moving from `pitch_prev` to `pitch_cur`).
    fn run(&mut self, input: &[f32; SEG]) -> [f32; SEG] {
        self.io[0] = *input;
        let params = VoiceParams::from_slices(&self.values, &self.cur, &self.cur);
        self.m.process(&mut VoiceCx {
            voices: &[0],
            notes: &self.notes,
            params,
            io: &mut self.io,
            sync_out: None,
            sync_in: None,
            audio_in: None,
            pre_level: None,
            io_r: None,
        });
        self.notes.trigger[0] = false;
        self.notes.fresh[0] = false;
        self.notes.pitch_prev[0] = self.notes.pitch_cur[0];
        self.io[0]
    }

    /// `n` frames from a click of height 1 at frame 0 (and nothing after).
    fn click(&mut self, n: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(n);
        let mut first = [0.0f32; SEG];
        first[0] = 1.0;
        out.extend_from_slice(&self.run(&first));
        while out.len() < n {
            out.extend_from_slice(&self.run(&[0.0; SEG]));
        }
        out.truncate(n);
        out
    }
}

fn modal_rig(values: Vec<f32>, key: f32) -> Rig<Modal> {
    let m = Modal::new(&values, &PrepareCfg::new(SR));
    Rig::new(values, key, m)
}

/// A click into a `modal` bank rings as a `partials` bank with the same lists plays (every partial in sine phase),
/// scaled by `gain`: the struck bank is the measured bank, so `enth spectrum --partials` lists fill either. (At `gain`
/// −12 dB, so the bar's peak of 1.6 stays under the soft ceiling's knee.)
#[test]
fn a_click_rings_as_the_partials_bank_with_the_same_lists_plays() {
    let mut mv = ModuleKind::Modal.defaults();
    mv[ModalParam::Gain.index()] = -12.0;
    let g = f64::from(math::db_to_gain(-12.0));
    bar(&mut mv);
    let mut pv = ModuleKind::Partials.defaults();
    pv[PartialsParam::PhaseMode.index()] = PhaseMode::Reset.index() as f32;
    bar(&mut pv);
    let n = 48_000;
    let struck = modal_rig(mv, 57.0).click(n);
    let mut partials = Rig::new(pv.clone(), 57.0, Partials::new(&pv, &PrepareCfg::new(SR)));
    let mut played = Vec::with_capacity(n);
    while played.len() < n {
        played.extend_from_slice(&partials.run(&[0.0; SEG]));
    }
    let top = peak(&played);
    let diff = struck
        .iter()
        .zip(&played)
        .map(|(&a, &b)| (f64::from(a) / g - f64::from(b)).abs())
        .fold(0.0, f64::max);
    eprintln!(
        "a click into the bar's lists against the partials bank: peak {top:.4}, largest difference {diff:.2e} ({:.1} dB under the peak)",
        db(diff / top)
    );
    assert_eq!(struck[0], 0.0, "sine phase at the strike");
    assert!(diff / top < 1e-3, "{diff}");
}

/// Struck by a noise burst at A3, each mode of the bar rings at its ratio and its T60 within a hair of the lists, and
/// with Rings' shapers at the ratios and decays the module computes for them.
#[test]
fn the_modes_ring_at_the_description() {
    for (structure, brightness, damping) in [
        (0.0f32, 100.0f32, 0.0f32),
        (30.0, 60.0, 20.0),
        (-60.0, 80.0, 0.0),
    ] {
        let p = rig(|m| {
            bar(&mut m.values);
            m.values[ModalParam::Structure.index()] = structure;
            m.values[ModalParam::Brightness.index()] = brightness;
            m.values[ModalParam::Damping.index()] = damping;
        });
        let values = &p.voice_fx[0].values;
        let ratios = Modal::ratios(values);
        let decays = Modal::decays(values);
        let (l, _, _) = render(&p, &[note(57, 0, 96_000)], 96_000, 512, SEED);
        let mut worst = (0.0f64, 0.0f64);
        for k in 0..4 {
            let f = 220.0 * ratios[k];
            let want = decays[k];
            // Two windows 10 dB of decay apart, each short enough that the mode falls at most 15 dB inside it.
            let gap = ((want * SRATE / 6.0) as usize).clamp(1_200, 24_000) / 32 * 32;
            let n = ((want * SRATE / 4.0) as usize).clamp(2_048, WIN);
            let (hz, _, t60) = measure_n(&l, 960, gap, f, n);
            let (e_ct, e_t) = (cents(hz, f), t60 / want - 1.0);
            eprintln!(
                "structure {structure} brightness {brightness} damping {damping}: mode {} at {hz:.3} Hz (ratio {:.5}, \
                 {e_ct:+.5} ct), T60 {t60:.4} s (want {want:.4}, {:+.3} %)",
                k + 1,
                hz / 220.0,
                100.0 * e_t
            );
            worst = (worst.0.max(e_ct.abs()), worst.1.max(e_t.abs()));
        }
        assert!(worst.0 < 0.01, "{worst:?}");
        assert!(worst.1 < 0.005, "{worst:?}");
        if structure == 0.0 {
            for k in 0..4 {
                assert_eq!(ratios[k], f64::from(BAR[k]));
                assert!((decays[k] - f64::from(BAR_MS[k]) * 0.001).abs() < 1e-12);
            }
        }
    }
}

#[test]
fn bends_and_glide_move_every_mode() {
    // Long rings (60 s) so the level holds while the pitch moves. A bend of +2 semitones at 0.25 s: after it every
    // mode sits 200 ct up. Then a legato glide from A3 to A4 over 100 ms: mode 1 at the end is A4's, and no
    // sample-to-sample step while gliding is larger than at A4 once it holds (no click).
    let held = |m: &mut ModuleInstance| {
        set(&mut m.values, PartialField::Ratio, &BAR);
        set(&mut m.values, PartialField::Level, &BAR_DB);
        set(&mut m.values, PartialField::Decay, &[60_000.0; 4]);
    };
    let p = rig(held);
    let mut ev = events(&[note(57, 0, 72_000)]);
    ev.push((
        12_000,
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
    for (k, r) in BAR.iter().enumerate() {
        let f = 220.0 * f64::from(*r) * up;
        let (hz, _, _) = measure_n(&l, 24_000, 12_000, f, WIN);
        worst = worst.max(cents(hz, f).abs());
        eprintln!(
            "bent: mode {} at {hz:.3} Hz ({:+.5} ct)",
            k + 1,
            cents(hz, f)
        );
    }
    assert!(worst < 0.01, "{worst}");

    let mut p = rig(held);
    p.voice.values[VoiceParam::Mode.index()] = VoiceMode::Legato.index() as f32;
    p.voice.values[VoiceParam::Glide.index()] = 100.0;
    p.voice.values[VoiceParam::GlideMode.index()] = GlideMode::Legato.index() as f32;
    let notes = [note(57, 0, 96_000), note(69, 24_000, 96_000)];
    let (l, _, _) = render(&p, &notes, 96_000, 512, SEED);
    let (hz, _, _) = measure_n(&l, 60_000, 12_000, 440.0, WIN);
    eprintln!(
        "after the glide: mode 1 at {hz:.4} Hz ({:+.5} ct)",
        cents(hz, 440.0)
    );
    assert!(cents(hz, 440.0).abs() < 0.01);
    let step = |a: &[f32]| {
        a.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max)
    };
    // The glide ends at 28,800; the 100 ms after it, at A4, are the reference (the ring falls 0.1 dB in them).
    let (gliding, steady) = (step(&l[24_000..28_800]), step(&l[28_800..33_600]));
    eprintln!("largest step: {gliding:.5} gliding, {steady:.5} at A4 after it");
    assert!(gliding <= steady * 1.02, "{gliding} vs {steady}");
}

#[test]
fn modes_fade_out_before_the_nyquist_limit() {
    // One mode on E7 (2637.0 Hz) at ratios that put it at 0.38, 0.425 and 0.46 of the sample rate, struck by a click:
    // full level, half (6.02 dB below), silent.
    let f0 = 440.0 * libm::pow(2.0, (100.0 - 69.0) / 12.0);
    let one = |ratio: f32| {
        let mut v = ModuleKind::Modal.defaults();
        v[ModalParam::Gain.index()] = 0.0;
        set(&mut v, PartialField::Ratio, &[ratio]);
        set(&mut v, PartialField::Level, &[0.0]);
        set(&mut v, PartialField::Decay, &[60_000.0]);
        v
    };
    let at = |share: f64| -> f64 {
        let x = modal_rig(one((share * SRATE / f0) as f32), 100.0).click(WIN);
        tone_n(&x, 0, share * SRATE, WIN).0
    };
    let (full, half, gone) = (at(0.38), at(0.425), at(0.46));
    eprintln!(
        "alias fade: {:.4} dB at 0.38 fs, {:.4} dB under it at 0.425 fs, {:.1} dB at 0.46 fs",
        db(full),
        db(half / full),
        db(gone)
    );
    assert!(db(full).abs() < 0.2, "{full}");
    assert!((db(half / full) + 6.0206).abs() < 0.01, "{half}");
    assert!(gone < 1e-6, "{gone}");
    // Gliding up through the fade (a pitch ramp of 2 s from 0.22 fs to 0.52 fs, the bank struck once): the level falls
    // smoothly, with no step from one 512-frame block to the next.
    let mut r = modal_rig(one(1.0), 100.0);
    let (from, to) = (
        f64::from(69.0f32) + 12.0 * math::log2(0.22 * SRATE / 440.0),
        f64::from(69.0f32) + 12.0 * math::log2(0.52 * SRATE / 440.0),
    );
    let segs = 2 * 48_000 / SEG;
    let mut x = Vec::with_capacity(segs * SEG);
    r.notes.pitch_cur[0] = from as f32;
    r.notes.pitch_prev[0] = from as f32;
    let mut first = [0.0f32; SEG];
    first[0] = 1.0;
    x.extend_from_slice(&r.run(&first));
    for s in 1..segs {
        r.notes.pitch_cur[0] = (from + (to - from) * s as f64 / segs as f64) as f32;
        x.extend_from_slice(&r.run(&[0.0; SEG]));
    }
    let blocks: Vec<f64> = x.chunks(512).map(rms).collect();
    let rise = blocks
        .windows(2)
        .map(|w| w[1] - w[0])
        .fold(f64::MIN, f64::max);
    let fall = blocks
        .windows(2)
        .map(|w| w[0] - w[1])
        .fold(f64::MIN, f64::max);
    eprintln!(
        "gliding through the fade: largest rise {rise:.6}, largest fall {fall:.6} per 512 frames (RMS)"
    );
    assert!(rise < 0.01, "{rise}");
    assert!(fall < 0.05, "{fall}");
    assert!(*blocks.last().unwrap() < 1e-6);
}

/// Rings' strike position at the middle silences the even-numbered modes of a harmonic bank, and leaves the odd ones
/// at their levels.
#[test]
fn a_strike_in_the_middle_silences_the_even_modes() {
    let mut v = ModuleKind::Modal.defaults();
    v[ModalParam::Gain.index()] = -12.0;
    set(&mut v, PartialField::Decay, &[60_000.0; 16]);
    let at_end = modal_rig(v.clone(), 45.0).click(WIN);
    v[ModalParam::Position.index()] = 50.0;
    let middle = modal_rig(v, 45.0).click(WIN);
    let f0 = 110.0;
    let mut worst_odd = 0.0f64;
    let mut loudest_even = f64::MIN;
    for k in 1..=8 {
        let f = f0 * f64::from(k);
        let a = tone_n(&at_end, 0, f, WIN).0;
        let b = tone_n(&middle, 0, f, WIN).0;
        if k % 2 == 1 {
            worst_odd = worst_odd.max(db(b / a).abs());
        } else {
            loudest_even = loudest_even.max(db(b / a));
        }
    }
    eprintln!(
        "position 50 %: odd modes within {worst_odd:.4} dB of the end strike, even modes at most {loudest_even:.1} dB"
    );
    assert!(worst_odd < 0.01);
    assert!(loudest_even < -100.0);
}

/// After `strike` (and its 1 ms fall) the bank hears nothing more: it rings free, falling at its T60, while with
/// `strike` at the top a held noise keeps it sounding (a narrow-band noise: its level wanders, but does not fall away).
#[test]
fn after_the_strike_the_bank_rings_free() {
    let struck = rig(|m| {
        bar(&mut m.values);
        m.values[ModalParam::Strike.index()] = 20.0;
    });
    let held = rig(|m| {
        bar(&mut m.values);
        m.values[ModalParam::Strike.index()] = 10_000.0;
        m.values[ModalParam::Gain.index()] = -60.0;
    });
    let (a, _, _) = render(&struck, &[note(57, 0, 96_000)], 96_000, 512, SEED);
    let (b, _, _) = render(&held, &[note(57, 0, 96_000)], 96_000, 512, SEED);
    // Struck: the fundamental falls at its T60 (3 s: 20 dB a second) from 0.1 s to 1.6 s.
    let (_, l1, _) = measure_n(&a, 4_800, 1, 220.0, WIN);
    let (_, l2, _) = measure_n(&a, 4_800 + 72_000, 1, 220.0, WIN);
    // Held: the noise keeps driving it.
    let (_, h1, _) = measure_n(&b, 4_800, 1, 220.0, WIN);
    let (_, h2, _) = measure_n(&b, 4_800 + 72_000, 1, 220.0, WIN);
    eprintln!(
        "struck for 20 ms: the fundamental falls {:.3} dB in 1.5 s (want 30); held: it moves {:+.2} dB",
        l1 - l2,
        h2 - h1
    );
    assert!((l1 - l2 - 30.0).abs() < 0.2);
    assert!(h2 - h1 > -12.0, "{h1} {h2}");
}

/// The bank's level at the defaults (printed for the docs): `Patch::init()`'s saw struck for 1 ms (the worst exciter
/// for the default harmonic bank: every harmonic sits on a mode) stays under −5 dBFS from A2 to A5, white noise
/// lower; with `strike` at the top a held saw builds up into the soft ceiling, which holds it at +6 dBFS (+3 dBFS on
/// a channel after the centre pan).
#[test]
fn the_level_at_the_defaults() {
    let mut saw = Patch::init();
    saw.voice_fx
        .push(ModuleInstance::new(id("modal1"), ModuleKind::Modal));
    let mut noise = rig(|_| {});
    noise.voice_fx[0].values = ModuleKind::Modal.defaults();
    let mut open = saw.clone();
    open.voice_fx[0].values[ModalParam::Strike.index()] = 10_000.0;
    let ceiling = 2.0 * core::f64::consts::FRAC_1_SQRT_2;
    for (name, p, limit) in [
        (
            "init saw, modal at its defaults",
            &saw,
            libm::pow(10.0, -5.0 / 20.0),
        ),
        (
            "white noise, modal at its defaults",
            &noise,
            libm::pow(10.0, -12.0 / 20.0),
        ),
        ("init saw, strike at the top", &open, ceiling + 1e-6),
    ] {
        for key in [45u8, 57, 69, 81] {
            let (l, r, _) = render(p, &[note(key, 0, 48_000)], 48_000, 512, SEED);
            let top = peak(&l).max(peak(&r));
            eprintln!(
                "{name}, key {key}: peak {:+.1} dBFS, RMS over the first 0.5 s {:+.1} dBFS, from 0.5 to 1 s {:+.1} dBFS",
                db(top),
                db(rms(&l[..24_000])),
                db(rms(&l[24_000..]))
            );
            assert!(top <= limit, "{name}, key {key}: {top}");
        }
    }
}

/// A sweep of the pitch (an LFO at 50 Hz over ±24 semitones) and of the damping (37 Hz, the whole range) with a held
/// noise driving the bank: the output stays within a small factor of the still bank's, finite and never subnormal.
#[test]
fn a_fast_sweep_of_pitch_and_damping_stays_bounded() {
    let base = |m: &mut ModuleInstance| {
        m.values[ModalParam::Strike.index()] = 10_000.0;
        m.values[ModalParam::Gain.index()] = -50.0;
        m.values[ModalParam::Damping.index()] = 50.0;
    };
    let still = rig(base);
    let mut swept = rig(base);
    let mut lfo1 = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo1.values[LfoParam::Rate.index()] = 50.0;
    let mut lfo2 = ModuleInstance::new(id("lfo2"), ModuleKind::Lfo);
    lfo2.values[LfoParam::Rate.index()] = 37.0;
    swept.modulators.push(lfo1);
    swept.modulators.push(lfo2);
    // semi spans 96 st, so 25 % is ±24 st; damping spans 100 %, so 50 % from 50 % reaches both ends.
    swept.routes.push(route("lfo1", "modal1.semi", 25.0));
    swept.routes.push(route("lfo2", "modal1.damping", 50.0));
    let notes = [
        note(45, 0, 96_000),
        note(57, 0, 96_000),
        note(64, 0, 96_000),
    ];
    let (a, _, _) = render(&still, &notes, 96_000, 512, SEED);
    let mut e = engine(&swept, SEED);
    let (b, _) = drive(&mut e, &events(&notes), 96_000, 512, |_, _, _| {});
    let (pa, pb) = (peak(&a[4_800..]), peak(&b[4_800..]));
    let (ra, rb) = (rms(&a[4_800..]), rms(&b[4_800..]));
    eprintln!(
        "swept against still: peak {:+.1} dB, RMS {:+.1} dB ({:.4} against {:.4})",
        db(pb / pa),
        db(rb / ra),
        pb,
        pa
    );
    assert!(b.iter().all(|x| x.is_finite()));
    assert!(pb < 4.0 * pa, "{pb} vs {pa}");
    assert!(pb < 0.5, "under the ceiling: {pb}");
    assert_eq!(e.subnormals(), 0);
    let _ = NoiseParam::Level;
}

#[test]
fn at_mix_zero_the_voice_is_bit_for_bit_the_dry_one() {
    let dry = Patch::init();
    let mut wet = Patch::init();
    let mut m = ModuleInstance::new(id("modal1"), ModuleKind::Modal);
    m.values[ModalParam::Mix.index()] = 0.0;
    wet.voice_fx.push(m);
    let notes = [note(57, 0, 20_000), note(64, 6_000, 30_000)];
    let (a, _, _) = render(&dry, &notes, 36_000, 512, SEED);
    let (b, _, _) = render(&wet, &notes, 36_000, 512, SEED);
    assert_eq!(bits(&a), bits(&b));
}

#[test]
fn the_same_bits_for_any_host_block() {
    let mut p = rig(|m| {
        bar(&mut m.values);
        m.values[ModalParam::Structure.index()] = 20.0;
        m.values[ModalParam::Position.index()] = 13.0;
        m.values[ModalParam::Mix.index()] = 80.0;
    });
    let mut lfo = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 5.0;
    p.modulators.push(lfo);
    p.routes.push(route("lfo1", "modal1.damping", 20.0));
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
}

#[test]
fn a_fast_decay_ends_in_true_silence() {
    // The shortest decays at full damping: the bank falls below the flush level within a few hundred milliseconds
    // after the strike, so the output is exactly 0 and nothing is left subnormal.
    let p = rig(|m| {
        set(&mut m.values, PartialField::Decay, &[10.0; 16]);
        m.values[ModalParam::Damping.index()] = 100.0;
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
