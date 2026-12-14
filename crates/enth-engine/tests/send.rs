//! `reverb_send` and `delay_send` through the engine (lane WID, 2026-12-14; `docs/dsp/send.md`): at `duck` 0 dB and
//! `pre_delay` 0 ms each is its plain effect bit for bit (across host block sizes, idle and wake-up, 48 and 96 kHz,
//! tempo changes); the pre-delay moves the first wet energy by exactly its samples (free and synced); a burst ducks the
//! wet path by its depth while it plays and the wet path blooms back after it, with the dip and the recovery measured;
//! tails end idle with no subnormals; `process` and plan swaps never allocate. The comparison kit's numbers (a phrase
//! with gaps through the reverb, before and after) are printed by `the_comparison_kit_numbers` (`--nocapture`).

mod common;

use common::{Note, SEED, bits, drive, events, id, note, reset_saw_patch};
use enth_engine::{Engine, EventKind, PrepareCfg, compile};
use enth_patch::catalogue::{
    AdsrParam, Beats, DelayParam, DelaySendParam, ReverbParam, ReverbSendParam,
};
use enth_patch::{ModuleInstance, ModuleKind, Patch};

/// Two phrases of four short notes (C3 E3 G3 C4, 0.2 s each, a quarter second apart) with a second of silence after
/// each, at `sr`: the comparison kit's phrase, in frames.
fn phrase(sr: f64) -> Vec<Note> {
    let f = |s: f64| (s * sr).round() as u64;
    let mut notes = Vec::new();
    for start in [0.0, 2.0] {
        for (i, key) in [48u8, 52, 55, 60].into_iter().enumerate() {
            let on = start + 0.25 * i as f64;
            notes.push(note(key, f(on), f(on + 0.2)));
        }
    }
    notes
}

/// The reset saw with a short release, so the dry signal stops soon after each note-off.
fn dry_patch() -> Patch {
    let mut p = reset_saw_patch();
    p.modulators[0].values[AdsrParam::Release.index()] = 30.0;
    p
}

fn with_fx(p: &Patch, m: ModuleInstance) -> Patch {
    let mut p = p.clone();
    p.fx.push(m);
    p
}

fn reverb(values: &[(ReverbParam, f32)]) -> ModuleInstance {
    let mut m = ModuleInstance::new(id("reverb1"), ModuleKind::Reverb);
    for &(k, v) in values {
        m.values[k.index()] = v;
    }
    m
}

/// A `reverb_send` with the reverb's values `rev` and its own `send` values.
fn reverb_send(rev: &[(ReverbParam, f32)], send: &[(ReverbSendParam, f32)]) -> ModuleInstance {
    let mut m = ModuleInstance::new(id("reverb_send1"), ModuleKind::ReverbSend);
    for &(k, v) in rev {
        m.values[k.index()] = v;
    }
    for &(k, v) in send {
        m.values[k.index()] = v;
    }
    m
}

fn delay(values: &[(DelayParam, f32)]) -> ModuleInstance {
    let mut m = ModuleInstance::new(id("delay1"), ModuleKind::Delay);
    for &(k, v) in values {
        m.values[k.index()] = v;
    }
    m
}

fn delay_send(dly: &[(DelayParam, f32)], send: &[(DelaySendParam, f32)]) -> ModuleInstance {
    let mut m = ModuleInstance::new(id("delay_send1"), ModuleKind::DelaySend);
    for &(k, v) in dly {
        let k = DelaySendParam::from_key(k.key()).expect("the send has the delay's keys");
        m.values[k.index()] = v;
    }
    for &(k, v) in send {
        m.values[k.index()] = v;
    }
    m
}

/// The send's settings that make it its plain effect.
const NO_DUCK_NO_PRE: [(ReverbSendParam, f32); 2] = [
    (ReverbSendParam::Duck, 0.0),
    (ReverbSendParam::PreDelay, 0.0),
];
const DELAY_NO_DUCK_NO_PRE: [(DelaySendParam, f32); 2] =
    [(DelaySendParam::Duck, 0.0), (DelaySendParam::PreDelay, 0.0)];

fn run(
    p: &Patch,
    ev: &[(u64, EventKind)],
    sr: f32,
    frames: usize,
    block: usize,
) -> (Vec<f32>, Vec<f32>, Engine) {
    let (plan, _) = compile(p, &PrepareCfg::new(sr)).expect("the patch compiles");
    let mut e = Engine::new(plan, SEED);
    let (l, r) = drive(&mut e, ev, frames, block, |_, _, _| {});
    (l, r, e)
}

/// Notes at 0 s and again at 6 s, past the short reverb's tail, so the module goes idle and wakes up in between.
fn idle_and_wake(sr: f64) -> Vec<(u64, EventKind)> {
    let mut notes = phrase(sr);
    notes.truncate(4);
    let later: Vec<Note> = notes
        .iter()
        .map(|n| Note {
            on: n.on + (6.0 * sr) as u64,
            off: n.off + (6.0 * sr) as u64,
            ..*n
        })
        .collect();
    notes.extend(later);
    events(&notes)
}

#[test]
fn a_reverb_send_with_no_duck_and_no_pre_delay_is_the_reverb_bit_for_bit() {
    let rev = [
        (ReverbParam::Decay, 400.0),
        (ReverbParam::Room, 40.0),
        (ReverbParam::Wet, 0.0),
    ];
    for (sr, blocks) in [
        (48_000.0f32, &[1usize, 100, 4_096][..]),
        (96_000.0, &[256][..]),
    ] {
        let ev = idle_and_wake(f64::from(sr));
        let frames = (8.0 * sr) as usize;
        let plain = with_fx(&dry_patch(), reverb(&rev));
        let send = with_fx(&dry_patch(), reverb_send(&rev, &NO_DUCK_NO_PRE));
        let (l0, r0, e0) = run(&plain, &ev, sr, frames, 512);
        assert!(l0.iter().any(|v| *v != 0.0));
        for &block in blocks {
            let (l1, r1, e1) = run(&send, &ev, sr, frames, block);
            assert_eq!(bits(&l0), bits(&l1), "{sr} Hz, block {block}");
            assert_eq!(bits(&r0), bits(&r1), "{sr} Hz, block {block}");
            assert_eq!(e1.subnormals(), 0);
        }
        assert_eq!(e0.subnormals(), 0);
    }
}

#[test]
fn a_delay_send_with_no_duck_and_no_pre_delay_is_the_delay_bit_for_bit() {
    let dly = [
        (DelayParam::Sync, 1.0),
        (DelayParam::Beats, Beats::Eighth.index() as f32),
        (DelayParam::Feedback, 60.0),
        (DelayParam::PingPong, 1.0),
    ];
    let sr = 48_000.0f32;
    let mut ev = idle_and_wake(f64::from(sr));
    // A tempo change in the middle: the read head crossfades in both.
    ev.push((100_000, EventKind::Tempo { bpm: 97.0 }));
    ev.sort_by_key(|(f, _)| *f);
    let frames = 8 * 48_000;
    let plain = with_fx(&dry_patch(), delay(&dly));
    let (l0, r0, _) = run(&plain, &ev, sr, frames, 512);
    for duck_feedback in [0.0, 1.0] {
        let mut send_values = DELAY_NO_DUCK_NO_PRE.to_vec();
        send_values.push((DelaySendParam::DuckFeedback, duck_feedback));
        let send = with_fx(&dry_patch(), delay_send(&dly, &send_values));
        for block in [1usize, 100, 4_096] {
            let (l1, r1, e1) = run(&send, &ev, sr, frames, block);
            assert_eq!(
                bits(&l0),
                bits(&l1),
                "block {block}, duck_feedback {duck_feedback}"
            );
            assert_eq!(
                bits(&r0),
                bits(&r1),
                "block {block}, duck_feedback {duck_feedback}"
            );
            assert_eq!(e1.subnormals(), 0);
        }
    }
}

fn first_nonzero(x: &[f32]) -> Option<usize> {
    x.iter().position(|v| *v != 0.0)
}

/// With the dry path off and no ducking, the reverb send's output is its wet path alone: a pre-delay of `d` samples
/// moves its first nonzero sample by exactly `d`, free (ms) or synced (beats of the tempo).
#[test]
fn the_pre_delay_moves_the_first_wet_energy_by_exactly_its_samples() {
    let sr = 48_000.0f32;
    let ev = events(&phrase(f64::from(sr))[..1]);
    let frames = 30_000;
    let rev = [(ReverbParam::Dry, -60.0)];
    let at = |send: &[(ReverbSendParam, f32)]| {
        let p = with_fx(&dry_patch(), reverb_send(&rev, send));
        let (l, r, _) = run(&p, &ev, sr, frames, 256);
        (first_nonzero(&l).unwrap(), first_nonzero(&r).unwrap())
    };
    let base = at(&[
        (ReverbSendParam::Duck, 0.0),
        (ReverbSendParam::PreDelay, 0.0),
    ]);
    for (ms, want) in [(1.0, 48), (12.5, 600), (30.0, 1_440), (250.0, 12_000)] {
        let got = at(&[
            (ReverbSendParam::Duck, 0.0),
            (ReverbSendParam::PreDelay, ms),
        ]);
        assert_eq!((got.0 - base.0, got.1 - base.1), (want, want), "{ms} ms");
    }
    // Synced: a sixteenth at the default 140 BPM is 0.25 · 60 / 140 · 48,000 = 5,142.86, rounded to 5,143.
    let got = at(&[
        (ReverbSendParam::Duck, 0.0),
        (ReverbSendParam::PreSync, 1.0),
        (ReverbSendParam::PreBeats, Beats::Sixteenth.index() as f32),
    ]);
    assert_eq!((got.0 - base.0, got.1 - base.1), (5_143, 5_143));
}

/// The delay send's echoes, where the dry signal is silent, are the pre-delay-free echoes moved by exactly `d`
/// samples: bit for bit when `d` is a whole number of 32-frame segments (the echo loop is the same per-sample machine
/// fed `d` samples later, and its state is flushed below 1e-15 at the same places), within 1e-12 otherwise (the
/// flush then lands elsewhere in the decaying filter tails).
#[test]
fn the_pre_delay_moves_the_delay_sends_echoes_exactly() {
    let sr = 48_000.0f32;
    let mut p = dry_patch();
    let env = &mut p.modulators[0].values;
    env[AdsrParam::Attack.index()] = 0.0;
    env[AdsrParam::Decay.index()] = 3.0;
    env[AdsrParam::Sustain.index()] = 0.0;
    env[AdsrParam::Release.index()] = 0.0;
    let ev = events(&[note(48, 0, 4_800)]);
    let frames = 60_000;
    let dly = [
        (DelayParam::Sync, 0.0),
        (DelayParam::Time, 100.0),
        (DelayParam::Feedback, 50.0),
    ];
    let (dry, _, _) = run(&p, &ev, sr, frames, 256);
    let quiet = dry.iter().rposition(|v| *v != 0.0).unwrap() + 1;
    assert!(quiet < 1_000, "the burst ends at {quiet}");
    let (l0, _, _) = run(
        &with_fx(&p, delay_send(&dly, &DELAY_NO_DUCK_NO_PRE)),
        &ev,
        sr,
        frames,
        256,
    );
    for (ms, d) in [(37.0, 1_776usize), (1_792.0 / 48.0, 1_792), (250.0, 12_000)] {
        let send = [(DelaySendParam::Duck, 0.0), (DelaySendParam::PreDelay, ms)];
        let (l1, _, _) = run(&with_fx(&p, delay_send(&dly, &send)), &ev, sr, frames, 256);
        // Before the first echo of the shifted render: only the dry burst.
        let want: Vec<f32> = l0[..4_800]
            .iter()
            .copied()
            .chain(std::iter::repeat_n(0.0, d))
            .collect();
        assert_eq!(bits(&l1[..4_800 + d]), bits(&want), "{ms} ms");
        let worst = (quiet..frames - d)
            .map(|n| (f64::from(l1[n + d]) - f64::from(l0[n])).abs())
            .fold(0.0f64, f64::max);
        if d % 32 == 0 {
            assert_eq!(
                worst, 0.0,
                "{ms} ms: a whole number of segments moves the echoes bit for bit"
            );
        } else {
            assert!(worst < 1e-12, "{ms} ms: {worst}");
        }
    }
}

/// Per-segment level in dB of `x` against `y` over frames `range` (32-frame RMS), for the ducking measurements.
fn segment_ratio_db(x: &[f32], y: &[f32], range: std::ops::Range<usize>) -> Vec<f64> {
    range
        .step_by(32)
        .map(|s| {
            let e = |v: &[f32]| {
                v[s..s + 32]
                    .iter()
                    .map(|a| f64::from(*a) * f64::from(*a))
                    .sum::<f64>()
            };
            10.0 * libm::log10(e(x) / e(y))
        })
        .collect()
}

/// A burst followed by silence: with the dry path off, the ducked wet path is the unducked one times the ducker's
/// gain. During the burst the gain sits at the depth; after the dry signal stops it blooms back with the release.
#[test]
fn the_wet_path_dips_during_a_burst_and_blooms_after_it() {
    let sr = 48_000.0f32;
    // A one-second chord, then three seconds of silence.
    let notes = [
        note(48, 0, 48_000),
        note(55, 0, 48_000),
        note(60, 0, 48_000),
    ];
    let ev = events(&notes);
    let frames = 6 * 48_000;
    let rev = [(ReverbParam::Dry, -60.0), (ReverbParam::Decay, 8_000.0)];
    let (dry, _, _) = run(&dry_patch(), &ev, sr, frames, 256);
    let dry_end = dry.iter().rposition(|v| *v != 0.0).unwrap() + 1;
    let pre = (ReverbSendParam::PreDelay, 20.0);
    let (w0, _, _) = run(
        &with_fx(
            &dry_patch(),
            reverb_send(&rev, &[(ReverbSendParam::Duck, 0.0), pre]),
        ),
        &ev,
        sr,
        frames,
        256,
    );
    for (depth, release) in [(12.0f32, 300.0f32), (24.0, 300.0), (12.0, 1_000.0)] {
        let send = [
            (ReverbSendParam::Duck, depth),
            (ReverbSendParam::DuckRelease, release),
            pre,
        ];
        let (w1, _, e) = run(
            &with_fx(&dry_patch(), reverb_send(&rev, &send)),
            &ev,
            sr,
            frames,
            256,
        );
        // During the burst (after the attack, well before the end): the full depth.
        let during = segment_ratio_db(&w1, &w0, 9_600..44_800);
        let worst = during
            .iter()
            .fold(0.0f64, |m, v| m.max((v + f64::from(depth)).abs()));
        assert!(
            worst < 0.1,
            "depth {depth}: {worst} dB off the depth during the burst"
        );
        // After the dry signal stops: back within 1 dB and within 0.1 dB.
        let after = segment_ratio_db(&w1, &w0, dry_end..frames - 32);
        let back = |db: f64| {
            after
                .iter()
                .position(|v| *v > -db)
                .map(|i| i as f64 * 32.0 / 48.0)
        };
        let (t3, t1) = (back(3.0).unwrap(), back(1.0).unwrap());
        eprintln!(
            "duck {depth} dB, release {release} ms: {:.2} dB during the burst; within 3 dB {t3:.0} ms and within 1 dB {t1:.0} ms after the dry stops",
            during.iter().sum::<f64>() / during.len() as f64
        );
        // The detector lets go in tens of milliseconds, then the release: ln(depth/1 dB) release times to 1 dB.
        let want = f64::from(release) * libm::log(f64::from(depth));
        assert!(
            t1 > 0.6 * want && t1 < 1.6 * want + 200.0,
            "depth {depth}, release {release}: {t1} ms, about {want} expected"
        );
        assert_eq!(e.subnormals(), 0);
    }
}

/// The comparison kit: the phrase with gaps through the plain reverb (before) and through the send at its defaults
/// (after: 30 ms pre-delay, 9 dB duck), and a deeper setting. The wet path is the output minus the dry render; its
/// level during the notes and in the gaps, in dBFS RMS.
#[test]
fn the_comparison_kit_numbers() {
    let sr = 48_000.0f32;
    let ev = events(&phrase(f64::from(sr)));
    let frames = 4 * 48_000;
    let (dry, _, _) = run(&dry_patch(), &ev, sr, frames, 256);
    let rms_db = |x: &[f64], ranges: &[std::ops::Range<usize>]| {
        let (mut e, mut n) = (0.0, 0usize);
        for r in ranges {
            e += x[r.clone()].iter().map(|v| v * v).sum::<f64>();
            n += r.len();
        }
        10.0 * libm::log10(e / n as f64)
    };
    let s = |t: f64| (t * 48_000.0) as usize;
    let during = [s(0.1)..s(0.95), s(2.1)..s(2.95)];
    let gaps = [s(1.1)..s(2.0), s(3.1)..s(4.0)];
    let mut contrast = Vec::new();
    for (name, m) in [
        ("before: reverb (defaults)", reverb(&[])),
        (
            "after: reverb_send (defaults: pre 30 ms, duck 9 dB)",
            reverb_send(&[], &[]),
        ),
        (
            "after: reverb_send (pre 40 ms, duck 15 dB, release 400 ms)",
            reverb_send(
                &[],
                &[
                    (ReverbSendParam::PreDelay, 40.0),
                    (ReverbSendParam::Duck, 15.0),
                    (ReverbSendParam::DuckRelease, 400.0),
                ],
            ),
        ),
        (
            "after: reverb_send (wet -1 dB, pre 30 ms, duck 12 dB, release 150 ms)",
            reverb_send(
                &[(ReverbParam::Wet, -1.0)],
                &[
                    (ReverbSendParam::Duck, 12.0),
                    (ReverbSendParam::DuckRelease, 150.0),
                ],
            ),
        ),
    ] {
        let (l, r, _) = run(&with_fx(&dry_patch(), m), &ev, sr, frames, 256);
        let wet: Vec<f64> = l
            .iter()
            .zip(&r)
            .zip(&dry)
            .map(|((a, b), d)| f64::midpoint(f64::from(*a), f64::from(*b)) - f64::from(*d))
            .collect();
        let (dn, gp) = (rms_db(&wet, &during), rms_db(&wet, &gaps));
        let dry_f: Vec<f64> = dry.iter().map(|v| f64::from(*v)).collect();
        eprintln!(
            "{name}: wet {dn:.1} dBFS during the notes, {gp:.1} dBFS in the gaps ({:+.1} dB); dry {:.1} dBFS during the notes",
            gp - dn,
            rms_db(&dry_f, &during)
        );
        contrast.push(gp - dn);
    }
    // The send moves the wet energy out of the notes and into the gaps.
    assert!(contrast[1] > contrast[0] + 4.0, "{contrast:?}");
    assert!(contrast[2] > contrast[1], "{contrast:?}");
}

#[cfg(debug_assertions)]
mod guarded {
    use super::*;
    use assert_no_alloc::{AllocDisabler, assert_no_alloc};
    use enth_engine::module::SEG;
    use enth_engine::{Event, Link, LinkCapacity};

    #[global_allocator]
    static ALLOCATOR: AllocDisabler = AllocDisabler;

    fn both() -> Patch {
        let p = with_fx(
            &dry_patch(),
            reverb_send(&[], &[(ReverbSendParam::PreSync, 1.0)]),
        );
        with_fx(
            &p,
            delay_send(
                &[(DelayParam::Feedback, 70.0)],
                &[
                    (DelaySendParam::PreDelay, 25.0),
                    (DelaySendParam::DuckFeedback, 1.0),
                ],
            ),
        )
    }

    /// `process()` with both sends never allocates: notes, a tempo change (the synced pre-delay and echo time move),
    /// every block shape.
    #[test]
    fn process_does_not_allocate() {
        let (plan, _) = compile(&both(), &PrepareCfg::new(48_000.0)).expect("compiles");
        let mut e = Engine::new(plan, SEED);
        let mut ev = events(&phrase(48_000.0));
        ev.push((30_000, EventKind::Tempo { bpm: 90.0 }));
        ev.sort_by_key(|(f, _)| *f);
        let mut left = vec![0.0f32; 60_000];
        let mut right = vec![0.0f32; 60_000];
        let mut next = 0;
        let mut start = 0;
        let mut chunk: Vec<Event> = Vec::with_capacity(16);
        while start < left.len() {
            let end = (start + 100).min(left.len());
            chunk.clear();
            while let Some(&(f, kind)) = ev.get(next) {
                if f >= end as u64 {
                    break;
                }
                chunk.push(Event {
                    offset: (f - start as u64) as u32,
                    kind,
                });
                next += 1;
            }
            let (l, r) = (&mut left[start..end], &mut right[start..end]);
            assert_no_alloc(|| e.process(l, r, &chunk));
            start = end;
        }
        assert!(left.iter().any(|x| *x != 0.0));
    }

    /// An instant swap (the rings are exchanged) and a crossfading one (copied) of a plan with both sends, under the
    /// guard, while the tails ring.
    #[test]
    fn plan_swaps_do_not_allocate() {
        for crossfade in [false, true] {
            let base = both();
            let mut edit = base.clone();
            if crossfade {
                // Adding a module crossfades the plans.
                edit.fx
                    .push(ModuleInstance::new(id("width1"), ModuleKind::Width));
            } else {
                edit.fx[0].values[ReverbSendParam::Duck.index()] = 3.0;
            }
            let plan = |p: &Patch| compile(p, &PrepareCfg::new(48_000.0)).expect("compiles").0;
            let (mut e, mut link): (Engine, Link) =
                Engine::with_link(plan(&base), SEED, LinkCapacity::default());
            let ev = events(&phrase(48_000.0)[..2]);
            let mut next = 0;
            for k in 0..1_000usize {
                if k == 600 {
                    link.send_plan(plan(&edit)).expect("room for a plan");
                }
                link.collect();
                let mut chunk = Vec::with_capacity(2);
                while let Some(&(f, kind)) = ev.get(next) {
                    if f >= ((k + 1) * SEG) as u64 {
                        break;
                    }
                    chunk.push(Event {
                        offset: (f - (k * SEG) as u64) as u32,
                        kind,
                    });
                    next += 1;
                }
                let (mut l, mut r) = ([0.0f32; SEG], [0.0f32; SEG]);
                assert_no_alloc(|| e.process(&mut l, &mut r, &chunk));
            }
            assert_eq!(e.stats().swaps, 1);
            assert_eq!(e.stats().crossfades, u64::from(crossfade));
        }
    }
}
