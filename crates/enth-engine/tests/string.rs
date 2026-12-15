//! `string` end to end (lane STR, a hidden voice effect): the fundamental on the note and its decay on `decay` from
//! C1 to C7 at every damping and stiffness, partials 1 to 8 against the harmonic series and the stiff-string law, a
//! slow glide through many changes of the loop's whole delay without a click, a fast LFO on the pitch staying bounded,
//! the level at the defaults, 384 kHz, and the module contract (the same bits for any host block, a dry pass at mix 0,
//! true silence). `docs/dsp/string.md` records the numbers (`cargo test -p enth-engine --test string -- --nocapture`).
#![allow(
    clippy::print_stderr,
    reason = "the measurements print what docs/dsp/string.md records"
)]

mod common;

use std::fmt::Write as _;

use common::{SEED, SR, bits, drive, engine, events, id, note, render};
use enth_dsp::util::math;
use enth_engine::module::{
    MAX_VOICES, NoteState, PrepareCfg, SEG, VoiceBus, VoiceCx, VoiceProcessor, VoiceStart,
};
use enth_engine::modules::StringLoop;
use enth_engine::params::VoiceParams;
use enth_patch::catalogue::{AdsrParam, GlideMode, LfoParam, StringParam, VoiceMode, VoiceParam};
use enth_patch::{ModuleInstance, ModuleKind, Patch, Route};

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
fn tone(x: &[f32], start: usize, f: f64, n: usize, sr: f64) -> (f64, f64) {
    let w = blackman_harris(n);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, (&s, &wi)) in x[start..start + n].iter().zip(&w).enumerate() {
        let a = -core::f64::consts::TAU * f * i as f64 / sr;
        re += f64::from(s) * wi * math::cos(a);
        im += f64::from(s) * wi * math::sin(a);
    }
    let sum: f64 = w.iter().sum();
    (2.0 * (re * re + im * im).sqrt() / sum, math::atan2(im, re))
}

/// A partial near `f` Hz from two windows of `n` frames, `gap` frames apart, from `start`: its frequency (from the
/// phase advance, first over 64 frames so an offset of up to 375 Hz reads unambiguously, then over `gap` from there)
/// and its T60 (s).
fn measure(x: &[f32], start: usize, gap: usize, f: f64, n: usize, sr: f64) -> (f64, f64) {
    let advance = |f: f64, gap: usize| {
        let (a1, p1) = tone(x, start, f, n, sr);
        let (a2, p2) = tone(x, start + gap, f, n, sr);
        let dt = gap as f64 / sr;
        let mut d = p2 - p1 - core::f64::consts::TAU * f * dt;
        d -= core::f64::consts::TAU * libm::round(d / core::f64::consts::TAU);
        (
            f + d / (core::f64::consts::TAU * dt),
            60.0 * dt / (20.0 * math::log10(a1 / a2)),
        )
    };
    let (coarse, _) = advance(f, 64);
    advance(coarse, gap)
}

fn cents(got: f64, want: f64) -> f64 {
    1200.0 * math::log2(got / want)
}

fn note_hz(key: f64) -> f64 {
    440.0 * math::exp2((key - 69.0) / 12.0)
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

fn route(src: &str, dst: &str, depth: f32) -> Route {
    Route {
        src: src.parse().expect("route source"),
        dst: dst.parse().expect("route destination"),
        depth,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The module driven directly: one voice, the parameters settled (cur == prev == base).
// ---------------------------------------------------------------------------------------------------------------

struct Rig {
    values: Vec<f32>,
    cur: Vec<[f32; MAX_VOICES]>,
    notes: NoteState,
    io: Box<VoiceBus>,
    m: StringLoop,
}

impl Rig {
    fn new(edit: &[(StringParam, f32)], key: f32, sr: f32) -> Self {
        let mut values = ModuleKind::String.defaults();
        values[StringParam::Gain.index()] = 0.0;
        for &(p, v) in edit {
            values[p.index()] = v;
        }
        let cur: Vec<[f32; MAX_VOICES]> = values.iter().map(|&v| [v; MAX_VOICES]).collect();
        let mut notes = NoteState::new();
        notes.gate[0] = true;
        notes.trigger[0] = true;
        notes.fresh[0] = true;
        notes.pitch_cur[0] = key;
        notes.pitch_prev[0] = key;
        let m = StringLoop::new(&values, &PrepareCfg::new(sr));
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

    /// `n` frames from a click of height 1 at frame 0 (and nothing after), fully wet.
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

/// The fundamental of a click's ring at `key` measured against the note and `decay`, through the module.
fn fundamental(edit: &[(StringParam, f32)], key: u8, sr: f32) -> (f64, f64) {
    let srate = f64::from(sr);
    let f0 = note_hz(f64::from(key));
    let n = ((16.0 * srate / f0) as usize).next_power_of_two().max(2048);
    let t60 = f64::from(
        edit.iter()
            .find(|e| e.0 == StringParam::Decay)
            .map_or(3_000.0, |e| e.1),
    ) * 0.001;
    let gap = (t60 * srate * 0.1) as usize;
    let mut rig = Rig::new(edit, f32::from(key), sr);
    let y = rig.click(1024 + gap + n);
    let (hz, got_t60) = measure(&y, 1024, gap, f0, n, srate);
    (cents(hz, f0), (got_t60 / t60 - 1.0) * 100.0)
}

/// The fundamental sits on the note and dies in `decay`, C1 to C7, damping open to full (the darkest), stiffness off
/// and at 50 % (the design page asked for 0.1 ct; the brief for 1 ct).
#[test]
fn the_fundamental_is_on_the_note_and_the_decay_from_c1_to_c7() {
    let (mut worst_ct, mut worst_t60) = (0.0f64, 0.0f64);
    for key in (24u8..=96).step_by(12) {
        for damping in [0.0f32, 50.0, 100.0] {
            for stiffness in [0.0f32, 50.0] {
                let (ct, t60) = fundamental(
                    &[
                        (StringParam::Damping, damping),
                        (StringParam::Stiffness, stiffness),
                    ],
                    key,
                    SR,
                );
                eprintln!(
                    "key {key} damping {damping} % stiffness {stiffness} %: fundamental {ct:+.4} ct, T60 {t60:+.4} %"
                );
                worst_ct = worst_ct.max(ct.abs());
                worst_t60 = worst_t60.max(t60.abs());
            }
        }
    }
    eprintln!("worst: {worst_ct:.4} ct, T60 {worst_t60:.4} %");
    assert!(worst_ct < 0.05, "{worst_ct} ct");
    assert!(worst_t60 < 0.1, "{worst_t60} %");
}

/// `decay` is the fundamental's T60 at every pitch, from 50 ms to 20 s.
#[test]
fn decay_is_the_fundamentals_t60_across_the_keyboard() {
    let mut worst = 0.0f64;
    for key in [36u8, 60, 84] {
        for decay in [50.0f32, 500.0, 5_000.0, 20_000.0] {
            let (ct, t60) = fundamental(&[(StringParam::Decay, decay)], key, SR);
            eprintln!("key {key} decay {decay} ms: T60 {t60:+.4} %, fundamental {ct:+.4} ct");
            worst = worst.max(t60.abs());
        }
    }
    assert!(worst < 0.5, "{worst} %");
}

/// Partials 1 to 8 of a click's ring through the module, C1 to C7 at a 5 s decay: against `k·f₀` without stiffness
/// (damping open and at 30 %, whose loss filter sharpens the low notes' partials), and against the stiff-string law at
/// `stiffness` 50 %. Prints what docs/dsp/string.md records; the bounds are the measured ones with a margin, C1 to C5
/// and, looser, C6 and C7 (the Thiran filter's own dispersion; `enth_dsp::string`'s tests hold the design to the
/// exact poles).
#[test]
fn partials_one_to_eight_across_the_range() {
    let srate = f64::from(SR);
    for (damping, stiffness, bound) in [(0.0f32, 0.0f32, 0.2), (30.0, 0.0, 7.0), (0.0, 50.0, 1.5)] {
        let b = enth_dsp::string::inharmonicity(stiffness * 0.01);
        let mut row = String::new();
        let (mut worst, mut worst_high) = (0.0f64, 0.0f64);
        for key in (24u8..=96).step_by(12) {
            let f0 = note_hz(f64::from(key));
            let n = ((16.0 * srate / f0) as usize).next_power_of_two().max(2048);
            let mut rig = Rig::new(
                &[
                    (StringParam::Damping, damping),
                    (StringParam::Stiffness, stiffness),
                    (StringParam::Decay, 5_000.0),
                ],
                f32::from(key),
                SR,
            );
            let y = rig.click(1024 + 4_800 + n);
            let mut sharp = 0.0f64;
            for k in 1..=8u32 {
                let want = f0 * enth_dsp::string::law(f64::from(k), b);
                if want > 0.45 * srate {
                    break;
                }
                let (hz, _) = measure(&y, 1024, 4_800, want, n, srate);
                let ct = cents(hz, want);
                if ct.abs() > sharp.abs() {
                    sharp = ct;
                }
            }
            if key <= 72 {
                worst = worst.max(sharp.abs());
            } else {
                worst_high = worst_high.max(sharp.abs());
            }
            write!(row, " C{} {sharp:+.2} ct;", key / 12 - 1).unwrap();
        }
        eprintln!("damping {damping} % stiffness {stiffness} %: partials 1-8 at worst{row}");
        assert!(
            worst < bound,
            "damping {damping} stiffness {stiffness}: {worst} ct"
        );
        assert!(
            worst_high < 30.0,
            "damping {damping} stiffness {stiffness}: {worst_high} ct above C5"
        );
    }
}

/// The module at 384 kHz: the fundamental on the note at C1 and C7 (the line holds 19,200 samples a voice).
#[test]
fn at_384_khz_the_string_is_in_tune() {
    for key in [24u8, 96] {
        let (ct, t60) = fundamental(&[(StringParam::Decay, 1_000.0)], key, 384_000.0);
        eprintln!("384 kHz key {key}: fundamental {ct:+.4} ct, T60 {t60:+.4} %");
        assert!(
            ct.abs() < 0.05 && t60.abs() < 0.1,
            "{key}: {ct} ct, {t60} %"
        );
    }
}

/// `Patch::init()` with a gate envelope (no attack, decay or release) and `string1` added with `edit` applied.
fn rig_patch(edit: impl FnOnce(&mut ModuleInstance)) -> Patch {
    let mut p = Patch::init();
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 0.0;
    let mut m = ModuleInstance::new(id("string1"), ModuleKind::String);
    edit(&mut m);
    p.voice_fx.push(m);
    p
}

/// A legato glide from C5 down to C4 over 2 s (about 90 changes of the loop's whole delay) makes no click: in every
/// 50 ms window the largest sample step is no larger than a held C5's, and the third difference (a finer click
/// detector) at most 1.25 times it (`enth_dsp::string`'s bend test says why).
#[test]
fn a_slow_glide_through_many_hops_makes_no_click() {
    let edit = |m: &mut ModuleInstance| {
        m.values[StringParam::Damping.index()] = 100.0;
        m.values[StringParam::Decay.index()] = 6_000.0;
    };
    let mut bent = rig_patch(edit);
    bent.voice.values[VoiceParam::Mode.index()] = VoiceMode::Legato.index() as f32;
    bent.voice.values[VoiceParam::Glide.index()] = 2_000.0;
    bent.voice.values[VoiceParam::GlideMode.index()] = GlideMode::Legato.index() as f32;
    let held = rig_patch(edit);
    let frames = 132_000;
    let (a, _, _) = render(
        &bent,
        &[note(72, 0, frames as u64), note(60, 9_600, frames as u64)],
        frames,
        512,
        SEED,
    );
    let (h, _, _) = render(&held, &[note(72, 0, frames as u64)], frames, 512, SEED);
    let step = |y: &[f32], i: usize| (y[i] - y[i - 1]).abs();
    let third = |y: &[f32], i: usize| (y[i] - 3.0 * y[i - 1] + 3.0 * y[i - 2] - y[i - 3]).abs();
    let win = 2_400;
    let (mut worst_step, mut worst_third) = (0.0f32, 0.0f32);
    let mut start = 9_600;
    while start + win <= frames {
        let peak = |y: &[f32], f: &dyn Fn(&[f32], usize) -> f32| {
            (start..start + win).map(|i| f(y, i)).fold(0.0f32, f32::max)
        };
        worst_step = worst_step.max(peak(&a, &step) / peak(&h, &step));
        worst_third = worst_third.max(peak(&a, &third) / peak(&h, &third));
        start += win;
    }
    // The glide reached C4: the fundamental sits there.
    let (hz, _) = measure(&a, 120_000, 2_400, note_hz(60.0), 8_192, f64::from(SR));
    eprintln!(
        "glide C5 to C4: worst window's largest step {worst_step:.3} x the held note's, third difference {worst_third:.3} x; at C4 {:+.4} ct",
        cents(hz, note_hz(60.0))
    );
    assert!(worst_step <= 1.0, "{worst_step}");
    assert!(worst_third <= 1.25, "{worst_third}");
    assert!(cents(hz, note_hz(60.0)).abs() < 0.05);
}

/// An LFO at 20 Hz over ±12 semitones on `semi` (and one at 37 Hz over the whole of `damping` and `stiffness`) with a
/// held noise driving the string: the output stays finite, within a small factor of the still string's, under the
/// ceiling and never subnormal.
#[test]
fn a_fast_lfo_on_the_pitch_stays_bounded() {
    let base = |m: &mut ModuleInstance| {
        m.values[StringParam::Strike.index()] = 10_000.0;
        m.values[StringParam::Gain.index()] = -40.0;
        m.values[StringParam::Damping.index()] = 50.0;
        m.values[StringParam::Stiffness.index()] = 50.0;
        m.values[StringParam::Position.index()] = 20.0;
    };
    let noise = |p: &mut Patch| {
        p.generators.clear();
        p.generators
            .push(ModuleInstance::new(id("noise1"), ModuleKind::Noise));
    };
    let mut still = rig_patch(base);
    noise(&mut still);
    let mut swept = still.clone();
    let mut lfo1 = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo1.values[LfoParam::Rate.index()] = 20.0;
    let mut lfo2 = ModuleInstance::new(id("lfo2"), ModuleKind::Lfo);
    lfo2.values[LfoParam::Rate.index()] = 37.0;
    swept.modulators.push(lfo1);
    swept.modulators.push(lfo2);
    // semi spans 96 st, so 12.5 % is ±12 st; damping and stiffness span 100 %, so 50 % from 50 % reaches both ends.
    swept.routes.push(route("lfo1", "string1.semi", 12.5));
    swept.routes.push(route("lfo2", "string1.damping", 50.0));
    swept.routes.push(route("lfo2", "string1.stiffness", 50.0));
    let notes = [
        note(33, 0, 96_000),
        note(57, 0, 96_000),
        note(88, 0, 96_000),
    ];
    let (a, _, _) = render(&still, &notes, 96_000, 512, SEED);
    let mut e = engine(&swept, SEED);
    let (b, _) = drive(&mut e, &events(&notes), 96_000, 512, |_, _, _| {});
    let (pa, pb) = (peak(&a[4_800..]), peak(&b[4_800..]));
    eprintln!(
        "swept against still: peak {:+.1} dB, RMS {:+.1} dB ({pb:.4} against {pa:.4})",
        db(pb / pa),
        db(rms(&b[4_800..]) / rms(&a[4_800..]))
    );
    assert!(b.iter().all(|x| x.is_finite()));
    assert!(pb < 4.0 * pa, "{pb} vs {pa}");
    assert!(pb < 1.5, "under the ceiling: {pb}");
    assert_eq!(e.subnormals(), 0);
}

/// The level at the defaults: `Patch::init()`'s saw struck for the default 1 ms rings at a peak of −16 dBFS at A1 to
/// −3 dBFS at A6 (the strike spans two periods there), white noise lower; with `strike` at the top a held saw builds up into the soft ceiling, which holds it at
/// +6 dBFS (+3 dBFS on a channel after the centre pan).
#[test]
fn the_level_at_the_defaults() {
    let mut saw = Patch::init();
    saw.voice_fx
        .push(ModuleInstance::new(id("string1"), ModuleKind::String));
    let mut noise = saw.clone();
    noise.generators.clear();
    noise
        .generators
        .push(ModuleInstance::new(id("noise1"), ModuleKind::Noise));
    let mut open = saw.clone();
    open.voice_fx[0].values[StringParam::Strike.index()] = 10_000.0;
    let ceiling = 2.0 * core::f64::consts::FRAC_1_SQRT_2;
    for (name, p, limit) in [
        (
            "init saw, string at its defaults",
            &saw,
            libm::pow(10.0, -2.0 / 20.0),
        ),
        (
            "white noise, string at its defaults",
            &noise,
            libm::pow(10.0, -2.0 / 20.0),
        ),
        ("init saw, strike at the top", &open, ceiling + 1e-6),
    ] {
        for key in [33u8, 45, 57, 69, 81, 93] {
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

#[test]
fn at_mix_zero_the_voice_is_bit_for_bit_the_dry_one() {
    let dry = Patch::init();
    let mut wet = Patch::init();
    let mut m = ModuleInstance::new(id("string1"), ModuleKind::String);
    m.values[StringParam::Mix.index()] = 0.0;
    m.values[StringParam::Position.index()] = 12.0;
    m.values[StringParam::Excite.index()] = 3_000.0;
    wet.voice_fx.push(m);
    let notes = [note(57, 0, 20_000), note(64, 6_000, 30_000)];
    let (a, _, _) = render(&dry, &notes, 36_000, 512, SEED);
    let (b, _, _) = render(&wet, &notes, 36_000, 512, SEED);
    assert_eq!(bits(&a), bits(&b));
}

#[test]
fn the_same_bits_for_any_host_block() {
    let mut p = rig_patch(|m| {
        m.values[StringParam::Stiffness.index()] = 40.0;
        m.values[StringParam::Position.index()] = 13.0;
        m.values[StringParam::Excite.index()] = 4_000.0;
        m.values[StringParam::Mix.index()] = 80.0;
    });
    let mut lfo = ModuleInstance::new(id("lfo1"), ModuleKind::Lfo);
    lfo.values[LfoParam::Rate.index()] = 5.0;
    p.modulators.push(lfo);
    p.routes.push(route("lfo1", "string1.semi", 2.0));
    p.routes.push(route("lfo1", "string1.damping", 20.0));
    let notes = [
        note(48, 0, 30_000),
        note(64, 9_000, 30_000),
        note(79, 18_000, 40_000),
    ];
    let (a, _, _) = render(&p, &notes, 48_000, 512, SEED);
    for block in [1, 37, 4_096] {
        let (b, _, _) = render(&p, &notes, 48_000, block, SEED);
        assert_eq!(bits(&a), bits(&b), "block {block}");
    }
}

#[test]
fn a_fast_decay_ends_in_true_silence() {
    // The shortest decay at full damping, a pick comb and a stiff string: the ring falls below the flush level within
    // a few hundred milliseconds of the strike, so the output is exactly 0 and nothing is left subnormal.
    let p = rig_patch(|m| {
        m.values[StringParam::Decay.index()] = 10.0;
        m.values[StringParam::Damping.index()] = 100.0;
        m.values[StringParam::Stiffness.index()] = 100.0;
        m.values[StringParam::Position.index()] = 30.0;
    });
    let mut e = engine(&p, SEED);
    let (l, _) = drive(
        &mut e,
        &events(&[note(33, 0, 144_000)]),
        144_000,
        512,
        |_, _, _| {},
    );
    assert!(l[48_000..].iter().all(|&s| s == 0.0));
    assert_eq!(e.subnormals(), 0);
}
