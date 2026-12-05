//! `ds2`'s commands and their contracts: the streams, the four lists and `ds1`'s three, the shards for any worker
//! count, `exclude check`, the near test, the audibility flag, the manifest.

use enth_patch::{ModuleId, Op, Patch, apply};

use super::pipeline::owned_rows;
use super::*;
use crate::exclude::{LISTS, S2B_LIST, default_gr3};

fn lists(extra: &str) -> Exclusions {
    let s2b = fs::read(default_s2b().join(S2B_LIST)).unwrap();
    let mut s = s2b;
    s.extend_from_slice(extra.as_bytes());
    let mut l: Vec<(&str, Vec<u8>)> = LISTS
        .iter()
        .map(|n| (*n, fs::read(default_gr3().join(n)).unwrap()))
        .collect();
    l.push((S2B_LIST, s));
    Exclusions::parse(&l).unwrap()
}

/// A pipeline with the generator targets only (no label references): fast, for the shard and screen tests.
fn bare(ex: Exclusions, stream: &str, seed: u64) -> Pipeline {
    let sampler = Sampler::new(Some(&ex), Weights::default()).unwrap();
    let refs = Refs::generators(&ex, sampler.layout()).unwrap();
    Pipeline::new(sampler, ex, refs, stream, seed)
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("enth-ds2-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn ds2_draws_its_own_streams_and_reserves_evds() {
    let ex = Exclusions::load_s2b(&default_gr3(), &default_s2b()).unwrap();
    assert!(check_stream(&ex, STREAM_TRAIN, false).is_ok());
    assert!(check_stream(&ex, STREAM_DEV, false).is_ok());
    // ds1's streams are not ds2's.
    for s in ["r3/train", "r3/dev", "r3/test", "train"] {
        assert!(
            check_stream(&ex, s, false).unwrap_err().contains("s2/"),
            "{s}"
        );
    }
    // EVD's streams: refused for training, dev loss and banks; `show` makes the targets.
    for s in [STREAM_EVAL_DEV, STREAM_EVAL_TEST] {
        assert!(
            check_stream(&ex, s, false)
                .unwrap_err()
                .contains("refusing"),
            "{s}"
        );
        assert!(check_stream(&ex, s, true).is_ok(), "{s}");
    }
    assert!(check_stream(&ex, "s2/eval/other", true).is_err());
    assert_eq!(role_of(STREAM_TRAIN), "train");
    assert_eq!(role_of(STREAM_DEV), "dev");
    assert_eq!(role_of(STREAM_EVAL_TEST), "eval");
}

#[test]
fn ds1_keeps_gr3s_three_lists_and_ds2_adds_the_s2b_list() {
    // ds1 must stay reproducible (TRE re-renders stored ds1 shards byte for byte): its lists are GR3's three, as
    // they were when `base0` and the v1 bank were built. Their hash is pinned here; the S2b entries never reach them.
    let one = Exclusions::load(&default_gr3()).unwrap();
    assert_eq!(
        crate::ds1::anchors::hex(&one.sha256),
        "5bcf2aa243182c9b9aef4d18f8de1a5ee7486d5143ddbefeae4685df300539df"
    );
    let two = Exclusions::load_s2b(&default_gr3(), &default_s2b()).unwrap();
    assert_ne!(one.sha256, two.sha256);
    assert_eq!(two.file_hashes.len(), 4);
    assert_eq!(&two.file_hashes[..3], &one.file_hashes[..]);
    // The S2b list holds report 04's sketches and EVD's targets (rule 9).
    let s2b = fs::read_to_string(default_s2b().join(S2B_LIST)).unwrap();
    for f in fs::read_dir(default_gr3().join("../templates/s2a/sketches")).unwrap() {
        let name = f.unwrap().file_name().into_string().unwrap();
        let stem = name.trim_end_matches(".patch.json");
        assert!(
            s2b.contains(&format!("preset-stem {stem}\n")),
            "sketch {stem}"
        );
        assert!(two.preset(stem, "", "").is_some(), "sketch {stem}");
    }
    assert!(two.stream(STREAM_EVAL_DEV).is_some() && two.stream(STREAM_EVAL_TEST).is_some());
    assert_eq!(
        two.counts["code"] - one.counts["code"],
        100,
        "EVD's 100 generator targets"
    );
    assert!(
        two.path("content/templates/s2a/sketches/s09-foghorn.patch.json")
            .is_some()
    );
    // None of the 15 anchors is on the four lists (the sampler refuses to build otherwise).
    assert_eq!(
        Sampler::new(Some(&two), Weights::default())
            .unwrap()
            .anchors()
            .len(),
        15
    );
    // A listed anchor stops the sampler.
    assert!(Sampler::new(Some(&lists("preset-stem growl\n")), Weights::default()).is_err());
}

#[test]
fn any_worker_count_writes_the_same_bytes_and_the_run_checks_clean() {
    let ex = lists("");
    let p = bare(ex, STREAM_TRAIN, 5);
    let run = run_key(&p, 4);
    let shard_bytes = |dir: &Path, workers: usize| -> Vec<Vec<u8>> {
        let pool = pool(workers).unwrap();
        let stats: Vec<ShardStats> = pool.install(|| {
            (0..3u32)
                .into_par_iter()
                .map(|k| compute_shard(&p, dir, &run, k, 4, 12).unwrap().0)
                .collect()
        });
        write_manifest(&p, dir, 12, 4, stats).unwrap();
        (0..3u32)
            .map(|k| fs::read(dir.join(shards::shard_name(k))).unwrap())
            .collect()
    };
    let (a, b) = (tmp("w1"), tmp("w3"));
    let one = shard_bytes(&a, 1);
    let three = shard_bytes(&b, 3);
    assert_eq!(one, three);
    assert_eq!(
        fs::read(a.join("manifest.json")).unwrap(),
        fs::read(b.join("manifest.json")).unwrap()
    );
    // The run verifies, its manifest holds source, strata and the weights, and its rows pass the checks again.
    let m = shard::verify(&a).unwrap();
    assert!(m.kept >= 8, "{}", m.kept);
    assert_eq!(m.sources.values().sum::<u64>(), m.kept);
    assert_eq!(m.strata.values().sum::<u64>(), m.kept);
    assert_eq!(m.sampler["weights"]["sources"]["v2"], 60);
    assert_eq!(m.sampler["weights"]["bass_percent"], 40);
    assert_eq!(m.sampler["strata"].as_array().unwrap().len(), 6);
    assert_eq!(weights_of(&m).unwrap(), Weights::default());
    let (checked, _, _) = check_rows(&p, &m, &a).unwrap();
    assert_eq!(checked, m.kept);
    // A rerun resumes every shard (the same bytes, nothing recomputed).
    let (_, _, again) = compute_shard(&p, &a, &run, 1, 4, 12).unwrap();
    assert!(again);
    // A shard checked against lists that name one of its samples' seeds, or under another run seed, fails.
    let (_, rows) = shard::decode(&fs::read(a.join(shards::shard_name(0))).unwrap()).unwrap();
    let q = bare(
        lists(&format!("seed-range {0}..{0}\n", rows.seed[0])),
        STREAM_TRAIN,
        5,
    );
    assert!(check_rows(&q, &m, &a).unwrap_err().contains("exclusion"));
    let mut moved = m.clone();
    moved.run_seed = 6;
    assert!(
        check_rows(&p, &moved, &a)
            .unwrap_err()
            .contains("not what its key draws")
    );
    for d in [a, b] {
        fs::remove_dir_all(d).unwrap();
    }
}

#[test]
fn a_listed_generator_draw_never_gets_past_the_screen() {
    let open = bare(lists(""), STREAM_TRAIN, 3);
    let (index, d) = (0..200)
        .find_map(|i| {
            let d = open.sampler.draw(STREAM_TRAIN, 3, i).ok()?;
            (d.generator.is_some() && open.screen(&d).is_ok()).then_some((i, d))
        })
        .unwrap();
    let g = d.generator.as_ref().unwrap();
    for (entry, code) in [
        (
            format!("seed-range {0}..{0}\n", g.spec.seed),
            "excluded_seed",
        ),
        (
            format!("code {}\n", g.code.clone().unwrap()),
            "excluded_code",
        ),
        (
            format!("fingerprint {}\n", g.fingerprint),
            "excluded_fingerprint",
        ),
    ] {
        let p = bare(lists(&entry), STREAM_TRAIN, 3);
        let o = p.sample(index);
        assert_eq!(o.result.unwrap_err().code, code, "{entry}");
    }
    // Rule 3: the draw's own generator target as a listed one.
    let p = bare(
        lists(&format!("code {}\n", g.code.clone().unwrap())),
        STREAM_TRAIN,
        3,
    );
    assert!(p.screen(&d).is_err());
}

#[test]
fn a_near_duplicate_of_a_reference_never_gets_past_the_pipeline() {
    let p = bare(lists(""), STREAM_TRAIN, 9);
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..60 {
        let Ok(s) = p.sample(i).result else { continue };
        if !seen.insert(s.source) {
            continue;
        }
        let mut q = bare(lists(""), STREAM_TRAIN, 9);
        q.refs
            .near
            .add("a target", &s.labelled.label, &s.labelled.mask);
        assert_eq!(
            q.sample(i).result.unwrap_err().code,
            "near_target",
            "{}",
            s.source.name()
        );
        if seen.len() == 3 {
            break;
        }
    }
    assert_eq!(seen.len(), 3, "{seen:?}");
}

#[test]
fn near_pairs_are_the_near_tests_pairs_in_order() {
    // `ds2 near` (the S2b evaluation sets' rule 5): a row equal to an earlier one is a pair at 0 steps, a sample of
    // another index is not, and a row of another width is refused.
    let p = bare(lists(""), STREAM_TRAIN, 9);
    let kept: Vec<Sample> = (0..40)
        .filter_map(|i| p.sample(i).result.ok())
        .take(3)
        .collect();
    assert_eq!(kept.len(), 3);
    let row = |id: &str, s: &Sample| {
        (
            id.to_owned(),
            s.labelled.label.clone(),
            s.labelled.mask.clone(),
        )
    };
    let rows = vec![
        row("a", &kept[0]),
        row("b", &kept[1]),
        row("a-again", &kept[0]),
        row("c", &kept[2]),
        row("a-third", &kept[0]),
    ];
    let pairs = near_pairs(&rows).unwrap();
    let twins: Vec<(&str, &str)> = pairs
        .iter()
        .filter(|(a, _, _)| a.starts_with("a-"))
        .map(|(a, b, _)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        twins,
        [("a-again", "a"), ("a-third", "a"), ("a-third", "a-again")]
    );
    assert!(
        pairs
            .iter()
            .filter(|(a, _, _)| a.starts_with("a-"))
            .all(|(_, _, d)| *d == 0.0)
    );
    // Every pair is one the pipeline's own near test finds.
    for (a, b, d) in &pairs {
        let (ra, rb) = (
            rows.iter().find(|r| &r.0 == a).unwrap(),
            rows.iter().find(|r| &r.0 == b).unwrap(),
        );
        let layout = p.sampler.layout();
        let mut one = NearIndex::with_scale(layout, NEAR_RADIUS, jnd::build(layout).0);
        one.add("x", &rb.1, &rb.2);
        assert_eq!(one.near(&ra.1, &ra.2), Some(("x", *d)));
    }
    let short = vec![("short".to_owned(), vec![0.0; 3], vec![0.0; 3])];
    assert!(near_pairs(&short).unwrap_err().contains("layout 2"));
}

#[test]
fn a_train_run_holds_out_a_dev_runs_labels() {
    // The mechanism: a candidate whose label a held-out run has is skipped.
    let p = bare(lists(""), STREAM_TRAIN, 9);
    let (i, s) = (0..40)
        .find_map(|i| p.sample(i).result.ok().map(|s| (i, s)))
        .unwrap();
    let mut q = bare(lists(""), STREAM_TRAIN, 9);
    let layout = q.sampler.layout();
    let mut near = NearIndex::with_scale(layout, NEAR_RADIUS, jnd::build(layout).0);
    near.add("s2/dev:0", &s.labelled.label, &s.labelled.mask);
    q.holdout = Some(Holdout {
        near,
        runs: Vec::new(),
    });
    let skip = q.sample(i).result.unwrap_err();
    assert_eq!(skip.code, "near_holdout", "{}", skip.detail);
    // The command's loader: a dev run held out of a train run is in the manifest and the run key.
    let dev = tmp("holdout-dev");
    let d = bare(lists(""), STREAM_DEV, 5);
    let run = run_key(&d, 4);
    let stats: Vec<ShardStats> = (0..2u32)
        .map(|k| compute_shard(&d, &dev, &run, k, 4, 8).unwrap().0)
        .collect();
    write_manifest(&d, &dev, 8, 4, stats).unwrap();
    let m = shard::verify(&dev).unwrap();
    let mut t = bare(lists(""), STREAM_TRAIN, 5);
    let before = run_key(&t, 4);
    assert_eq!(describe(&t)["sampler"]["holdout"], json!([]));
    t.holdout = holdout(&t, std::slice::from_ref(&dev)).unwrap();
    let h = t.holdout.as_ref().unwrap();
    assert_eq!(h.near.len() as u64, m.kept);
    assert_eq!(
        h.runs,
        vec![HeldRun {
            stream: STREAM_DEV.to_owned(),
            run_seed: 5,
            kept: m.kept,
            manifest_sha256: shards::sha256_hex(&fs::read(dev.join("manifest.json")).unwrap()),
        }]
    );
    assert_eq!(describe(&t)["sampler"]["holdout"][0]["stream"], STREAM_DEV);
    assert_ne!(run_key(&t, 4), before);
    // A run of the same stream is refused (that is dedup, not a hold-out), and so is a directory without a run.
    assert!(
        holdout(&d, std::slice::from_ref(&dev))
            .unwrap_err()
            .contains("another stream")
    );
    assert!(holdout(&t, &[dev.join("nothing")]).is_err());
    fs::remove_dir_all(dev).unwrap();
}

#[test]
fn the_audibility_flag_drops_the_loss_of_an_inaudible_switch_only() {
    let p = bare(lists(""), STREAM_TRAIN, 13);
    let l = p.sampler.layout();
    let (d, s) = (0..80)
        .find_map(|i| {
            let o = p.sample(i);
            let s = o.result.ok()?;
            (s.source == Source::V2).then(|| (o.draw.unwrap(), s))
        })
        .unwrap();
    let offset = |id: &str| {
        l.enables()
            .iter()
            .find(|e| e.id.as_str() == id)
            .unwrap()
            .offset
    };
    let mut quiet = d.clone();
    let mut loud = d.clone();
    // A comb at mix 0 (the mask hides its parameters; switching it off changes nothing) and a hard clipper at 36 dB.
    for (patch, id, settings) in [
        (&mut quiet, "comb1", vec![("comb1.mix", 0.0)]),
        (
            &mut loud,
            "dist1",
            vec![
                ("dist1.mode", 1.0),
                ("dist1.drive", 36.0),
                ("dist1.mix", 100.0),
            ],
        ),
    ] {
        apply(
            &mut patch.patch,
            Op::SetEnabled {
                id: ModuleId::new(id).unwrap(),
                enabled: true,
            },
        )
        .unwrap();
        for (a, v) in settings {
            apply(
                &mut patch.patch,
                Op::SetParam {
                    addr: a.parse().unwrap(),
                    value: v,
                },
            )
            .unwrap();
        }
    }
    let (q, _) = p.sample_of(&quiet);
    let q = q.unwrap();
    let comb = q
        .heard
        .iter()
        .find(|h| l.enables()[h.enable].id.as_str() == "comb1")
        .unwrap();
    assert!(comb.inaudible(), "{comb:?}");
    assert_eq!(
        q.labelled.label[offset("comb1")],
        1.0,
        "the label still says on"
    );
    assert_eq!(q.labelled.mask[offset("comb1")], 0.0, "and carries no loss");
    // M1: nor does any row the comb owns (its parameters, the cells into it, the classes of its semi).
    let comb_rows = owned_rows(l, &ModuleId::new("comb1").unwrap());
    assert!(comb_rows.len() > 16, "{comb_rows:?}");
    for i in &comb_rows {
        assert_eq!(q.labelled.mask[*i], 0.0, "row {i}");
    }
    let (h, _) = p.sample_of(&loud);
    let h = h.unwrap();
    let dist = h
        .heard
        .iter()
        .find(|x| l.enables()[x.enable].id.as_str() == "dist1")
        .unwrap();
    assert!(!dist.inaudible(), "{dist:?}");
    assert_eq!(h.labelled.mask[offset("dist1")], 1.0);
    // The old switches keep ds1's rule: always a loss.
    for e in l.enables().iter().filter(|e| e.offset < l.prefix()) {
        assert_eq!(s.labelled.mask[e.offset], 1.0, "{}", e.id);
    }
}

#[test]
fn the_manifest_carries_lays_block_the_loss_scale_and_the_strata() {
    let p = bare(lists(""), STREAM_TRAIN, 1);
    let d = describe(&p);
    let pinned: Value = serde_json::from_str(include_str!(
        "../../../../crates/enth-solver/src/propose/layout-v2.json"
    ))
    .unwrap();
    assert_eq!(d["layout"], pinned);
    assert_eq!(d["jnd"]["scale"].as_array().unwrap().len(), 346);
    assert_eq!(d["jnd"]["table"].as_array().unwrap().len(), 33 + 59);
    assert_eq!(d["jnd"]["steps"].as_array().unwrap().len(), 33 + 59);
    let strata = d["sampler"]["strata"].as_array().unwrap();
    let total: f64 = strata
        .iter()
        .map(|s| s["share_percent"].as_f64().unwrap())
        .sum();
    assert!((total - 100.0).abs() < 1e-9);
    assert_eq!(d["sampler"]["mseg_length_cap_ms"], 2000.0);
    assert_eq!(d["sampler"]["anchors"].as_array().unwrap().len(), 15);
    assert_eq!(d["exclusions"]["files"].as_object().unwrap().len(), 4);
    assert_eq!(d["arrays"].as_array().unwrap().len(), 10);
}

/// The F3m judge's M1: an inaudible `wt1` loses the loss of every row it owns, and so do the silent operator that
/// feeds only it (`osc2` at level 0) and an LFO routed only into it; the rest of the label keeps its loss.
#[test]
fn an_inaudible_module_loses_every_row_it_owns_and_what_only_it_reveals() {
    let p = bare(lists(""), STREAM_TRAIN, 13);
    let l = p.sampler.layout();
    let d0 = (0..80)
        .find_map(|i| {
            let o = p.sample(i);
            let s = o.result.ok()?;
            (s.source == Source::V2 && s.labelled.cue.key == o.draw.as_ref()?.notes[0].key)
                .then(|| o.draw.unwrap())
        })
        .unwrap();
    let set = |patch: &mut Patch, a: &str, v: f32| {
        apply(
            patch,
            Op::SetParam {
                addr: a.parse().unwrap(),
                value: v,
            },
        )
        .unwrap();
    };
    let on = |patch: &mut Patch, id: &str| {
        apply(
            patch,
            Op::SetEnabled {
                id: ModuleId::new(id).unwrap(),
                enabled: true,
            },
        )
        .unwrap();
    };
    let route = |patch: &mut Patch, src: &str, dst: &str, depth: f32| {
        let index = patch.routes.len();
        apply(
            patch,
            Op::InsertRoute {
                index,
                route: enth_patch::Route {
                    src: enth_patch::ModSource::Module(ModuleId::new(src).unwrap()),
                    dst: dst.parse().unwrap(),
                    depth,
                },
            },
        )
        .unwrap();
    };
    // A saw through the filter, and a wavetable 50 dB under it: an FM carrier fed by a silent osc2, its position
    // swept by lfo1, which drives nothing else.
    let mut d = d0.clone();
    let mut patch = l.template().clone();
    set(&mut patch, "osc1.wave", 2.0);
    on(&mut patch, "wt1");
    set(&mut patch, "wt1.level", 0.3);
    set(&mut patch, "wt1.pm_index", 0.5);
    on(&mut patch, "osc2");
    set(&mut patch, "osc2.level", 0.0);
    set(&mut patch, "osc2.semi", 12.0);
    set(&mut patch, "osc2.wave", 0.0);
    route(&mut patch, "osc2", "wt1.pm", 100.0);
    set(&mut patch, "lfo1.rate", 3.0);
    route(&mut patch, "lfo1", "wt1.position", 40.0);
    d.patch = patch;
    let (r, _) = p.sample_of(&d);
    let s = r.unwrap();
    let wt = s
        .heard
        .iter()
        .find(|h| l.enables()[h.enable].id.as_str() == "wt1")
        .unwrap();
    assert!(wt.inaudible(), "{wt:?}");
    assert!(
        wt.model.is_some(),
        "the model-input measure was read: {wt:?}"
    );
    let mask = &s.labelled.mask;
    for id in ["wt1", "osc2", "lfo1"] {
        let rows = owned_rows(l, &ModuleId::new(id).unwrap());
        for i in rows.iter().filter(|i| **i >= l.prefix() || id != "lfo1") {
            assert_eq!(mask[*i], 0.0, "{id}: row {i} ({})", l.entry_names()[*i]);
        }
    }
    let name = |n: &str| l.entry_names().iter().position(|x| x == n).unwrap();
    for n in [
        "lfo1.rate",
        "lfo1.shape=sine",
        "lfo1.phase=0",
        "osc2.enabled",
        "osc2.level",
    ] {
        assert_eq!(mask[name(n)], 0.0, "{n}");
    }
    // What the sound does depend on keeps its loss: osc1, the filter, the other switches.
    for n in [
        "osc1.semi",
        "osc1.wave=saw",
        "filter1.cutoff",
        "comb1.enabled",
        "noise1.enabled",
    ] {
        assert_eq!(mask[name(n)], 1.0, "{n}");
    }
    // The values are the label's own: the label still says wt1 and osc2 are on.
    assert_eq!(s.labelled.label[name("wt1.enabled")], 1.0);
    assert_eq!(s.labelled.label[name("osc2.enabled")], 1.0);
    // An audible wt1 (the same patch at full level) keeps all of it.
    let mut loud = d.clone();
    set(&mut loud.patch, "wt1.level", 80.0);
    let (r, _) = p.sample_of(&loud);
    let s = r.unwrap();
    for n in [
        "wt1.enabled",
        "wt1.position",
        "osc2.semi",
        "lfo1.rate",
        "route lfo1->wt1.position present",
    ] {
        assert_eq!(s.labelled.mask[name(n)], 1.0, "{n}");
    }
}

/// The F3m judge's M2: on `ds2` samples, each semi's interval class is its re-keyed scalar's, under its mask.
#[test]
fn a_ds2_samples_semi_classes_are_its_rekeyed_scalars() {
    let p = bare(lists(""), STREAM_TRAIN, 21);
    let l = p.sampler.layout();
    let (mut seen, mut rekeyed, mut osc1) = (0, 0, [0u32; 2]);
    for i in 0..40 {
        let o = p.sample(i);
        let (Some(d), Ok(s)) = (o.draw, o.result) else {
            continue;
        };
        let (label, mask) = (&s.labelled.label, &s.labelled.mask);
        for g in l.bins() {
            let v = g.twin.spec.from_norm(label[g.twin.offset]);
            let group = &label[g.offset..g.offset + g.len()];
            let class = group.iter().position(|x| *x == 1.0).unwrap();
            let exact = g.values.iter().position(|c| (c - v).abs() < 1e-3);
            assert_eq!(
                class,
                exact.unwrap_or(15),
                "sample {i}: {} {v}",
                g.twin.addr
            );
            assert!(
                mask[g.offset..g.offset + g.len()]
                    .iter()
                    .all(|m| *m == mask[g.twin.offset]),
                "sample {i}: {}",
                g.twin.addr
            );
            if g.twin.addr.to_string() == "osc1.semi" && mask[g.twin.offset] == 1.0 {
                osc1[usize::from(exact.is_some())] += 1;
            }
        }
        // The re-key: the label's osc1.semi is the patch's plus (played key - told key).
        let semi = l
            .continuous()
            .iter()
            .find(|e| e.addr.to_string() == "osc1.semi")
            .unwrap();
        let shift = f32::from(d.notes[0].key) - f32::from(s.labelled.cue.key);
        let drawn = s.canonical.value(&semi.addr).unwrap();
        if mask[semi.offset] == 1.0 {
            assert!(
                (semi.spec.from_norm(label[semi.offset]) - (drawn + shift)).abs() < 1e-3,
                "sample {i}"
            );
            rekeyed += u32::from(shift != 0.0);
        }
        seen += 1;
    }
    assert!(
        seen > 30 && osc1[1] > 20,
        "{seen} samples, osc1.semi other / class {osc1:?}, {rekeyed} re-keyed"
    );
}
