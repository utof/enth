//! Lane RCH (S2b, part 1): search reach on the axes (`enth_solver::create::reach`). Each step, and all three
//! together, keeps the determinism contract: the same result for 1 and 8 workers, and a run capped at any budget is
//! an exact prefix of a longer one. With every step off a job is today's (the record carries no `reach`).

#[path = "../examples/support/pool.rs"]
mod pool;

mod create_support;

use create_support::{SR, init, proxy, target, templates};
use enth_analysis::descriptors::Want;
use enth_analysis::features::{FeatureCfg, FeatureExtractor};
use enth_analysis::{Describer, Descriptors};
use enth_challenge::random;
use enth_challenge::spec::PRESETS;
use enth_patch::Patch;
use enth_render::{Performance, RenderSpec, render};
use enth_solver::create::record::RecordContext;
use enth_solver::create::s2a::s2a_templates;
use enth_solver::create::{
    CreateCfg, CreateJob, CreateRecord, CreateResult, CreateStop, Inputs, Portfolio, Reach, Target,
    Template, create, run,
};
use enth_solver::nearest::{
    BANK_FORMAT, Bank, BankEntry, BankHeader, EMBEDDING_VERSION, REF_NOTE, UNPITCHED, embed,
    reference_hz,
};
use enth_solver::search::MetricTarget;

/// Each step alone, then all three.
const STEPS: [(&str, Reach); 4] = [
    (
        "intervals",
        Reach {
            intervals: true,
            ..Reach::OFF
        },
    ),
    (
        "mixed",
        Reach {
            mixed: true,
            ..Reach::OFF
        },
    ),
    (
        "spread",
        Reach {
            spread: true,
            ..Reach::OFF
        },
    ),
    (
        "all",
        Reach {
            intervals: true,
            mixed: true,
            spread: true,
        },
    ),
];

/// Create's templates and two S2a ones, so the interval axes meet a stack (`reese`) and an FM operator (`fm_bass`).
fn every_template() -> Vec<Template> {
    let mut t = templates();
    t.extend(
        s2a_templates()
            .into_iter()
            .filter(|x| x.name == "reese" || x.name == "fm_bass"),
    );
    t
}

/// A small bank of generator-v1 patches (levels 2 and 5), as `create.rs` builds one, so the spread has neighbours.
fn small_bank() -> Bank {
    let perf = Performance::note(REF_NOTE, 0.8, 0.6, 1.0);
    let spec = RenderSpec::new(SR, 3);
    let cfg = FeatureCfg {
        sample_rate: f64::from(SR),
        ..FeatureCfg::default()
    };
    let mut fx = FeatureExtractor::new(cfg);
    let mut describer = Describer::new(f64::from(SR));
    let mut entries = Vec::new();
    for (i, preset) in [1usize, 4, 1, 4, 4, 2].into_iter().enumerate() {
        let rspec = PRESETS[preset].spec(1, 0x5450_0000 + i as u64);
        let g = random::target(&rspec).unwrap();
        let mid = render(&g.patch, &perf, &spec).unwrap().mid();
        let f = fx.extract(&mid);
        let desc: Option<Descriptors> = describer
            .describe_some(&mid, enth_solver::note_timing(&perf), Want::CORE)
            .ok();
        entries.push(BankEntry {
            seed: rspec.seed,
            difficulty: rspec.difficulty,
            musical: rspec.musical,
            pitch_cents: UNPITCHED,
            fingerprint_prefix: g.fingerprint.prefix().0,
            embedding: embed(
                &f,
                &cfg,
                0.0,
                reference_hz(desc.as_ref()),
                f64::from(SR) / 2.0,
            ),
        });
    }
    Bank::new(
        BankHeader {
            format: BANK_FORMAT,
            generator: 1,
            template: 0,
            embedding: EMBEDDING_VERSION,
            note: REF_NOTE,
            velocity: 0.8,
            hold_s: 0.6,
            duration_s: 1.0,
            sample_rate: SR,
            render_seed: 3,
            exclusions_sha256: [0; 32],
        },
        entries,
    )
}

fn cfg(budget: usize, reach: Reach) -> CreateCfg {
    CreateCfg {
        k: 6,
        budget,
        seed: 11,
        neighbours: 6,
        min_spread: 0.0,
        reach,
        ..CreateCfg::default()
    }
}

/// A job over every template and the bank, scored by the cheap proxy; every evaluated patch comes back, in order.
fn logged(t: &Target, bank: &Bank, cfg: &CreateCfg) -> (CreateResult, Vec<Patch>) {
    let init = init();
    let tpl = every_template();
    let inputs = Inputs {
        init: &init,
        templates: &tpl,
        bank: Some(bank),
        proposals: &[],
    };
    let a = t.analyse().unwrap();
    let mut job = CreateJob::new(t, &a, Portfolio::build(t, &a, &inputs, cfg), cfg).unwrap();
    let mut log = Vec::new();
    {
        let mut objective = |p: &Patch| {
            log.push(p.clone());
            proxy(p)
        };
        run(&mut job, &mut objective, &mut |_| true).unwrap();
    }
    (job.result(), log)
}

#[test]
fn every_step_keeps_a_capped_run_a_prefix_of_a_longer_one() {
    let t = target();
    let bank = small_bank();
    let (off, off_log) = logged(&t, &bank, &cfg(1_500, Reach::OFF));
    for (name, reach) in STEPS {
        let (long, long_log) = logged(&t, &bank, &cfg(1_500, reach));
        assert_eq!(long.stop, CreateStop::Budget, "{name}");
        assert_eq!(long.renders, long_log.len(), "{name}");
        assert_eq!(
            long.starts, off.starts,
            "{name}: the same starts and screening"
        );
        assert!(
            long_log != off_log,
            "{name}: the step changes what is searched"
        );
        for budget in [3, 13, 101, 342, 777] {
            let (short, log) = logged(&t, &bank, &cfg(budget, reach));
            assert!(short.renders <= budget, "{name}, budget {budget}");
            assert!(
                log[..] == long_log[..log.len()],
                "{name}, budget {budget}: the evaluated patches are the longer run's first ones"
            );
            let n = short.rounds.len();
            assert_eq!(short.rounds[..n - 1], long.rounds[..n - 1], "{name}");
        }
    }
}

#[test]
fn every_step_gives_the_same_result_for_1_and_8_workers() {
    let t = target();
    let bank = small_bank();
    let metric = MetricTarget::from_audio(&t.audio, &t.performance(), &t.render_spec());
    let init = init();
    let tpl = every_template();
    let inputs = Inputs {
        init: &init,
        templates: &tpl,
        bank: Some(&bank),
        proposals: &[],
    };
    for (name, reach) in STEPS {
        let c = CreateCfg {
            k: 4,
            ..cfg(240, reach)
        };
        let one = create(
            &t,
            &inputs,
            &mut pool::Pool::new(&metric, 1),
            &c,
            &mut |_| true,
        )
        .unwrap();
        let eight = create(
            &t,
            &inputs,
            &mut pool::Pool::new(&metric, 8),
            &c,
            &mut |_| true,
        )
        .unwrap();
        assert_eq!(one, eight, "{name}: the worker count changes nothing");
        assert!(one.renders <= c.budget, "{name}");
        let best = one.best().unwrap();
        assert!(
            best.distance <= best.proposal_distance.unwrap(),
            "{name}: search never loses its start"
        );
    }
}

#[test]
fn the_record_carries_the_steps_and_replays_them() {
    let t = target();
    let bank = small_bank();
    let names: Vec<String> = every_template().iter().map(|x| x.name.clone()).collect();
    let a = t.analyse().unwrap();
    for (name, reach) in [("off", Reach::OFF)].into_iter().chain(STEPS) {
        let c = cfg(300, reach);
        let (result, _) = logged(&t, &bank, &c);
        let rec = CreateRecord::new(
            &result,
            &RecordContext {
                target: &t,
                analysis: &a,
                intake: None,
                objective: "proxy/0",
                bank: Some(&bank),
                templates: &names,
            },
        );
        assert_eq!(rec.settings.reach.is_some(), !reach.is_off(), "{name}");
        assert_eq!(rec.cfg(), c, "{name}");
        // The replay from the record's starts and settings is the run.
        let mut again = CreateJob::new(&t, &a, rec.starts().unwrap(), &rec.replay_cfg()).unwrap();
        run(&mut again, &mut proxy, &mut |_| true).unwrap();
        let replay = again.result();
        assert_eq!(replay.renders, result.renders, "{name}");
        assert_eq!(replay.rounds, result.rounds, "{name}");
        let seen = |r: &CreateResult| {
            r.candidates
                .iter()
                .map(|c| (c.distance, c.state, c.renders, c.patch.generators.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(seen(&replay), seen(&result), "{name}");
    }
}
