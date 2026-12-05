//! **Owner: lane EVK** (the GR3 kit, R3); **`EVb`** adds the model's proposer when R3b's model exists. Driven by
//! `cargo xtask gr3-run`, which stays light: it reads `content/gr3/synth.toml`, picks the targets, checks the freeze
//! and writes a job file; this command runs the arms in-process with the engine crates and appends the results.
//!
//! ```text
//! enth-datagen gr3 run --job JOB.json      # the arms over the job's targets; one JSON line per target appended
//! enth-datagen gr3 proposals --job JOB.json --model M --out F [--side S]   # a model's proposals file (lane FTL)
//! ```
//!
//! # What a run does, per target (docs/gr3.md has the protocol)
//!
//! 1. **The upload:** the target patch (a generator-v1 code regenerated and checked against its fingerprint, or a
//!    frozen preset file checked against its SHA-256) rendered through the target's own performance (the code's
//!    phrase; the preset's note) at 48 kHz with the default render seed, mono. Never audio from disk: renders are
//!    bit-exact.
//! 2. **The clock starts**, under `flock -x` on the quiet lock in wall-clock mode (per target, so other lanes wait
//!    at most one target): FE's intake, `Target::from_intake_scored` (the scored window), the analysis, the arm's
//!    portfolio (B and C: the proposer's inference, charged to the clock), then the create job, one merged batch per
//!    round on a pool of `workers` threads. Wall-clock mode stops the job from its progress callback at the cap;
//!    render mode caps it by its budget. Either way the job is an exact prefix of a longer one (docs/r3.md, the
//!    determinism contract, point 3).
//! 3. **Checkpoints:** after every round the kit keeps the best candidate by the arm's own objective; at each mark
//!    of the grid (seconds in wall mode, renders in render mode) it records the state of the last round that ended
//!    at or before the mark: its renders (the render-equivalent twin's budget), its objective distance and its patch.
//! 4. **The clock stops; the lock is released;** then, untimed, every checkpoint's patch is scored with `sound/1`
//!    against the target patch through the target's performance (pass at 90), `structure/1`, and the independent
//!    metric no arm optimises (MFCC mean squared error between the two scoring renders).
//! 5. **One JSON line** (`enth.gr3-run/1`, `record = "target"`) is appended to the job's `out` file and flushed,
//!    with the machine's conditions over the timed window (load, the CPU other processes used, the lock's wait).
//!    A run also writes a `run` line first and a `run_end` line last. Nothing is ever rewritten or dropped.
//!
//! # The arms (docs/r3.md, "GR3 and its hygiene"; the F1s judge's mapping)
//!
//! | Arm | Portfolio | Budget |
//! | --- | --- | --- |
//! | A | `create`'s own: the heuristic start, the templates, the k-NN neighbours | the cap |
//! | B | A's, plus the proposer's starts as [`Provenance::Model`] (`Inputs::proposals`); the proposer's inference is charged to the clock | the cap |
//! | C | the proposer's starts only | their count (a screening round, no search) |
//! | D | A's, with the templates replaced by the oracle template: the target's own structure (modules, routes) with every parameter its phrase reveals at its default | the cap |
//!
//! **Where B plugs in:** [`arm::Proposer`]. Today the only proposer reads a proposals file
//! (`enth.gr3-proposals/1`), for dry runs of the B and C paths; lane `EVb` adds one that calls
//! `enth_solver::propose` (lane ONX) on the target and the analysis, inside the clock, and nothing else changes.
//!
//! [`Provenance::Model`]: enth_solver::create::Provenance::Model
#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tooling: reads the job and the bank, appends the runs, reads the clock and /proc, runs a rayon pool"
)]

pub mod arm;
pub mod job;
pub mod machine;
pub mod propose;
pub mod record;
pub mod rescore;
pub mod target;

use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::time::Instant;

use enth_solver::create::Template;
use enth_solver::nearest::Bank;

use self::arm::{Ctx, FileProposer, Proposer};
use self::job::{Arm, Job};
use self::record::{RunEnd, RunHeader};

const USAGE: &str = "usage: enth-datagen gr3 run --job JOB.json   (run it through `cargo xtask gr3-run`)
       enth-datagen gr3 proposals --job JOB.json --model enth-model-<id>.bin --out proposals.json [--side side.json]
       enth-datagen gr3 rescore --job JOB.json --runs RUNS.jsonl --patches PATCHES.jsonl [--out FAMILIES.jsonl] [--workers N]";

/// `gr3`: run a job.
pub fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("run") => {
            let path = args
                .iter()
                .position(|a| a == "--job")
                .and_then(|i| args.get(i + 1))
                .ok_or(USAGE)?;
            let text =
                fs::read_to_string(path).map_err(|e| format!("cannot read the job {path}: {e}"))?;
            let job: Job =
                serde_json::from_str(&text).map_err(|e| format!("the job {path}: {e}"))?;
            run_job(&job)
        }
        Some("proposals") => propose::run(&args[1..]),
        Some("rescore") => rescore::run(&args[1..]),
        _ => Err(USAGE.to_owned()),
    }
}

/// The templates `create` proposes (`content/templates/`), compiled in so a run never reads a moved file.
pub fn templates() -> Result<(enth_patch::Patch, Vec<Template>), String> {
    let load = |text: &str| {
        enth_patch::file::load(text)
            .map(|l| l.patch)
            .map_err(|e| format!("a template does not load: {e}"))
    };
    let init = load(include_str!("../../../content/templates/init.patch.json"))?;
    let templates = vec![
        Template {
            name: "pluck_1osc".into(),
            patch: load(include_str!(
                "../../../content/templates/pluck_1osc.patch.json"
            ))?,
        },
        Template {
            name: "pad_2osc".into(),
            patch: load(include_str!(
                "../../../content/templates/pad_2osc.patch.json"
            ))?,
        },
        Template {
            name: "bass_sub".into(),
            patch: load(include_str!(
                "../../../content/templates/bass_sub.patch.json"
            ))?,
        },
    ];
    Ok((init, templates))
}

/// The S2a templates plus today's, by name: what a job's `templates` list can name.
fn named_template(name: &str) -> Result<Template, String> {
    let (_, today) = templates()?;
    if let Some(t) = today.into_iter().find(|t| t.name == name) {
        return Ok(t);
    }
    if let Some(t) = enth_solver::create::s2a::s2a_template(name) {
        return Ok(t);
    }
    let path = Path::new(name);
    if name.contains('/')
        || path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("cannot read the template file {name}: {e}"))?;
        let patch = enth_patch::file::load(&text)
            .map_err(|e| format!("the template file {name} does not load: {e}"))?
            .patch;
        let stem = path
            .file_name()
            .and_then(|f| f.to_str())
            .map_or("template", |f| {
                f.strip_suffix(".patch.json")
                    .or_else(|| f.strip_suffix(".json"))
                    .unwrap_or(f)
            });
        return Ok(Template {
            name: stem.to_owned(),
            patch,
        });
    }
    Err(format!(
        "the job names an unknown template {name} (known: pluck_1osc, pad_2osc, bass_sub, {}; or a path to a patch file)",
        enth_solver::create::s2a::s2a_names().join(", ")
    ))
}

/// The start patch and the templates a job's create gets (`Job::templates`).
pub fn job_templates(job: &Job) -> Result<(enth_patch::Patch, Vec<Template>), String> {
    let (init, mut list) = templates()?;
    match &job.templates {
        None => list.extend(enth_solver::create::s2a::enabled_s2a_templates()),
        Some(names) => {
            list = names
                .iter()
                .map(|n| named_template(n))
                .collect::<Result<Vec<_>, _>>()?;
        }
    }
    Ok((init, list))
}

/// Load the job's bank, cut to its first `entries` when asked (the builder takes candidates in order, so the first
/// N entries of a bank are the bank `--entries N` builds).
pub fn load_bank(path: &Path, entries: Option<usize>) -> Result<Bank, String> {
    let bytes =
        fs::read(path).map_err(|e| format!("cannot read the bank {}: {e}", path.display()))?;
    let bank = Bank::parse(&bytes).map_err(|e| format!("the bank {}: {e}", path.display()))?;
    Ok(match entries {
        Some(n) if n < bank.len() => Bank::new(*bank.header(), bank.entries()[..n].to_vec()),
        _ => bank,
    })
}

/// Load the job's S2a bank (lane CRE): an `ENTHBANK` format-2 file, refused when it is another format.
pub fn load_s2a_bank(path: &Path) -> Result<enth_solver::nearest::v2::Bank, String> {
    use enth_solver::nearest::{format_of, v2};
    let bytes =
        fs::read(path).map_err(|e| format!("cannot read the S2a bank {}: {e}", path.display()))?;
    match format_of(&bytes) {
        Ok(v2::FORMAT) => {
            v2::Bank::parse(&bytes).map_err(|e| format!("the S2a bank {}: {e}", path.display()))
        }
        Ok(f) => Err(format!(
            "the S2a bank {} is bank format {f}, not {} (the first bank goes in `bank`)",
            path.display(),
            v2::FORMAT
        )),
        Err(e) => Err(format!("the S2a bank {}: {e}", path.display())),
    }
}

/// Append one JSON line to `path` and flush it.
pub fn append(path: &Path, line: &impl serde::Serialize) -> Result<(), String> {
    let text =
        serde_json::to_string(line).map_err(|e| format!("cannot serialise a record: {e}"))?;
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    // One write of the whole line: concurrent runs appending to one file never interleave inside a line.
    let mut line = text;
    line.push('\n');
    f.write_all(line.as_bytes())
        .map_err(|e| format!("cannot append to {}: {e}", path.display()))?;
    f.flush()
        .map_err(|e| format!("cannot flush {}: {e}", path.display()))
}

/// The target ids `out` already holds a `target` line of run `run_id` for (none when the file does not exist).
pub fn recorded_targets(
    out: &Path,
    run_id: &str,
) -> Result<std::collections::BTreeSet<String>, String> {
    let mut ids = std::collections::BTreeSet::new();
    let text = match fs::read_to_string(out) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ids),
        Err(e) => return Err(format!("cannot read {}: {e}", out.display())),
    };
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let v: serde_json::Value = serde_json::from_str(line)
            .map_err(|e| format!("{}: a line is not JSON: {e}", out.display()))?;
        if v.get("record").and_then(|r| r.as_str()) == Some("target")
            && v.get("run_id").and_then(|r| r.as_str()) == Some(run_id)
            && let Some(id) = v.pointer("/target/id").and_then(|r| r.as_str())
        {
            ids.insert(id.to_owned());
        }
    }
    Ok(ids)
}

/// Run every target of `job`, appending as it goes.
pub fn run_job(job: &Job) -> Result<(), String> {
    job.check()?;
    let (init, templates) = job_templates(job)?;
    let bank = match &job.bank {
        Some(p) => Some(load_bank(p, job.bank_entries)?),
        None => None,
    };
    let bank_s2a = match &job.bank_s2a {
        Some(p) => Some(load_s2a_bank(p)?),
        None => None,
    };
    let proposer: Option<Box<dyn Proposer>> = match (&job.proposals, job.arm) {
        (Some(p), _) => Some(Box::new(FileProposer::load(p)?)),
        (None, Arm::B | Arm::C) => {
            return Err(format!(
                "arm {} needs a model's proposals, and R3b's model does not exist yet: pass a proposals file \
                 (enth.gr3-proposals/1) for a dry run, or wait for lanes ONX, TR and MS (docs/gr3.md, \"Arm B\")",
                job.arm.name()
            ));
        }
        (None, _) => None,
    };
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(job.workers.max(1))
        .thread_name(|i| format!("enth-gr3-{i}"))
        .build()
        .map_err(|e| format!("cannot start {} threads: {e}", job.workers))?;
    let ctx = Ctx {
        init: &init,
        templates: &templates,
        bank: bank.as_ref(),
        bank_s2a: bank_s2a.as_ref(),
        pool: &pool,
        proposer: proposer.as_deref(),
    };
    let started = Instant::now();
    // A resumed run skips every target it already recorded (render mode: a target's line does not depend on when
    // or where it ran, so a run in slices is the run in one go).
    let recorded = if job.resume {
        recorded_targets(&job.out, &job.run_id)?
    } else {
        std::collections::BTreeSet::new()
    };
    append(
        &job.out,
        &RunHeader::new(job, bank.as_ref(), proposer.as_deref(), job.resume)
            .with_s2a(job, bank_s2a.as_ref()),
    )?;
    if job.resume {
        println!(
            "gr3: resuming run {}: {} of {} targets already recorded",
            job.run_id,
            job.targets
                .iter()
                .filter(|t| recorded.contains(&t.id))
                .count(),
            job.targets.len()
        );
    }
    let (mut done, mut failed, mut passed) = (0usize, 0usize, 0usize);
    for (i, t) in job.targets.iter().enumerate() {
        if recorded.contains(&t.id) {
            continue;
        }
        match arm::run_target(job, t, &ctx) {
            Ok((rec, patches)) => {
                if rec.final_score().is_some_and(|s| s.passed) {
                    passed += 1;
                }
                println!("{}", rec.summary_line(i + 1, job.targets.len()));
                append(&job.out, &rec)?;
                if let Some(p) = &job.patches_out {
                    append(p, &patches)?;
                }
                done += 1;
            }
            Err(e) => {
                // A failed target is recorded too: none is dropped.
                eprintln!("gr3: {}: {e}", t.id);
                append(&job.out, &record::TargetFailure::new(job, t, &e))?;
                failed += 1;
            }
        }
    }
    append(
        &job.out,
        &RunEnd::new(job, done, failed, passed, started.elapsed().as_secs_f64()),
    )?;
    println!(
        "gr3: run {} done: {done} targets, {passed} passed, {failed} failed, appended to {}",
        job.run_id,
        job.out.display()
    );
    if failed > 0 {
        return Err(format!(
            "{failed} target(s) failed (recorded in {})",
            job.out.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    //! The kit's own checks, on one cheap dev target (a level-1 generator code; tuning targets, never test ones):
    //! the result does not depend on the worker count, a checkpoint's renders are its twin's budget, arm C renders
    //! exactly its proposals, arm D's oracle keeps the structure and drops the values, and the bookkeeping of
    //! checkpoints, strata and the register shift.
    use std::path::PathBuf;

    use enth_challenge::random::observable;
    use enth_solver::create::Provenance;

    use super::arm::{self, Ctx, Proposer};
    use super::job::{Arm, CfgJob, Job, Kind, Mode, SCHEMA, TargetJob};
    use super::target::{
        Gr3Target, LOGMEL_JND, ODD_JND, PITCH_JND, family_ids, stratum, transpose,
    };
    use super::*;

    /// `gen-d-l1-01` of content/gr3/synth.toml (dev).
    fn dev_target() -> TargetJob {
        TargetJob {
            id: "gen-d-l1-01".into(),
            split: "dev".into(),
            kind: Kind::Generator,
            level: Some(1),
            phrase: Some(1),
            core: false,
            code: Some("1040-1PD3-SPQ1-H4".into()),
            fingerprint: Some(
                "eb30ccd04b3edf5f6f5ad62c140e2613f8c33c685fced0afd518c144bdd2eac5".into(),
            ),
            file: None,
            sha256: None,
            perf: None,
            budget: None,
            marks: None,
        }
    }

    fn job(arm: Arm, budget: usize, marks: Vec<f64>, workers: usize) -> Job {
        Job {
            schema: SCHEMA.into(),
            run_id: "test".into(),
            out: PathBuf::from("/dev/null"),
            patches_out: None,
            arm,
            mode: Mode::Renders,
            seconds: None,
            budget: Some(budget),
            marks,
            workers,
            lock: None,
            cfg: CfgJob {
                score_s: 1.0,
                ..CfgJob::default()
            },
            bank: None,
            bank_entries: None,
            bank_s2a: None,
            create_mode: None,
            proposals: None,
            templates: None,
            objective: None,
            resume: false,
            split: "dev".into(),
            header: serde_json::Value::Null,
            targets: vec![dev_target()],
        }
    }

    fn run_one(
        j: &Job,
        proposer: Option<&dyn Proposer>,
    ) -> (record::TargetRecord, record::PatchesLine) {
        let (init, templates) = templates().unwrap();
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(j.workers)
            .build()
            .unwrap();
        let ctx = Ctx {
            init: &init,
            templates: &templates,
            bank: None,
            bank_s2a: None,
            pool: &pool,
            proposer,
        };
        arm::run_target(j, &j.targets[0], &ctx).unwrap()
    }

    fn hashes(r: &record::TargetRecord) -> Vec<(f64, usize, String)> {
        r.checkpoints
            .iter()
            .map(|c| (c.mark, c.renders, c.patch_sha256.clone()))
            .collect()
    }

    #[test]
    fn a_run_is_the_same_for_any_worker_count_and_a_checkpoint_is_its_twins_budget() {
        let one = run_one(&job(Arm::A, 90, vec![30.0], 1), None).0;
        let three = run_one(&job(Arm::A, 90, vec![30.0], 3), None).0;
        assert_eq!(hashes(&one), hashes(&three));
        assert_eq!(one.fin.renders, three.fin.renders);
        assert!(one.fin.renders <= 90);
        // Every checkpoint is scored, and the last is at the cap.
        assert!(one.checkpoints.iter().all(|c| c.score.is_some()));
        assert_eq!(one.checkpoints.last().unwrap().mark, 90.0);
        // The twin of the checkpoint at 30: a run with its renders as the budget ends on the same patch.
        let at30 = &one.checkpoints[0];
        assert_eq!(at30.mark, 30.0);
        assert!(at30.renders <= 30);
        let twin = run_one(&job(Arm::A, at30.renders.max(1), vec![], 2), None).0;
        let last = twin.checkpoints.last().unwrap();
        assert_eq!(last.renders, at30.renders);
        assert_eq!(last.patch_sha256, at30.patch_sha256);
    }

    struct Fixed(Vec<enth_patch::Patch>);

    impl Proposer for Fixed {
        fn id(&self) -> String {
            "fixed".into()
        }
        fn propose(
            &self,
            _: &str,
            _: &enth_solver::create::Target,
            _: &enth_solver::create::Analysis,
        ) -> Result<Vec<enth_solver::create::Start>, String> {
            Ok(self
                .0
                .iter()
                .enumerate()
                .map(|(i, p)| enth_solver::create::Start {
                    patch: p.clone(),
                    provenance: Provenance::Model {
                        model: "fixed".into(),
                        hypothesis: i,
                        confidence: None,
                    },
                })
                .collect())
        }
        fn charged_s(&self, _: &str) -> f64 {
            0.5
        }
    }

    #[test]
    fn arm_c_renders_its_proposals_once_and_arm_b_adds_them_to_the_portfolio() {
        let (init, templates) = templates().unwrap();
        // The true patch, moved into the frame create searches in: the intake hears this target 12 semitones up
        // (its oscillators sit an octave above the key it is played at), so the model would propose it 12 down, and
        // the kit's register shift moves it back before scoring.
        let t = Gr3Target::build(&dev_target()).unwrap();
        let intake = enth_analysis::intake::Intake::new(&t.upload().unwrap(), 1, 48_000).unwrap();
        let shift = i32::from(intake.report.perf.key) - i32::from(t.true_key());
        assert_eq!(shift, 12);
        let truth = transpose(&t.patch, -shift);
        let p = Fixed(vec![init.clone(), templates[1].patch.clone(), truth]);
        let c = run_one(&job(Arm::C, 1000, vec![], 1), Some(&p)).0;
        assert_eq!(c.fin.renders, 3);
        assert_eq!(c.fin.starts, 3);
        assert!(c.inference_s >= 0.5);
        // The true patch is among the proposals: arm C's best is it, and it passes.
        let last = c.checkpoints.last().unwrap();
        assert_eq!(last.provenance, "model");
        assert_eq!(c.register_shift, 12);
        assert!(last.score.unwrap().passed, "{:?}", last.score);
        // Its families (lane EVB): moved back by the shift it is the target, so `sound/1` hears the target's own
        // render and every held-out measure reads exactly 0; the split adds up to `sound/1`'s JND.
        let f = last
            .families
            .as_ref()
            .expect("families on a scored checkpoint");
        assert_eq!(
            f.keys().copied().collect::<Vec<_>>().len(),
            family_ids().len()
        );
        for id in ["mfcc-dtw/1", "sot/1", "rms-env/1", "modspec/1"] {
            assert_eq!(f[id], Some(0.0), "{id}");
        }
        let split = f[LOGMEL_JND].unwrap() + (f[PITCH_JND].unwrap() + f[ODD_JND].unwrap());
        assert!(
            (split - last.score.unwrap().jnd).abs() < 1e-12,
            "{f:?} {:?}",
            last.score
        );
        // Arm B: the heuristic, the templates (one equals init and is skipped) and the three proposals (init again
        // is a duplicate of no start: the heuristic start is init with the heuristic applied).
        let b = run_one(&job(Arm::B, 60, vec![], 1), Some(&p)).0;
        assert!(b.fin.starts >= 6, "{}", b.fin.starts);
        assert!(b.fin.branch_provenance.iter().any(|k| k == "model"));
    }

    #[test]
    fn the_oracle_template_keeps_the_structure_and_drops_the_values() {
        let t = Gr3Target::build(&dev_target()).unwrap();
        let o = t.oracle_template().unwrap();
        let enabled = |p: &enth_patch::Patch| -> Vec<(String, bool)> {
            p.modules()
                .map(|(_, m)| (m.id.as_str().to_owned(), m.enabled))
                .collect()
        };
        assert_eq!(enabled(&o), enabled(&t.patch));
        assert_eq!(o.routes, t.patch.routes);
        let mask = observable(&t.patch, t.phrase);
        let mut moved = 0;
        for addr in mask.observable_params() {
            let spec = t.patch.spec(addr).unwrap();
            assert_eq!(o.value(addr), Some(spec.clamp(spec.default)), "{addr}");
            moved += usize::from(t.patch.value(addr) != o.value(addr));
        }
        assert!(moved > 0, "the target moved nothing off its defaults?");
        // Arm D runs with it as its only template.
        let d = run_one(&job(Arm::D, 40, vec![], 1), None).0;
        assert!(d.fin.branch_provenance.iter().any(|k| k == "template"));
    }

    #[test]
    fn strata_shift_and_marks() {
        assert_eq!(stratum(Kind::Generator, Some(1)), "gen-1note");
        assert_eq!(stratum(Kind::Generator, Some(2)), "gen-2note");
        assert_eq!(stratum(Kind::Generator, Some(3)), "gen-2note");
        assert_eq!(stratum(Kind::Preset, None), "preset");
        let t = Gr3Target::build(&dev_target()).unwrap();
        assert_eq!(t.true_key(), 48);
        let semi: enth_patch::ParamAddr = "osc1.semi".parse().unwrap();
        let before = t.patch.value(&semi).unwrap();
        let up = transpose(&t.patch, 12);
        assert_eq!(
            up.value(&semi),
            Some(t.patch.spec(&semi).unwrap().clamp(before + 12.0))
        );
        assert_eq!(transpose(&t.patch, 0), t.patch);
        // A wavetable oscillator moves with the oscillators (S2a lane TPL).
        let wt = enth_patch::file::load(include_str!(
            "../../../content/templates/s2a/growl.patch.json"
        ))
        .unwrap()
        .patch;
        let (wsemi, osemi): (enth_patch::ParamAddr, enth_patch::ParamAddr) =
            ("wt1.semi".parse().unwrap(), "osc2.semi".parse().unwrap());
        let down = transpose(&wt, -7);
        assert_eq!(down.value(&wsemi), Some(-7.0));
        assert_eq!(down.value(&osemi), Some(-7.0));
        // The marks: the grid below the cap, then the cap.
        let j = job(Arm::A, 300, vec![], 1);
        assert_eq!(j.marks_of(&j.targets[0]), vec![100.0, 250.0, 300.0]);
        // A target's own marks replace the job's, below its own budget (a quality run's grid).
        let mut q = job(Arm::A, 300, vec![100.0], 1);
        q.targets[0].budget = Some(9000);
        q.targets[0].marks = Some(vec![250.0, 8000.0, 9000.0, 16000.0]);
        assert_eq!(q.marks_of(&q.targets[0]), vec![250.0, 8000.0, 9000.0]);
        let mut w = job(Arm::A, 300, vec![], 1);
        w.mode = Mode::Wall;
        w.seconds = Some(30.0);
        assert_eq!(
            w.marks_of(&w.targets[0]),
            vec![2.0, 5.0, 10.0, 15.0, 20.0, 30.0]
        );
        assert_eq!(w.budget_of(&w.targets[0]), job::UNREACHED);
    }

    /// A scratch file for one test.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("enth-gr3-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn a_resumed_run_skips_what_it_recorded_and_a_rescore_gives_the_runs_families() {
        // Two targets, the first recorded by a run that stopped there; the resumed run adds only the second.
        let mut second = dev_target();
        second.id = "gen-d-l1-01-again".into();
        let mut j = job(Arm::A, 60, vec![30.0], 2);
        j.out = scratch("runs.jsonl");
        j.patches_out = Some(scratch("patches.jsonl"));
        j.targets = vec![dev_target()];
        run_job(&j).unwrap();
        j.targets.push(second);
        j.resume = true;
        run_job(&j).unwrap();
        let text = std::fs::read_to_string(&j.out).unwrap();
        let kinds: Vec<String> = text
            .lines()
            .map(|l| {
                let v: serde_json::Value = serde_json::from_str(l).unwrap();
                format!(
                    "{}:{}",
                    v["record"].as_str().unwrap(),
                    v.pointer("/target/id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                )
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "run:",
                "target:gen-d-l1-01",
                "run_end:",
                "run_resume:",
                "target:gen-d-l1-01-again",
                "run_end:"
            ]
        );
        // The run header names the objective (rule 11) and the families' ids.
        let first: serde_json::Value = serde_json::from_str(text.lines().next().unwrap()).unwrap();
        assert_eq!(first["objective"], "logmel-l1/1");
        assert_eq!(first["selection"], "objective-best");
        // Rescoring the run from its sidecar gives the families the run recorded, checked against its scores.
        let job_path = scratch("job.json");
        std::fs::write(&job_path, serde_json::to_string(&j).unwrap()).unwrap();
        let fam = scratch("families.jsonl");
        let args: Vec<String> = [
            "--job",
            job_path.to_str().unwrap(),
            "--runs",
            j.out.to_str().unwrap(),
            "--patches",
            j.patches_out.as_ref().unwrap().to_str().unwrap(),
            "--out",
            fam.to_str().unwrap(),
            "--workers",
            "2",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        rescore::run(&args).unwrap();
        let recorded: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .filter(|v: &serde_json::Value| v["record"] == "target")
            .collect();
        let lines: Vec<serde_json::Value> = std::fs::read_to_string(&fam)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        for (r, l) in recorded.iter().zip(&lines) {
            assert_eq!(l["record"], "families");
            assert_eq!(l["checked"], "same", "{l}");
            assert_eq!(l["target"], r["target"]["id"]);
            let want: Vec<&serde_json::Value> = r["checkpoints"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| &c["families"])
                .collect();
            let got: Vec<&serde_json::Value> = l["checkpoints"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| &c["families"])
                .collect();
            assert_eq!(got, want);
            // The rescore's own scores are the run's.
            let scores = |v: &serde_json::Value| -> Vec<serde_json::Value> {
                v["checkpoints"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c["score"].clone())
                    .collect()
            };
            assert_eq!(scores(l), scores(r));
        }
    }

    #[test]
    fn a_moved_target_is_refused() {
        let mut t = dev_target();
        t.fingerprint = Some("00".repeat(32));
        assert!(Gr3Target::build(&t).err().unwrap().contains("fingerprint"));
        let mut t = dev_target();
        t.phrase = Some(2);
        assert!(Gr3Target::build(&t).err().unwrap().contains("phrase"));
    }

    /// Lane CRE: a job names create's mode (flash when absent, refused when unknown), and the S2a bank is read only
    /// from a format-2 file.
    #[test]
    fn the_create_mode_and_the_s2a_bank_are_read_from_the_job() {
        use enth_solver::create::CreateMode;
        let mut j = job(Arm::A, 40, vec![], 1);
        assert_eq!(j.create_mode(), Ok(CreateMode::Flash));
        j.create_mode = Some("quality".into());
        assert_eq!(j.create_mode(), Ok(CreateMode::Quality));
        assert!(j.check().is_ok());
        j.create_mode = Some("turbo".into());
        assert!(j.check().unwrap_err().contains("create_mode"));
        let dir = std::env::temp_dir().join(format!("enth-gr3-s2a-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let junk = dir.join("junk.bin");
        std::fs::write(&junk, b"not a bank").unwrap();
        assert!(
            super::load_s2a_bank(&junk)
                .unwrap_err()
                .contains("S2a bank")
        );
        assert!(
            super::load_s2a_bank(&dir.join("missing.bin"))
                .unwrap_err()
                .contains("cannot read")
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
