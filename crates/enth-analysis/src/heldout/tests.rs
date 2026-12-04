//! Tests of the held-out measures: the acceptance row of lane HOM (`docs/phase-s2b.md`).

use super::*;
use crate::test_signals::{
    Rng, SR, Wave, gain_db, linear_attack, oscillator, random_toy, render_toy, sine, tremolo,
    white_noise,
};

fn saw(freq: f64, seconds: f64) -> Vec<f32> {
    let mut x = oscillator(SR, Wave::Saw, freq, seconds, 0.0);
    gain_db(&mut x, -12.0);
    x
}

/// A tremolo whose cycle starts `phase` radians in.
fn tremolo_phase(x: &mut [f32], rate_hz: f64, depth: f64, phase: f64) {
    for (i, s) in x.iter_mut().enumerate() {
        let t = i as f64 / SR;
        *s *= (1.0 - depth * 0.5 * (1.0 - libm::cos(2.0 * PI * rate_hz * t + phase))) as f32;
    }
}

fn toys(seed: u64, n: usize) -> Vec<Vec<f32>> {
    let mut rng = Rng(seed);
    (0..n)
        .map(|_| {
            let (p, perf) = random_toy(&mut rng);
            render_toy(SR, &p, &perf, (0.0, 0.37), 0.0)
        })
        .collect()
}

fn all(a: &Clip, b: &Clip) -> [f64; 4] {
    Measure::ALL.map(|m| m.distance(a, b))
}

fn bits(v: [f64; 4]) -> [u64; 4] {
    v.map(f64::to_bits)
}

/// A mixed bag: tones, noise, toy voices, a tremolo, very short clips.
fn bag() -> Vec<Vec<f32>> {
    let mut wobble = saw(110.0, 1.0);
    tremolo(&mut wobble, SR, 5.0, 0.8);
    let mut v = vec![
        saw(220.0, 1.0),
        saw(55.0, 0.7),
        sine(SR, 997.0, 0.3, 0.4),
        white_noise(SR, 0.2, 0.5, 3),
        wobble,
        sine(SR, 440.0, 0.5, 0.004),
        vec![0.25],
    ];
    v.extend(toys(11, 3));
    v
}

#[test]
fn identical_clips_read_zero() {
    let mut h = HeldOut::new(HeldOutCfg::default());
    for x in bag() {
        let (a, b) = (h.prepare(&x), h.prepare(&x));
        assert_eq!(a, b);
        assert_eq!(all(&a, &b), [0.0; 4], "{} samples", x.len());
        let u = h.prepare_unnormalised(&x);
        assert_eq!(all(&u, &u), [0.0; 4], "{} samples, unnormalised", x.len());
    }
}

#[test]
fn every_measure_is_symmetric() {
    let mut h = HeldOut::new(HeldOutCfg::default());
    let clips: Vec<Clip> = bag().iter().map(|x| h.prepare(x)).collect();
    for (i, a) in clips.iter().enumerate() {
        for b in &clips[i + 1..] {
            let (ab, ba) = (all(a, b), all(b, a));
            assert_eq!(bits(ab), bits(ba));
            assert!(ab.iter().all(|v| v.is_finite() && *v >= 0.0), "{ab:?}");
        }
    }
}

#[test]
fn the_same_bits_for_any_call_order() {
    let bag = bag();
    // One extractor, pairs in index order.
    let mut h = HeldOut::new(HeldOutCfg::default());
    let clips: Vec<Clip> = bag.iter().map(|x| h.prepare(x)).collect();
    let mut forward = Vec::new();
    for a in &clips {
        for b in &clips {
            forward.push(bits(all(a, b)));
        }
    }
    // The same extractor again, clips prepared last to first and measures called in reverse.
    let mut again: Vec<Clip> = bag.iter().rev().map(|x| h.prepare(x)).collect();
    again.reverse();
    assert_eq!(clips, again);
    // A fresh extractor, pairs and measures in reverse order.
    let mut h2 = HeldOut::new(HeldOutCfg::default());
    let mut clips2: Vec<Clip> = bag.iter().rev().map(|x| h2.prepare(x)).collect();
    clips2.reverse();
    let mut backward = Vec::new();
    for a in clips2.iter().rev() {
        for b in clips2.iter().rev() {
            let mut v = [0u64; 4];
            for (k, m) in Measure::ALL.iter().enumerate().rev() {
                v[k] = m.distance(a, b).to_bits();
            }
            backward.push(v);
        }
    }
    backward.reverse();
    assert_eq!(forward, backward);
}

/// Each measure's median over twelve pairs of unrelated toy sounds: the unit that makes the four comparable
/// ("how large is this move beside the distance between two unrelated sounds").
fn unrelated_medians(h: &mut HeldOut) -> [f64; 4] {
    let clips: Vec<Clip> = toys(7, 24).iter().map(|x| h.prepare(x)).collect();
    let mut out = [0.0; 4];
    for (k, m) in Measure::ALL.iter().enumerate() {
        let mut v: Vec<f64> = (0..12)
            .map(|i| m.distance(&clips[2 * i], &clips[2 * i + 1]))
            .collect();
        v.sort_by(f64::total_cmp);
        out[k] = f64::midpoint(v[5], v[6]);
    }
    out
}

/// The three probes on a 2 s saw at `freq`: an octave shift, a tremolo at 4 Hz against 6 Hz, a 5 ms attack
/// against 50 ms. Rows of raw distances in [`Measure::ALL`]'s order.
fn probes(h: &mut HeldOut, freq: f64) -> [[f64; 4]; 3] {
    let base = saw(freq, 2.0);
    let octave = all(&h.prepare(&base), &h.prepare(&saw(2.0 * freq, 2.0)));
    let (mut t4, mut t6) = (base.clone(), base.clone());
    tremolo(&mut t4, SR, 4.0, 0.5);
    tremolo(&mut t6, SR, 6.0, 0.5);
    let rate = all(&h.prepare(&t4), &h.prepare(&t6));
    let (mut fast, mut slow) = (base.clone(), base);
    linear_attack(&mut fast, SR, 0.005);
    linear_attack(&mut slow, SR, 0.05);
    let attack = all(&h.prepare(&fast), &h.prepare(&slow));
    [octave, rate, attack]
}

#[test]
fn each_probe_moves_the_measure_built_for_it_most() {
    let (dtw, tr, env, md) = (0usize, 1usize, 2usize, 3usize);
    let mut h = HeldOut::new(HeldOutCfg::default());
    let unit = unrelated_medians(&mut h);
    println!("unrelated-pair medians {unit:.4?}");
    for freq in [220.0, 55.0] {
        let raw = probes(&mut h, freq);
        let rel = raw.map(|row| std::array::from_fn::<f64, 4, _>(|k| row[k] / unit[k]));
        for (name, (r, s)) in ["octave", "tremolo 4/6 Hz", "attack 5/50 ms"]
            .iter()
            .zip(raw.iter().zip(&rel))
        {
            println!("{freq:5} Hz {name:15} raw {r:.5?} relative {s:.5?}");
        }
        let [octave, rate, attack] = rel;
        // An octave shift: transport and MFCC-dtw, each above both others.
        for own in [dtw, tr] {
            for other in [env, md] {
                assert!(octave[own] > 2.0 * octave[other], "{freq}: {octave:?}");
            }
        }
        // A tremolo-rate change: the modulation spectrum.
        for other in [dtw, tr, env] {
            assert!(rate[md] > 2.0 * rate[other], "{freq}: {rate:?}");
        }
        // An attack change: the envelope.
        for other in [dtw, tr, md] {
            assert!(attack[env] > 2.0 * attack[other], "{freq}: {attack:?}");
        }
        // And each measure answers its own probe more than the other two probes.
        assert!(octave[dtw] > rate[dtw].max(attack[dtw]));
        assert!(octave[tr] > rate[tr].max(attack[tr]));
        assert!(rate[md] > octave[md].max(attack[md]));
        // Not so for the envelope: a rate change alters the whole level curve and an attack only its first
        // 50 ms, so the raw envelope distance is larger for the tremolo probe. Recorded, not hidden.
        assert!(rate[env] > attack[env]);
    }
}

#[test]
fn a_tremolos_phase_moves_the_envelope_but_not_the_modulation_spectrum() {
    let mut h = HeldOut::new(HeldOutCfg::default());
    let base = saw(220.0, 2.0);
    let (mut a, mut b, mut c) = (base.clone(), base.clone(), base);
    tremolo_phase(&mut a, 4.0, 0.5, 0.0);
    tremolo_phase(&mut b, 4.0, 0.5, PI);
    tremolo_phase(&mut c, 6.0, 0.5, 0.0);
    let (a, b, c) = (h.prepare(&a), h.prepare(&b), h.prepare(&c));
    // Opposite phase at the same rate: the envelope reads more than for a rate change, the modulation
    // spectrum under a twentieth of it.
    assert!(rms_env(&a, &b) > rms_env(&a, &c));
    assert!(
        modspec(&a, &b) < 0.05 * modspec(&a, &c),
        "{} {}",
        modspec(&a, &b),
        modspec(&a, &c)
    );
}

#[test]
fn a_level_change_moves_nothing_after_loudness_matching() {
    let mut h = HeldOut::new(HeldOutCfg::default());
    let unit = unrelated_medians(&mut h);
    for x in [saw(220.0, 2.0), toys(5, 1).remove(0)] {
        let a = h.prepare(&x);
        for db in [-18.0, 9.0] {
            let mut y = x.clone();
            gain_db(&mut y, db);
            let d = all(&a, &h.prepare(&y));
            for (v, u) in d.iter().zip(&unit) {
                // f32 rounding of the scaled samples only: under a millionth of an unrelated pair.
                assert!(v / u < 1e-6, "{db} dB: {d:?}");
            }
        }
        // Without matching, MFCC-dtw (c0) sees the level; the other three are blind to it by construction.
        let mut y = x.clone();
        gain_db(&mut y, 9.0);
        let d = all(&h.prepare_unnormalised(&x), &h.prepare_unnormalised(&y));
        assert!(d[0] / unit[0] > 0.01, "{d:?}");
        for k in 1..4 {
            assert!(d[k] / unit[k] < 1e-5, "{d:?}");
        }
    }
}

#[test]
fn short_and_silent_clips_are_measured_never_refused() {
    let mut h = HeldOut::new(HeldOutCfg::default());
    let long = h.prepare(&saw(220.0, 1.0));
    // Shorter than every window: one sample, 2 ms, 15 ms.
    for n in [1usize, 96, 720] {
        let x = sine(SR, 1000.0, 0.5, 1.0)[1..=n].to_vec();
        let c = h.prepare(&x);
        assert!(!c.silent(), "{n} samples");
        assert_eq!(c.mfcc_frames(), n.div_ceil(480));
        assert_eq!(all(&c, &c), [0.0; 4]);
        let (d, e) = (all(&c, &long), all(&long, &c));
        assert_eq!(bits(d), bits(e));
        assert!(
            d.iter().all(|v| v.is_finite() && *v > 0.0 && *v < SILENT),
            "{n}: {d:?}"
        );
    }
    // Silence and the empty clip: equal to each other, SILENT against a sound.
    for quiet in [
        h.prepare(&[]),
        h.prepare(&vec![0.0; 4800]),
        h.prepare_unnormalised(&[0.0; 10]),
    ] {
        assert!(quiet.silent());
        assert_eq!(all(&quiet, &h.prepare(&[])), [0.0; 4]);
        assert_eq!(bits(all(&quiet, &long)), [SILENT.to_bits(); 4]);
        assert_eq!(bits(all(&long, &quiet)), [SILENT.to_bits(); 4]);
    }
    // Different sample rates do not compare.
    let other = HeldOut::new(HeldOutCfg {
        sample_rate: 44_100.0,
        ..HeldOutCfg::default()
    })
    .prepare(&sine(44_100.0, 440.0, 0.3, 0.5));
    assert!(all(&long, &other).iter().all(|v| v.is_nan()));
    assert!(all(&other, &other).iter().all(|v| *v == 0.0));
}

#[test]
fn transport_reads_octaves() {
    let mut h = HeldOut::new(HeldOutCfg::default());
    let tone = |f: f64| sine(SR, f, 0.3, 1.0);
    let a = h.prepare(&tone(440.0));
    let octave = sot(&a, &h.prepare(&tone(880.0)));
    assert!((octave - 1.0).abs() < 0.02, "{octave}");
    let fifth = sot(&a, &h.prepare(&tone(660.0)));
    assert!((fifth - libm::log2(1.5)).abs() < 0.02, "{fifth}");
    // 20 cents of detune is seen, and reads less than a semitone.
    let detuned = sot(&a, &h.prepare(&tone(440.0 * libm::exp2(20.0 / 1200.0))));
    let semitone = sot(&a, &h.prepare(&tone(440.0 * libm::exp2(1.0 / 12.0))));
    assert!(
        detuned > 0.005 && detuned < semitone,
        "{detuned} {semitone}"
    );
}

#[test]
fn ranks_break_ties_toward_the_lower_index() {
    assert_eq!(
        ranks(&[0.3, 0.1, 0.3, 0.1, f64::NAN, 0.0]),
        [3, 1, 4, 2, 5, 0]
    );
    assert_eq!(ranks(&[]), Vec::<usize>::new());
    let members = [Measure::Sot, Measure::RmsEnv];
    let agg = aggregate_scores(
        &members,
        vec![vec![1.0, 0.5, 0.5, 2.0], vec![0.2, 0.9, 0.1, 0.2]],
    );
    assert_eq!(agg.ranks, [[2, 0, 1, 3], [1, 3, 0, 2]]);
    assert_eq!(agg.rank_sum, [3, 3, 1, 5]);
    assert_eq!(agg.order, [2, 0, 1, 3]);
    assert_eq!(agg.best(), Some(2));
    // No members: every candidate ties, the first wins. No candidates: nothing wins.
    assert_eq!(aggregate_scores(&[], Vec::new()).best(), None);
    assert_eq!(aggregate_scores(&[], vec![vec![1.0, 0.0]]).best(), Some(0));
    assert_eq!(
        rank_aggregate(
            &Measure::ALL,
            &HeldOut::new(HeldOutCfg::default()).prepare(&[]),
            &[]
        )
        .best(),
        None
    );
}

#[test]
fn the_aggregate_picks_by_its_member_list() {
    let mut h = HeldOut::new(HeldOutCfg::default());
    let base = saw(220.0, 1.0);
    let target = h.prepare(&base);
    let mut wobbling = base.clone();
    tremolo(&mut wobbling, SR, 5.0, 0.6);
    let candidates = [
        h.prepare(&saw(440.0, 1.0)),
        h.prepare(&wobbling),
        h.prepare(&saw(220.0 * libm::exp2(10.0 / 1200.0), 1.0)),
        h.prepare(&base),
    ];
    let agg = rank_aggregate(&Measure::ALL, &target, &candidates);
    assert_eq!(agg.members, Measure::ALL);
    assert_eq!(agg.best(), Some(3));
    assert_eq!(agg.rank_sum[3], 0);
    assert_eq!(agg.order[1], 2, "{agg:?}");
    for (m, row) in agg.members.iter().zip(&agg.scores) {
        for (c, v) in candidates.iter().zip(row) {
            assert_eq!(v.to_bits(), m.distance(&target, c).to_bits());
        }
    }
    // One member: its own order. Transport puts the octave last; the envelope puts the tremolo last.
    assert_eq!(
        rank_aggregate(&[Measure::Sot], &target, &candidates).order[3],
        0
    );
    assert_eq!(
        rank_aggregate(&[Measure::RmsEnv], &target, &candidates).order[3],
        1
    );
}

#[test]
fn ids_are_stable_and_distinct() {
    let ids = Measure::ALL.map(Measure::id);
    assert_eq!(ids, ["mfcc-dtw/1", "sot/1", "rms-env/1", "modspec/1"]);
    for m in Measure::ALL {
        assert_eq!(Measure::from_id(m.id()), Some(m));
    }
    assert_eq!(Measure::from_id(RANK_AGGREGATE), None);
}

/// The unnormalised path depends on this crate's code and the scalar FFT only, so its bits are pinned: the same
/// natively and on wasm32. A pin changes only when a measure's definition does, and then its id changes too.
#[test]
fn pinned_bits_on_the_unnormalised_path() {
    let mut h = HeldOut::new(HeldOutCfg::default());
    let mut a = saw(110.0, 1.0);
    tremolo(&mut a, SR, 4.0, 0.5);
    let mut b = saw(165.0, 1.2);
    linear_attack(&mut b, SR, 0.03);
    let d = all(&h.prepare_unnormalised(&a), &h.prepare_unnormalised(&b));
    println!("pinned {d:?} {:#x?}", bits(d));
    assert_eq!(bits(d), PINNED);
}

const PINNED: [u64; 4] = [
    0x402a_6e39_5816_1bed,
    0x3fee_3afe_3388_e6e1,
    0x3fbd_c0d1_99b7_9c60,
    0x3fd7_1951_b793_f4a1,
];
