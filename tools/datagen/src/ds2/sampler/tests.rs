//! The `ds2` sampler's rules, each pinned (docs/phase-s2b.md: "every rule pinned by a test").

use std::collections::{BTreeMap, BTreeSet};

use enth_challenge::random::v2::KINDS;
use enth_solver::propose::decode::Hearing;
use enth_solver::propose::features::Cue;

use super::*;
use crate::test_counts::Count;

fn sampler() -> Sampler {
    Sampler::new(None, Weights::default()).unwrap()
}

fn draws(s: &Sampler, seed: u64, n: u64) -> Vec<Draw> {
    (0..n)
        .filter_map(|i| s.draw(STREAM_TRAIN, seed, i).ok())
        .collect()
}

fn v(p: &Patch, a: &str) -> f32 {
    value(p, a).unwrap()
}

#[test]
fn a_sample_is_a_pure_function_of_its_key_and_the_weights() {
    let s = sampler();
    for i in 0..20 {
        let a = s.draw(STREAM_TRAIN, 7, i).unwrap();
        let b = s.draw(STREAM_TRAIN, 7, i).unwrap();
        assert_eq!(a.seed, b.seed);
        assert_eq!(a.patch, b.patch);
        assert_eq!(
            (a.notes.clone(), a.length_ms, a.rate),
            (b.notes, b.length_ms, b.rate)
        );
    }
    let base = s.draw(STREAM_TRAIN, 7, 3).unwrap();
    assert_ne!(base.seed, s.draw(STREAM_TRAIN, 7, 4).unwrap().seed);
    assert_ne!(base.seed, s.draw(STREAM_TRAIN, 8, 3).unwrap().seed);
    assert_ne!(base.seed, s.draw(STREAM_DEV, 7, 3).unwrap().seed);
    // The weights are an input: all-preset weights make every draw a preset one, from the same seeds.
    let presets = Sampler::new(
        None,
        Weights {
            sources: [0, 1, 0],
            bass: 100,
        },
    )
    .unwrap();
    for i in 0..30 {
        let d = presets.draw(STREAM_TRAIN, 7, i).unwrap();
        assert_eq!((d.source, d.register), (Source::Preset, Register::Bass));
        assert_eq!(d.seed, s.draw(STREAM_TRAIN, 7, i).unwrap().seed);
    }
}

#[test]
fn ds2_streams_are_disjoint_from_each_other_and_from_ds1s() {
    // The acceptance row: r3/ and s2/ streams are disjoint. ds2's seeds carry "ds2/1", ds1's "ds1/1".
    let mut seen = BTreeSet::new();
    for stream in [STREAM_TRAIN, STREAM_DEV, STREAM_EVAL_DEV, STREAM_EVAL_TEST] {
        for i in 0..4_000 {
            assert!(seen.insert(sample_seed(stream, 1, i)), "{stream} {i}");
        }
    }
    for stream in ["r3/train", "r3/dev", "r3/test", STREAM_TRAIN] {
        for i in 0..4_000 {
            assert!(
                seen.insert(crate::ds1::sampler::sample_seed(stream, 1, i)),
                "ds1 {stream} {i}"
            );
        }
    }
}

#[test]
fn the_strata_and_the_phrase_follow_their_weights() {
    let s = sampler();
    let c = Count::of(3_000);
    let n = c.n;
    let mut sources: BTreeMap<&str, u32> = BTreeMap::new();
    let (mut bass, mut pairs) = (0u32, 0u32);
    for i in 0..n {
        let Ok(d) = s.draw(STREAM_TRAIN, 11, i) else {
            continue;
        };
        *sources.entry(d.source.name()).or_default() += 1;
        let k = d.notes[0].key;
        match d.register {
            Register::Bass => {
                bass += 1;
                assert!((24..=48).contains(&k), "{k}");
            }
            Register::Above => assert!((49..=84).contains(&k), "{k}"),
        }
        assert_eq!(d.stratum(), stratum_id(d.source, d.register));
        assert_eq!(d.phrase().validate(), Ok(()), "{i}");
        assert!((3_000..=4_000).contains(&d.length_ms));
        if d.notes.len() == 2 {
            pairs += 1;
        }
        for note in &d.notes {
            assert!(
                (24..=96).contains(&note.key) && (30..=127).contains(&note.velocity),
                "{note:?}"
            );
        }
    }
    let share = |k: u32| f64::from(k) / n as f64;
    let (tol, tol_pairs) = (c.tolerance(0.04), c.tolerance(0.03));
    assert!(
        (share(sources["v2"]) - 0.60).abs() < tol,
        "{sources:?} of {c:?}"
    );
    assert!(
        (share(sources["preset"]) - 0.25).abs() < tol,
        "{sources:?} of {c:?}"
    );
    assert!(
        (share(sources["uniform"]) - 0.15).abs() < tol,
        "{sources:?} of {c:?}"
    );
    assert!((share(bass) - 0.40).abs() < tol, "{bass} of {c:?}");
    assert!((share(pairs) - 0.10).abs() < tol_pairs, "{pairs} of {c:?}");
    assert_eq!(
        Weights::parse(Some("1,2,3"), Some("10")).unwrap().sources,
        [1, 2, 3]
    );
    assert!(Weights::parse(Some("1,2"), None).is_err());
    assert!(Weights::parse(Some("0,0,0"), None).is_err());
    assert!(Weights::parse(None, Some("101")).is_err());
    assert!((Weights::default().share(Source::V2, Register::Bass) - 24.0).abs() < 1e-9);
}

#[test]
fn every_draw_is_on_layout_2() {
    // Whatever the source, the canonical patch encodes under layout 2 (a re-key past +-48 semitones or a heard
    // keytrack is the only refusal, counted as `rekey` by the pipeline).
    let s = sampler();
    let l = s.layout();
    let mut by_source: BTreeMap<&str, (u32, u32)> = BTreeMap::new();
    for i in 0..600 {
        let Ok(d) = s.draw(STREAM_TRAIN, 3, i) else {
            continue;
        };
        let mut canon = d.patch.clone();
        l.canonicalise(&mut canon, d.phrase()).unwrap();
        let cue = Cue {
            key: d.notes[0].key,
            f0_hz: None,
            on_s: 0.005,
            hold_s: f64::from(d.notes[0].hold_ms) / 1000.0,
            bandwidth_hz: None,
        };
        let hearing = Hearing::sample(&cue, &d.notes, d.length_ms).unwrap();
        let e = by_source.entry(d.source.name()).or_default();
        e.0 += 1;
        match l.encode(&canon, &hearing) {
            Ok(_) => {}
            Err(err) if err.code() == "rekey" => e.1 += 1,
            Err(err) => panic!("{i} ({}): {err}", d.source.name()),
        }
    }
    assert_eq!(by_source.len(), 3, "{by_source:?}");
    for (src, (n, rekey)) in &by_source {
        assert!(*rekey * 10 < *n, "{src}: {rekey} of {n} re-keys");
    }
}

#[test]
fn each_kind_is_on_at_its_table_rate_in_the_v2_source() {
    let s = sampler();
    let c = Count::of(4_000);
    let d: Vec<Draw> = draws(&s, 21, c.n)
        .into_iter()
        .filter(|d| d.source == Source::V2)
        .collect();
    let n = d.len() as f64;
    assert!(n > c.scaled(2_000) as f64, "{n} of {c:?}");
    let tol = c.tolerance(0.04);
    for k in KINDS {
        let on = d
            .iter()
            .filter(|x| super::anchors::kinds_on(&x.patch).contains(&k.id))
            .count() as f64;
        let want = f64::from(k.percent) / 100.0;
        assert!(
            (on / n - want).abs() < tol,
            "{}: {:.3} against {want} (+-{tol:.3}, {c:?})",
            k.id,
            on / n
        );
    }
}

#[test]
fn rule_old_draws_keeps_generator_v1s_draw_on_the_old_entries() {
    let s = sampler();
    let l = s.layout();
    let old_rows = [
        "lfo1.rate",
        "lfo2.rate",
        "osc2.semi",
        "osc2.wave",
        "osc2.level",
    ];
    let mut checked = 0;
    for d in draws(&s, 31, 600)
        .into_iter()
        .filter(|d| d.source == Source::V2)
    {
        let g = &d.generator.as_ref().unwrap().generated;
        let carried = l.carry(&g.patch).unwrap();
        for e in l
            .continuous()
            .iter()
            .chain(l.categorical())
            .filter(|e| e.offset < l.prefix())
        {
            let a = e.addr.to_string();
            if old_rows.contains(&a.as_str()) || a == "lfo1.shape" || a == "lfo2.shape" {
                continue; // redrawn by an old row or by rule first-route (an LFO v1 did not route)
            }
            assert_eq!(
                d.patch.value(&e.addr),
                carried.value(&e.addr),
                "{}: {a}",
                d.index
            );
        }
        // Generator v1's routes stay, with their depths; its switches stay on.
        for r in &g.patch.routes {
            assert!(
                d.patch
                    .routes
                    .iter()
                    .any(|x| x.src == r.src && x.dst == r.dst && x.depth == r.depth),
                "{}: {}->{}",
                d.index,
                r.src,
                r.dst
            );
        }
        for e in l.enables().iter().filter(|e| e.offset < l.prefix()) {
            let on = |p: &Patch| p.find(&e.id).is_some_and(|(_, m)| m.enabled);
            assert!(!on(&g.patch) || on(&d.patch), "{}", e.id);
        }
        // An LFO that generator v1 routed keeps its shape.
        for id in ["lfo1", "lfo2"] {
            if routed(&g.patch, id) {
                assert_eq!(
                    value(&d.patch, &format!("{id}.shape")),
                    value(&carried, &format!("{id}.shape"))
                );
            }
        }
        checked += 1;
    }
    assert!(checked > 250, "{checked}");
}

#[test]
fn rule_ott_balance_formant_order_and_warp_amount() {
    let s = sampler();
    let c = Count::of(2_500);
    let (mut ott, mut formant, mut warp) = (0, 0, 0);
    for d in draws(&s, 41, c.n) {
        let p = &d.patch;
        if is_on(p, "ott1") {
            assert_eq!(
                v(p, "ott1.upward").max(v(p, "ott1.downward")),
                100.0,
                "{}",
                d.index
            );
            ott += 1;
        }
        if is_on(p, "formant1") {
            assert!(
                v(p, "formant1.f2") >= 1.2 * v(p, "formant1.f1"),
                "{}",
                d.index
            );
            formant += 1;
        }
        if is_on(p, "wt1") && v(p, "wt1.warp") > 0.0 {
            let a = v(p, "wt1.warp_amount");
            assert!(a.abs() >= 10.0, "{}: {a}", d.index);
            if v(p, "wt1.warp") >= 4.0 {
                assert!(
                    a > 0.0,
                    "{}: sync and quantize read only the magnitude",
                    d.index
                );
            }
            warp += 1;
        }
    }
    assert!(
        ott > c.scaled(100) && formant > c.scaled(50) && warp > c.scaled(50),
        "{ott} {formant} {warp} of {c:?}"
    );
}

/// Rule `am-balance` (the F3m judge's M4): with an AM route into `wt1.am`, the larger of `am` and the largest AM
/// depth is 100, in every source; and the drawn patch is already what layout 2's canonicalise keeps.
#[test]
fn rule_am_balance() {
    let s = sampler();
    let l = s.layout();
    let am = |p: &Patch| {
        p.routes
            .iter()
            .filter(|r| r.dst.to_string() == "wt1.am")
            .map(|r| r.depth.abs())
            .collect::<Vec<f32>>()
    };
    let (mut balanced, mut ring, mut clamped, mut sources) =
        (0, 0, 0, std::collections::BTreeSet::new());
    let c = Count::of(6_000);
    for d in draws(&s, 47, c.n) {
        let p = &d.patch;
        let depths = am(p);
        if depths.is_empty() {
            continue;
        }
        let top = depths.iter().copied().fold(v(p, "wt1.am"), f32::max);
        // A level its routes could push past 100 % is left as drawn (it would clamp, and scaled it would not).
        let reach: f32 = p
            .routes
            .iter()
            .filter(|r| r.dst.to_string() == "wt1.level")
            .map(|r| r.depth.abs())
            .sum();
        if v(p, "wt1.level") + reach > 100.0 {
            clamped += 1;
            continue;
        }
        assert_eq!(
            top,
            100.0,
            "{} ({:?}): am {} depths {depths:?}",
            d.index,
            d.source,
            v(p, "wt1.am")
        );
        ring += usize::from(v(p, "wt1.am") == 0.0);
        balanced += 1;
        sources.insert(d.source.name());
        // Canonicalising moves no AM value: the draw is already balanced.
        let mut c = p.clone();
        l.canonicalise(&mut c, d.phrase()).unwrap();
        if c.routes.iter().any(|r| r.dst.to_string() == "wt1.am") {
            assert_eq!(v(&c, "wt1.am"), v(p, "wt1.am"), "{}", d.index);
            assert_eq!(am(&c), depths, "{}", d.index);
        }
    }
    assert!(
        balanced > c.scaled(60) && ring > c.scaled(10),
        "{balanced} balanced, {ring} in ring mode, {clamped} left for a level that could clamp, of {c:?}"
    );
    assert!(
        sources.contains("v2") && sources.contains("uniform"),
        "{sources:?}"
    );
}

#[test]
fn rule_whole_semis_and_operator() {
    let s = sampler();
    let ratios: Vec<f32> = match PARAMS.iter().find(|r| r.addr == "osc2.semi").unwrap().prior {
        Prior::Pick(items) => items.iter().map(|(x, _)| *x).collect(),
        _ => panic!("osc2.semi's prior is a pick of intervals"),
    };
    let c = Count::of(3_000);
    let (mut operators, mut musical) = (0, 0);
    for d in draws(&s, 51, c.n) {
        let p = &d.patch;
        for a in ["wt1.semi", "comb1.semi"] {
            let x = v(p, a);
            assert_eq!(x, x.round(), "{}: {a} {x}", d.index);
            assert!(x.abs() <= 24.0);
        }
        // Rule operator: an audio route from osc2 switches osc2 on; a PM route's depth is 100.
        for r in &p.routes {
            if r.dst.to_string() == "wt1.pm" {
                assert_eq!(r.depth.to_bits(), PM_DEPTH.to_bits(), "{}", d.index);
            }
            if r.src.to_string() == "osc2" && r.dst.module_id().is_some_and(|m| m.as_str() == "wt1")
            {
                assert!(is_on(p, "osc2"), "{}", d.index);
            }
        }
        if d.source == Source::V2 && has_route(p, "osc2", "wt1.pm") {
            operators += 1;
            let semi = v(p, "osc2.semi");
            assert_eq!(semi, semi.round());
            assert!(semi.abs() <= 24.0);
            if ratios.contains(&(semi - v(p, "wt1.semi"))) {
                musical += 1;
            }
        }
    }
    assert!(operators > c.scaled(100), "{operators} of {c:?}");
    assert!(
        musical * 2 > operators,
        "{musical} of {operators} on the FM ratios"
    );
}

/// The full 4,000 draws in the gate too, unlike the other rate and rule tests ([`Count`]): the cap in `apply_rules`
/// changes a draw rarely (the table's own caps bound most values first). With that cap removed, the first draw that
/// fails here is index 3,626, so a quarter of the sample never sees it (lane TSH tried it).
#[test]
fn rule_key_caps() {
    let s = sampler();
    let mut high = 0;
    for d in draws(&s, 61, 4_000) {
        let p = &d.patch;
        let top = d.notes.iter().map(|n| n.key).max().unwrap();
        if is_on(p, "wt1") && i32::from(top) + v(p, "wt1.semi") as i32 > 72 {
            assert!(v(p, "wt1.pm_index") <= 2.5, "{}", d.index);
            assert!(v(p, "wt1.feedback") <= 50.0, "{}", d.index);
            high += 1;
        }
    }
    assert!(high > 100, "{high}");
}

#[test]
fn rule_mseg_shape_and_the_length_cap() {
    let s = sampler();
    let mut routed_n = 0;
    let mut families = BTreeSet::new();
    let c = Count::of(3_000);
    for d in draws(&s, 71, c.n) {
        let p = &d.patch;
        if !routed(p, "mseg1") {
            continue;
        }
        routed_n += 1;
        let n = v(p, "mseg1.points") as usize;
        assert!((2..=8).contains(&n));
        let len = v(p, "mseg1.length");
        assert!(
            (50.0..=MSEG_LENGTH_CAP_MS).contains(&len),
            "{}: {len}",
            d.index
        );
        let times: Vec<f32> = (1..=n).map(|i| v(p, &format!("mseg1.time{i}"))).collect();
        let levels: Vec<f32> = (1..=n).map(|i| v(p, &format!("mseg1.level{i}"))).collect();
        assert_eq!(times[0], 0.0);
        assert!(
            times.windows(2).all(|w| w[1] > w[0]),
            "{}: {times:?}",
            d.index
        );
        assert!(times.iter().chain(&levels).all(|x| *x == x.round()));
        if d.source != Source::Preset {
            assert_eq!(*times.last().unwrap(), 100.0, "{}: {times:?}", d.index);
            let (lo, hi) = (
                levels.iter().copied().fold(f32::INFINITY, f32::min),
                levels.iter().copied().fold(0.0, f32::max),
            );
            assert_eq!((lo, hi), (0.0, 100.0), "{}: {levels:?}", d.index);
        }
        if n < 8 {
            assert_eq!(
                v(p, &format!("mseg1.curve{n}")),
                0.0,
                "{}: the last live curve",
                d.index
            );
        }
        // Points beyond `points` keep the template's values.
        for i in n + 1..=8 {
            let a: ParamAddr = format!("mseg1.time{i}").parse().unwrap();
            assert_eq!(p.value(&a), s.layout().template().value(&a));
        }
        families.insert(n);
    }
    assert!(routed_n > c.scaled(300), "{routed_n} of {c:?}");
    assert!(families.len() >= 5, "{families:?}");
}

#[test]
fn rule_lfo_phase_and_one_shot() {
    let s = sampler();
    let c = Count::of(3_000);
    let (mut sym, mut saw, mut shots) = (0, 0, 0);
    for d in draws(&s, 81, c.n) {
        let p = &d.patch;
        for id in ["lfo1", "lfo2"] {
            let phase = v(p, &format!("{id}.phase"));
            assert!(
                [0.0, 90.0, 180.0, 270.0].contains(&phase),
                "{}: {phase}",
                d.index
            );
            if !routed(p, id) {
                continue;
            }
            let shape = v(p, &format!("{id}.shape"));
            if shape == 2.0 || shape == 3.0 {
                saw += 1;
            } else {
                assert!(phase < 180.0, "{}: a symmetric {id} at {phase}", d.index);
                sym += 1;
            }
            if v(p, &format!("{id}.one_shot")) == 1.0 {
                // M5: the cycle ends inside the 2 s window (at 0.5 Hz it fills it and the one-shot is not heard).
                let rate = v(p, &format!("{id}.rate"));
                assert!(rate >= ONE_SHOT_MIN_HZ, "{}: {rate}", d.index);
                shots += 1;
            }
        }
    }
    assert!(
        sym > c.scaled(200) && saw > c.scaled(30) && shots > c.scaled(20),
        "{sym} {saw} {shots} of {c:?}"
    );
}

#[test]
fn rule_first_route_draws_the_shape_and_rate_of_an_lfo_only_a_new_cell_routes() {
    let s = sampler();
    let mut shapes = BTreeMap::new();
    let mut rates = BTreeSet::new();
    let c = Count::of(4_000);
    for d in draws(&s, 91, c.n)
        .into_iter()
        .filter(|d| d.source == Source::V2)
    {
        let g = &d.generator.as_ref().unwrap().generated.patch;
        for id in ["lfo1", "lfo2"] {
            if !routed(g, id) && routed(&d.patch, id) {
                *shapes
                    .entry(v(&d.patch, &format!("{id}.shape")) as u8)
                    .or_insert(0) += 1;
                rates.insert(v(&d.patch, &format!("{id}.rate")).to_bits());
                assert!(v(&d.patch, &format!("{id}.shape")) < 5.0);
            }
        }
    }
    assert!(shapes.len() >= 4, "{shapes:?} of {c:?}");
    assert!(rates.len() > c.scaled(20), "{} of {c:?}", rates.len());
}

#[test]
fn rule_rounding_and_route_steps() {
    let s = sampler();
    let l = s.layout();
    for d in draws(&s, 101, 1_500) {
        let p = &d.patch;
        for e in l.continuous() {
            let x = p.value(&e.addr).unwrap();
            if x != e.template {
                assert_eq!(sig3(x), x, "{}: {} = {x}", d.index, e.addr);
            }
        }
        for r in &p.routes {
            assert_eq!(
                depth_step(r.depth),
                r.depth,
                "{}: {}->{}",
                d.index,
                r.src,
                r.dst
            );
            assert!(r.depth != 0.0);
        }
    }
}

#[test]
fn rule_headroom_counts_wt1() {
    let s = sampler();
    let t = s.layout().template();
    let mut lowered = 0;
    for d in draws(&s, 111, 1_500) {
        let p = &d.patch;
        let sum: f64 = p
            .generators
            .iter()
            .filter(|m| m.enabled)
            .filter_map(|m| m.get("level"))
            .map(|x| f64::from(x) / 100.0)
            .sum();
        let master = v(p, "master.level");
        if sum <= 1.0 {
            assert_eq!(Some(master), value(t, "master.level"), "{}", d.index);
        } else {
            let db = ((20.0 * math::log10(sum) * 2.0).ceil() / 2.0).min(12.0);
            assert_eq!(master, -db as f32, "{}: sum {sum}", d.index);
            if is_on(p, "wt1") {
                lowered += 1;
            }
        }
    }
    assert!(lowered > 50, "{lowered}");
}

#[test]
fn rule_anchors_perturbs_a_random_subset() {
    // Amendment A3: k uniform over 1..n of the anchor's non-default entries, so near and far samples both occur.
    let s = sampler();
    let (mut n_draws, mut all, mut ones) = (0, 0, 0);
    let mut by_anchor: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let c = Count::of(4_000);
    for d in draws(&s, 121, c.n)
        .into_iter()
        .filter(|d| d.source == Source::Preset)
    {
        let (k, n) = d.perturbed.unwrap();
        assert!((1..=n).contains(&k), "{k} of {n}");
        assert_eq!(
            n,
            super::anchors::non_default(s.layout(), &s.anchors()[d.anchor.unwrap()].projected)
                .len()
        );
        if k == n {
            all += 1;
        }
        if k == 1 {
            ones += 1;
        }
        by_anchor.entry(d.anchor.unwrap()).or_default().push(k);
        n_draws += 1;
    }
    assert!(n_draws > c.scaled(800), "{n_draws} of {c:?}");
    assert_eq!(by_anchor.len(), 15, "every anchor is drawn");
    assert!(
        all * 5 < n_draws,
        "{all} of {n_draws} perturbed every entry"
    );
    assert!(ones > c.scaled(20), "{ones} of {c:?}");
}

#[test]
fn the_v1_priors_ds2_copies_are_generator_v1s() {
    // Rule first-route and the old rows read generator v1's priors, which are private to enth-challenge: the copies
    // here are pinned against its source text, so a change there fails this test (and is generator v2 anyway).
    let src = include_str!("../../../../../crates/enth-challenge/src/priors.rs");
    for needle in [
        "const SHAPE_PRIOR: &[(f32, u32)] = &[(0.0, 55), (1.0, 20), (4.0, 10), (2.0, 8), (3.0, 7)];",
        "_ => (0.5, 5.0),",
        "Domain::Range(0.25, 20.0)",
        "|_, d| 30.0 + 60.0 * d.u(),",
    ] {
        assert!(src.contains(needle), "priors.rs no longer has: {needle}");
    }
    assert_eq!(
        V1_SHAPE_PRIOR,
        [(0.0, 55), (1.0, 20), (4.0, 10), (2.0, 8), (3.0, 7)]
    );
    assert_eq!(V1_RATE_PRIOR, (0.5, 5.0));
    assert_eq!(V1_RATE_RANGE, (0.25, 20.0));
    assert_eq!(V1_OSC2_LEVEL, (30.0, 90.0));
    // `sig3` is generator v1's rounding: every value v1 draws is already on it.
    for seed in 0..60 {
        let g = random::target(&RandomSpec {
            generator: 1,
            seed,
            difficulty: 100,
            amounts: [Some(100); Category::COUNT],
            musical: 100,
            template: 0,
        })
        .unwrap();
        for a in &g.params {
            let x = g.patch.value(a).unwrap();
            assert_eq!(sig3(x), x, "{a} = {x}");
        }
    }
}

#[test]
fn the_uniform_source_covers_the_new_rows() {
    let s = sampler();
    let mut seen: BTreeMap<&str, BTreeSet<u32>> = BTreeMap::new();
    let c = Count::of(4_000);
    for d in draws(&s, 131, c.n)
        .into_iter()
        .filter(|d| d.source == Source::Uniform)
    {
        for row in PARAMS.iter().filter(|r| !r.old) {
            if gate_open(&d.patch, row) {
                seen.entry(row.addr)
                    .or_default()
                    .insert(v(&d.patch, row.addr).to_bits());
            }
        }
    }
    for a in [
        "wt1.position",
        "dist1.drive",
        "comb1.feedback",
        "formant1.f1",
        "ott1.depth",
        "chorus1.rate",
        "mseg1.length",
    ] {
        assert!(
            seen.get(a).is_some_and(|s| s.len() > c.scaled(30)),
            "{a}: {:?} of {c:?}",
            seen.get(a).map(BTreeSet::len)
        );
    }
}

#[test]
fn the_sampler_never_moves_a_gauge_or_a_parameter_outside_the_layout() {
    // Rule 3 (the label space is what the sampler draws) and rule 4 (a gauge is fixed, not labelled): every
    // parameter of template 1 outside layout 2's entries keeps the template's value in every draw, bar the context
    // entry `osc1.fine` (the note noise) and `master.level` (the headroom gauge); every gauge of the table among them.
    use enth_challenge::random::v2::GAUGES;
    let s = sampler();
    let l = s.layout();
    let t = l.template();
    let in_layout = |a: &ParamAddr| {
        l.continuous()
            .iter()
            .chain(l.categorical())
            .any(|e| &e.addr == a)
    };
    let mut addrs: Vec<ParamAddr> = Vec::new();
    for (_, m) in t.modules() {
        for spec in m.kind.params() {
            if let Ok(a) = ParamAddr::module(m.id.clone(), spec.key) {
                addrs.push(a);
            }
        }
    }
    let outside: Vec<ParamAddr> = addrs
        .into_iter()
        .filter(|a| !in_layout(a) && a.to_string() != "osc1.fine")
        .collect();
    for g in &GAUGES {
        let a: ParamAddr = g.addr.parse().unwrap();
        assert!(
            outside.contains(&a),
            "{} is a gauge, so not a layout entry",
            g.addr
        );
        assert_eq!(
            t.value(&a),
            Some(g.value),
            "template 1 holds {} at its gauge value",
            g.addr
        );
    }
    let mut by_source: BTreeMap<&str, u32> = BTreeMap::new();
    for d in draws(&s, 141, 1_500) {
        for a in &outside {
            assert_eq!(
                d.patch.value(a),
                t.value(a),
                "{} ({}): {a}",
                d.index,
                d.source.name()
            );
        }
        for (_, m) in d.patch.modules() {
            assert!(t.find(&m.id).is_some(), "{}: module {}", d.index, m.id);
        }
        *by_source.entry(d.source.name()).or_default() += 1;
    }
    assert_eq!(by_source.len(), 3);
    for a in s.anchors() {
        for x in &outside {
            assert_eq!(a.projected.value(x), t.value(x), "anchor {}: {x}", a.stem);
        }
    }
}
