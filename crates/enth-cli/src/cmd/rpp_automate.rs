//! **Owner: lane ENV** (2026-12-15). `enth rpp automate`: a performance's macro moves (an `enth gesture` curve, or any
//! `enth.perf/1` with timed macro moves) written into a REAPER project as the instance's automation envelopes, in a
//! copy of the project (docs/agent-cli.md, "Macro moves into a REAPER project"; the text rules in `crate::rpp_env`).
//!
//! ```text
//! enth rpp automate PROJECT.rpp PERF.json (--performance RECEIPT.json | --at TIME) [--fx N|{GUID}]
//!                   [--controls macro1,Edge] [--replace] [--from TIME] [--to TIME]
//!                   [--out COPY.rpp [--overwrite] | --in-place | --live [--exchange-dir DIR]]
//! ```
//!
//! The receipt the export action wrote with the capture (`<fx-guid>.receipt.json`) places the performance: its time 0
//! is the receipt's `window.start_s` (the span's start less the lead-in), and the range written is the performance's
//! window, `[window.start_s, + dur_s)`, unless `--from` / `--to` narrow it. Each macro's moves become points (jumps
//! square, glides linear: exact), the envelope's points inside the range are replaced (`--replace`; without it an
//! envelope with points is refused), the points outside stay byte for byte and the edges join the old curve exactly.
//! The copy is read back before the command answers (`verified`). `--live` writes the same plan for the running REAPER
//! instead (`<fx-guid>.automation.json` in the exchange folder): "enth: write automation" applies it as one undo point.
//!
//! Only an instance in a track's or the master's FX chain is written: REAPER plays those envelopes in project time,
//! the time the points are written in (F7 of the second review, 2026-12-15: a take FX envelope counts from the item's
//! start, so the curve landed offset by the item's position). Any other chain is refused with `not_on_a_track`, as
//! `rpp audition` refuses it.
//!
//! **Errors:** exit 2 `which_fx`, `unknown_fx`, `other_instance`, `not_on_a_track`, `bad_at`, `bad_range`,
//! `envelope_exists`, `not_a_macro`, `no_moves`, `out_exists`, `same_file`, `no_guid`, `usage`; exit 3 `bad_rpp`, `no_instance`,
//! `in_container`, `bad_performance`, `curved_join`, `automation_items`, `no_fxid`, a performance's own codes; exit 4 `write_failed`,
//! `verify_failed`; exit 5 `file_not_found`.

use std::path::{Path, PathBuf};

use enth_patch::{MacroIndex, ModSource, Patch};
use enth_render::Controller;

use super::rpp::{instance_out, pick, read, refuse_in_container, write_backup};
use super::{Reply, Res};
use crate::error::{self, CliError};
use crate::patchio;
use crate::perf::{Perf, Source, parse_time};
use crate::rpp::{self, Instance};
use crate::rpp_env::{self, EnvError, Planned, Pt};
use crate::schema::{
    AutomateEnvelopeOut, AutomateJoinOut, AutomatePerfOut, AutomateRangeOut,
    AutomationPlanEnvelope, PerfFile, PerfFromReaperOut, RppAutomateOut, RppAutomationPlan, ids,
};

/// `enth rpp automate`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent command-line switches (--replace, --overwrite, --in-place, --live)"
)]
pub struct Args {
    /// The project (`.rpp`) REAPER saved.
    #[arg(value_name = "PROJECT.rpp")]
    pub project: PathBuf,
    /// The performance whose macro moves are written: `enth gesture --out DIR`'s `gesture.perf.json`, a capture's
    /// `<fx-guid>.perf.json`, or any `enth.perf/1` file.
    #[arg(value_name = "PERF.json")]
    pub perf: PathBuf,
    /// The receipt that places the performance (`<fx-guid>.receipt.json`, written with the capture): its time 0 is the
    /// receipt's `window.start_s`, and the instance is the receipt's.
    #[arg(long, value_name = "RECEIPT.json", conflicts_with = "at")]
    pub performance: Option<PathBuf>,
    /// Without a receipt: where the performance's time 0 is in the project (`12.5`, `12.5s`, `800ms`).
    #[arg(long, value_name = "TIME")]
    pub at: Option<String>,
    /// Which instance: its number in `enth rpp list` (from 1) or its FX GUID (`{…}`). Default: the receipt's.
    #[arg(long, value_name = "N|{GUID}")]
    pub fx: Option<String>,
    /// The macros to write, comma-separated (`macro1`, `1` or the macro's name). Default: every macro the performance
    /// moves.
    #[arg(long, value_name = "LIST", value_delimiter = ',')]
    pub controls: Vec<String>,
    /// Replace the points an envelope already has inside the range (the points outside it stay). Without it, a macro
    /// whose envelope has points is refused.
    #[arg(long)]
    pub replace: bool,
    /// Write from here (project seconds; default: the performance's start, the receipt's `window.start_s`).
    #[arg(long, value_name = "TIME")]
    pub from: Option<String>,
    /// Write up to here (project seconds; default: the performance's end).
    #[arg(long, value_name = "TIME")]
    pub to: Option<String>,
    /// Where to write the copy (default: `PROJECT.enth.rpp` beside the project).
    #[arg(long, value_name = "COPY.rpp", conflicts_with_all = ["in_place", "live"])]
    pub out: Option<PathBuf>,
    /// Replace an existing copy at `--out` (or the default copy).
    #[arg(long, conflicts_with = "live")]
    pub overwrite: bool,
    /// Write the project itself (close it in REAPER first); its old bytes go to `PROJECT.rpp.enth-backup`, or to the
    /// first free `…-2`, `-3`, … when that exists (a backup is never overwritten).
    #[arg(long, conflicts_with = "live")]
    pub in_place: bool,
    /// For the running REAPER: write the plan (`<fx-guid>.automation.json`) to the exchange folder instead of a copy;
    /// then run the "enth: write automation" action (one undo point).
    #[arg(long)]
    pub live: bool,
    /// With `--live`: the exchange folder (default: `enth-exchange` beside the project, as the actions use).
    #[arg(long, value_name = "DIR", requires = "live")]
    pub exchange_dir: Option<PathBuf>,
}

/// Times to the nanosecond, as the capture writes them.
fn ns(x: f64) -> f64 {
    (x * 1e9).round() / 1e9
}

fn time_flag(flag: &str, code: &str, text: &str) -> Result<f64, CliError> {
    parse_time(text).map_err(|_| {
        error::usage(
            code,
            format!("--{flag} {text}: not a time"),
            "give seconds (12.5), 12.5s or 800ms",
        )
    })
}

/// The receipt (`enth.perf-from-reaper/1`).
fn read_receipt(path: &Path) -> Result<PerfFromReaperOut, CliError> {
    let shown = patchio::show(path);
    let bytes = patchio::read_bytes(path)?;
    let bad = |why: String| {
        error::invalid(
            "bad_performance",
            format!("{shown}: {why}"),
            "give the receipt the export action wrote with a time selection (<fx-guid>.receipt.json), or --at TIME",
        )
        .in_file(shown.clone())
    };
    let v: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| bad(format!("not JSON: {e}")))?;
    match v.get("schema").and_then(serde_json::Value::as_str) {
        Some(ids::PERF_FROM_REAPER) => {}
        Some(other) => {
            return Err(bad(format!(
                "its schema is {other}, not a receipt ({})",
                ids::PERF_FROM_REAPER
            )));
        }
        None => return Err(bad("no schema".to_owned())),
    }
    serde_json::from_value(v).map_err(|e| bad(format!("not a receipt this reads: {e}")))
}

/// The performance file and its fingerprint.
fn read_perf(path: &Path) -> Result<(PerfFile, Perf), CliError> {
    let shown = patchio::show(path);
    let bytes = patchio::read_bytes(path)?;
    let file: PerfFile = serde_json::from_slice(&bytes).map_err(|e| {
        error::invalid(
            "bad_performance",
            format!("{shown} is not an enth.perf/1 performance: {e}"),
            "give the performance file (gesture.perf.json, <fx-guid>.perf.json); the receipt goes to --performance",
        )
        .in_file(shown.clone())
    })?;
    let perf = Perf::from_file(&file, Source::Flag)?;
    Ok((file, perf))
}

/// `--controls`: macros by number or name.
fn parse_controls(patch: &Patch, list: &[String]) -> Result<Vec<MacroIndex>, CliError> {
    let mut out = Vec::new();
    for text in list.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let lower = text.to_ascii_lowercase();
        let number = lower.strip_prefix("macro").unwrap_or(&lower);
        let index = if let Ok(n) = number.parse::<usize>() {
            MacroIndex::from_one_based(n)
        } else {
            patch
                .macros
                .iter()
                .position(|m| {
                    m.name
                        .as_deref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(text))
                })
                .and_then(MacroIndex::new)
        };
        let Some(index) = index else {
            let names: Vec<String> = patch
                .macros
                .iter()
                .enumerate()
                .map(|(i, m)| m.name.clone().unwrap_or_else(|| format!("macro{}", i + 1)))
                .collect();
            return Err(error::usage(
                "not_a_macro",
                format!("'{text}' is not a macro of the instance's patch (macro1 to macro{}, or a macro's name)", enth_patch::model::MACROS),
                "REAPER automates the macros: name one; a gesture's parameter rides on its carrier macro (the macro its played.patch.json routes to it)",
            )
            .suggest(error::nearest(text, names.iter().map(String::as_str))));
        };
        if !out.contains(&index) {
            out.push(index);
        }
    }
    Ok(out)
}

fn env_error(e: &EnvError, project: &str) -> CliError {
    let name = |p: usize| format!("macro{}", p + 1);
    match e {
        EnvError::Exists {
            param,
            points,
            inside,
        } => error::usage(
            "envelope_exists",
            format!(
                "{} already has an envelope with {points} point(s) in {project}, {inside} of them inside the range",
                name(*param)
            ),
            "--replace writes over the points inside the range (the points outside stay and join it), or leave this macro out with --controls",
        ),
        EnvError::CurvedJoin { param, edge, curve } => error::invalid(
            "curved_join",
            format!(
                "the {edge} of the range falls inside a curved segment of {}'s envelope ({} to {} s): REAPER cannot cut a curve there without changing its shape",
                name(*param),
                curve.from_s,
                curve.to_s
            ),
            "make that segment straight or square in REAPER (right-click its first point: Set point shape), or narrow the range with --from/--to to a point; nothing was written",
        ),
        EnvError::AutomationItems { param, count } => error::invalid(
            "automation_items",
            format!(
                "{}'s envelope holds {count} automation item(s), which play over the points beneath them",
                name(*param)
            ),
            "glue or delete the automation items in REAPER first (Automation item: Glue), or leave this macro out; nothing was written",
        ),
        EnvError::Twice { param } => error::invalid(
            "bad_rpp",
            format!("{project} has two envelopes for {}", name(*param)),
            "save the project from REAPER again",
        ),
        EnvError::NoFxid => error::invalid(
            "no_fxid",
            format!("{project}: the instance has no FXID line to put an envelope after"),
            "save the project from REAPER again",
        ),
    }
}

/// `PROJECT.enth.rpp` beside `PROJECT.rpp`.
fn default_copy(project: &Path) -> PathBuf {
    let stem = project
        .file_stem()
        .map_or_else(|| "project".into(), |s| s.to_string_lossy().into_owned());
    let ext = project
        .extension()
        .map_or_else(|| "rpp".into(), |s| s.to_string_lossy().into_owned());
    project.with_file_name(format!("{stem}.enth.{ext}"))
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// The text with the instance's envelope blocks of `params` taken out: what must not change.
fn without_blocks(text: &str, inst: &Instance, params: &[usize]) -> String {
    let ls = rpp::lines(text);
    let envs = rpp_env::envelopes(text, inst);
    let skip: Vec<(usize, usize)> = envs
        .iter()
        .filter(|e| e.param.is_some_and(|p| params.contains(&p)))
        .map(|e| (e.open, e.close))
        .collect();
    ls.iter()
        .enumerate()
        .filter(|(n, _)| !skip.iter().any(|(a, b)| n >= a && n <= b))
        .map(|(_, l)| *l)
        .collect()
}

/// Sample times for a curve check: every point's time and the middle between neighbours.
fn sample_times(pts: &[Pt]) -> Vec<f64> {
    let mut out: Vec<f64> = pts.iter().map(|p| p.t).collect();
    out.extend(pts.windows(2).map(|w| f64::midpoint(w[0].t, w[1].t)));
    out
}

/// One envelope to write, with what the check after writing needs.
struct Job {
    index: MacroIndex,
    planned: Planned,
    /// The new points alone (0-1, project seconds, no joins): what the live plan carries.
    new: Vec<Pt>,
    /// The performance's curve in project seconds (0-1), the old envelope's (0-1), and the patch's value.
    curve: Vec<Pt>,
    old: Vec<Pt>,
    rest: f64,
    moves: usize,
    created: bool,
}

/// The written text read back: the instance and every other is as it was, every planned envelope holds its points and
/// plays the performance inside the range and its old curve outside, and every other line is the project's.
fn verify(old: &str, new: &str, k: usize, jobs: &[Job]) -> Result<Vec<Instance>, String> {
    let before = rpp::instances(old).map_err(|e| e.to_string())?;
    let after = rpp::instances(new).map_err(|e| e.to_string())?;
    if before.len() != after.len() {
        return Err("the number of instances changed".to_owned());
    }
    for (j, (x, y)) in before.iter().zip(&after).enumerate() {
        let same = if j == k {
            x.patch == y.patch && x.fx_guid == y.fx_guid && x.format == y.format
        } else {
            instance_out(j, x) == instance_out(j, y)
        };
        if !same {
            return Err(format!("instance {} changed", j + 1));
        }
    }
    let params: Vec<usize> = jobs.iter().map(|j| j.planned.param).collect();
    if without_blocks(old, &before[k], &params) != without_blocks(new, &after[k], &params) {
        return Err("lines outside the written envelopes changed".to_owned());
    }
    let envs = rpp_env::envelopes(new, &after[k]);
    for job in jobs {
        let p = &job.planned;
        let env = rpp_env::find(&envs, p.param)
            .map_err(|_| format!("macro{} has two envelopes", p.param + 1))?
            .ok_or_else(|| format!("macro{} has no envelope", p.param + 1))?;
        let got = env.pts();
        let mut want: Vec<Pt> = Vec::new();
        let old_env = rpp_env::envelopes(old, &before[k]);
        let old_raw = rpp_env::find(&old_env, p.param)
            .ok()
            .flatten()
            .map(rpp_env::Envelope::pts)
            .unwrap_or_default();
        want.extend(old_raw.iter().filter(|q| q.t < p.from_s));
        want.extend(p.points.iter());
        want.extend(old_raw.iter().filter(|q| q.t >= p.to_s));
        if got != want {
            return Err(format!(
                "macro{}'s points read back are not the ones planned",
                p.param + 1
            ));
        }
        let unit = env.unit_pts();
        for t in sample_times(&job.old) {
            if t >= p.from_s && t < p.to_s {
                continue;
            }
            if let (Ok((a, _)), Ok((b, _))) = (
                rpp_env::value_after(&job.old, t, job.rest),
                rpp_env::value_after(&unit, t, job.rest),
            ) && (a - b).abs() > 1e-9
            {
                return Err(format!(
                    "macro{} plays {b} at {t} s, outside the range, where it played {a}",
                    p.param + 1
                ));
            }
        }
        let mut inside = sample_times(&job.curve);
        inside.retain(|t| *t >= p.from_s && *t < p.to_s);
        for t in inside {
            if let (Ok((a, _)), Ok((b, _))) = (
                rpp_env::value_after(&job.curve, t, job.rest),
                rpp_env::value_after(&unit, t, job.rest),
            ) && (a - b).abs() > 1e-9
            {
                return Err(format!(
                    "macro{} plays {b} at {t} s, where the performance has {a}",
                    p.param + 1
                ));
            }
        }
    }
    Ok(after)
}

#[expect(
    clippy::too_many_lines,
    reason = "read, place, plan, write, read back and say what happened, in order"
)]
pub fn run(a: &Args) -> Res {
    let receipt = a.performance.as_deref().map(read_receipt).transpose()?;
    if receipt.is_none() && a.at.is_none() {
        return Err(error::usage(
            "bad_at",
            "where does the performance start in the project? neither --performance nor --at was given",
            "give --performance <fx-guid>.receipt.json (the capture's receipt), or --at TIME (its time 0 in project seconds)",
        ));
    }
    let p = read(&a.project)?;
    let k = pick(
        &p,
        a.fx.as_deref()
            .or(receipt.as_ref().map(|r| r.instance.fx_guid.as_str())),
    )?;
    refuse_in_container(&p, k)?;
    let inst = &p.instances[k];
    // F7: the points are project times, which only a track's and the master's chain play them in.
    if !matches!(inst.chain, "track" | "master") {
        let why = match inst.chain {
            "take" => {
                "REAPER counts a take FX envelope's times from the item's start, and automate writes project times"
            }
            "chain" => "an FX chain file has no project time to write points in",
            _ => {
                "only a track's or the master's FX chain plays envelopes in project time, which automate writes"
            }
        };
        return Err(error::usage(
            "not_on_a_track",
            format!("instance {} is in the {} chain: {why}", k + 1, inst.chain),
            "automate an instance in a track's (or the master's) FX chain: move enth there in REAPER and save; nothing was written",
        ));
    }
    let bare = |g: &str| g.trim().trim_matches(['{', '}']).to_ascii_uppercase();
    if let Some(r) = &receipt
        && inst
            .fx_guid
            .as_deref()
            .is_none_or(|g| bare(g) != bare(&r.instance.fx_guid))
    {
        return Err(error::usage(
            "other_instance",
            format!(
                "the receipt is of instance {}, not of instance {} ({})",
                r.instance.fx_guid,
                k + 1,
                inst.fx_guid.as_deref().unwrap_or("no GUID")
            ),
            "give the receipt of this instance, or leave --fx out (the receipt names its instance)",
        ));
    }
    let (patch, _) = patchio::parse(inst.patch.as_bytes(), "the project's patch")?;
    let (file, perf) = read_perf(&a.perf)?;
    let mut notes: Vec<String> = Vec::new();
    let time0 = match (&receipt, &a.at) {
        (Some(r), _) => r.window.start_s,
        (None, Some(t)) => time_flag("at", "bad_at", t)?,
        (None, None) => unreachable!("checked above"),
    };
    if time0 < 0.0 {
        return Err(error::usage(
            "bad_at",
            format!("the performance would start at {time0} s, before the project's start"),
            "give --at 0 or later",
        ));
    }
    if let Some(r) = &receipt {
        if (r.window.dur_s - perf.dur_s).abs() > 1e-3 {
            notes.push(format!(
                "the performance is {} s long and the receipt's window {} s: is it this capture's? (a gesture keeps the capture's length)",
                perf.dur_s, r.window.dur_s
            ));
        }
        if r.fingerprints.patch != inst.fingerprint() {
            notes.push(format!(
                "the capture was made with patch {}; the instance has {} now",
                r.fingerprints.patch,
                inst.fingerprint()
            ));
        }
    }
    let end0 = ns(time0 + perf.dur_s);
    let from = match &a.from {
        Some(t) => ns(time_flag("from", "bad_range", t)?),
        None => ns(time0),
    };
    let to = match &a.to {
        Some(t) => ns(time_flag("to", "bad_range", t)?),
        None => end0,
    };
    if from < ns(time0) - 1e-9 || to > end0 + 1e-9 || to <= from {
        return Err(error::usage(
            "bad_range",
            format!(
                "--from {from} --to {to}: the range must lie inside the performance ({} to {end0} s) and end after it starts",
                ns(time0)
            ),
            "leave --from and --to out to write the whole performance",
        ));
    }

    // Which macros.
    let moved: Vec<MacroIndex> = (0..enth_patch::model::MACROS)
        .filter_map(MacroIndex::new)
        .filter(|i| {
            perf.controls
                .iter()
                .any(|m| m.control == Controller::Macro(*i))
        })
        .collect();
    let wheel = perf
        .controls
        .iter()
        .filter(|m| m.control == Controller::ModWheel)
        .count();
    if wheel > 0 {
        notes.push(format!(
            "the mod wheel's {wheel} move(s) are MIDI CC 1 in REAPER's items: not written"
        ));
    }
    let chosen = if a.controls.is_empty() {
        moved.clone()
    } else {
        parse_controls(&patch, &a.controls)?
    };
    if let Some(i) = chosen.iter().find(|i| !moved.contains(i)) {
        return Err(error::usage(
            "no_moves",
            format!("the performance has no moves of macro{}", i.one_based()),
            format!(
                "it moves {}",
                if moved.is_empty() {
                    "no macro".to_owned()
                } else {
                    moved
                        .iter()
                        .map(|m| format!("macro{}", m.one_based()))
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            ),
        ));
    }
    if chosen.is_empty() {
        return Err(error::usage(
            "no_moves",
            "the performance moves no macro: there is nothing to write",
            "give a performance with macro moves (enth gesture --out DIR writes gesture.perf.json)",
        ));
    }
    let left_out: Vec<String> = moved
        .iter()
        .filter(|m| !chosen.contains(m))
        .map(|m| format!("macro{}", m.one_based()))
        .collect();
    if !left_out.is_empty() {
        notes.push(format!(
            "{} also move(s) in the performance and are left as the project has them (not in --controls)",
            left_out.join(", ")
        ));
    }

    // Plan each envelope.
    let envs = rpp_env::envelopes(&p.text, inst);
    let mut jobs: Vec<Job> = Vec::new();
    for &index in &chosen {
        let param = index.get();
        let rest = patch.macros.get(param).map_or(0.0, |m| f64::from(m.value));
        let moves: Vec<(f64, f64, bool)> = perf
            .controls
            .iter()
            .filter(|m| m.control == Controller::Macro(index))
            .map(|m| (m.time_s, m.value, m.ramp))
            .collect();
        let curve_rel = rpp_env::points_of_moves(&moves, rest);
        let new_rel = rpp_env::restrict(&curve_rel, ns(from - time0), ns(to - time0), rest);
        let shift = |q: &Pt| Pt {
            t: ns(time0 + q.t),
            ..*q
        };
        let mut new: Vec<Pt> = new_rel.iter().map(shift).collect();
        // The edges exactly, whatever the float sum gave.
        if let Some(f) = new.first_mut() {
            f.t = from;
        }
        for q in &mut new {
            q.t = q.t.clamp(from, to);
        }
        let old = rpp_env::find(&envs, param).map_err(|e| env_error(&e, &p.name))?;
        let planned = rpp_env::plan(param, old, &new, from, to, rest, a.replace)
            .map_err(|e| env_error(&e, &p.name))?;
        if planned.inactive {
            notes.push(format!(
                "macro{}'s envelope is inactive in REAPER: the points written do not play until it is made active",
                index.one_based()
            ));
        }
        if !patch
            .routes
            .iter()
            .any(|r| r.src == ModSource::Macro(index))
        {
            notes.push(format!(
                "macro{} drives nothing in the instance's patch: its envelope moves nothing until a route starts at it (a gesture's carrier: apply its played.patch.json with enth rpp apply first)",
                index.one_based()
            ));
        }
        jobs.push(Job {
            index,
            new,
            curve: curve_rel.iter().map(shift).collect(),
            old: old.map(rpp_env::Envelope::unit_pts).unwrap_or_default(),
            rest,
            moves: moves.len(),
            created: old.is_none(),
            planned,
        });
    }
    let plans: Vec<Planned> = jobs.iter().map(|j| j.planned.clone()).collect();
    let written = rpp_env::write(&p.text, inst, &plans).map_err(|e| env_error(&e, &p.name))?;
    let verify_failed = |why: String| {
        error::failed(
            "verify_failed",
            format!("the written project would not be right: {why}"),
            "nothing was written; report this with the project and the performance",
        )
    };
    let after = verify(&p.text, &written, k, &jobs).map_err(verify_failed)?;
    let new_inst = &after[k];

    // Where it goes.
    let fingerprint_before = inst.fingerprint();
    let fingerprint = new_inst.fingerprint();
    let (out, backup, plan_file) = if a.live {
        let guid = inst.fx_guid.as_deref().ok_or_else(|| {
            error::usage(
                "no_guid",
                format!("instance {} has no FX GUID in {}", k + 1, p.name),
                "save the project from REAPER again (REAPER writes an FXID for every FX)",
            )
        })?;
        let dir = a.exchange_dir.clone().unwrap_or_else(|| {
            a.project
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("enth-exchange")
        });
        std::fs::create_dir_all(&dir).map_err(|e| error::write_failed(&patchio::show(&dir), &e))?;
        let path = dir.join(format!(
            "{}.automation.json",
            guid.trim_matches(['{', '}']).to_ascii_lowercase()
        ));
        let plan = RppAutomationPlan {
            schema: ids::RPP_AUTOMATION.to_owned(),
            fx_guid: guid.to_owned(),
            base: fingerprint_before.clone(),
            written_at: super::journal::now_utc(),
            performance: patchio::show(&a.perf),
            perf_fingerprint: crate::capture::perf_fingerprint(&file),
            from_s: from,
            to_s: to,
            replace: a.replace,
            envelopes: jobs
                .iter()
                .map(|j| AutomationPlanEnvelope {
                    // The new points alone: the action joins the live envelope itself.
                    param_index: j.planned.param,
                    control: format!("macro{}", j.index.one_based()),
                    points: j
                        .new
                        .iter()
                        .map(|q| [q.t, q.v, f64::from(q.shape)])
                        .collect(),
                })
                .collect(),
        };
        let text = serde_json::to_string_pretty(&plan).unwrap_or_else(|e| unreachable!("{e}"));
        std::fs::write(&path, format!("{text}\n"))
            .map_err(|e| error::write_failed(&patchio::show(&path), &e))?;
        // Lane FXA (review F6): where the plan went, and where the action will look for it.
        notes.push(format!(
            "the plan is in {}: \"enth: write automation\" reads <fx-guid>.automation.json from the folder REAPER's ExtState enth/exchange_dir names when that is set (a sandboxed REAPER's setup sets it), else from enth-exchange beside the open project, else from REAPER's resource folder; give --exchange-dir that folder when it is not this one. The action refuses the plan once the instance's patch is no longer {fingerprint_before}, and renames a plan it wrote to <fx-guid>.automation.done.json",
            patchio::show(&dir)
        ));
        (None, None, Some(patchio::show(&path)))
    } else {
        let out = if a.in_place {
            a.project.clone()
        } else {
            let out = a.out.clone().unwrap_or_else(|| default_copy(&a.project));
            if same_file(&out, &a.project) {
                return Err(error::usage(
                    "same_file",
                    format!("--out {} is the project itself", patchio::show(&out)),
                    "automate writes a copy; give another --out, or --in-place to write the project (close it in REAPER first)",
                ));
            }
            if out.exists() && !a.overwrite {
                return Err(error::usage(
                    "out_exists",
                    format!("{} exists", patchio::show(&out)),
                    "give another --out, or --overwrite to replace it",
                ));
            }
            out
        };
        let backup = if a.in_place {
            Some(write_backup(&a.project, p.text.as_bytes())?)
        } else {
            None
        };
        std::fs::write(&out, written.as_bytes())
            .map_err(|e| error::write_failed(&patchio::show(&out), &e))?;
        let on_disk = std::fs::read_to_string(&out)
            .map_err(|e| error::write_failed(&patchio::show(&out), &e))?;
        if on_disk != written {
            return Err(error::failed(
                "verify_failed",
                format!("{} does not read back as written", patchio::show(&out)),
                "check the disk and write again",
            ));
        }
        (
            Some(patchio::show(&out)),
            backup.as_deref().map(patchio::show),
            None,
        )
    };
    if fingerprint != fingerprint_before {
        notes.push(format!(
            "the instance's fingerprint is {fingerprint} now (was {fingerprint_before}): a macro that gained an envelope is REAPER's to set, and the fingerprint leaves its value out; the next enth rpp apply checks the new one"
        ));
    }
    let envelopes: Vec<AutomateEnvelopeOut> = jobs
        .iter()
        .map(|j| {
            let m = patch.macros.get(j.planned.param);
            AutomateEnvelopeOut {
                control: format!("macro{}", j.index.one_based()),
                name: m.and_then(|m| m.name.clone()),
                routes: patch
                    .routes
                    .iter()
                    .filter(|r| r.src == ModSource::Macro(j.index))
                    .map(|r| format!("{} {:+}%", r.dst, r.depth))
                    .collect(),
                param_index: j.planned.param,
                ident: rpp_env::param_ident(j.planned.param).unwrap_or_default(),
                created: j.created,
                moves: j.moves,
                points: j.planned.points.len(),
                shapes: "exact".to_owned(),
                replaced: j.planned.removed,
                kept_before: j.planned.kept_before,
                kept_after: j.planned.kept_after,
                joins: j
                    .planned
                    .joins
                    .iter()
                    .map(|x| AutomateJoinOut {
                        edge: x.edge.to_owned(),
                        at_s: x.at_s,
                        outside: x.outside,
                        inside: x.inside,
                    })
                    .collect(),
            }
        })
        .collect();
    let lead_in = receipt
        .as_ref()
        .is_some_and(|r| from < r.span.start_s - 5e-4);
    let fx = inst.fx_guid.clone().unwrap_or_else(|| format!("{}", k + 1));
    let hint = match (&out, &plan_file) {
        (_, Some(plan)) => format!(
            "in REAPER, select the instance's track (or click its window) and run \"enth: write automation\" (scripts/reaper/enth_write_automation.lua): it writes {plan} as one undo point"
        ),
        (Some(o), _) => format!(
            "open {o} in REAPER (File > Open) to hear it; a new capture of the span (\"enth: export patch\" with the same time selection) gives back these moves; enth rpp apply on it checks --fingerprint {fingerprint} --fx {fx}"
        ),
        (None, None) => String::new(),
    };
    Ok(Reply::exact(&RppAutomateOut {
        schema: ids::RPP_AUTOMATE.to_owned(),
        project: p.name.clone(),
        performance: AutomatePerfOut {
            file: patchio::show(&a.perf),
            fingerprint: crate::capture::perf_fingerprint(&file),
            dur_s: perf.dur_s,
            receipt: a.performance.as_deref().map(patchio::show),
        },
        instance: instance_out(k, new_inst),
        time0_s: time0,
        range: AutomateRangeOut {
            from_s: from,
            to_s: to,
            lead_in,
        },
        envelopes,
        fingerprint_before,
        fingerprint,
        out,
        backup,
        plan: plan_file,
        verified: true,
        notes,
        hint,
    }))
}
