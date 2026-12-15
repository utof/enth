//! `grain` end to end (lane TEX, a hidden kind): a cloud of short grains read from a sound of the patch's assets. It is
//! silent without its asset (or with a missing one); gives the same bits for any host block and any render seed, and
//! another cloud for another `seed`; a snapshot of the engine resumes the same grains; no setting clicks (a constant
//! asset leaves only the windows, and automation jumps of every parameter ramp); it plays at the note's pitch from
//! `root` with `track` on, follows bends, and scatters each grain's pitch by `pitch_spread`; its level holds at any
//! density; `stereo_spread` 0 is one signal on both channels and 100 % decorrelates them; an edit keeps the cloud
//! and another asset crossfades. `docs/dsp/grain.md` records the numbers (`cargo test -p enth-engine --test grain --
//! --nocapture`). Every sound here is synthesised by the test.
#![allow(
    clippy::print_stderr,
    reason = "the measurements print what docs/dsp/grain.md records"
)]

mod common;

use std::sync::Arc;

use common::{Note, SEED, SR, bits, drive, engine, events, id, note, render};
use enth_engine::SEG;
use enth_engine::module::PrepareCfg;
use enth_engine::{
    Engine, Event, EventKind, Link, LinkCapacity, Plan, StereoMode, compile, compile_with,
};
use enth_patch::catalogue::{AdsrParam, GrainParam};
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

/// White noise from a 32-bit LCG, peak `amp`.
fn noise(frames: usize, amp: f64) -> Vec<i16> {
    let mut x: u32 = 0x1234_5678;
    (0..frames)
        .map(|_| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let u = f64::from(x >> 8) / f64::from(1u32 << 24) * 2.0 - 1.0;
            (amp * 32_767.0 * u).round() as i16
        })
        .collect()
}

fn asset(rate: u32, pcm: Vec<i16>) -> Arc<Asset> {
    Arc::new(Asset::from_pcm(rate, pcm).expect("a valid asset"))
}

/// `Patch::init()` with its oscillator replaced by `grain1` under a gate envelope (sustain 100 %, no attack, decay
/// or release), reading `sound` when given.
fn rig(sound: Option<&Arc<Asset>>, edit: impl FnOnce(&mut ModuleInstance)) -> Patch {
    let mut p = Patch::init();
    p.generators.clear();
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 0.0;
    env[AdsrParam::Sustain.index()] = 100.0;
    env[AdsrParam::Release.index()] = 0.0;
    let mut m = ModuleInstance::new(id("grain1"), ModuleKind::Grain);
    edit(&mut m);
    p.generators.push(m);
    if let Some(a) = sound {
        bind(&mut p, a);
    }
    p
}

/// Put `a` into `p` and give it to `grain1`.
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
            module: id("grain1"),
            asset: Some(a.id()),
        },
    )
    .expect("grain takes an asset");
}

fn set(m: &mut ModuleInstance, p: GrainParam, v: f32) {
    m.values[p.index()] = v;
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * libm::log10(x)
}

/// The largest second difference (a kink or a step shows there).
fn largest_bend(x: &[f32]) -> f32 {
    x.windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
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

/// Pearson correlation of two channels.
fn correlation(l: &[f32], r: &[f32]) -> f64 {
    let n = l.len() as f64;
    let (ml, mr) = (
        l.iter().map(|&v| f64::from(v)).sum::<f64>() / n,
        r.iter().map(|&v| f64::from(v)).sum::<f64>() / n,
    );
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (&a, &b) in l.iter().zip(r) {
        let (x, y) = (f64::from(a) - ml, f64::from(b) - mr);
        sxy += x * y;
        sxx += x * x;
        syy += y * y;
    }
    sxy / (sxx * syy).sqrt()
}

#[test]
fn without_its_asset_it_is_silent() {
    let p = rig(None, |_| {});
    let (l, r, _) = render(&p, &[note(60, 0, 20_000)], 24_000, 512, SEED);
    assert!(l.iter().chain(&r).all(|&v| v == 0.0));
    // A missing asset (what `enth asset strip` leaves): silence too, and the patch still compiles.
    let a = asset(48_000, noise(24_000, 0.5));
    let mut p = rig(Some(&a), |_| {});
    apply(
        &mut p,
        Op::SetAsset {
            id: a.id(),
            asset: Some(Arc::new(a.stripped())),
        },
    )
    .unwrap();
    let (l, r, _) = render(&p, &[note(60, 0, 20_000)], 24_000, 512, SEED);
    assert!(l.iter().chain(&r).all(|&v| v == 0.0));
}

/// A busy cloud: every spread wide, short grains, a chord.
fn busy(a: &Arc<Asset>) -> Patch {
    rig(Some(a), |m| {
        set(m, GrainParam::PositionSpread, 60.0);
        set(m, GrainParam::Length, 35.0);
        set(m, GrainParam::Density, 70.0);
        set(m, GrainParam::PitchSpread, 7.0);
        set(m, GrainParam::StereoSpread, 100.0);
        set(m, GrainParam::Shape, 30.0);
    })
}

const CHORD: [Note; 3] = [
    Note {
        key: 60,
        velocity: 0.8,
        on: 0,
        off: 30_000,
    },
    Note {
        key: 67,
        velocity: 0.8,
        on: 9_000,
        off: 30_000,
    },
    Note {
        key: 79,
        velocity: 0.8,
        on: 18_011,
        off: 40_000,
    },
];

#[test]
fn the_same_grains_for_any_host_block_and_render_seed_and_another_cloud_for_another_seed() {
    let a = asset(48_000, noise(48_000, 0.5));
    let p = busy(&a);
    let (l0, r0, _) = render(&p, &CHORD, 48_000, 512, SEED);
    assert!(rms(&l0) > 0.01 && rms(&r0) > 0.01);
    for block in [1, 37, 4_096] {
        let (l, r, _) = render(&p, &CHORD, 48_000, block, SEED);
        assert_eq!(bits(&l0), bits(&l), "block {block}");
        assert_eq!(bits(&r0), bits(&r), "block {block}");
    }
    // The render seed does not reach it: the module's own `seed` fixes the cloud.
    let (l, _, _) = render(&p, &CHORD, 48_000, 512, SEED ^ 0xFFFF);
    assert_eq!(bits(&l0), bits(&l));
    let mut other = p.clone();
    set(&mut other.generators[0], GrainParam::Seed, 1.0);
    let (l, _, _) = render(&other, &CHORD, 48_000, 512, SEED);
    assert_ne!(bits(&l0), bits(&l));
    // The same note again in a later render position plays the next note index's cloud, not the first's.
    let again = [note(60, 0, 10_000), note(60, 20_000, 30_000)];
    let (l, _, _) = render(&p, &again, 30_000, 512, SEED);
    assert_ne!(bits(&l[..8_000]), bits(&l[20_000..28_000]));
}

#[test]
fn a_snapshot_resumes_the_same_grains() {
    let a = asset(48_000, noise(48_000, 0.5));
    let p = busy(&a);
    let ev = events(&CHORD);
    let mut whole = engine(&p, SEED);
    let (wl, wr) = drive(&mut whole, &ev, 48_000, 256, |_, _, _| {});
    // Paused at frames inside grains (not on a segment boundary), snapshotted, and resumed from the copy.
    for pause in [4_001usize, 19_013, 25_600] {
        let mut e = engine(&p, SEED);
        let head: Vec<(u64, EventKind)> = ev
            .iter()
            .copied()
            .filter(|(f, _)| *f < pause as u64)
            .collect();
        let (hl, _) = drive(&mut e, &head, pause, 256, |_, _, _| {});
        let mut copy = e.snapshot();
        drop(e);
        let tail: Vec<(u64, EventKind)> = ev
            .iter()
            .filter(|(f, _)| *f >= pause as u64)
            .map(|&(f, k)| (f - pause as u64, k))
            .collect();
        let (tl, tr) = drive(&mut copy, &tail, 48_000 - pause, 256, |_, _, _| {});
        assert_eq!(bits(&hl), bits(&wl[..pause]), "pause {pause}");
        assert_eq!(bits(&tl), bits(&wl[pause..]), "pause {pause}");
        assert_eq!(bits(&tr), bits(&wr[pause..]), "pause {pause}");
    }
}

/// A constant at half of full scale with 200 ms raised-cosine fades at both ends (a smooth sound: whatever a grain
/// adds to it is the module's own).
fn level_sound() -> Arc<Asset> {
    let fade = 9_600usize;
    let pcm = (0..48_000usize)
        .map(|i| {
            let d = i.min(47_999 - i);
            let g = if d >= fade {
                1.0
            } else {
                0.5 - 0.5 * libm::cos(core::f64::consts::PI * d as f64 / fade as f64)
            };
            (16_384.0 * g).round() as i16
        })
        .collect();
    asset(48_000, pcm)
}

/// The engine's gain from a grain's output to the render (`Patch::init`'s voice and master): one firm 400 ms grain,
/// centred, read in its flat middle from the constant.
fn engine_gain(a: &Arc<Asset>) -> f32 {
    let p = rig(Some(a), |m| {
        set(m, GrainParam::Density, 1.0);
        set(m, GrainParam::Length, 400.0);
        set(m, GrainParam::Shape, 100.0);
        set(m, GrainParam::PositionSpread, 0.0);
        set(m, GrainParam::StereoSpread, 0.0);
    });
    let (l, _, _) = render(&p, &[note(60, 0, 12_000)], 12_000, 512, SEED);
    l[9_600] / 0.5
}

/// What eight raised-cosine edges of `MIN_EDGE_MS` (48 samples) bend at most per sample, `8·½(π/49)²·√2` of a grain's
/// output, with headroom 1.5 for two edges meeting (a window and the end guard); a cut bends by about the output.
fn bend_bound(a: &Arc<Asset>, density: f32, length_ms: f32) -> f32 {
    let edge = (enth_engine::modules::grain::MIN_EDGE_MS * 0.001 * SR).round();
    let x = core::f32::consts::PI / (edge + 1.0);
    let overlap = (density * length_ms * 0.001).clamp(1.0, 8.0);
    let grain = 0.5 * engine_gain(a) / overlap.sqrt();
    8.0 * 0.5 * x * x * core::f32::consts::SQRT_2 * 1.5 * grain
}

#[test]
fn no_setting_clicks() {
    // The constant sound: every grain reads (nearly) the same value, so the output is the grains' windows and
    // nothing else.
    let a = level_sound();
    let settings: [(&str, &[(GrainParam, f32)]); 8] = [
        ("defaults", &[]),
        (
            "shortest, firmest, densest",
            &[
                (GrainParam::Length, 5.0),
                (GrainParam::Shape, 100.0),
                (GrainParam::Density, 100.0),
            ],
        ),
        (
            "longest, densest",
            &[(GrainParam::Length, 500.0), (GrainParam::Density, 100.0)],
        ),
        (
            "sparse firm grains",
            &[
                (GrainParam::Length, 20.0),
                (GrainParam::Shape, 100.0),
                (GrainParam::Density, 1.0),
            ],
        ),
        (
            "every spread wide",
            &[
                (GrainParam::PositionSpread, 100.0),
                (GrainParam::PitchSpread, 24.0),
                (GrainParam::StereoSpread, 100.0),
                (GrainParam::Shape, 100.0),
                (GrainParam::Length, 12.0),
                (GrainParam::Density, 100.0),
            ],
        ),
        (
            "the sound's ends",
            &[
                (GrainParam::Position, 100.0),
                (GrainParam::PositionSpread, 100.0),
                (GrainParam::Shape, 100.0),
            ],
        ),
        (
            "four octaves up, longer than the sound",
            &[
                (GrainParam::Semi, 48.0),
                (GrainParam::Length, 500.0),
                (GrainParam::Shape, 100.0),
                (GrainParam::Density, 10.0),
            ],
        ),
        (
            "six octaves up at most",
            &[
                (GrainParam::Semi, 48.0),
                (GrainParam::PitchSpread, 24.0),
                (GrainParam::Shape, 100.0),
                (GrainParam::PositionSpread, 100.0),
            ],
        ),
    ];
    let notes = [note(60, 0, 47_000)];
    for (name, values) in settings {
        let get =
            |k: GrainParam, d: f32| values.iter().find(|(p, _)| *p == k).map_or(d, |&(_, v)| v);
        let p = rig(Some(&a), |m| {
            for &(k, v) in values {
                set(m, k, v);
            }
        });
        let (l, r, _) = render(&p, &notes, 47_000, 512, SEED);
        // From the third segment: the voice's own amp envelope opens over its first two (a 1 ms ramp in two
        // linear steps, `adsr`'s minimum), which kinks the first grain's rise at their boundaries.
        let worst = largest_bend(&l[3 * SEG..]).max(largest_bend(&r[3 * SEG..]));
        let bound = bend_bound(
            &a,
            get(GrainParam::Density, 20.0),
            get(GrainParam::Length, 80.0),
        );
        let peak = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
        eprintln!(
            "{name}: largest bend {worst:.2e}, {:.2} % of the bound {bound:.2e} (peak {peak:.3})",
            100.0 * worst / bound
        );
        assert!(peak > 0.0 && worst <= bound, "{name}: {worst} > {bound}");
    }
}

#[test]
fn automation_jumps_do_not_click() {
    // Every modulatable parameter jumped from one end to the other mid-note: a grain takes its settings when it starts
    // and the overlap gain and level ramp over a segment, so nothing steps.
    let a = level_sound();
    let p = rig(Some(&a), |m| {
        set(m, GrainParam::Density, 1.0);
        set(m, GrainParam::Length, 500.0);
    });
    let (_, map) = compile(&p, &PrepareCfg::new(SR)).unwrap();
    let mut ev = events(&[note(60, 0, 47_000)]);
    for (frame, key, value) in [
        (12_000u64, "density", 100.0f32),
        (12_000, "length", 5.0),
        (20_000, "length", 500.0),
        (24_000, "level", 0.0),
        (26_000, "level", 100.0),
        (30_000, "shape", 100.0),
        (30_000, "position", 0.0),
        (30_000, "semi", 24.0),
        (34_000, "density", 1.0),
        (40_000, "density", 100.0),
        (40_000, "semi", -24.0),
    ] {
        let id = map.get(&format!("grain1.{key}").parse().unwrap()).unwrap();
        ev.push((frame, EventKind::Param { id, value }));
    }
    ev.sort_by_key(|e| e.0);
    let mut e = engine(&p, SEED);
    let (l, _) = drive(&mut e, &ev, 47_000, 512, |_, _, _| {});
    // The bound of the loudest setting (one grain at a time, gain 1), after the voice's onset as above.
    let bound = bend_bound(&a, 1.0, 500.0);
    let worst = largest_bend(&l[3 * SEG..]);
    eprintln!(
        "automation jumps: largest bend {worst:.2e}, {:.2} % of the bound {bound:.2e}",
        100.0 * worst / bound
    );
    assert!(worst <= bound, "{worst} > {bound}");
}

#[test]
fn track_plays_the_grains_on_the_note_and_follows_bends() {
    // One long, firm grain at a time (density 1, 400 ms, 5 % edges) of a 220 Hz sine recorded on middle C.
    let a = asset(48_000, tone(48_000, 220.0, 96_000, 0.5));
    let single = |m: &mut ModuleInstance| {
        set(m, GrainParam::Density, 1.0);
        set(m, GrainParam::Length, 400.0);
        set(m, GrainParam::Shape, 100.0);
        set(m, GrainParam::PositionSpread, 0.0);
        set(m, GrainParam::StereoSpread, 0.0);
    };
    let p = rig(Some(&a), single);
    let (l, _, _) = render(&p, &[note(72, 0, 40_000)], 40_000, 512, SEED);
    let hz = zero_crossing_hz(&l[2_000..17_000]);
    eprintln!("track on, key 72: {hz:.4} Hz ({:+.4} ct)", cents(hz, 440.0));
    assert!(cents(hz, 440.0).abs() < 0.05, "{hz}");
    // `track` off: the sound's own speed on any key, transposed by `semi` and `fine`.
    let fixed = rig(Some(&a), |m| {
        single(m);
        set(m, GrainParam::Track, 0.0);
        set(m, GrainParam::Semi, -5.0);
        set(m, GrainParam::Fine, 20.0);
    });
    for key in [30, 100] {
        let (l, _, _) = render(&fixed, &[note(key, 0, 40_000)], 40_000, 512, SEED);
        let want = 220.0 * libm::pow(2.0, -4.8 / 12.0);
        let hz = zero_crossing_hz(&l[2_000..17_000]);
        assert!(cents(hz, want).abs() < 0.05, "key {key}: {hz} vs {want}");
    }
    // A bend of +2 semitones inside the grain is followed by the grain already sounding.
    let mut ev = events(&[note(60, 0, 40_000)]);
    ev.push((
        6_000,
        EventKind::Bend {
            channel: -1,
            semitones: 2.0,
        },
    ));
    ev.sort_by_key(|e| e.0);
    let mut e = engine(&p, SEED);
    let (l, _) = drive(&mut e, &ev, 40_000, 512, |_, _, _| {});
    let want = 220.0 * libm::pow(2.0, 2.0 / 12.0);
    let hz = zero_crossing_hz(&l[7_000..17_000]);
    eprintln!(
        "bent +2 inside a grain: {hz:.4} Hz ({:+.4} ct)",
        cents(hz, want)
    );
    assert!(cents(hz, want).abs() < 0.05, "{hz}");
}

#[test]
fn pitch_spread_scatters_each_grain_around_the_note() {
    // One 400 ms grain a second, ±12 semitones: each grain at its own pitch between an octave down and up.
    let a = asset(48_000, tone(48_000, 220.0, 96_000, 0.5));
    let p = rig(Some(&a), |m| {
        set(m, GrainParam::Density, 1.0);
        set(m, GrainParam::Length, 400.0);
        set(m, GrainParam::Shape, 100.0);
        set(m, GrainParam::PositionSpread, 0.0);
        set(m, GrainParam::PitchSpread, 12.0);
        set(m, GrainParam::StereoSpread, 0.0);
    });
    let (l, _, _) = render(&p, &[note(60, 0, 288_000)], 288_000, 512, SEED);
    let pitches: Vec<f64> = (0..6)
        .map(|k| {
            cents(
                zero_crossing_hz(&l[k * 48_000 + 2_000..k * 48_000 + 17_000]),
                220.0,
            ) / 100.0
        })
        .collect();
    eprintln!("six grains at ±12 st: {pitches:.2?} semitones");
    assert!(pitches.iter().all(|s| s.abs() <= 12.0));
    let (lo, hi) = pitches
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &s| (a.min(s), b.max(s)));
    assert!(hi - lo > 3.0, "{lo} {hi}");
}

#[test]
fn the_level_holds_at_any_density() {
    // A noise texture: the cloud's RMS over a second moves by under 3 dB from 17 grains a second of 60 ms (one at a
    // time) to 100 (six at once). Sparser clouds leave gaps between their grains, and are quieter by those.
    let a = asset(48_000, noise(48_000, 0.5));
    let mut levels = Vec::new();
    for density in [17.0f32, 30.0, 60.0, 100.0] {
        let p = rig(Some(&a), |m| {
            set(m, GrainParam::Density, density);
            set(m, GrainParam::Length, 60.0);
            set(m, GrainParam::PositionSpread, 100.0);
        });
        let (l, r, _) = render(&p, &[note(60, 0, 48_000)], 48_000, 512, SEED);
        let level = db(f64::midpoint(rms(&l[4_800..]), rms(&r[4_800..])));
        eprintln!("density {density}: {level:.2} dB");
        levels.push(level);
    }
    let (lo, hi) = levels
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), &s| (a.min(s), b.max(s)));
    assert!(hi - lo < 3.0, "{levels:?}");
}

#[test]
fn stereo_spread_zero_is_one_signal_and_full_spread_decorrelates() {
    let a = asset(48_000, noise(48_000, 0.5));
    let centre = rig(Some(&a), |m| {
        set(m, GrainParam::StereoSpread, 0.0);
        set(m, GrainParam::PositionSpread, 100.0);
    });
    let (l, r, _) = render(&centre, &[note(60, 0, 48_000)], 48_000, 512, SEED);
    assert_eq!(bits(&l), bits(&r));
    let wide = rig(Some(&a), |m| {
        set(m, GrainParam::StereoSpread, 100.0);
        set(m, GrainParam::PositionSpread, 100.0);
    });
    let (l, r, _) = render(&wide, &[note(60, 0, 48_000)], 48_000, 512, SEED);
    let full = correlation(&l[4_800..], &r[4_800..]);
    let half = rig(Some(&a), |m| {
        set(m, GrainParam::StereoSpread, 50.0);
        set(m, GrainParam::PositionSpread, 100.0);
    });
    let (l, r, _) = render(&half, &[note(60, 0, 48_000)], 48_000, 512, SEED);
    let mid = correlation(&l[4_800..], &r[4_800..]);
    // Each grain is one signal panned, so the channels share it: for pans uniform over the whole arc the expected
    // correlation is E[sin 2θ] = 2/π ≈ 0.64; at half spread about 0.9.
    eprintln!(
        "a noise texture: inter-channel correlation {mid:.3} at stereo_spread 50 %, {full:.3} at 100 %"
    );
    assert!(
        full < mid && mid < 0.97 && (full - 2.0 / core::f64::consts::PI).abs() < 0.08,
        "{mid} {full}"
    );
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
fn an_edit_keeps_the_cloud_and_another_asset_crossfades() {
    let a = asset(48_000, noise(48_000, 0.5));
    let base = rig(Some(&a), |_| {});
    let mut edit = base.clone();
    set(&mut edit.generators[0], GrainParam::Position, 20.0);
    let (l0, _) = swap_run(&base, &base);
    let (l1, e1) = swap_run(&base, &edit);
    assert_eq!(e1.stats().swaps, 1);
    assert_eq!(e1.stats().crossfades, 0, "the same asset: instant");
    let cut = 100 * enth_engine::SEG;
    assert_eq!(bits(&l1[..cut]), bits(&l0[..cut]));
    // The grains sounding at the swap play on: the first segment after it is the one the old plan would render.
    assert_eq!(
        bits(&l1[cut..cut + enth_engine::SEG]),
        bits(&l0[cut..cut + enth_engine::SEG])
    );
    let b = asset(48_000, noise(47_999, 0.5));
    let mut other = base.clone();
    bind(&mut other, &b);
    let (_, e2) = swap_run(&base, &other);
    assert_eq!(e2.stats().crossfades, 1);
}

/// The module's size by value and what a voice costs in wall time (debug or release, whichever runs it; the
/// instruction counts of `benches/cost.rs` are the budget). Not a gate: run by hand with `--include-ignored`.
#[test]
#[ignore = "a measurement for docs/dsp/grain.md: run by hand"]
#[allow(
    clippy::disallowed_methods,
    reason = "a clock, because the thing measured is wall time; it gates nothing and runs only by hand"
)]
fn state_size_and_time_per_voice() {
    use std::time::Instant;

    eprintln!(
        "grain module: {} bytes by value (its voice slots of 8 grains on the heap; the bank shared behind an Arc)",
        core::mem::size_of::<enth_engine::modules::Grain>()
    );
    let a = asset(48_000, noise(48_000, 0.5));
    let chord: Vec<Note> = (0..16u8).map(|k| note(36 + 3 * k, 0, 48_000)).collect();
    for (name, density, length) in [
        ("defaults", 20.0f32, 80.0f32),
        ("eight at once", 100.0, 500.0),
    ] {
        let p = rig(Some(&a), |m| {
            set(m, GrainParam::Density, density);
            set(m, GrainParam::Length, length);
            set(m, GrainParam::PositionSpread, 100.0);
            set(m, GrainParam::PitchSpread, 12.0);
        });
        let silent = rig(None, |_| {});
        let mut best = [f64::INFINITY; 2];
        for _ in 0..5 {
            for (i, q) in [&p, &silent].into_iter().enumerate() {
                let t = Instant::now();
                let _ = render(q, &chord, 48_000, 512, SEED);
                best[i] = best[i].min(t.elapsed().as_secs_f64());
            }
        }
        let own = (best[0] - best[1]).max(0.0);
        eprintln!(
            "{name}: 16 voices for 1 s in {:.1} ms, {:.1} ms without the asset: {:.2} % of one core per voice",
            best[0] * 1e3,
            best[1] * 1e3,
            100.0 * own / 16.0
        );
    }
}
