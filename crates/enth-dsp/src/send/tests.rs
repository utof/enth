//! White-box tests of the pre-delay, the ducker and the cores' send paths (lane WID). Engine-level tests:
//! `crates/enth-engine/tests/send.rs`.

use super::*;
use crate::delay::{BLOCK, BlockParams, Delay};
use crate::reverb::{Reverb, ReverbParams};
use crate::util::rng::Rng;

const SR: f32 = 48_000.0;
const B: usize = 32;

fn noise(seed: u64, n: usize, amp: f32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    (0..n).map(|_| amp * rng.bipolar_f32()).collect()
}

fn blocks(n: usize) -> impl Iterator<Item = core::ops::Range<usize>> {
    (0..n / B).map(|k| k * B..(k + 1) * B)
}

fn arr(x: &[f32]) -> &[f32; B] {
    x.try_into().unwrap()
}

fn arr_mut(x: &mut [f32]) -> &mut [f32; B] {
    x.try_into().unwrap()
}

#[test]
fn a_pre_delay_of_zero_passes_its_input_bit_for_bit() {
    let mut p = PreDelay::new(SR);
    let mut x = noise(1, 4_096, 0.8);
    x[7] = -0.0;
    x[9] = 1.0e-40;
    let y = noise(2, 4_096, 0.8);
    let (mut ol, mut or) = (vec![0.0; 4_096], vec![0.0; 4_096]);
    for s in blocks(4_096) {
        let mut l = [0.0f32; B];
        let mut r = [0.0f32; B];
        p.process(
            0,
            (arr(&x[s.clone()]), arr(&y[s.clone()])),
            (&mut l, &mut r),
        );
        ol[s.clone()].copy_from_slice(&l);
        or[s].copy_from_slice(&r);
    }
    assert!(ol.iter().zip(&x).all(|(a, b)| a.to_bits() == b.to_bits()));
    assert!(or.iter().zip(&y).all(|(a, b)| a.to_bits() == b.to_bits()));
}

#[test]
fn a_pre_delay_moves_an_impulse_by_exactly_its_samples_and_a_change_crossfades() {
    let max = PreDelay::new(SR).max_delay();
    assert_eq!(max, 24_000);
    for d in [1usize, 31, 32, 1_440, 12_000, 24_000] {
        let mut p = PreDelay::new(SR);
        let n = 30_000;
        let mut x = vec![0.0f32; n];
        x[100] = 1.0;
        let mut out = vec![0.0f32; n];
        for s in blocks(n - n % B) {
            let mut l = [0.0f32; B];
            let mut r = [0.0f32; B];
            p.process(
                d,
                (arr(&x[s.clone()]), arr(&x[s.clone()])),
                (&mut l, &mut r),
            );
            out[s].copy_from_slice(&l);
        }
        let first = out.iter().position(|v| *v != 0.0).unwrap();
        assert_eq!(first, 100 + d, "delay {d}");
        assert_eq!(out[100 + d], 1.0);
        assert_eq!(out.iter().filter(|v| **v != 0.0).count(), 1);
    }
    // pre_delay_for_ms rounds and clamps.
    assert_eq!(pre_delay_for_ms(0.0, SR, max), 0);
    assert_eq!(pre_delay_for_ms(30.0, SR, max), 1_440);
    assert_eq!(pre_delay_for_ms(250.0, SR, max), 12_000);
    assert_eq!(pre_delay_for_ms(1e9, SR, max), max);
    assert_eq!(pre_delay_for_ms(f32::NAN, SR, max), 0);
    // A change on a running line fades over 20 ms (960 frames), and the largest step stays a sine's own size.
    let mut p = PreDelay::new(SR);
    let n = 48_000;
    let x: Vec<f32> = (0..n)
        .map(|i| {
            (0.5 * math::sin(2.0 * core::f64::consts::PI * 440.0 * i as f64 / 48_000.0)) as f32
        })
        .collect();
    let mut out = vec![0.0f32; n];
    for (k, s) in blocks(n).enumerate() {
        let d = if k < 500 { 1_000 } else { 3_777 };
        let mut l = [0.0f32; B];
        let mut r = [0.0f32; B];
        p.process(
            d,
            (arr(&x[s.clone()]), arr(&x[s.clone()])),
            (&mut l, &mut r),
        );
        out[s].copy_from_slice(&l);
        if k == 500 {
            assert!(p.s.fading);
        }
    }
    assert_eq!(p.current_delay(), 3_777);
    let steady = 2.0 * core::f32::consts::PI * 440.0 / 48_000.0 * 0.5;
    let worst = out[2_000..]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(
        worst < steady * 1.2,
        "largest step {worst} against {steady}"
    );
}

#[test]
fn a_clear_pre_delay_does_nothing_on_silence_and_takes_a_new_delay_at_once() {
    let mut p = PreDelay::new(SR);
    assert!(p.is_clear());
    let z = [0.0f32; B];
    let mut l = [1.0f32; B];
    let mut r = [1.0f32; B];
    p.process(500, (&z, &z), (&mut l, &mut r));
    assert_eq!((l, r), ([0.0; B], [0.0; B]));
    assert_eq!(p.s, PreState::FRESH);
    let mut x = [0.0f32; B];
    x[0] = 1.0;
    p.process(5, (&x, &x), (&mut l, &mut r));
    assert_eq!(p.current_delay(), 5);
    assert!(!p.s.fading);
    assert_eq!(l[5], 1.0);
    // It clears again once every slot has been overwritten by zeros.
    let frames = p.max_delay() + 1;
    for _ in 0..frames.div_ceil(B) {
        p.process(5, (&z, &z), (&mut l, &mut r));
    }
    assert!(p.is_clear());
}

/// Run the ducker over `dry` (both channels) and return the gain per frame.
fn duck(d: &mut Ducker, p: &DuckParams, dry: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0f32; dry.len()];
    for s in blocks(dry.len()) {
        let mut g = [0.0f32; B];
        d.process(p, (arr(&dry[s.clone()]), arr(&dry[s.clone()])), &mut g);
        out[s].copy_from_slice(&g);
    }
    out
}

#[test]
fn a_ducker_at_depth_zero_writes_exactly_one() {
    let mut d = Ducker::new(SR);
    let g = duck(&mut d, &DuckParams::OFF, &noise(3, 9_600, 1.0));
    assert!(g.iter().all(|v| v.to_bits() == 1.0f32.to_bits()));
}

#[test]
fn a_ducker_dips_by_its_depth_during_a_burst_and_recovers_with_its_release() {
    let p = DuckParams {
        depth_db: 12.0,
        threshold_db: -30.0,
        attack_ms: 5.0,
        release_ms: 300.0,
    };
    let mut d = Ducker::new(SR);
    // 0.5 s of a -6 dBFS 220 Hz sine, then 4 s of silence.
    let n_on = 24_000;
    let mut x: Vec<f32> = (0..n_on)
        .map(|i| {
            (0.5 * math::sin(2.0 * core::f64::consts::PI * 220.0 * i as f64 / 48_000.0)) as f32
        })
        .collect();
    x.extend(vec![0.0; 192_000]);
    let g = duck(&mut d, &p, &x);
    let gdb = |i: usize| 20.0 * math::log10(f64::from(g[i]));
    // Within 30 ms of the onset the gain is 10 dB down or more; during the burst it holds the full depth.
    let reached = (0..n_on).find(|&i| gdb(i) <= -10.0).unwrap();
    assert!(reached < 1_440, "10 dB down after {reached} frames");
    assert!(
        (gdb(n_on - 1) + 12.0).abs() < 0.05,
        "{} dB during the burst",
        gdb(n_on - 1)
    );
    // After the burst the gain comes back: 63 % of the way (to -4.4 dB) about one release after the detector has
    // fallen under the threshold. The detector falls from -6 to -30 dBFS in 50 ms · ln(0.5 / 0.0316) = 138 ms, and the
    // target keeps rising for a while after that as the level sinks further under the threshold: measured 492 ms.
    let back = (n_on..x.len())
        .find(|&i| gdb(i) >= -12.0 * (1.0 - 0.632))
        .unwrap()
        - n_on;
    let ms = back as f64 / 48.0;
    assert!(
        (420.0..=560.0).contains(&ms),
        "63 % recovery after {ms:.0} ms"
    );
    // And it settles at exactly 1, with the state at rest.
    assert_eq!(*g.last().unwrap(), 1.0);
    assert!(d.is_settled());
}

#[test]
fn quiet_dry_signal_ducks_in_proportion_to_its_level_under_the_threshold() {
    for (level_db, want_db) in [(-6.0, -12.0), (-36.0, -6.0), (-50.0, -1.2)] {
        let p = DuckParams {
            depth_db: 12.0,
            threshold_db: -30.0,
            attack_ms: 1.0,
            release_ms: 50.0,
        };
        let mut d = Ducker::new(SR);
        let x = vec![math::db_to_gain(level_db); 48_000];
        let g = duck(&mut d, &p, &x);
        let got = 20.0 * math::log10(f64::from(*g.last().unwrap()));
        assert!((got - want_db).abs() < 0.05, "{level_db} dBFS: {got:.2} dB");
    }
}

#[test]
fn the_reverb_send_with_its_own_input_and_no_duck_is_the_plain_reverb() {
    let n = 48_000;
    let (x, y) = (noise(4, n, 0.5), noise(5, n, 0.5));
    let params = ReverbParams {
        room_ms: 60.0,
        rt20_s: 0.8,
        ..ReverbParams::default()
    };
    let mut a = Reverb::prepare(SR);
    let mut b = Reverb::prepare(SR);
    a.set_params(&params);
    b.set_params(&params);
    let (mut al, mut ar) = (x.clone(), y.clone());
    let (mut bl, mut br) = (x.clone(), y.clone());
    let ones = [1.0f32; B];
    for (k, s) in blocks(n).enumerate() {
        if k == 300 {
            let q = ReverbParams {
                wet_pct: 80.0,
                dry_pct: 30.0,
                room_ms: 120.0,
                ..params
            };
            a.set_params(&q);
            b.set_params(&q);
        }
        a.process_in_place(&mut al[s.clone()], &mut ar[s.clone()]);
        b.process_send(
            &x[s.clone()],
            &y[s.clone()],
            &ones,
            &mut bl[s.clone()],
            &mut br[s],
        );
    }
    assert!(al.iter().zip(&bl).all(|(p, q)| p.to_bits() == q.to_bits()));
    assert!(ar.iter().zip(&br).all(|(p, q)| p.to_bits() == q.to_bits()));
}

#[test]
fn the_reverb_send_ducks_only_the_wet_and_feeds_the_network_its_send() {
    let n = 9_600;
    let x = noise(6, n, 0.5);
    let params = ReverbParams {
        dry_pct: 100.0,
        wet_pct: 100.0,
        ..ReverbParams::default()
    };
    // Duck 0 (gain 0): the output is the dry path alone.
    let mut a = Reverb::prepare(SR);
    a.set_params(&params);
    let (mut l, mut r) = (x.clone(), x.clone());
    let zeros = [0.0f32; B];
    for s in blocks(n) {
        a.process_send(
            &x[s.clone()],
            &x[s.clone()],
            &zeros,
            &mut l[s.clone()],
            &mut r[s],
        );
    }
    assert!(l.iter().zip(&x).all(|(p, q)| p.to_bits() == q.to_bits()));
    // A silent send gives the dry signal and a silent tail; the dry signal never enters the network.
    let mut b = Reverb::prepare(SR);
    b.set_params(&ReverbParams {
        dry_pct: 0.0,
        ..params
    });
    let silent = vec![0.0f32; n];
    let ones = [1.0f32; B];
    let (mut l, mut r) = (x.clone(), x.clone());
    for s in blocks(n) {
        b.process_send(
            &silent[s.clone()],
            &silent[s.clone()],
            &ones,
            &mut l[s.clone()],
            &mut r[s],
        );
    }
    assert!(l.iter().chain(&r).all(|v| *v == 0.0));
}

fn delay_params() -> BlockParams {
    BlockParams {
        low_cut_hz: 80.0,
        high_cut_hz: 9_000.0,
        ..BlockParams::steady(7_000, 0.6, 0.8)
    }
}

#[test]
fn the_delay_send_with_its_own_input_and_no_duck_is_the_plain_delay() {
    let n = 96_000;
    let mut x = noise(7, n, 0.6);
    x[20_000..40_000].fill(0.0);
    let y = noise(8, n, 0.6);
    for ping_pong in [false, true] {
        for duck_feedback in [false, true] {
            let mut a = Delay::new(SR);
            let mut b = Delay::new(SR);
            let (mut al, mut ar) = (x.clone(), y.clone());
            let (mut bl, mut br) = (x.clone(), y.clone());
            let ones = [1.0f32; BLOCK];
            for (k, s) in blocks(n).enumerate() {
                let p = BlockParams {
                    ping_pong,
                    delay: if k < 1_000 { 7_000 } else { 3_000 },
                    ..delay_params()
                };
                a.process(&p, arr_mut(&mut al[s.clone()]), arr_mut(&mut ar[s.clone()]));
                b.process_send(
                    &p,
                    (arr(&x[s.clone()]), arr(&y[s.clone()])),
                    &ones,
                    duck_feedback,
                    arr_mut(&mut bl[s.clone()]),
                    arr_mut(&mut br[s]),
                );
            }
            assert!(
                al.iter().zip(&bl).all(|(p, q)| p.to_bits() == q.to_bits()),
                "{ping_pong} {duck_feedback}"
            );
            assert!(
                ar.iter().zip(&br).all(|(p, q)| p.to_bits() == q.to_bits()),
                "{ping_pong} {duck_feedback}"
            );
        }
    }
}

#[test]
fn the_delay_send_ducks_the_echoes_and_optionally_the_feedback() {
    // A 10 ms burst of a 1 kHz sine, its echoes every 4,800 frames at feedback 0.5 with the loop's filters wide open
    // (they pass 1 kHz at 0.999 a lap); a duck gain of 0.5 everywhere.
    let n = 48_000;
    let mut x = vec![0.0f32; n];
    for (i, v) in x.iter_mut().take(480).enumerate() {
        *v = (0.5 * math::sin(2.0 * core::f64::consts::PI * 1_000.0 * i as f64 / 48_000.0)) as f32;
    }
    let half = [0.5f32; BLOCK];
    let p = BlockParams {
        low_cut_hz: 20.0,
        high_cut_hz: 20_000.0,
        ..BlockParams::steady(4_800, 0.5, 1.0)
    };
    let echo = |duck_feedback: bool| {
        let mut d = Delay::new(SR);
        let (mut l, mut r) = (x.clone(), x.clone());
        for s in blocks(n) {
            d.process_send(
                &p,
                (arr(&x[s.clone()]), arr(&x[s.clone()])),
                &half,
                duck_feedback,
                arr_mut(&mut l[s.clone()]),
                arr_mut(&mut r[s]),
            );
        }
        let peak = |k: usize| {
            l[k * 4_800..k * 4_800 + 480]
                .iter()
                .fold(0.0f32, |m, v| m.max(v.abs()))
        };
        (peak(1), peak(2), peak(3))
    };
    let (e1, e2, e3) = echo(false);
    // The output echoes are halved; the loop is not: successive echoes still fall by the feedback.
    assert!((e2 / e1 - 0.5).abs() < 0.01, "{e1} {e2}");
    assert!((e3 / e2 - 0.5).abs() < 0.01, "{e2} {e3}");
    let (f1, f2, f3) = echo(true);
    // Ducking the feedback too: the first echo is the same, each repeat falls by feedback × duck.
    assert!((f1 - e1).abs() < 1e-6);
    assert!((f2 / f1 - 0.25).abs() < 0.01, "{f1} {f2}");
    assert!((f3 / f2 - 0.25).abs() < 0.01, "{f2} {f3}");
}
