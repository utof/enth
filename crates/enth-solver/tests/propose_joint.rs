//! Lane JNT (S2b): the joint decode in `Model::propose_with` and `CreateCfg::joint` (docs/s2b-heads.md, "The decode
//! lane JNT builds"; docs/r3.md, "The joint decode (lane JNT, S2b)"). A hand-built model file (ONX's `ModelBuilder`)
//! whose eight hypotheses make three discrete choices among them: off is today's `propose` bit for bit; on, the kept
//! starts are today's but the replaced repeats, and the new starts are decoded choices no hypothesis chose, distinct,
//! in descending probability, after them; a job records the setting and replays from its starts.

#[path = "../examples/support/pool.rs"]
mod pool;

mod create_support;
mod propose_support;

use std::collections::BTreeSet;

use create_support::{init, target_patch, templates};
use enth_analysis::intake::Intake;
use enth_render::{DEFAULT_SEED, Note, Performance, RenderSpec, render};
use enth_solver::create::record::RecordContext;
use enth_solver::create::{
    CreateCfg, CreateJob, CreateRecord, CreateResult, Inputs, JointCfg, Model, Portfolio,
    Provenance, Start, Target, run,
};
use enth_solver::propose::decode::{Hearing, OutputLayout};
use enth_solver::propose::features::Cue;
use enth_solver::propose::joint::{Choice, Table};
use enth_solver::propose::pack::{ModelBuilder, OpCode, Val};
use propose_support::values;

const SR: u32 = 22_050;
const KM: u32 = 8;
const W: u32 = 102;

/// Hypothesis `k`'s discrete pattern: A for 0, 2, 4, 6; B for 1, 5; C for 3, 7 (five repeats).
fn pattern(k: usize) -> usize {
    match k {
        1 | 5 => 1,
        3 | 7 => 2,
        _ => 0,
    }
}

/// Bias rows: the pattern's discrete logits at ±1 (uncertain enough to leave other joint choices probable), and
/// continuous values that differ per hypothesis.
fn bias_rows(layout: &OutputLayout) -> Vec<f32> {
    let mut out = vec![0.0f32; (KM * W) as usize];
    for k in 0..KM as usize {
        let p = pattern(k);
        let row = &mut out[k * W as usize..(k + 1) * W as usize];
        for (i, e) in layout.continuous().iter().enumerate() {
            row[e.offset] = 0.25 + 0.5 * ((0.37 * k as f32 + 0.61 * i as f32).fract());
        }
        for (g, e) in layout.categorical().iter().enumerate() {
            let n = e.len();
            for item in 0..n {
                row[e.offset + item] = if item == (p + g) % n { 1.0 } else { -1.0 };
            }
        }
        for e in layout.enables() {
            let on = match e.id.as_str() {
                "osc2" => p == 0,
                "noise1" => p == 1,
                _ => false,
            };
            row[e.offset] = if on { 1.0 } else { -1.5 };
        }
        for (c, cell) in layout.routes().iter().enumerate() {
            row[cell.presence] = if c == 4 + 3 * p { 1.0 } else { -1.5 };
            row[cell.depth] = 0.8;
        }
    }
    out
}

/// A K = 8 model: the bias rows plus a small clip-dependent term, and confidences that interleave the patterns.
fn fixture() -> Vec<u8> {
    let layout = OutputLayout::v1();
    let mut b = ModelBuilder::new("jnt-fixture", KM as u16);
    let g = b.node(OpCode::GlobalAvgPool, &[Val::MEL], &[]);
    let g = b.node(OpCode::Reshape, &[g], &[3]);
    let x = b.node(OpCode::Concat, &[g, Val::CONTEXT], &[0]);
    let w = b.tensor_f16(
        "hyp.w",
        &[KM * W, 8],
        &values(41, (KM * W * 8) as usize, 1.0 / 512.0),
    );
    let bias = b.tensor("hyp.b", &[KM * W], &bias_rows(&layout));
    let h = b.node(OpCode::Linear, &[x, w, bias], &[]);
    let h = b.node(OpCode::Reshape, &[h], &[KM as i32, W as i32]);
    let wc = b.tensor("conf.w", &[KM, 8], &values(42, (KM * 8) as usize, 0.01));
    let bc = b.tensor("conf.b", &[KM], &[2.0, 1.9, 1.5, 1.4, 1.0, 0.9, 0.5, 0.4]);
    let c = b.node(OpCode::Linear, &[x, wc, bc], &[]);
    b.output("hypotheses", h, &[KM, W]);
    b.output("confidence", c, &[KM]);
    b.build()
}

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

fn hypothesis(s: &Start) -> (usize, Option<f64>) {
    match &s.provenance {
        Provenance::Model {
            hypothesis,
            confidence,
            ..
        } => (*hypothesis, *confidence),
        other => panic!("not a model start: {other:?}"),
    }
}

#[test]
fn off_is_todays_propose_bit_for_bit() {
    let model = Model::parse(&fixture()).unwrap();
    let intake = intake();
    let target = Target::from_intake(&intake, DEFAULT_SEED);
    let today = model.propose(&intake, &target);
    let off = model.propose_with(&intake, &target, JointCfg::OFF);
    assert_eq!(today, off);
    assert!(off.joint().is_none());
    assert_eq!(CreateCfg::default().joint, JointCfg::OFF, "off by default");
    assert_eq!(CreateCfg::flash().joint, JointCfg::OFF);
    assert_eq!(CreateCfg::quality().joint, JointCfg::OFF);
}

#[test]
fn the_kept_starts_are_todays_and_the_new_ones_are_choices_no_hypothesis_chose() {
    let model = Model::parse(&fixture()).unwrap();
    let intake = intake();
    let target = Target::from_intake(&intake, DEFAULT_SEED);
    let today = model.propose(&intake, &target);
    assert_eq!(today.starts.len(), 8);
    let layout = OutputLayout::v1();
    let table = Table::of(&layout);
    let sig = |s: &Start| -> Choice { table.key(&table.read(&s.patch)) };
    let own: BTreeSet<Choice> = today.starts.iter().map(sig).collect();
    assert_eq!(own.len(), 3, "three decoded choices among eight hypotheses");
    for (replace, extra) in [(2, 0), (4, 0), (2, 4), (9, 0)] {
        let cfg = JointCfg { replace, extra };
        let mp = model.propose_with(&intake, &target, cfg);
        let report = mp.joint().unwrap();
        assert_eq!(report.cfg, cfg);
        assert_eq!(report.replaced.len(), replace.min(5));
        assert!(!report.capped && report.undecodable == 0);
        // The kept starts: today's, in today's order, without the replaced hypotheses.
        let kept: Vec<&Start> = today
            .starts
            .iter()
            .filter(|s| !report.replaced.contains(&hypothesis(s).0))
            .collect();
        assert_eq!(mp.starts.len(), kept.len() + report.added.len());
        for (a, b) in mp.starts.iter().zip(&kept) {
            assert_eq!(a, *b);
        }
        // The replaced ones are the lowest-ranked repeats.
        let ranks: Vec<usize> = today.starts.iter().map(|s| hypothesis(s).0).collect();
        for h in &report.replaced {
            let i = ranks.iter().position(|x| x == h).unwrap();
            assert!(
                today.starts[..i]
                    .iter()
                    .any(|s| sig(s) == sig(&today.starts[i]))
            );
        }
        // The new starts: as many as wanted, no hypothesis's choice, distinct, in descending probability, each on
        // the row of the hypothesis the report names, with no confidence of their own.
        let new = &mp.starts[kept.len()..];
        assert_eq!(new.len(), report.replaced.len() + extra);
        let sigs: BTreeSet<Choice> = new.iter().map(sig).collect();
        assert_eq!(sigs.len(), new.len());
        assert!(sigs.is_disjoint(&own));
        for (s, (h, _)) in new.iter().zip(&report.added) {
            assert_eq!(hypothesis(s), (*h, None));
        }
        assert!(report.added.windows(2).all(|w| w[0].1 >= w[1].1));
        assert!(
            mp.notes
                .iter()
                .any(|n| n.contains(&format!("joint decode {}", cfg.id())))
        );
        // The same bits on every run.
        assert_eq!(model.propose_with(&intake, &target, cfg), mp);
    }
}

#[test]
fn a_new_start_decodes_under_the_jobs_hearing() {
    let model = Model::parse(&fixture()).unwrap();
    let intake = intake();
    let target = Target::from_intake(&intake, DEFAULT_SEED);
    let mp = model.propose_with(
        &intake,
        &target,
        JointCfg {
            replace: 2,
            extra: 0,
        },
    );
    let layout = OutputLayout::v1();
    let table = Table::of(&layout);
    let hearing = Hearing::job(&Cue::from_intake(&intake), &target.perf).unwrap();
    // One note at one velocity: the voice mode and the velocity row are closed, so no start differs only there.
    let hidden = table.hidden(&layout, &hearing);
    assert!(hidden[table.index("voice.mode").unwrap()]);
    assert!(hidden[table.index("velocity->filter1.cutoff").unwrap()]);
    for s in &mp.starts {
        assert_eq!(
            s.patch
                .routes
                .iter()
                .filter(|r| r.src.to_string() == "velocity")
                .count(),
            0
        );
    }
}

fn job(
    target: &Target,
    proposals: &[Start],
    cfg: &CreateCfg,
) -> (CreateJob, enth_solver::create::Analysis) {
    let analysis = target.analyse().unwrap();
    let (init, templates) = (init(), templates());
    let inputs = Inputs {
        init: &init,
        templates: &templates,
        bank: None,
        proposals,
    };
    let portfolio = Portfolio::build(target, &analysis, &inputs, cfg);
    (
        CreateJob::new(target, &analysis, portfolio, cfg).unwrap(),
        analysis,
    )
}

#[test]
fn a_job_records_the_joint_decode_and_replays_from_its_starts() {
    let model = Model::parse(&fixture()).unwrap();
    let intake = intake();
    let target = Target::from_intake(&intake, DEFAULT_SEED);
    let names: Vec<String> = templates().iter().map(|t| t.name.clone()).collect();
    for joint in [
        JointCfg::OFF,
        JointCfg {
            replace: 2,
            extra: 2,
        },
    ] {
        let cfg = CreateCfg {
            budget: 120,
            first_rung: 20,
            seed: 3,
            joint,
            ..CreateCfg::default()
        };
        let mp = model.propose_with(&intake, &target, cfg.joint);
        let (mut j, analysis) = job(&target, &mp.starts, &cfg);
        let metric = target.metric_target();
        run(&mut j, &mut pool::Pool::new(&metric, 4), &mut |_| true).unwrap();
        let result = j.result();
        let model_starts = result
            .starts
            .iter()
            .filter(|s| s.provenance.kind() == "model")
            .count();
        assert_eq!(model_starts, 8 + joint.extra, "every proposal is a start");
        let record = CreateRecord::new(
            &result,
            &RecordContext {
                target: &target,
                analysis: &analysis,
                intake: Some(&intake.report),
                objective: "logmel-l1/1",
                bank: None,
                templates: &names,
            },
        );
        assert_eq!(
            record.settings.joint,
            (!joint.is_off()).then(|| joint.id()),
            "written only when on"
        );
        assert_eq!(record.cfg().joint, joint);
        // The recorded starts replay the run with no model and no inference.
        let mut again = CreateJob::new(
            &target,
            &analysis,
            record.starts().unwrap(),
            &record.replay_cfg(),
        )
        .unwrap();
        run(&mut again, &mut pool::Pool::new(&metric, 2), &mut |_| true).unwrap();
        let (replay, result) = (unstamped(again.result()), unstamped(result));
        assert_eq!(replay.starts, result.starts);
        assert_eq!(replay.candidates, result.candidates);
    }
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
