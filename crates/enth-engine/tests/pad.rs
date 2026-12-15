//! `pad` end to end (lane PAD, a hidden kind): a stereo generator whose spread sets the channels' correlation, whose
//! left channel is the mono plan's render, which follows bends and glide, gives the same bits for any host block,
//! starts each note where its mode says, and keeps playing through an edit of its profiles (the same texture: an
//! instant swap) while a new seed is a new noise (the swap crossfades). `docs/dsp/pad.md` records the numbers
//! (`cargo test -p enth-engine --test pad -- --nocapture`).
#![allow(
    clippy::print_stderr,
    reason = "the measurements print what docs/dsp/pad.md records"
)]

mod common;

use common::{SEED, SR, bits, drive, engine, events, id, note, render};
use enth_engine::module::PrepareCfg;
use enth_engine::{Engine, Event, EventKind, Link, LinkCapacity, Plan, StereoMode, compile_with};
use enth_patch::catalogue::{AdsrParam, GlideMode, PadParam, PhaseMode, VoiceMode, VoiceParam};
use enth_patch::{ModuleInstance, ModuleKind, Patch};

/// `Patch::init()` with its oscillator replaced by `pad1` under a gate envelope (sustain 100 %, no attack, decay or
/// release).
fn rig(edit: impl FnOnce(&mut ModuleInstance)) -> Patch {
    let mut p = Patch::init();
    p.generators.clear();
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 0.0;
    let mut m = ModuleInstance::new(id("pad1"), ModuleKind::Pad);
    edit(&mut m);
    p.generators.push(m);
    p
}

fn set(m: &mut ModuleInstance, p: PadParam, v: f32) {
    m.values[p.index()] = v;
}

/// Profile A and B as one harmonic (the fundamental) at width 0: a plain sine.
fn sine(m: &mut ModuleInstance) {
    for k in 2..=24 {
        for b in [false, true] {
            let i = enth_patch::catalogue::spectrum_level_param(b, k)
                .unwrap()
                .index();
            m.values[i] = -60.0;
        }
    }
    set(m, PadParam::Width, 0.0);
    set(m, PadParam::Spread, 0.0);
}

fn plan(patch: &Patch, mode: StereoMode) -> Plan {
    compile_with(patch, &PrepareCfg::new(SR), mode)
        .expect("the patch compiles")
        .0
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt()
}

fn correlation(l: &[f32], r: &[f32]) -> f64 {
    let lr: f64 = l
        .iter()
        .zip(r)
        .map(|(&a, &b)| f64::from(a) * f64::from(b))
        .sum();
    lr / (rms(l) * rms(r) * l.len() as f64)
}

/// The frequency of a sine from its rising zero crossings (linear interpolation between samples).
fn zero_crossing_hz(x: &[f32]) -> f64 {
    let mut first = None;
    let mut last = 0.0;
    let mut n = 0u32;
    for i in 1..x.len() {
        let (a, b) = (f64::from(x[i - 1]), f64::from(x[i]));
        if a < 0.0 && b >= 0.0 {
            let t = (i - 1) as f64 + a / (a - b);
            first.get_or_insert(t);
            last = t;
            n += 1;
        }
    }
    f64::from(n - 1) / ((last - first.unwrap()) / f64::from(SR))
}

fn cents(got: f64, want: f64) -> f64 {
    1200.0 * libm::log2(got / want)
}

#[test]
fn a_pad_makes_the_plan_stereo_and_its_spread_sets_the_correlation() {
    let chord = [
        note(48, 0, 96_000),
        note(55, 0, 96_000),
        note(64, 0, 96_000),
    ];
    for (spread, want) in [(0.0f32, 1.0f64), (50.0, 0.707), (100.0, 0.0)] {
        let p = rig(|m| set(m, PadParam::Spread, spread));
        assert!(plan(&p, StereoMode::Auto).is_stereo());
        let (l, r, _) = render(&p, &chord, 96_000, 512, SEED);
        let (l, r) = (&l[24_000..], &r[24_000..]);
        let c = correlation(l, r);
        eprintln!(
            "spread {spread} %: correlation {c:.3} (cos θ {want:.3}), R/L {:+.3} dB",
            20.0 * libm::log10(rms(r) / rms(l))
        );
        if spread == 0.0 {
            assert_eq!(bits(l), bits(r), "spread 0: the channels are equal");
        } else {
            assert!((c - want).abs() < 0.05, "{spread}: {c}");
            assert!((20.0 * libm::log10(rms(r) / rms(l))).abs() < 0.3);
        }
    }
    // A disabled pad does not ask for the stereo path.
    let mut p = rig(|_| {});
    p.generators[0].enabled = false;
    assert!(!plan(&p, StereoMode::Auto).is_stereo());
}

#[test]
fn the_left_channel_is_the_mono_plan_s_render() {
    let mut p = rig(|m| set(m, PadParam::Spread, 80.0));
    p.voice.values[VoiceParam::Pan.index()] = -30.0;
    let chord = [note(48, 0, 30_000), note(60, 6_000, 30_000)];
    let ev = events(&chord);
    let mut stereo = Engine::new(plan(&p, StereoMode::Auto), SEED);
    let mut mono = Engine::new(plan(&p, StereoMode::Off), SEED);
    let (ls, rs) = drive(&mut stereo, &ev, 36_000, 512, |_, _, _| {});
    let (lm, rm) = drive(&mut mono, &ev, 36_000, 512, |_, _, _| {});
    assert_eq!(bits(&ls), bits(&lm), "left");
    assert_ne!(bits(&rs), bits(&rm), "the right is the spread one");
}

#[test]
fn bends_and_glide_are_followed() {
    // A bend of +2 semitones at 0.5 s: the sine sits 200 ct up after it.
    let p = rig(sine);
    let mut ev = events(&[note(57, 0, 72_000)]);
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
    let want = 220.0 * libm::pow(2.0, 2.0 / 12.0);
    let hz = zero_crossing_hz(&l[36_000..72_000]);
    eprintln!("bent: {hz:.4} Hz ({:+.4} ct)", cents(hz, want));
    assert!(cents(hz, want).abs() < 0.05, "{hz}");
    let hz = zero_crossing_hz(&l[2_000..23_000]);
    assert!(cents(hz, 220.0).abs() < 0.05, "{hz}");

    // A legato glide from A3 to A4 over 100 ms: A4 at the end, and no step during the glide larger than the steady
    // tone's at A4 (the zones change on the way without a click).
    let mut p = rig(sine);
    p.voice.values[VoiceParam::Mode.index()] = VoiceMode::Legato.index() as f32;
    p.voice.values[VoiceParam::Glide.index()] = 100.0;
    p.voice.values[VoiceParam::GlideMode.index()] = GlideMode::Legato.index() as f32;
    let notes = [note(57, 0, 96_000), note(69, 24_000, 96_000)];
    let (l, _, _) = render(&p, &notes, 96_000, 512, SEED);
    let hz = zero_crossing_hz(&l[60_000..96_000]);
    eprintln!("after the glide: {hz:.4} Hz ({:+.4} ct)", cents(hz, 440.0));
    assert!(cents(hz, 440.0).abs() < 0.05);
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
fn the_same_bits_for_any_host_block_and_starts_per_mode() {
    let p = rig(|m| set(m, PadParam::Morph, 40.0));
    let notes = [
        note(60, 0, 30_000),
        note(64, 9_000, 30_000),
        note(67, 18_000, 40_000),
    ];
    let (a, ar, _) = render(&p, &notes, 48_000, 512, SEED);
    for block in [1, 37, 4_096] {
        let (b, br, _) = render(&p, &notes, 48_000, block, SEED);
        assert_eq!(bits(&a), bits(&b), "block {block}");
        assert_eq!(bits(&ar), bits(&br), "block {block}, right");
    }
    // Free (the default): the render seed moves the starts.
    let (f2, _, _) = render(&p, &notes, 9_000, 512, SEED + 1);
    assert_ne!(bits(&a[..9_000]), bits(&f2));
    // Seeded: the module's seed moves them, not the render seed.
    let mut p = p;
    set(
        &mut p.generators[0],
        PadParam::PhaseMode,
        PhaseMode::Seeded.index() as f32,
    );
    let (s1, _, _) = render(&p, &notes, 9_000, 512, SEED);
    let (s2, _, _) = render(&p, &notes, 9_000, 512, SEED + 1);
    assert_eq!(bits(&s1), bits(&s2));
    // Reset: every note starts at `start`; two notes of one key a while apart start alike.
    set(
        &mut p.generators[0],
        PadParam::PhaseMode,
        PhaseMode::Reset.index() as f32,
    );
    set(&mut p.generators[0], PadParam::Start, 25.0);
    let (r1, _, _) = render(&p, &[note(60, 0, 4_000)], 4_000, 512, SEED);
    let (r2, _, _) = render(&p, &[note(60, 0, 4_000)], 4_000, 512, SEED + 9);
    assert_eq!(bits(&r1), bits(&r2));
    set(&mut p.generators[0], PadParam::Start, 26.0);
    let (r3, _, _) = render(&p, &[note(60, 0, 4_000)], 4_000, 512, SEED);
    assert_ne!(bits(&r1), bits(&r3));
}

/// A chord held through a swap at segment 200 of 600; returns the left channel and the engine.
fn swap_run(base: &Patch, edit: &Patch) -> (Vec<f32>, Engine) {
    let (mut e, mut link): (Engine, Link) =
        Engine::with_link(plan(base, StereoMode::Auto), SEED, LinkCapacity::default());
    let mut next = Some(plan(edit, StereoMode::Auto));
    let seg = enth_engine::SEG;
    let segments = 600;
    let (mut left, mut right) = (vec![0.0; segments * seg], vec![0.0; segments * seg]);
    for k in 0..segments {
        if k == 200 {
            link.send_plan(next.take().unwrap())
                .expect("room for a plan");
        }
        link.collect();
        let evs: Vec<Event> = if k == 0 {
            [48u8, 55, 64]
                .iter()
                .map(|&key| Event {
                    offset: 0,
                    kind: EventKind::NoteOn {
                        key: enth_engine::NoteKey::new(key, i32::from(key)),
                        velocity: 0.8,
                    },
                })
                .collect()
        } else {
            Vec::new()
        };
        e.process(
            &mut left[k * seg..(k + 1) * seg],
            &mut right[k * seg..(k + 1) * seg],
            &evs,
        );
    }
    link.collect();
    (left, e)
}

#[test]
fn a_profile_edit_plays_on_and_a_new_seed_crossfades() {
    let base = rig(|m| set(m, PadParam::Spread, 50.0));
    // An edit of a level and the width keeps the bins and phases: an instant swap, and the render goes on without a
    // jump.
    let mut edit = base.clone();
    let a3 = enth_patch::catalogue::spectrum_level_param(false, 3)
        .unwrap()
        .index();
    edit.generators[0].values[a3] = -3.0;
    edit.generators[0].values[PadParam::Width.index()] = 28.0;
    let (l0, _) = swap_run(&base, &base);
    let (l1, e1) = swap_run(&base, &edit);
    assert_eq!(e1.stats().swaps, 1);
    assert_eq!(e1.stats().crossfades, 0, "the same texture: instant");
    let cut = 200 * enth_engine::SEG;
    assert_eq!(bits(&l1[..cut]), bits(&l0[..cut]));
    let slope = (cut - 4_000..cut)
        .map(|i| (l0[i + 1] - l0[i]).abs())
        .fold(0.0, f32::max);
    let jump = (cut - 4..cut + 4)
        .map(|i| (l1[i + 1] - l1[i]).abs())
        .fold(0.0, f32::max);
    eprintln!("a level and width edit: largest step at the swap {jump:.4}, the tone's {slope:.4}");
    assert!(jump < 1.5 * slope, "{jump} vs {slope}");
    // Another seed is another noise: the swap crossfades.
    let mut reseeded = base.clone();
    reseeded.generators[0].values[PadParam::Seed.index()] = 9.0;
    let (_, e2) = swap_run(&base, &reseeded);
    assert_eq!(e2.stats().crossfades, 1);
    // A swap to an equal plan changes no bit.
    let (l3, e3) = swap_run(&base, &base);
    assert_eq!(e3.stats().crossfades, 0);
    assert_eq!(bits(&l3), bits(&l0));
}
