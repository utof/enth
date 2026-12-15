//! Lane SEL (S2b, toward F-obj): the checkpoint archive, the tie band, the held-out pick and the two modes keep
//! create's determinism contract (docs/r3.md, "Selection: the archive, the tie band and the two modes").
//!
//! - **Flash is today's `CreateCfg`,** and quality differs from it only in the cap, so a quality run's first renders
//!   are the flash run's.
//! - **A run capped at any mark archives and picks what a longer run archives and picks there.**
//! - **The tie band and the pick are passive:** with either on, a job evaluates the same patches in the same order.
//! - **The record** holds the archive, the held-out scores and the disagreement, and reads back; a record without
//!   them (an older one) still loads.

mod create_support;

use create_support::{cfg, init, inputs, proxy, target, templates};
use enth_analysis::heldout::Measure;
use enth_patch::Patch;
use enth_solver::create::pick::{self, PickCfg, PoolKind, Scores, Select};
use enth_solver::create::record::RecordContext;
use enth_solver::create::{
    CreateCfg, CreateJob, CreateMode, CreateRecord, CreateResult, CreateStop, JudgeTarget,
    Portfolio, QUALITY_BUDGET, Target, TieBand, run,
};

/// Run a job over the support's starts with `cfg`; every patch the objective evaluated, in order, comes back with
/// the result.
fn logged(t: &Target, cfg: &CreateCfg) -> (CreateResult, Vec<Patch>) {
    let init = init();
    let tpl = templates();
    let inputs = inputs(&init, &tpl);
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

/// A judge that needs no render: three of the proxy's axes, each as its own "measure", so it disagrees with the
/// objective (their sum) in a way the test controls. Pure per patch.
fn judge(p: &Patch) -> Scores {
    let v = |a: &str| f64::from(p.value(&a.parse().unwrap()).unwrap_or(0.0));
    [
        v("env1.decay"),
        (v("env1.attack") - 4.0).abs(),
        (v("env1.sustain") - 30.0).abs(),
        (v("env1.release") - 120.0).abs(),
    ]
}

/// Scores a batch from its last patch to its first, as one worker per candidate might finish.
struct Reversed;

impl pick::Judge for Reversed {
    fn scores(&mut self, c: &[Patch]) -> Vec<Scores> {
        let mut out: Vec<Scores> = c.iter().rev().map(judge).collect();
        out.reverse();
        out
    }
}

/// The support's settings with small archive marks, so a short proxy run reaches several.
fn small(budget: usize) -> CreateCfg {
    CreateCfg {
        archive_from: 50,
        ..cfg(budget)
    }
}

#[test]
fn flash_is_todays_create_cfg_and_quality_only_raises_the_cap() {
    let flash = CreateCfg::flash();
    assert_eq!(flash, CreateCfg::default());
    // Today's values (main before lane SEL), field by field.
    assert_eq!(
        (
            flash.k,
            flash.budget,
            flash.seed,
            flash.neighbours,
            flash.min_spread,
            flash.lambda,
            flash.stop_at,
            flash.first_rung,
            flash.eta,
            flash.finalists,
            flash.model_cap,
        ),
        (8, 4_000, 1, 16, 0.25, 0, None, 50, 2, 2, true)
    );
    // The new switches at their flash settings: the archive (passive), no band, the objective's best returned.
    assert_eq!(flash.archive_from, 250);
    assert_eq!(flash.tie_band, TieBand::Off);
    assert_eq!(flash.select, Select::Objective);
    assert_eq!(flash.pick, PickCfg::default());
    let quality = CreateCfg::quality();
    assert_eq!(
        quality,
        CreateCfg {
            budget: QUALITY_BUDGET,
            mode: CreateMode::Quality,
            ..flash.clone()
        }
    );
    assert_eq!(flash.mode, CreateMode::Flash);
    assert_eq!(QUALITY_BUDGET, 128_000);
    assert_eq!(
        flash.marks_upto(flash.budget).collect::<Vec<_>>(),
        [250, 500, 1_000, 2_000, 4_000]
    );
    assert_eq!(
        quality.marks_upto(quality.budget).collect::<Vec<_>>(),
        [
            250, 500, 1_000, 2_000, 4_000, 8_000, 16_000, 32_000, 64_000, 128_000
        ]
    );
    for m in CreateMode::ALL {
        assert_eq!(CreateMode::from_id(m.id()), Some(m));
    }
    assert_eq!(CreateMode::Flash.cfg(), flash);
    assert_eq!(CreateMode::Quality.cfg(), quality);
}

#[test]
fn a_quality_runs_first_renders_are_the_flash_runs() {
    let t = target();
    // The modes' own settings (everything but the cap), with the support's K and neighbours and the caps scaled
    // down for a debug build.
    let over = |c: CreateCfg, budget: usize| CreateCfg {
        k: 4,
        budget,
        seed: 11,
        neighbours: 3,
        min_spread: 0.0,
        ..c
    };
    let (flash, flash_log) = logged(&t, &over(CreateCfg::flash(), 1_200));
    let (quality, quality_log) = logged(&t, &over(CreateCfg::quality(), 4_000));
    assert!(quality_log.len() > flash_log.len());
    assert!(
        quality_log[..flash_log.len()] == flash_log[..],
        "quality evaluates flash's patches first, in order"
    );
    // The archive at flash's marks is the same in both.
    let at = |r: &CreateResult, upto: usize| {
        r.archive
            .iter()
            .filter(|c| c.mark <= upto)
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        flash.archive.iter().map(|c| c.mark).max(),
        Some(1_000),
        "flash archived its marks"
    );
    assert_eq!(at(&quality, 1_000), at(&flash, 1_000));
}

#[test]
fn a_run_capped_at_a_mark_archives_and_picks_what_a_longer_run_does_there() {
    let t = target();
    let pick_cfg = PickCfg {
        members: Measure::ALL.to_vec(),
        pool: PoolKind::All,
    };
    for band in [TieBand::Off, TieBand::Width(0.02)] {
        let with = |budget: usize| CreateCfg {
            tie_band: band,
            pick: pick_cfg.clone(),
            ..small(budget)
        };
        let (mut long, long_log) = logged(&t, &with(3_000));
        assert_eq!(long.stop, CreateStop::Budget);
        let marks: Vec<usize> = with(3_000).marks_upto(long.renders).collect();
        assert_eq!(marks, [50, 100, 200, 400, 800, 1_600]);
        let per_mark = long.archive.len() / marks.len();
        assert_eq!(long.archive.len(), per_mark * marks.len());
        assert_eq!(
            per_mark,
            long.candidates.len(),
            "every branch at every mark"
        );
        for &m in &marks {
            let (mut short, log) = logged(&t, &with(m));
            assert!(log[..] == long_log[..log.len()], "{band:?}, budget {m}");
            // The capped run archives the same checkpoints up to its cap, its own cap included.
            let upto: Vec<_> = long
                .archive
                .iter()
                .filter(|c| c.mark <= m)
                .cloned()
                .collect();
            assert_eq!(short.archive, upto, "{band:?}, mark {m}");
            // Its candidates are the longer run's checkpoints at the mark.
            for c in &short.candidates {
                let a = long
                    .archive
                    .iter()
                    .find(|a| a.mark == m && a.branch == c.branch)
                    .unwrap();
                assert_eq!((&c.patch, c.distance), (&a.patch, a.distance));
            }
            // And it picks what the longer run's archive picks at the mark.
            short.judge(&mut judge, 1.0);
            let at = long.judge_at(m, &mut judge, 1.0).unwrap();
            assert_eq!(short.pick.as_ref(), Some(&at), "{band:?}, mark {m}");
        }
        // Between marks: the capped run's archive is still the longer run's, up to the marks it reached.
        for budget in [77, 333, 999] {
            let (short, _) = logged(&t, &with(budget));
            let upto: Vec<_> = long
                .archive
                .iter()
                .filter(|c| c.mark <= budget)
                .cloned()
                .collect();
            assert_eq!(short.archive, upto, "{band:?}, budget {budget}");
        }
        long.judge(&mut judge, 1.0);
        assert!(long.pick.is_some());
    }
}

#[test]
fn the_tie_band_changes_what_a_branch_reports_never_what_is_evaluated() {
    let t = target();
    let (plain, plain_log) = logged(&t, &small(2_000));
    for w in [0.0, 0.01, 0.05, 0.3] {
        let (banded, log) = logged(
            &t,
            &CreateCfg {
                tie_band: TieBand::Width(w),
                ..small(2_000)
            },
        );
        assert!(
            log == plain_log,
            "width {w}: the same renders in the same order"
        );
        assert_eq!(banded.rounds, plain.rounds, "width {w}");
        for (b, p) in banded.candidates.iter().zip(&plain.candidates) {
            assert_eq!(
                b.state, p.state,
                "pruning ranks the search's best, not the band's"
            );
            assert!(
                b.distance >= p.distance,
                "the band never reports better than the best"
            );
            if w == 0.0 {
                assert_eq!((&b.patch, b.distance), (&p.patch, p.distance));
            }
        }
    }
    // A wide band holds at least one branch back from its best.
    let (wide, _) = logged(
        &t,
        &CreateCfg {
            tie_band: TieBand::Width(0.3),
            ..small(2_000)
        },
    );
    assert!(
        wide.candidates
            .iter()
            .zip(&plain.candidates)
            .any(|(b, p)| b.distance > p.distance)
    );
}

#[test]
fn the_pick_is_the_same_for_any_judging_order_and_returned_follows_the_rule() {
    let t = target();
    let base = CreateCfg {
        pick: PickCfg {
            members: Measure::ALL.to_vec(),
            pool: PoolKind::All,
        },
        ..small(1_500)
    };
    let (mut r, _) = logged(&t, &base);
    r.judge(&mut judge, 2.0);
    let mut again = r.clone();
    again.judge(&mut Reversed, 2.0);
    assert_eq!(again.pick, r.pick);
    let p = r.pick.as_ref().unwrap();
    assert_eq!(p.renders, p.pool.len());
    assert_eq!(
        p.pool[0].patch,
        r.best().unwrap().patch,
        "entry 0 is the objective's best"
    );
    // Under the objective rule create returns its best whatever the pick says; under the held-out rule, the pick.
    let ret = r.returned().unwrap();
    assert_eq!(ret.by, Select::Objective);
    assert_eq!(ret.patch, &r.best().unwrap().patch);
    r.cfg.select = Select::HeldOut;
    let ret = r.returned().unwrap();
    assert_eq!(ret.by, Select::HeldOut);
    assert_eq!(ret.patch, &p.chosen().patch);
    assert_eq!(ret.earlier, p.earlier);
    // An unjudged result returns the objective's best under either rule.
    let (mut plain, _) = logged(&t, &base);
    plain.cfg.select = Select::HeldOut;
    assert_eq!(plain.returned().unwrap().by, Select::Objective);
}

#[test]
fn the_judge_hears_the_whole_clip_and_scores_the_target_itself_as_zero() {
    let t = target();
    let jt = JudgeTarget::from_target(&t);
    assert!((jt.window_s() - t.perf.duration_s).abs() < 1e-12);
    let s = jt.worker().score(&create_support::target_patch());
    assert_eq!(
        s, [0.0; 4],
        "the target's own patch reads 0 on every measure"
    );
    let other = jt.worker().score(&init());
    assert!(other.iter().all(|v| v.is_finite()));
    assert!(other[1] > 0.0);
    // Scoring is per candidate: a batch, or one worker per candidate, gives the same bits.
    let batch = pick::Judge::scores(&mut jt.worker(), &[init(), create_support::target_patch()]);
    assert_eq!(batch, vec![other, s]);
}

#[test]
fn the_record_holds_the_archive_and_the_pick_and_older_records_still_load() {
    let t = target();
    let a = t.analyse().unwrap();
    let c = CreateCfg {
        tie_band: TieBand::Width(0.01),
        select: Select::HeldOut,
        pick: PickCfg {
            members: vec![Measure::Sot, Measure::RmsEnv],
            pool: PoolKind::All,
        },
        ..small(1_000)
    };
    let (mut r, _) = logged(&t, &c);
    r.judge(&mut judge, 2.5);
    let names = vec!["pluck_1osc".to_owned()];
    let ctx = RecordContext {
        target: &t,
        analysis: &a,
        intake: None,
        objective: "proxy",
        bank: None,
        templates: &names,
    };
    let rec = CreateRecord::new(&r, &ctx);
    assert_eq!(rec.cfg(), c, "the settings replay");
    // A patch file stamps the engine's version (a record, never an input): compare without it.
    let stamp = |v: Vec<enth_solver::create::Checkpoint>| {
        v.into_iter()
            .map(|mut c| {
                c.patch.engine.clear();
                c
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        stamp(rec.archive().unwrap()),
        stamp(r.archive.clone()),
        "the archive reads back whole"
    );
    let p = rec.pick.as_ref().unwrap();
    assert_eq!(p.entries.len(), r.pick.as_ref().unwrap().pool.len());
    assert_eq!(p.members, ["sot/1", "rms-env/1"]);
    assert_eq!(p.pool, "all");
    assert!(
        p.entries
            .iter()
            .all(|e| e.scores.iter().all(Option::is_some))
    );
    assert_eq!(rec.returned.as_ref().unwrap().by, "held-out");
    // A patch is written once per branch until it changes.
    assert!(rec.archive.iter().any(|c| c.patch.is_none()));
    // Replaying the record from its starts gives the same archive.
    let mut again = CreateJob::new(&t, &a, rec.starts().unwrap(), &rec.replay_cfg()).unwrap();
    run(&mut again, &mut proxy, &mut |_| true).unwrap();
    assert_eq!(stamp(again.result().archive), stamp(r.archive.clone()));

    // A record of a default run carries none of the new fields (each is skipped when absent or default), so it
    // serialises as before S2b; an older record, read with them absent, replays under create's defaults.
    let (plain, _) = logged(&t, &cfg(40));
    let old = CreateRecord::new(&plain, &ctx);
    assert!(old.archive.is_empty() && old.pick.is_none() && old.returned.is_none());
    let st = &old.settings;
    assert!(st.archive_from.is_none() && st.tie_band.is_none());
    assert!(st.select.is_none() && st.pick.is_none());
    assert_eq!(old.cfg(), cfg(40));
    let mut older = rec.clone();
    older.archive.clear();
    older.pick = None;
    older.returned = None;
    older.settings.archive_from = None;
    older.settings.tie_band = None;
    older.settings.select = None;
    older.settings.pick = None;
    assert_eq!(older.cfg(), cfg(c.budget));
    assert_eq!(older.archive().unwrap().len(), 0);
}
