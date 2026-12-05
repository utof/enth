//! Lane CRE (S2b): create reads layout 2 (docs/phase-s2b.md, the CRE row). A hand-built layout-2 model (ONX's
//! `ModelBuilder` on layout 2, no trained model) loads, its hypotheses decode onto template 1 and compete in a job; the
//! S2a bank (`ENTHBANK` format 2, built here from template-1 patches) joins the starts after the first bank's
//! neighbours and before the model's; the record names the layout, the decode, the mode and the S2a bank, and replays
//! without the model or either bank; a job without the S2a bank is the one before S2b, bit for bit.

#[path = "../examples/support/pool.rs"]
mod pool;

mod create_support;
mod propose_support;

use create_support::{init, set, target_patch, templates};
use enth_analysis::intake::Intake;
use enth_patch::{ModuleId, Op, Patch, apply};
use enth_render::{DEFAULT_SEED, Note, Performance, RenderSpec, render};
use enth_solver::create::record::{RecordContext, S2aBankRecord};
use enth_solver::create::schedule::DECODE_SCALAR;
use enth_solver::create::{
    CreateCfg, CreateJob, CreateMode, CreateRecord, CreateResult, Inputs, Model, Portfolio,
    Provenance, Start, Target, TargetPerf, run,
};
use enth_solver::nearest::UNPITCHED;
use enth_solver::nearest::v2::{self, Entry, HeldOut, Signature, Template as BankTemplate};
use enth_solver::propose::decode::OutputLayout;
use enth_solver::propose::pack::{ModelBuilder, OpCode, Val};
use propose_support::values;

/// A low rate keeps a debug build's renders cheap.
const SR: u32 = 22_050;
/// Kₘ of the fixture model.
const KM: u32 = 8;

/// A fractional part, for spreading the fixture's biases.
fn frac(x: f32) -> f32 {
    x - x.floor()
}

/// Per hypothesis, a layout-2 bias row that decodes to a plausible template-1 patch which changes with `k`:
/// continuous values within 0.2–0.8 of their range, one categorical item lifted per group, the S2a modules switched
/// on in some hypotheses (`wt1` in the odd ones, `dist1` in every third; the compressor, the reverb and the other
/// effects never, to keep renders cheap), one modulation route and, in hypothesis 1, the first audio route. The
/// reserved interval classes stay 0: the scalar decode does not read them.
fn bias_rows(layout: &OutputLayout) -> Vec<f32> {
    let w = layout.width();
    let mut out = vec![0.0f32; KM as usize * w];
    for k in 0..KM as usize {
        let row = &mut out[k * w..(k + 1) * w];
        for (i, e) in layout.continuous().iter().enumerate() {
            row[e.offset] = 0.2 + 0.6 * frac(0.37 * k as f32 + 0.61 * i as f32);
        }
        for (g, e) in layout.categorical().iter().enumerate() {
            let n = e.len();
            for item in 0..n {
                row[e.offset + item] = if item == (k + g) % n { 1.0 } else { -1.0 };
            }
        }
        for e in layout.enables() {
            let on = match e.id.as_str() {
                "osc2" => k % 2 == 0,
                "wt1" => k % 2 == 1,
                "dist1" => k % 3 == 0,
                _ => false,
            };
            row[e.offset] = if on { 1.0 } else { -1.0 };
        }
        let n = layout.routes().len();
        for (c, cell) in layout.routes().iter().enumerate() {
            row[cell.presence] = if c == (3 * k) % n { 1.0 } else { -1.0 };
            row[cell.depth] = 0.8;
        }
        for (a, cell) in layout.audio().iter().enumerate() {
            row[cell.cell.presence] = if k == 1 && a == 0 { 1.0 } else { -1.0 };
            row[cell.cell.depth] = 1.0;
        }
    }
    out
}

/// A K = 8 layout-2 model whose hypotheses and confidences depend on the clip (the mel's global average) and on the
/// context, as lane MS's layout-1 fixture does.
fn fixture(id: &str) -> Vec<u8> {
    let layout = OutputLayout::v2();
    let w = layout.width() as u32;
    let mut b = ModelBuilder::new(id, KM as u16);
    b.on_layout(&layout);
    let g = b.node(OpCode::GlobalAvgPool, &[Val::MEL], &[]); // [3, 1, 1]
    let g = b.node(OpCode::Reshape, &[g], &[3]);
    let x = b.node(OpCode::Concat, &[g, Val::CONTEXT], &[0]); // [8]
    let wt = b.tensor_f16(
        "hyp.w",
        &[KM * w, 8],
        &values(41, (KM * w * 8) as usize, 1.0 / 128.0),
    );
    let bias = b.tensor("hyp.b", &[KM * w], &bias_rows(&layout));
    let h = b.node(OpCode::Linear, &[x, wt, bias], &[]);
    let h = b.node(OpCode::Reshape, &[h], &[KM as i32, w as i32]);
    let wc = b.tensor("conf.w", &[KM, 8], &values(42, (KM * 8) as usize, 0.25));
    let bc = b.tensor("conf.b", &[KM], &values(43, KM as usize, 2.0));
    let c = b.node(OpCode::Linear, &[x, wc, bc], &[]);
    b.output("hypotheses", h, &[KM, w]);
    b.output("confidence", c, &[KM]);
    b.build()
}

/// The upload: the pluck-like sine of `create_support`, a note at 50 ms held 0.3 s, in a 1 s file.
fn intake() -> Intake {
    let perf = Performance {
        notes: vec![Note::new(57, 100.0 / 127.0, 0.05, 0.35)],
        duration_s: 1.0,
        ..Performance::default()
    };
    let audio = render(&target_patch(), &perf, &RenderSpec::new(SR, DEFAULT_SEED))
        .unwrap()
        .mid();
    Intake::new(&audio, 1, SR).unwrap()
}

fn enable(p: &mut Patch, id: &str) {
    apply(
        p,
        Op::SetEnabled {
            id: ModuleId::new(id).unwrap(),
            enabled: true,
        },
    )
    .unwrap();
}

/// Four template-1 patches near the upload: the pluck on template 1, and with `wt1`, `dist1` and `osc2` on.
fn bank_patches() -> Vec<Patch> {
    let base = || {
        let mut p = BankTemplate::v2().patch().clone();
        set(&mut p, "osc1.wave", 0.0);
        set(&mut p, "env1.attack", 4.0);
        set(&mut p, "env1.decay", 180.0);
        set(&mut p, "env1.sustain", 30.0);
        set(&mut p, "env1.release", 120.0);
        p
    };
    let mut wt = base();
    enable(&mut wt, "wt1");
    let mut dist = base();
    enable(&mut dist, "dist1");
    let mut two = base();
    enable(&mut two, "osc2");
    set(&mut two, "osc2.semi", 12.0);
    vec![base(), wt, dist, two]
}

/// An S2a bank of [`bank_patches`], each entry's embedding that of its own render under `target`'s performance (so
/// the distances are real), its signature what is on.
fn s2a_bank(target: &Target) -> v2::Bank {
    let template = BankTemplate::v2();
    let entries = bank_patches()
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let audio = render(p, &target.performance(), &target.render_spec())
                .unwrap()
                .mid();
            let own = Target {
                audio,
                ..target.clone()
            };
            Entry {
                index: 100 + i as u64,
                stratum: 1,
                note: target.perf.key,
                pitch_cents: UNPITCHED,
                signature: Signature::of(p),
                embedding: own.analyse().unwrap().embedding,
                delta: template.delta(p).unwrap(),
            }
        })
        .collect();
    let header = v2::Header {
        ds2: 1,
        template: 1,
        layout: 2,
        embedding: enth_solver::nearest::EMBEDDING_VERSION,
        velocity: 0.8,
        hold_s: 1.0,
        duration_s: 2.0,
        sample_rate: 48_000,
        render_seed: 7,
        stream: "s2/bank".to_owned(),
        run_seed: 1,
        weights: [60, 25, 15, 40],
        holdout: vec![HeldOut {
            stream: "s2/dev".to_owned(),
            run_seed: 1,
            count: 64,
        }],
        template_sha256: template.sha256(),
        layout_sha256: OutputLayout::v2().sha256(),
        exclusions_sha256: [3; 32],
    };
    v2::Bank::new(header, entries)
}

fn cfg() -> CreateCfg {
    CreateCfg {
        k: 12,
        budget: 360,
        seed: 7,
        first_rung: 20,
        min_spread: 0.0,
        ..CreateCfg::default()
    }
}

fn inputs<'a>(
    init: &'a Patch,
    templates: &'a [enth_solver::create::Template],
    proposals: &'a [Start],
) -> Inputs<'a> {
    Inputs {
        init,
        templates,
        bank: None,
        proposals,
    }
}

fn run_job(
    target: &Target,
    proposals: &[Start],
    s2a: Option<&v2::Bank>,
    cfg: &CreateCfg,
    workers: usize,
) -> CreateResult {
    let analysis = target.analyse().unwrap();
    let (init, templates) = (init(), templates());
    let portfolio = Portfolio::build_with(
        target,
        &analysis,
        &inputs(&init, &templates, proposals),
        s2a,
        cfg,
    );
    let mut job = CreateJob::new(target, &analysis, portfolio, cfg).unwrap();
    let metric = target.metric_target();
    run(
        &mut job,
        &mut pool::Pool::new(&metric, workers),
        &mut |_| true,
    )
    .unwrap();
    job.result()
}

#[test]
fn a_layout_2_model_loads_and_its_hypotheses_decode_onto_template_1() {
    let bytes = fixture("cre-l2-fixture");
    let model = Model::parse(&bytes).unwrap();
    assert_eq!(
        (model.layout().id(), model.layout().width(), model.decode()),
        (2, 346, DECODE_SCALAR)
    );
    let intake = intake();
    let target = Target::from_intake(&intake, DEFAULT_SEED);
    let mp = model.propose(&intake, &target);
    assert!(
        mp.dropped.is_empty() && mp.notes.is_empty(),
        "{:?}",
        mp.notes
    );
    assert_eq!(mp.starts.len(), KM as usize, "every hypothesis decodes");
    assert_eq!(mp.layout(), 2);
    let template = BankTemplate::v2();
    let on = |p: &Patch, id: &str| {
        p.find(&ModuleId::new(id).unwrap())
            .is_some_and(|(_, m)| m.enabled)
    };
    for s in &mp.starts {
        // Every start is a template-1 patch: the S2a modules are there, on or off.
        assert!(template.delta(&s.patch).is_ok(), "{:?}", s.provenance);
        assert_eq!(s.provenance.kind(), "model");
    }
    assert!(
        mp.starts.iter().any(|s| on(&s.patch, "wt1")),
        "an S2a structure is proposed"
    );
    assert!(mp.starts.iter().any(|s| !on(&s.patch, "wt1")));
    // The record names the layout and the decode; a layout-1 model's would not (as before S2b).
    let r = mp.record();
    assert_eq!(
        (r.id.as_str(), r.layout, r.decode.as_deref()),
        ("cre-l2-fixture", Some(2), Some(DECODE_SCALAR))
    );
    // The same bytes propose the same starts, bit for bit.
    assert_eq!(Model::parse(&bytes).unwrap().propose(&intake, &target), mp);
}

#[test]
fn the_layout_2_hypotheses_compete_in_a_job_for_any_worker_count() {
    let bytes = fixture("cre-l2-fixture");
    let intake = intake();
    let target = Target::from_intake(&intake, DEFAULT_SEED);
    let mp = Model::parse(&bytes).unwrap().propose(&intake, &target);
    // K 8 of 12 starts: the hypotheses compete with the heuristic and the templates for the places.
    let k8 = CreateCfg { k: 8, ..cfg() };
    let one = run_job(&target, &mp.starts, None, &k8, 1);
    let eight = run_job(&target, &mp.starts, None, &k8, 8);
    assert_eq!(one, eight, "the worker count changes nothing");
    let models: Vec<_> = one
        .starts
        .iter()
        .filter(|s| s.provenance.kind() == "model")
        .collect();
    assert_eq!(models.len(), mp.starts.len());
    assert!(
        models.iter().all(|s| s.screen_distance.is_some()),
        "every hypothesis is screened"
    );
    let branches = models.iter().filter(|s| s.branch.is_some()).count();
    // The model's share cap: half of the K places after screening (the four others take the rest).
    assert_eq!(branches, 4, "{branches} model branches");
    assert_eq!(one.candidates.len(), 8);
    assert!(
        one.candidates
            .iter()
            .any(|c| c.provenance.kind() == "model" && c.renders > 0),
        "a layout-2 hypothesis is searched"
    );
    assert!(one.renders <= cfg().budget);
}

#[test]
fn the_s2a_banks_neighbours_join_after_the_first_banks_and_before_the_model() {
    let bytes = fixture("cre-l2-fixture");
    let intake = intake();
    let target = Target::from_intake(&intake, DEFAULT_SEED);
    let analysis = target.analyse().unwrap();
    let mp = Model::parse(&bytes).unwrap().propose(&intake, &target);
    let bank = s2a_bank(&target);
    let (init, templates) = (init(), templates());
    let inputs = inputs(&init, &templates, &mp.starts);
    // Without the S2a bank, the portfolio is the one before S2b.
    assert_eq!(
        Portfolio::build_with(&target, &analysis, &inputs, None, &cfg()),
        Portfolio::build(&target, &analysis, &inputs, &cfg())
    );
    let with = Portfolio::build_with(&target, &analysis, &inputs, Some(&bank), &cfg());
    let kinds: Vec<&str> = with.starts.iter().map(|s| s.provenance.kind()).collect();
    let first_s2a = kinds.iter().position(|k| *k == "knn_s2a").unwrap();
    let first_model = kinds.iter().position(|k| *k == "model").unwrap();
    assert_eq!(
        first_s2a,
        1 + templates.len(),
        "after the templates: {kinds:?}"
    );
    assert!(
        kinds[first_s2a..first_model]
            .iter()
            .all(|k| *k == "knn_s2a"),
        "{kinds:?}"
    );
    assert!(kinds[first_model..].iter().all(|k| *k == "model"));
    let s2a: Vec<&Start> = with
        .starts
        .iter()
        .filter(|s| s.provenance.kind() == "knn_s2a")
        .collect();
    // The four entries are proposed (the base's twin of a template may be skipped as a duplicate), ranked nearest
    // first, each named by its `ds2` key and its structure.
    assert!((3..=4).contains(&s2a.len()), "{}", s2a.len());
    let mut last = f64::NEG_INFINITY;
    for (i, s) in s2a.iter().enumerate() {
        let Provenance::KnnS2a {
            rank,
            bank_index,
            key,
            structure,
            embedding_distance,
            ..
        } = &s.provenance
        else {
            unreachable!()
        };
        assert!(*rank >= i);
        assert_eq!(*key, 100 + *bank_index as u64);
        assert_eq!(
            *structure,
            bank.entries()[*bank_index].signature.to_string()
        );
        assert_eq!(s.patch, bank.patch(*bank_index).unwrap());
        assert!(*embedding_distance >= last);
        last = *embedding_distance;
    }
    assert!(s2a.iter().any(|s| matches!(
        &s.provenance,
        Provenance::KnnS2a { structure, .. } if structure.contains("wt1")
    )));
    // `s2a_neighbours` 0 proposes none.
    let none = Portfolio::build_with(
        &target,
        &analysis,
        &inputs,
        Some(&bank),
        &CreateCfg {
            s2a_neighbours: 0,
            ..cfg()
        },
    );
    assert_eq!(none, Portfolio::build(&target, &analysis, &inputs, &cfg()));
}

#[test]
fn the_record_names_the_layout_the_decode_the_mode_and_both_banks_and_replays() {
    let bytes = fixture("cre-l2-fixture");
    let intake = intake();
    let target = Target::from_intake(&intake, DEFAULT_SEED);
    let analysis = target.analyse().unwrap();
    let mp = Model::parse(&bytes).unwrap().propose(&intake, &target);
    let bank = s2a_bank(&target);
    let quality = CreateCfg {
        budget: 300,
        ..CreateCfg {
            mode: CreateMode::Quality,
            ..cfg()
        }
    };
    let result = run_job(&target, &mp.starts, Some(&bank), &quality, 8);
    assert!(
        result
            .candidates
            .iter()
            .any(|c| c.provenance.kind() == "knn_s2a")
            || result
                .starts
                .iter()
                .any(|s| s.provenance.kind() == "knn_s2a" && s.screen_distance.is_some()),
        "the S2a neighbours are screened"
    );
    let names: Vec<String> = templates().iter().map(|t| t.name.clone()).collect();
    let ctx = RecordContext {
        target: &target,
        analysis: &analysis,
        intake: Some(&intake.report),
        objective: "logmel-l1/1",
        bank: None,
        templates: &names,
    };
    let mut record = CreateRecord::new_with_s2a(&result, &ctx, Some(&bank));
    record.settings.model = Some(mp.record());
    let s = &record.settings;
    assert_eq!(s.mode.as_deref(), Some("quality"));
    assert_eq!(s.bank_s2a, Some(S2aBankRecord::new(&bank, 16)));
    assert_eq!(
        s.bank_s2a
            .as_ref()
            .map(|b| (b.entries, b.ds2, b.template, b.layout)),
        Some((4, 1, 1, 2))
    );
    let m = s.model.as_ref().unwrap();
    assert_eq!((m.layout, m.decode.as_deref()), (Some(2), Some("scalar")));
    // The settings read back as the job ran them, the mode and the S2a count included.
    assert_eq!(record.cfg(), result.cfg);
    // The recorded starts replay the run with neither the model nor the bank.
    let mut job = CreateJob::new(
        &target,
        &analysis,
        record.starts().unwrap(),
        &record.replay_cfg(),
    )
    .unwrap();
    let metric = target.metric_target();
    run(&mut job, &mut pool::Pool::new(&metric, 3), &mut |_| true).unwrap();
    let (replay, result) = (unstamped(job.result()), unstamped(result));
    assert_eq!(replay.starts, result.starts);
    // The patches, distances and renders come back the same (a rung or state at the budget's cut may read
    // differently: `CreateRecord::replay_cfg`).
    let found = |r: &CreateResult| -> Vec<(usize, Patch, u64)> {
        r.candidates
            .iter()
            .map(|c| (c.branch, c.patch.clone(), c.distance.to_bits()))
            .collect()
    };
    assert_eq!(found(&replay), found(&result));
    assert_eq!(replay.renders, result.renders);

    // Flash without the S2a bank and with a layout-1 model or none: no new field is written.
    let flash = run_job(&target, &[], None, &cfg(), 2);
    let record = CreateRecord::new_with_s2a(&flash, &ctx, None);
    assert_eq!(record, CreateRecord::new(&flash, &ctx));
    assert_eq!(
        (&record.settings.mode, &record.settings.bank_s2a),
        (&None, &None)
    );
    assert_eq!(record.cfg().mode, CreateMode::Flash);
}

/// The result with every patch's engine stamp cleared (a patch file records the engine that wrote it).
fn unstamped(mut r: CreateResult) -> CreateResult {
    for s in &mut r.starts {
        s.patch.engine.clear();
    }
    for c in &mut r.candidates {
        c.proposal.engine.clear();
        c.patch.engine.clear();
    }
    r
}

#[test]
fn the_perf_override_decodes_a_layout_2_row_under_the_job() {
    // A job played at another key than the intake inferred decodes the same hypotheses re-keyed (the layout's own
    // rule), never refusing a layout-2 model.
    let bytes = fixture("cre-l2-fixture");
    let intake = intake();
    let mut target = Target::from_intake(&intake, DEFAULT_SEED);
    target.perf = TargetPerf {
        key: target.perf.key + 3,
        ..target.perf
    };
    let mp = Model::parse(&bytes).unwrap().propose(&intake, &target);
    assert_eq!(mp.starts.len() + mp.dropped.len(), KM as usize);
    assert!(!mp.starts.is_empty());
}
