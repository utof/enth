//! `attack` end to end (lane TEX, a hidden kind): a short sound from the patch's assets, played once per note. It is
//! silent without its asset (or with a missing one), plays the samples as they are at its own speed, follows the note
//! from `root` with `track` on (and bends), ends at `length` plus `fade`, skips `start` with a fade-in, scales by
//! velocity as `velocity` says, restarts on a mono retrigger without a click, gives the same bits for any host block,
//! and a new asset crossfades the swap while an edit keeps playing. Its aliasing is measured with the repo's harness
//! (`enth_dsp::alias`) on a band-limited saw transposed up to three octaves. `docs/dsp/attack.md` records the numbers
//! (`cargo test -p enth-engine --test attack -- --nocapture`). Every sound here is synthesised by the test.
#![allow(
    clippy::print_stderr,
    reason = "the measurements print what docs/dsp/attack.md records"
)]

mod common;

use std::sync::Arc;

use common::{Note, SEED, SR, bits, drive, engine, events, id, note, render};
use enth_dsp::alias::{Measure, Sweep, midi_hz};
use enth_engine::module::PrepareCfg;
use enth_engine::{Engine, Event, EventKind, Link, LinkCapacity, Plan, StereoMode, compile_with};
use enth_patch::catalogue::{AdsrParam, AttackParam, VoiceMode, VoiceParam};
use enth_patch::{Asset, ModuleInstance, ModuleKind, Op, Patch, apply};

/// A sine of `hz` at `rate`, `frames` long, peak `amp` (of full scale), as PCM16.
fn tone(rate: u32, hz: f64, frames: usize, amp: f64) -> Vec<i16> {
    (0..frames)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            (amp * 32_767.0 * libm::sin(2.0 * core::f64::consts::PI * hz * t)).round() as i16
        })
        .collect()
}

/// A saw of `f0` at `rate` from its harmonics below `top_hz` (band-limited: no harmonic folds), peak about `amp`.
fn saw(rate: u32, f0: f64, frames: usize, top_hz: f64, amp: f64) -> Vec<i16> {
    let harmonics = (top_hz / f0).floor() as u32;
    let raw: Vec<f64> = (0..frames)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            (1..=harmonics)
                .map(|k| {
                    let k = f64::from(k);
                    libm::sin(2.0 * core::f64::consts::PI * k * f0 * t) / k
                })
                .sum()
        })
        .collect();
    let peak = raw.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    raw.iter()
        .map(|v| (amp * 32_767.0 * v / peak).round() as i16)
        .collect()
}

fn asset(rate: u32, pcm: Vec<i16>) -> Arc<Asset> {
    Arc::new(Asset::from_pcm(rate, pcm).expect("a valid asset"))
}

/// `Patch::init()` with its oscillator replaced by `attack1` under a gate envelope (sustain 100 %, no attack, decay
/// or release), at velocity 0 % (every note at full level), playing `sound` when given.
fn rig(sound: Option<&Arc<Asset>>, edit: impl FnOnce(&mut ModuleInstance)) -> Patch {
    let mut p = Patch::init();
    p.generators.clear();
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 0.0;
    let mut m = ModuleInstance::new(id("attack1"), ModuleKind::Attack);
    m.values[AttackParam::Velocity.index()] = 0.0;
    edit(&mut m);
    p.generators.push(m);
    if let Some(a) = sound {
        bind(&mut p, a);
    }
    p
}

/// Put `a` into `p` and give it to `attack1`.
fn bind(p: &mut Patch, a: &Arc<Asset>) {
    apply(
        p,
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::clone(a)),
        },
    )
    .expect("room for the asset");
    apply(
        p,
        Op::UseAsset {
            module: id("attack1"),
            asset: Some(a.id()),
        },
    )
    .expect("attack takes an asset");
}

fn set(m: &mut ModuleInstance, p: AttackParam, v: f32) {
    m.values[p.index()] = v;
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// The last sample that is not 0, plus one (0 for silence).
fn sounding(x: &[f32]) -> usize {
    x.iter().rposition(|&v| v != 0.0).map_or(0, |i| i + 1)
}

/// `pcm` with a raised-cosine fade-in over its first `frames` (a recorded sound's own onset).
fn faded_in(mut pcm: Vec<i16>, frames: usize) -> Vec<i16> {
    for (i, s) in pcm.iter_mut().take(frames).enumerate() {
        let g = 0.5 - 0.5 * libm::cos(core::f64::consts::PI * i as f64 / frames as f64);
        *s = (f64::from(*s) * g).round() as i16;
    }
    pcm
}

/// The largest second difference (a kink or a step shows there, far above a tone's own curvature).
fn largest_bend(x: &[f32]) -> f32 {
    x.windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0f32, f32::max)
}

/// The largest step between two neighbouring samples.
fn largest_step(x: &[f32]) -> f32 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max)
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
            if first.is_none() {
                first = Some(t);
            } else {
                n += 1;
            }
            last = t;
        }
    }
    f64::from(n) * f64::from(SR) / (last - first.unwrap_or(last))
}

fn cents(got: f64, want: f64) -> f64 {
    1200.0 * libm::log2(got / want)
}

/// The gain from the module's output to the engine's (the voice's level and the master's): a render of a sine asset
/// over its own samples, in the middle of the sound.
fn through(l: &[f32], pcm: &[i16], from: usize, to: usize) -> f64 {
    let src: Vec<f32> = pcm[from..to]
        .iter()
        .map(|&s| f32::from(s) / 32_768.0)
        .collect();
    rms(&l[from..to]) / rms(&src)
}

#[test]
fn without_its_asset_it_is_silent() {
    // No asset bound: the patch compiles and renders silence.
    let p = rig(None, |_| {});
    let (l, r, _) = render(&p, &[note(60, 0, 20_000)], 24_000, 512, SEED);
    assert!(l.iter().chain(&r).all(|&v| v == 0.0));
    // A missing asset (a reference without its data, what `enth asset strip` leaves): silence too.
    let a = asset(48_000, tone(48_000, 440.0, 9_600, 0.5));
    let mut p = rig(Some(&a), |_| {});
    apply(
        &mut p,
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::new(a.stripped())),
        },
    )
    .unwrap();
    assert!(!p.assets.get(&a.id()).unwrap().is_present());
    let (l, _, _) = render(&p, &[note(60, 0, 20_000)], 24_000, 512, SEED);
    assert!(l.iter().all(|&v| v == 0.0));
}

#[test]
fn it_plays_its_samples_once_per_note() {
    // A 200 ms sine at the engine's rate, `track` off: the render is the asset (times the voice's gain), at its own
    // pitch on any key, and silent once the sound and its filters' tails are over, while the note is still held.
    let pcm = tone(48_000, 440.0, 9_600, 0.5);
    let a = asset(48_000, pcm.clone());
    let p = rig(Some(&a), |_| {});
    let (l, _, _) = render(&p, &[note(72, 0, 40_000)], 40_000, 512, SEED);
    let gain = through(&l, &pcm, 1_000, 8_000);
    let worst = (1_000..8_000)
        .map(|i| (f64::from(l[i]) - gain * f64::from(pcm[i]) / 32_768.0).abs())
        .fold(0.0, f64::max);
    let peak = gain * 0.5;
    eprintln!(
        "a 440 Hz sine read at its own speed: gain {gain:.5}, largest error {:.2e} of the peak ({:.1} dB)",
        worst / peak,
        20.0 * libm::log10(worst / peak)
    );
    assert!(worst / peak < 0.006, "{worst} of {peak}");
    let hz = zero_crossing_hz(&l[500..9_000]);
    assert!(cents(hz, 440.0).abs() < 0.05, "{hz}");
    // The end: the bank's 1 ms fade to 0 and its filters' tails (a few dozen samples) are all that follow.
    let end = sounding(&l);
    eprintln!(
        "the sound ends {} samples after the asset's last frame",
        end as i64 - 9_600
    );
    assert!(end > 9_500 && end < 9_600 + 128, "{end}");
    // A second note plays it again, identically (a fresh voice in the same slot).
    let (l2, _, _) = render(
        &p,
        &[note(72, 0, 12_000), note(72, 20_000, 40_000)],
        40_000,
        512,
        SEED,
    );
    assert_eq!(bits(&l2[20_000..30_000]), bits(&l[..10_000]));
}

#[test]
fn track_plays_it_on_the_note_and_follows_bends() {
    // A 1 s sine of 220 Hz recorded at 48 kHz on middle C (`root` 60).
    let a = asset(48_000, tone(48_000, 220.0, 48_000, 0.5));
    let tracked = rig(Some(&a), |m| set(m, AttackParam::Track, 1.0));
    // An octave up on key 72 (twice as fast: 440 Hz, half as long).
    let (l, _, _) = render(&tracked, &[note(72, 0, 48_000)], 48_000, 512, SEED);
    let hz = zero_crossing_hz(&l[1_000..20_000]);
    eprintln!("track on, key 72: {hz:.4} Hz ({:+.4} ct)", cents(hz, 440.0));
    assert!(cents(hz, 440.0).abs() < 0.05, "{hz}");
    let end = sounding(&l);
    assert!(end.abs_diff(24_000) < 128, "{end}");
    // A fifth down on key 53, with `root` 60.
    let (l, _, _) = render(&tracked, &[note(53, 0, 48_000)], 48_000, 512, SEED);
    let want = 220.0 * libm::pow(2.0, -7.0 / 12.0);
    let hz = zero_crossing_hz(&l[1_000..40_000]);
    assert!(cents(hz, want).abs() < 0.05, "{hz} vs {want}");
    // `root` 72 plays key 72 at its own speed.
    let mut rooted = tracked.clone();
    set(&mut rooted.generators[0], AttackParam::Root, 72.0);
    let (l, _, _) = render(&rooted, &[note(72, 0, 48_000)], 48_000, 512, SEED);
    let hz = zero_crossing_hz(&l[1_000..40_000]);
    assert!(cents(hz, 220.0).abs() < 0.05, "{hz}");
    // A bend of +2 semitones at 0.25 s is followed.
    let mut ev = events(&[note(60, 0, 48_000)]);
    ev.push((
        12_000,
        EventKind::Bend {
            channel: -1,
            semitones: 2.0,
        },
    ));
    ev.sort_by_key(|e| e.0);
    let mut e = engine(&tracked, SEED);
    let (l, _) = drive(&mut e, &ev, 48_000, 512, |_, _, _| {});
    let want = 220.0 * libm::pow(2.0, 2.0 / 12.0);
    let hz = zero_crossing_hz(&l[14_000..30_000]);
    eprintln!("bent +2: {hz:.4} Hz ({:+.4} ct)", cents(hz, want));
    assert!(cents(hz, want).abs() < 0.05, "{hz}");
    // `track` off: every key at its own speed, and `semi` and `fine` transpose it.
    let fixed = rig(Some(&a), |m| {
        set(m, AttackParam::Semi, 12.0);
        set(m, AttackParam::Fine, -50.0);
    });
    for key in [40, 90] {
        let (l, _, _) = render(&fixed, &[note(key, 0, 40_000)], 40_000, 512, SEED);
        let want = 220.0 * libm::pow(2.0, 11.5 / 12.0);
        let hz = zero_crossing_hz(&l[1_000..20_000]);
        assert!(cents(hz, want).abs() < 0.05, "key {key}: {hz} vs {want}");
    }
}

#[test]
fn another_rate_plays_at_its_own_speed() {
    // A 440 Hz sine recorded at 22.05 kHz and at 96 kHz plays at 440 Hz at 48 kHz, as long as it lasts.
    for rate in [22_050u32, 96_000] {
        let frames = rate as usize / 2;
        let a = asset(rate, tone(rate, 440.0, frames, 0.5));
        let p = rig(Some(&a), |_| {});
        let (l, _, _) = render(&p, &[note(60, 0, 36_000)], 36_000, 512, SEED);
        let hz = zero_crossing_hz(&l[1_000..20_000]);
        eprintln!(
            "recorded at {rate} Hz: {hz:.4} Hz ({:+.4} ct)",
            cents(hz, 440.0)
        );
        assert!(cents(hz, 440.0).abs() < 0.05, "{rate}: {hz}");
        let end = sounding(&l);
        assert!(end.abs_diff(24_000) < 160, "{rate}: {end}");
    }
}

#[test]
fn length_and_fade_end_it_and_start_skips_in() {
    let pcm = tone(48_000, 330.0, 48_000, 0.5);
    let a = asset(48_000, pcm);
    // `length` 50 ms, `fade` 20 ms: full until 50 ms, silent from 70 ms (plus one segment of the ramp).
    let p = rig(Some(&a), |m| {
        set(m, AttackParam::Length, 50.0);
        set(m, AttackParam::Fade, 20.0);
    });
    let (l, _, _) = render(&p, &[note(60, 0, 20_000)], 20_000, 512, SEED);
    let end = sounding(&l);
    eprintln!("length 50 ms, fade 20 ms: silent from sample {end} (70 ms is 3360)");
    assert!(end > 3_300 && end <= 3_360 + 64, "{end}");
    let full = rms(&l[1_000..2_400]);
    let fading = rms(&l[2_880..3_120]);
    assert!(
        fading < 0.8 * full && fading > 0.1 * full,
        "{fading} vs {full}"
    );
    // No step in the fade larger than the tone's own.
    assert!(largest_step(&l[2_300..3_500]) <= largest_step(&l[1_000..2_300]) * 1.001);
    // `start` 101 ms: the sound starts 4848 frames in (at 0.87 of its peak), fading in with a raised cosine over 1 ms.
    // No click: the first sample is near 0, the steepest step is the tone's own, and the sharpest bend (second
    // difference) a few times the steady tone's: a raised cosine's own curvature. A linear fade over one segment
    // would bend 15 times the tone's, a cut 460 times.
    let mut later = rig(Some(&a), |m| set(m, AttackParam::Start, 101.0));
    let (l, _, _) = render(&later, &[note(60, 0, 20_000)], 20_000, 512, SEED);
    let (whole, _, _) = render(
        &rig(Some(&a), |_| {}),
        &[note(60, 0, 20_000)],
        20_000,
        512,
        SEED,
    );
    let peak = whole.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(l[0].abs() <= peak * 0.01, "{} of {peak}", l[0]);
    let (step, tone_step) = (
        largest_step(&l[..2_000]),
        largest_step(&whole[1_000..2_000]),
    );
    let (bend, tone_bend) = (
        largest_bend(&l[..2_000]),
        largest_bend(&whole[1_000..2_000]),
    );
    eprintln!(
        "start 101 ms: largest step {step:.5} (the tone's {tone_step:.5}), largest bend {bend:.6} (the tone's {tone_bend:.6})"
    );
    assert!(step <= tone_step * 1.5 && bend <= tone_bend * 6.0);
    // After the fade-in it is the whole sound from 101 ms on.
    let err = (64..2_000)
        .map(|i| (l[i] - whole[i + 4_848]).abs())
        .fold(0.0f32, f32::max);
    assert!(err < 1e-6, "{err}");
    // A start past the sound's end: silence.
    set(&mut later.generators[0], AttackParam::Start, 2_000.0);
    let (l, _, _) = render(&later, &[note(60, 0, 20_000)], 20_000, 512, SEED);
    assert!(l.iter().all(|&v| v == 0.0));
}

#[test]
fn velocity_sets_its_level_as_much_as_it_says() {
    let a = asset(48_000, tone(48_000, 330.0, 24_000, 0.5));
    let level = |sens: f32, velocity: f32| {
        let p = rig(Some(&a), |m| set(m, AttackParam::Velocity, sens));
        let n = Note {
            key: 60,
            velocity,
            on: 0,
            off: 20_000,
        };
        let (l, _, _) = render(&p, &[n], 20_000, 512, SEED);
        rms(&l[2_000..18_000])
    };
    let full = level(100.0, 1.0);
    // 0 %: every velocity at full level; 100 %: the level is the velocity; 50 %: half way.
    assert!((level(0.0, 0.25) / full - 1.0).abs() < 1e-4);
    assert!((level(100.0, 0.25) / full - 0.25).abs() < 1e-4);
    assert!((level(50.0, 0.25) / full - 0.625).abs() < 1e-4);
}

#[test]
fn a_mono_retrigger_restarts_it_without_a_click() {
    // A long sine (with a 5 ms onset of its own) in mono mode: a second key while the first is held restarts the
    // sound; the old read fades out with a raised cosine over 2.5 ms while the new one starts. A cut would show as a
    // kink: the curvature (second difference) around the retrigger stays under the two tones' together.
    let a = asset(48_000, faded_in(tone(48_000, 330.0, 48_000, 0.5), 240));
    let mut p = rig(Some(&a), |m| set(m, AttackParam::Track, 1.0));
    p.voice.values[VoiceParam::Mode.index()] = VoiceMode::Mono.index() as f32;
    let notes = [note(60, 0, 30_000), note(62, 10_007, 30_000)];
    let (l, _, _) = render(&p, &notes, 30_000, 512, SEED);
    let (old, new) = (
        largest_bend(&l[4_000..9_000]),
        largest_bend(&l[12_000..20_000]),
    );
    let around = largest_bend(&l[9_900..10_400]);
    eprintln!(
        "mono retrigger: largest second difference {around:.5} around it; the old tone's {old:.5}, the new one's {new:.5}"
    );
    // The two fades' own curvature adds a little; a cut would bend 10 times as much.
    assert!(around <= (old + new) * 1.5, "{around} vs {old} + {new}");
    // The new note starts the sound again: after the old read's fade it is the sound from its start, a tone up.
    let (fresh, _, _) = render(&p, &[note(62, 0, 30_000)], 30_000, 512, SEED);
    let start = 10_007usize.div_ceil(32) * 32;
    let err = (start + 160..start + 4_000)
        .map(|i| (l[i] - fresh[i - start]).abs())
        .fold(0.0f32, f32::max);
    assert!(err < 1e-6, "{err}");
}

/// RV5 A1 (the December 15 review): a voice kept one fading read, so a second mono retrigger inside the 2.5 ms fade
/// cut the first one's tail to 0, a step. Three note-ons in three segments in a row on a held tone: the largest second
/// difference around them is held to the single retrigger's bound (measured before the fix: 0.14095, 204 times the
/// tone's 0.00069; after: 0.00072).
#[test]
fn quick_mono_retriggers_cut_no_tail() {
    let a = asset(48_000, faded_in(tone(48_000, 330.0, 48_000, 0.5), 240));
    let mut p = rig(Some(&a), |_| {});
    p.voice.values[VoiceParam::Mode.index()] = VoiceMode::Mono.index() as f32;
    // A held tone, then note-ons in three segments in a row (each restarts the sound from its 5 ms onset): the first
    // read's tail is still fading when the next two land.
    let at = 313 * 32;
    let notes = [
        note(60, 0, 30_000),
        note(62, at, 30_000),
        note(64, at + 32, 30_000),
        note(65, at + 64, 30_000),
    ];
    let (l, _, _) = render(&p, &notes, 30_000, 512, SEED);
    let at = at as usize;
    let (old, new) = (
        largest_bend(&l[4_000..9_000]),
        largest_bend(&l[at + 2_000..at + 8_000]),
    );
    let around = largest_bend(&l[at - 100..at + 400]);
    let (step, tone_step) = (
        largest_step(&l[at - 100..at + 400]),
        largest_step(&l[4_000..9_000]),
    );
    eprintln!(
        "three mono retriggers 32 samples apart: largest second difference {around:.5} around them (the tones' own {old:.5} and {new:.5}); largest step {step:.5} (the tone's {tone_step:.5})"
    );
    // A tail still fading when a new one starts keeps fading: three reads overlap there, so the sharpest bend is no
    // more than the single retrigger's bound.
    assert!(around <= (old + new) * 1.5, "{around} vs {old} + {new}");
}

/// RV5 A1's second case: a retrigger 32 samples into a note that starts 101 ms into the sound, while it still fades in
/// (1 ms is 48 samples). Its tail fades out from the level the fade-in had reached, so the bounds of the fade-in alone
/// (`length_and_fade_end_it_and_start_skips_in`) hold (measured before the fix, when the tail started at full level:
/// a step of 0.03128, twice the tone's, and a second difference 28.6 times the tone's; after: the tone's step, 4.8
/// times).
#[test]
fn a_retrigger_during_the_fade_in_fades_out_from_where_it_was() {
    let a = asset(48_000, faded_in(tone(48_000, 330.0, 48_000, 0.5), 240));
    let p = {
        let mut p = rig(Some(&a), |m| set(m, AttackParam::Start, 101.0));
        p.voice.values[VoiceParam::Mode.index()] = VoiceMode::Mono.index() as f32;
        p
    };
    let (l, _, _) = render(
        &p,
        &[note(60, 0, 20_000), note(62, 32, 20_000)],
        20_000,
        512,
        SEED,
    );
    let (whole, _, _) = render(
        &rig(Some(&a), |_| {}),
        &[note(60, 0, 20_000)],
        20_000,
        512,
        SEED,
    );
    let (step, tone_step) = (
        largest_step(&l[..2_000]),
        largest_step(&whole[1_000..2_000]),
    );
    let (bend, tone_bend) = (
        largest_bend(&l[..2_000]),
        largest_bend(&whole[1_000..2_000]),
    );
    eprintln!(
        "a retrigger during the fade-in: largest step {step:.5} (the tone's {tone_step:.5}), largest bend {bend:.6} (the tone's {tone_bend:.6})"
    );
    assert!(
        step <= tone_step * 1.5 && bend <= tone_bend * 6.0,
        "{step} {bend}"
    );
}

#[test]
fn the_same_bits_for_any_host_block() {
    let a = asset(48_000, saw(48_000, 110.0, 30_000, 20_000.0, 0.5));
    let p = rig(Some(&a), |m| {
        set(m, AttackParam::Track, 1.0);
        set(m, AttackParam::Start, 12.5);
        set(m, AttackParam::Length, 300.0);
        set(m, AttackParam::Velocity, 60.0);
    });
    let notes = [
        note(60, 0, 30_000),
        note(67, 9_000, 30_000),
        note(79, 18_011, 40_000),
    ];
    let (a0, _, _) = render(&p, &notes, 48_000, 512, SEED);
    for block in [1, 37, 4_096] {
        let (b, _, _) = render(&p, &notes, 48_000, block, SEED);
        assert_eq!(bits(&a0), bits(&b), "block {block}");
    }
    // Nothing random: another render seed changes nothing.
    let (c, _, _) = render(&p, &notes, 48_000, 512, SEED + 1);
    assert_eq!(bits(&a0), bits(&c));
}

fn plan(patch: &Patch) -> Plan {
    compile_with(patch, &PrepareCfg::new(SR), StereoMode::Auto)
        .expect("the patch compiles")
        .0
}

/// A note held through a swap at segment 100 of 400; returns the left channel and the engine.
fn swap_run(base: &Patch, edit: &Patch) -> (Vec<f32>, Engine) {
    let (mut e, mut link): (Engine, Link) =
        Engine::with_link(plan(base), SEED, LinkCapacity::default());
    let mut next = Some(plan(edit));
    let seg = enth_engine::SEG;
    let segments = 400;
    let (mut left, mut right) = (vec![0.0; segments * seg], vec![0.0; segments * seg]);
    for k in 0..segments {
        if k == 100 {
            link.send_plan(next.take().unwrap())
                .expect("room for a plan");
        }
        link.collect();
        let evs: Vec<Event> = if k == 0 {
            vec![Event {
                offset: 0,
                kind: EventKind::NoteOn {
                    key: enth_engine::NoteKey::new(60, 60),
                    velocity: 0.8,
                },
            }]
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
fn an_edit_plays_on_and_another_asset_crossfades() {
    let a = asset(48_000, tone(48_000, 330.0, 24_000, 0.5));
    let base = rig(Some(&a), |_| {});
    // A level edit keeps the asset: an instant swap, the read goes on.
    let mut edit = base.clone();
    set(&mut edit.generators[0], AttackParam::Level, 70.0);
    let (l0, _) = swap_run(&base, &base);
    let (l1, e1) = swap_run(&base, &edit);
    assert_eq!(e1.stats().swaps, 1);
    assert_eq!(e1.stats().crossfades, 0, "the same asset: instant");
    let cut = 100 * enth_engine::SEG;
    assert_eq!(bits(&l1[..cut]), bits(&l0[..cut]));
    assert!(largest_step(&l1[cut - 64..cut + 64]) <= largest_step(&l0[..cut]) * 1.001);
    // Another asset is another sound: the swap crossfades.
    let b = asset(48_000, tone(48_000, 331.0, 24_000, 0.5));
    let mut other = base.clone();
    bind(&mut other, &b);
    let (_, e2) = swap_run(&base, &other);
    assert_eq!(e2.stats().crossfades, 1);
    // Taking the asset away crossfades to silence; an equal plan changes no bit.
    let mut none = base.clone();
    apply(
        &mut none,
        Op::UseAsset {
            module: id("attack1"),
            asset: None,
        },
    )
    .unwrap();
    let (_, e3) = swap_run(&base, &none);
    assert_eq!(e3.stats().crossfades, 1);
    let (l4, e4) = swap_run(&base, &base);
    assert_eq!(e4.stats().crossfades, 0);
    assert_eq!(bits(&l4), bits(&l0));
}

/// The harness's measure on a shorter window (8,192 samples, ±4 bins): a sound sped up three octaves lasts only
/// 16,384 output samples at the asset cap, under the harness's 32,768.
const SHORT: Measure = Measure {
    fft_len: 8_192,
    band_hz: (20.0, 20_000.0),
    guard_bins: 4.0,
};

#[test]
fn aliasing_of_a_transposed_saw() {
    // A band-limited saw on middle C (harmonics to 21.6 kHz, 0.45 of 48 kHz), 2.7 s (the asset cap), played with
    // `track` on from two octaves down to three up: what folds back under 20 kHz, in dB of the harmonics, from the
    // window that ends 1,000 samples before the sound does (or at 1.5 s). The harness's own measure (32,768 samples)
    // up to key 78; above, the sound is shorter than that, and the short one (8,192) measures it.
    let frames = 131_072;
    let pcm = saw(48_000, midi_hz(60.0), frames, 21_600.0, 0.5);
    let a = asset(48_000, pcm.clone());
    let p = rig(Some(&a), |m| set(m, AttackParam::Track, 1.0));
    let held = |key: u8, window: usize| {
        let speed = libm::pow(2.0, f64::from(i32::from(key) - 60) / 12.0);
        let lasts = (frames as f64 / speed) as usize;
        let to = lasts.min(72_000 + window) - 1_000;
        let (l, _, _) = render(&p, &[note(key, 0, to as u64)], to, 512, SEED);
        l
    };
    let long = Sweep::run_keys(
        &[36, 48, 60, 61, 66, 72, 78],
        f64::from(SR),
        &Measure::REPORT_02,
        |key| held(key, Measure::REPORT_02.fft_len),
    );
    let short = Sweep::run_keys(&[78, 84, 90, 95, 96], f64::from(SR), &SHORT, |key| {
        held(key, SHORT.fft_len)
    });
    // The floor: the asset's own samples (PCM16's quantisation), read by no resampler.
    let src: Vec<f32> = pcm[..40_000]
        .iter()
        .map(|&s| f32::from(s) / 32_768.0)
        .collect();
    let floor = enth_dsp::alias::alias_db(&src, midi_hz(60.0), f64::from(SR), &Measure::REPORT_02);
    let floor_short = enth_dsp::alias::alias_db(&src, midi_hz(60.0), f64::from(SR), &SHORT);
    eprintln!(
        "attack, a band-limited saw on middle C transposed by key (the asset itself: {floor:.1} dB; {floor_short:.1} dB \
         on the short window):\n{}short window:\n{}",
        long.table(),
        short.table()
    );
    long.assert_below(-85.0, "attack's transposed saw");
    short.assert_below(-85.0, "attack's transposed saw, short window");
}

#[test]
#[ignore = "timing, information only: run it by hand under the exclusive lock"]
#[allow(
    clippy::disallowed_methods,
    reason = "a clock, because the thing measured is wall time; it gates nothing and runs only by hand"
)]
fn state_memory_and_preparation_time() {
    use enth_dsp::sample::Bank;
    use std::time::Instant;

    eprintln!(
        "attack module: {} bytes by value (its 32 voices' state is on the heap; the bank is shared behind an Arc)",
        core::mem::size_of::<enth_engine::modules::Attack>()
    );
    // A bank per asset: its floats (every level with its guards) and the time to build it (the best of five), for a
    // 30 ms click, 1 s and the cap (131,072 frames) at 48 kHz, and the cap at 192 kHz.
    for (rate, frames) in [
        (48_000u32, 1_440usize),
        (48_000, 48_000),
        (48_000, 131_072),
        (192_000, 131_072),
    ] {
        let pcm = saw(rate, 110.0, frames, f64::from(rate) * 0.45, 0.5);
        let mut best = f64::INFINITY;
        let mut floats = 0;
        let mut levels = 0;
        for _ in 0..5 {
            let t = Instant::now();
            let b = Bank::build(rate, &pcm);
            best = best.min(t.elapsed().as_secs_f64());
            floats = b.floats();
            levels = b.levels();
        }
        eprintln!(
            "{frames:>7} frames at {rate:>6} Hz: {levels} levels, {floats} floats ({:.2} MB, {:.2}x the PCM16 data), built in {:.1} ms",
            floats as f64 * 4.0 / 1e6,
            floats as f64 * 4.0 / (frames as f64 * 2.0),
            best * 1e3
        );
    }
}
