//! **Owner: lane CAP** (2026-12-14). `enth rpp audition`: a passage of a REAPER project rendered by REAPER itself,
//! with the project's patch and with candidates, as the synth alone, its track or the mix, handed to `enth audition`
//! as aligned, labelled clips (docs/agent-cli.md, "A passage rendered by REAPER").
//!
//! ```text
//! enth rpp audition PROJECT.rpp [CANDIDATE.patch.json …] [--fx N|{GUID}] --start S --end E [--pre S] [--tail S]
//!                   [--sources synth,track,mix] [--labels A,B] (--reaper PATH | --reaper-command 'TEMPLATE {project}')
//!                   [--wine] [--path-map POSIX=WINDOWS …] [--reaper-config FILE.ini] [--timeout S] [--render-rate HZ]
//!                   [--performance RECEIPT.json|PERF.json] [--rate HZ] [--no-match] --out DIR [--overwrite]
//!                   [--keep-copies]
//! ```
//!
//! With `--performance RECEIPT.json` (lane DOG), `--fx`, `--start` and `--end` default to the receipt's instance and
//! span, and `--pre` to its lead-in when that is longer than the default, so the renders start where the performance
//! does; a note says where its time 0 sits in them.
//!
//! The safe route: the project is read and never written. For every patch (the baseline, the project's own, first)
//! and source, a copy of the project is written beside it (where its relative media paths still resolve) with the
//! patch in the instance (`rpp::write_patch_with_range`, as `enth rpp apply` writes it: a candidate that proposes a
//! bend range is rendered with the instance's range set to it, lane SFU, while the baseline keeps the project's) and
//! its render settings set by `crate::rpp_render`; REAPER renders the copy from its command line (`-nosplash -newinst -renderproject COPY`, or the
//! caller's template) into `DIR/renders/`, the copy is removed, and the files go to `enth audition` with their
//! `--signals` and one window. The project's bytes are read again at the end (`project_unchanged`).
//!
//! The output is saved in `DIR` as `rpp-audition.json` too, with the patches' fingerprints and, given
//! `--performance`, the performance's: `enth rpp check` (`cmd/rpp_check.rs`) sets them against the project later.
//!
//! A Windows REAPER under Wine (`--wine`, `--path-map`; lane EXC, 2026-12-15) is given Windows paths: the copy's and
//! the render folder in it ([`PathMap`]). It writes into the same folder seen through the prefix's drive, so the
//! renders are read back from here.
//!
//! **Errors:** exit 2 `no_reaper`, `bad_template`, `bad_path_map`, `unmapped_path`, `bad_span`, `bad_sources`,
//! `bad_labels`, `too_many_candidates`, `not_on_a_track`, `out_exists`, `bad_timeout`, `bad_rate`, `which_fx`,
//! `unknown_fx`, `other_instance`; exit 3 `bad_performance`; exit 3 `bad_rpp`,
//! `no_instance`, `in_container`, a candidate's own codes; exit 4 `render_failed`, `render_timeout`, `write_failed`, `verify_failed`;
//! exit 5 `file_not_found`; `enth audition`'s own.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::rpp::{Project, instance_out, pick, read, refuse_in_container};
use super::{Reply, Res, audition, common};
use crate::error::{self, CliError};
use crate::patchio;
use crate::perf::{PerfArgs, parse_time};
use crate::rpp::{self, Instance};
use crate::rpp_played;
use crate::rpp_render::{self, PathMap, Plan, Source};
use crate::schema::{
    AuditionOut, HostClipOut, HostPatchOut, HostPerfOut, HostRendersOut, HostSourceOut,
    HostSpanOut, HostWindowOut, PerfFile, PerfFromReaperOut, PlayedOut, RppAuditionOut, ids,
};

/// The file every audition leaves in its `--out` (this command's output): what `enth rpp check` reads.
pub const RECORD: &str = "rpp-audition.json";

/// Two spans are the same to the half millisecond (REAPER's time selection and a typed time differ in the last bits).
pub(super) fn same_span(a: &HostSpanOut, b: &HostSpanOut) -> bool {
    (a.start_s - b.start_s).abs() <= 5e-4 && (a.end_s - b.end_s).abs() <= 5e-4
}

/// An FX GUID without braces, upper case.
pub(super) fn bare_guid(g: &str) -> String {
    g.trim().trim_matches(['{', '}']).to_ascii_uppercase()
}

/// `--performance`: a receipt (`enth.perf-from-reaper/1`, for the instance `guid` when it has one) or a performance
/// file (`enth.perf/1`), and its fingerprint.
pub(super) fn read_performance(path: &Path, guid: Option<&str>) -> Result<HostPerfOut, CliError> {
    let bytes = patchio::read_bytes(path)?;
    let shown = patchio::show(&absolute(path));
    let bad = |why: String| {
        error::invalid(
            "bad_performance",
            format!("{shown}: {why}"),
            "give the receipt the export action wrote with a time selection (<fx-guid>.receipt.json) or an enth.perf/1 file",
        )
        .in_file(shown.clone())
    };
    let v: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| bad(format!("not JSON: {e}")))?;
    match v.get("schema").and_then(serde_json::Value::as_str) {
        Some(ids::PERF_FROM_REAPER) => {
            let r: PerfFromReaperOut = serde_json::from_value(v)
                .map_err(|e| bad(format!("not a receipt this reads: {e}")))?;
            if let Some(g) = guid
                && bare_guid(g) != bare_guid(&r.instance.fx_guid)
            {
                return Err(error::usage(
                    "other_instance",
                    format!(
                        "{shown} is a receipt of instance {}, not {g}",
                        r.instance.fx_guid
                    ),
                    "give the receipt the export action wrote for this instance (named after its FX GUID)",
                ));
            }
            Ok(HostPerfOut {
                from: "receipt".to_owned(),
                file: shown,
                fingerprint: r.fingerprints.perf,
                span: Some(HostSpanOut {
                    start_s: r.span.start_s,
                    end_s: r.span.end_s,
                }),
                patch_fingerprint: Some(r.fingerprints.patch),
            })
        }
        Some(ids::PERF) | None => {
            let f: PerfFile = serde_json::from_value(v)
                .map_err(|e| bad(format!("not an enth.perf/1 performance: {e}")))?;
            Ok(HostPerfOut {
                from: "perf".to_owned(),
                file: shown,
                fingerprint: crate::capture::perf_fingerprint(&f),
                span: None,
                patch_fingerprint: None,
            })
        }
        Some(other) => Err(bad(format!(
            "its schema is {other}: neither a receipt nor a performance"
        ))),
    }
}

/// What a receipt says about time (lane DOG): its span and where its performance starts, in project seconds.
#[derive(Clone, Copy)]
struct ReceiptTimes {
    span: (f64, f64),
    /// The performance's start (its time 0), the span's start less the lead-in.
    perf_start_s: f64,
    lead_in_s: f64,
}

/// The span, lead-in and instance of `--performance` when it is a receipt (`None` for a performance file or anything
/// else: [`read_performance`] gives the errors later).
fn receipt_times(path: &Path) -> (Option<ReceiptTimes>, Option<String>) {
    let Ok(bytes) = std::fs::read(path) else {
        return (None, None);
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return (None, None);
    };
    if v.get("schema").and_then(serde_json::Value::as_str) != Some(ids::PERF_FROM_REAPER) {
        return (None, None);
    }
    let num = |a: &str, b: &str| {
        v.get(a)
            .and_then(|x| x.get(b))
            .and_then(serde_json::Value::as_f64)
    };
    let guid = v
        .get("instance")
        .and_then(|i| i.get("fx_guid"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned);
    let times = match (
        num("span", "start_s"),
        num("span", "end_s"),
        num("window", "start_s"),
        v.get("lead_in_s").and_then(serde_json::Value::as_f64),
    ) {
        (Some(a), Some(b), Some(w), Some(l)) => Some(ReceiptTimes {
            span: (a, b),
            perf_start_s: w,
            lead_in_s: l,
        }),
        _ => None,
    };
    (times, guid)
}

/// At most this many candidates beside the baseline.
pub const MAX_CANDIDATES: usize = 3;
/// `--pre` and `--tail` when not given (s).
pub const DEFAULT_PRE_S: f64 = 0.5;
pub const DEFAULT_TAIL_S: f64 = 1.5;
/// The longest `--pre` or `--tail` (s).
const MAX_MARGIN_S: f64 = 10.0;

/// `enth rpp audition`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent command-line switches (--wine, --no-match, --overwrite, --keep-copies)"
)]
pub struct Args {
    /// The project (`.rpp`) REAPER saved. It is read, never written.
    #[arg(value_name = "PROJECT.rpp")]
    pub project: PathBuf,
    /// Up to three candidate patches, each rendered in the instance's place (none: the project's patch alone).
    #[arg(value_name = "CANDIDATE.patch.json")]
    pub candidates: Vec<PathBuf>,
    /// Which instance: its number in `enth rpp list` (from 1) or its FX GUID (`{…}`). Needed when there are several,
    /// unless `--performance` is a receipt (its instance).
    #[arg(long, value_name = "N|{GUID}")]
    pub fx: Option<String>,
    /// The passage's start in the project (`12.5`, `12.5s`, `800ms`). Default: the span of the `--performance`
    /// receipt.
    #[arg(long, value_name = "TIME")]
    pub start: Option<String>,
    /// The passage's end in the project. Default: the span of the `--performance` receipt.
    #[arg(long, value_name = "TIME")]
    pub end: Option<String>,
    /// Render this much before the start, so the window starts before the passage (default 0.5 s, or the receipt's
    /// lead-in when it is longer, so a note held into the passage sounds from its own note-on; at most 10 s).
    #[arg(long, value_name = "TIME")]
    pub pre: Option<String>,
    /// Render this much after the end, so the window carries the release and the effects' tails (default 1.5 s).
    #[arg(long, value_name = "TIME")]
    pub tail: Option<String>,
    /// What to render, comma-separated: `synth` (the instance's track with the FX after it bypassed), `track` (the
    /// track as it is), `mix` (the master mix). Default: all three (`synth` is left out when no FX follows the
    /// instance: it would be the track).
    #[arg(long, value_name = "synth,track,mix")]
    pub sources: Option<String>,
    /// The candidates' labels, comma-separated, one each (default: their file names). The project's is `baseline`.
    #[arg(long, value_name = "A,B,...")]
    pub labels: Option<String>,
    /// The REAPER binary to run (`reaper`, a path): run as `REAPER -nosplash -newinst -renderproject COPY`.
    #[arg(long, value_name = "PATH", conflicts_with = "reaper_command")]
    pub reaper: Option<PathBuf>,
    /// A shell command that renders a project, `{project}` standing for the copy's path (quoted for `sh`): for a
    /// REAPER that needs a wrapper (a display, a Wine prefix). It must start a new REAPER (`-newinst`), never send the
    /// file to a running one.
    #[arg(long, value_name = "TEMPLATE")]
    pub reaper_command: Option<String>,
    /// The REAPER is a Windows REAPER under Wine: give it Windows paths (the copy's and the render folder in it), `/`
    /// as `Z:\` (Wine's default drive) unless `--path-map` says otherwise.
    #[arg(long)]
    pub wine: bool,
    /// `POSIX=WINDOWS`: a folder of this system as the Wine prefix's drives see it (`/media/songs=D:\songs`), for a
    /// prefix without the default `Z:` drive or with the songs on another one; repeatable, the longest folder first.
    /// Implies `--wine`.
    #[arg(long, value_name = "POSIX=WINDOWS")]
    pub path_map: Vec<String>,
    /// Run REAPER with this configuration file (`-cfgfile`): its folder is REAPER's resource folder for the renders,
    /// so the REAPER in use keeps its recent-projects list, recent FX and window places (each render otherwise adds
    /// its copy to that list). Keep one such folder with a copy of `reaper.ini` (for the plugin folders); REAPER fills
    /// it with its default resources on the first run. With `--reaper-command`, the template says where it goes:
    /// `{config}`.
    #[arg(long, value_name = "FILE.ini")]
    pub reaper_config: Option<PathBuf>,
    /// The performance the clips are made against: the receipt the export action writes with a time selection
    /// (`<fx-guid>.receipt.json`, `enth perf from-reaper`'s) or an `enth.perf/1` file. Its fingerprint is recorded, so
    /// `enth rpp check` can tell later whether the playing changed (REAPER renders the project's own playing either
    /// way).
    #[arg(long, value_name = "RECEIPT.json|PERF.json")]
    pub performance: Option<PathBuf>,
    /// Give up on one REAPER run after this many seconds, ending its process group (default 120).
    #[arg(long, value_name = "SECONDS", default_value_t = 120)]
    pub timeout: u64,
    /// The renders' sample rate (Hz, 8000 to 192000; default 48000).
    #[arg(long, value_name = "HZ", default_value_t = 48_000)]
    pub render_rate: u32,
    /// The clips' sample rate (`enth audition --rate`).
    #[arg(long, value_name = "HZ", default_value_t = crate::listen::DEFAULT_RATE)]
    pub rate: u32,
    /// Keep the renders' own levels in the clips (when level is the question): `enth audition --no-match`.
    #[arg(long)]
    pub no_match: bool,
    /// The folder for the clips, the manifest and REAPER's files (made when missing; it must be empty).
    #[arg(long, value_name = "DIR")]
    pub out: PathBuf,
    /// Use `--out` even when it holds files (they may be replaced).
    #[arg(long)]
    pub overwrite: bool,
    /// Keep the copies REAPER rendered (beside the project, `PROJECT.enth-audition-N.rpp`).
    #[arg(long)]
    pub keep_copies: bool,
}

/// How REAPER is run.
enum Reaper<'a> {
    Binary(&'a Path),
    Template(&'a str),
}

impl Reaper<'_> {
    fn shown(&self) -> String {
        match self {
            Reaper::Binary(p) => patchio::show(p),
            Reaper::Template(t) => (*t).to_owned(),
        }
    }

    /// The command for one copy, `copy` the copy's path and `config` the `--reaper-config` file as REAPER is to be
    /// given them ([`PathMap::path`]). A template runs through `sh -c` with the paths in `sh`'s single quotes, and on
    /// Windows through `cmd` with the paths in environment variables (`rpp_render::cmd_line`, F13 of the second
    /// review: built for Windows by construction, not run there).
    #[cfg_attr(
        not(windows),
        expect(
            clippy::unnecessary_wraps,
            reason = "only the Windows template can fail (a path cmd cannot take)"
        )
    )]
    fn command(&self, copy: &str, config: Option<&str>) -> Result<Command, CliError> {
        match self {
            Reaper::Binary(p) => {
                let mut c = Command::new(p);
                if let Some(cfg) = config {
                    c.arg("-cfgfile").arg(cfg);
                }
                c.args(["-nosplash", "-newinst", "-renderproject"])
                    .arg(copy);
                Ok(c)
            }
            #[cfg(windows)]
            Reaper::Template(t) => {
                use std::os::windows::process::CommandExt as _;
                let (line, env) = rpp_render::cmd_line(t, copy, config).map_err(|why| {
                    error::usage(
                        "unmapped_path",
                        why,
                        "cmd cannot be given that path: use --reaper PATH, or another folder",
                    )
                })?;
                let mut c = Command::new("cmd");
                // As it is: Rust's own quoting of an argument writes \", which cmd does not read as a quote.
                c.raw_arg(rpp_render::cmd_arguments(&line));
                c.envs(env);
                Ok(c)
            }
            #[cfg(not(windows))]
            Reaper::Template(t) => {
                let mut line = rpp_render::command_line(t, copy);
                if let Some(cfg) = config {
                    line = line.replace("{config}", &rpp_render::sh_quoted(cfg));
                }
                let mut c = Command::new("sh");
                c.arg("-c").arg(line);
                Ok(c)
            }
        }
    }
}

fn seconds(flag: &str, text: &str) -> Result<f64, CliError> {
    parse_time(text).map_err(|_| {
        error::usage(
            "bad_span",
            format!("--{flag} {text}: not a time"),
            "give seconds (12.5), 12.5s or 800ms",
        )
    })
}

/// The sources asked for, in the order synth, track, mix.
fn sources(text: Option<&str>) -> Result<Vec<Source>, CliError> {
    let Some(text) = text else {
        return Ok(vec![Source::Synth, Source::Track, Source::Mix]);
    };
    let mut out = Vec::new();
    for word in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let s = Source::parse(word).ok_or_else(|| {
            error::usage(
                "bad_sources",
                format!("--sources: '{word}' is not a source"),
                "synth (the track with the FX after the instance bypassed), track (as it is), mix (the master)",
            )
            .suggest(error::nearest(word, ["synth", "track", "mix"]))
        })?;
        if !out.contains(&s) {
            out.push(s);
        }
    }
    if out.is_empty() {
        return Err(error::usage(
            "bad_sources",
            "--sources names no source",
            "synth, track, mix, comma-separated",
        ));
    }
    out.sort_by_key(|s| match s {
        Source::Synth => 0,
        Source::Track => 1,
        Source::Mix => 2,
    });
    Ok(out)
}

fn labels(text: Option<&str>, candidates: &[PathBuf]) -> Result<Vec<String>, CliError> {
    let given: Vec<String> = match text {
        Some(t) => t.split(',').map(|l| l.trim().to_owned()).collect(),
        None => candidates
            .iter()
            .map(|p| {
                let name = p
                    .file_name()
                    .map_or_else(|| patchio::show(p), |n| n.to_string_lossy().into_owned());
                name.strip_suffix(".patch.json")
                    .or_else(|| name.strip_suffix(".json"))
                    .unwrap_or(&name)
                    .to_owned()
            })
            .collect(),
    };
    let bad = |why: String| {
        error::usage(
            "bad_labels",
            why,
            "one label per candidate, comma-separated, none empty, none twice, not `baseline`: --labels brighter,darker",
        )
    };
    if given.len() != candidates.len() {
        return Err(bad(format!(
            "--labels names {} of {} candidates",
            given.len(),
            candidates.len()
        )));
    }
    for (i, l) in given.iter().enumerate() {
        if l.is_empty() || l == "baseline" || given[..i].contains(l) {
            return Err(bad(format!(
                "label '{l}' is empty, `baseline` or given twice"
            )));
        }
    }
    Ok(given)
}

/// The copy's path for render `n`: beside the project, so its relative media paths resolve.
fn copy_path(project: &Path, n: usize) -> PathBuf {
    let stem = project
        .file_stem()
        .map_or_else(|| "project".into(), |s| s.to_string_lossy().into_owned());
    project.with_file_name(format!("{stem}.enth-audition-{}.rpp", n + 1))
}

fn absolute(p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir().map_or_else(|_| p.to_path_buf(), |d| d.join(p))
    }
}

/// One REAPER run: the command, its output in `log`, ended (with its process group) after `timeout`. `given` is the
/// copy's path as REAPER is given it.
fn launch(
    reaper: &Reaper<'_>,
    copy: &Path,
    given: (&str, Option<&str>),
    log: &Path,
    timeout: Duration,
) -> Result<f64, CliError> {
    let out =
        std::fs::File::create(log).map_err(|e| error::write_failed(&patchio::show(log), &e))?;
    let err = out
        .try_clone()
        .map_err(|e| error::write_failed(&patchio::show(log), &e))?;
    let mut command = reaper.command(given.0, given.1)?;
    command.stdin(Stdio::null()).stdout(out).stderr(err);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    let began = Instant::now();
    let mut child = command.spawn().map_err(|e| {
        error::failed(
            "render_failed",
            format!("cannot run REAPER ({}): {e}", reaper.shown()),
            "give the REAPER binary with --reaper PATH, or a command that runs it with --reaper-command",
        )
    })?;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if began.elapsed() < timeout => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) | Err(_) => {
                // Its own process group only: what this command started.
                #[cfg(unix)]
                {
                    let _ = Command::new("kill")
                        .args(["-KILL", "--", &format!("-{}", child.id())])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(error::failed(
                    "render_timeout",
                    format!(
                        "REAPER did not finish rendering {} in {} s; it was ended",
                        patchio::show(copy),
                        timeout.as_secs()
                    ),
                    format!(
                        "see its output in {}; a dialog (missing media or plugin) blocks a command-line render; or give a longer --timeout",
                        patchio::show(log)
                    ),
                ));
            }
        }
    }
    Ok(began.elapsed().as_secs_f64())
}

/// The one WAV REAPER wrote into `dir` (`given`: the folder as REAPER was given it).
fn rendered(
    dir: &Path,
    given: &str,
    log: &Path,
    reaper: &Reaper<'_>,
    paths: &PathMap,
) -> Result<PathBuf, CliError> {
    let mut wavs: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")))
                .collect()
        })
        .unwrap_or_default();
    wavs.sort();
    let shown = reaper.shown().to_ascii_lowercase();
    let why = if paths.is_windows() {
        format!(
            "; it was told to write into {given}: check that the Wine prefix's drives reach this folder (winecfg, Drives) and --path-map"
        )
    } else if shown.contains("wine") || shown.contains(".exe") {
        "; a Windows REAPER under Wine needs Windows paths: add --wine (and --path-map for drives other than Z:)"
            .to_owned()
    } else {
        String::new()
    };
    match wavs.len() {
        1 => Ok(wavs.remove(0)),
        n => Err(error::failed(
            "render_failed",
            format!(
                "REAPER wrote {n} WAV files into {}, not one",
                patchio::show(dir)
            ),
            format!(
                "see its output in {}; the REAPER given must support -renderproject (REAPER 6 or later){why}",
                patchio::show(log)
            ),
        )),
    }
}

/// One render: a patch, a source.
struct Job {
    patch: usize,
    source: Source,
    label: String,
}

#[expect(
    clippy::too_many_lines,
    reason = "check, read, render each copy, read back, audition and say what happened, in order"
)]
pub fn run(a: &Args) -> Res {
    // The flags first: a mistake costs no render.
    let reaper = match (&a.reaper, &a.reaper_command) {
        (Some(p), None) => Reaper::Binary(p),
        (None, Some(t)) if t.contains("{project}") => Reaper::Template(t),
        (None, Some(t)) => {
            return Err(error::usage(
                "bad_template",
                format!("--reaper-command '{t}' has no {{project}}"),
                "write {project} where the copy's path goes: --reaper-command 'reaper -nosplash -newinst -renderproject {project}'",
            ));
        }
        _ => {
            return Err(error::usage(
                "no_reaper",
                "which REAPER renders? none was given",
                "--reaper /path/to/reaper, or --reaper-command 'TEMPLATE {project}' for one that needs a wrapper",
            ));
        }
    };
    let mut maps = Vec::with_capacity(a.path_map.len());
    for m in &a.path_map {
        maps.push(PathMap::parse_map(m).map_err(|e| {
            error::usage(
                "bad_path_map",
                format!("--path-map {e}"),
                r"--path-map /media/songs=D:\songs: an absolute folder of this system, =, the same folder as the Wine prefix sees it (a drive letter and a path, or \\server\share)",
            )
        })?);
    }
    let paths = if a.wine || !maps.is_empty() {
        PathMap::wine(&maps)
    } else {
        PathMap::native()
    };
    if let Reaper::Template(t) = &reaper
        && a.reaper_config.is_some() != t.contains("{config}")
    {
        return Err(error::usage(
            "bad_template",
            if a.reaper_config.is_some() {
                format!("--reaper-command '{t}' has no {{config}} for --reaper-config")
            } else {
                format!("--reaper-command '{t}' has {{config}} and no --reaper-config gives it")
            },
            "write -cfgfile {config} where REAPER's options go, and give --reaper-config FILE.ini; or neither",
        ));
    }
    // A receipt (lane DOG) gives the span, the lead-in and the instance, so they need not be typed again.
    let (receipt, receipt_guid) = a.performance.as_deref().map_or((None, None), receipt_times);
    let (start, end) = match (&a.start, &a.end, &receipt) {
        (Some(s), Some(e), _) => (seconds("start", s)?, seconds("end", e)?),
        (None, None, Some(r)) => r.span,
        (s, e, Some(r)) => (
            s.as_deref().map_or(Ok(r.span.0), |t| seconds("start", t))?,
            e.as_deref().map_or(Ok(r.span.1), |t| seconds("end", t))?,
        ),
        _ => {
            return Err(error::usage(
                "bad_span",
                "which passage? neither --start and --end nor a receipt was given",
                "give --start and --end in project seconds, or --performance <fx-guid>.receipt.json (the export action's, made with a time selection), whose span they default to",
            ));
        }
    };
    // The receipt's lead-in counts only for its own span.
    let lead_in = receipt.filter(|r| {
        same_span(
            &HostSpanOut {
                start_s: r.span.0,
                end_s: r.span.1,
            },
            &HostSpanOut {
                start_s: start,
                end_s: end,
            },
        )
    });
    let pre = match (&a.pre, lead_in) {
        (Some(t), _) => seconds("pre", t)?,
        (None, Some(r)) if r.lead_in_s > DEFAULT_PRE_S => r.lead_in_s.min(MAX_MARGIN_S),
        (None, _) => DEFAULT_PRE_S,
    };
    let tail = a
        .tail
        .as_deref()
        .map_or(Ok(DEFAULT_TAIL_S), |t| seconds("tail", t))?;
    if end <= start {
        return Err(error::usage(
            "bad_span",
            format!("--end {end} s is not after --start {start} s"),
            "give the passage's start and end in project seconds",
        ));
    }
    if pre > MAX_MARGIN_S || tail > MAX_MARGIN_S {
        return Err(error::usage(
            "bad_span",
            format!("--pre and --tail are at most {MAX_MARGIN_S} s"),
            "0.5 s before and 1.5 s after suit most passages",
        ));
    }
    // To the nanosecond, as the copies hold them.
    let ns = |x: f64| (x * 1e9).round() / 1e9;
    let from = ns((start - pre).max(0.0));
    let to = ns(end + tail);
    let window_s = ns(to - from);
    if window_s > audition::MAX_WINDOW_S {
        return Err(error::usage(
            "bad_span",
            format!(
                "the window would be {window_s} s; a clip is at most {} s",
                audition::MAX_WINDOW_S
            ),
            "give a shorter passage (3 to 12 s suits a listener)",
        ));
    }
    if a.candidates.len() > MAX_CANDIDATES {
        return Err(error::usage(
            "too_many_candidates",
            format!(
                "{} candidates; at most {MAX_CANDIDATES} are rendered beside the baseline",
                a.candidates.len()
            ),
            "compare a few at a time",
        ));
    }
    if !(1..=3600).contains(&a.timeout) {
        return Err(error::usage(
            "bad_timeout",
            format!("--timeout {}: 1 to 3600 seconds", a.timeout),
            "120 s is plenty for a short passage",
        ));
    }
    if !(8000..=192_000).contains(&a.render_rate) {
        return Err(error::usage(
            "bad_rate",
            format!("--render-rate {}: 8000 to 192000 Hz", a.render_rate),
            "48000 is REAPER's usual",
        ));
    }
    let asked = sources(a.sources.as_deref())?;
    let names = labels(a.labels.as_deref(), &a.candidates)?;
    if a.out.exists()
        && !a.overwrite
        && std::fs::read_dir(&a.out).is_ok_and(|mut d| d.next().is_some())
    {
        return Err(error::usage(
            "out_exists",
            format!("{} holds files", patchio::show(&a.out)),
            "give an empty or new folder, or --overwrite",
        ));
    }

    // Every path REAPER is given, before anything is written: the copies beside the project, the render folders.
    let project_abs = absolute(&a.project);
    let out_dir = absolute(&a.out);
    let renders_dir = out_dir.join("renders");
    let unmapped = |e: String| {
        error::usage(
            "unmapped_path",
            format!("REAPER cannot be given {e}"),
            if paths.is_windows() {
                "a Windows REAPER needs every folder on the way to the project and --out to have names Windows allows; rename the folder or copy the project, or map the folder with --path-map"
            } else {
                "give the project and --out as paths of this system (UTF-8)"
            },
        )
    };
    paths
        .path(&copy_path(&project_abs, 0))
        .and_then(|_| paths.path(&renders_dir.join("01-baseline-synth")))
        .map_err(unmapped)?;
    let config = match &a.reaper_config {
        Some(c) => Some(paths.path(&absolute(c)).map_err(unmapped)?),
        None => None,
    };

    // The project, as it is now.
    let original = patchio::read_bytes(&a.project)?;
    let p: Project = read(&a.project)?;
    let k = pick(&p, a.fx.as_deref().or(receipt_guid.as_deref()))?;
    refuse_in_container(&p, k)?;
    let inst: &Instance = &p.instances[k];
    if inst.chain != "track" && asked.iter().any(|s| *s != Source::Mix) {
        return Err(error::usage(
            "not_on_a_track",
            format!(
                "instance {} is in the {} chain: it has no track to render alone",
                k + 1,
                inst.chain
            ),
            "--sources mix",
        ));
    }
    let (baseline, _) = patchio::parse(inst.patch.as_bytes(), "the project's patch")?;
    let mut notes: Vec<String> = Vec::new();
    // What the project plays the instance over the window (lane ENV): `enth rpp check` computes it again.
    let played = {
        let pl = rpp_played::played(&p.text, inst, from, to);
        PlayedOut {
            from_s: from,
            to_s: to,
            fingerprint: pl.fingerprint,
            envelopes: pl.envelopes,
            points: pl.points,
            items: pl.items,
            tracks: pl.tracks,
        }
    };
    // Where the performance's time 0 falls in the renders (lane ENV: a field, as well as the note below).
    let time0_s = lead_in.map(|r| ns(r.perf_start_s - from));
    let performance = match &a.performance {
        Some(f) => {
            let perf = read_performance(f, inst.fx_guid.as_deref())?;
            if let Some(span) = &perf.span
                && !same_span(
                    span,
                    &HostSpanOut {
                        start_s: start,
                        end_s: end,
                    },
                )
            {
                notes.push(format!(
                    "the performance was captured over {}-{} s and the clips cover {start}-{end} s: enth rpp check compares performances of the same span only",
                    span.start_s, span.end_s
                ));
            }
            if let Some(r) = lead_in {
                // Where the performance's time 0 sits in every render, for `enth phrase` and `enth gesture`.
                let at = ns(r.perf_start_s - from);
                if at >= -5e-4 {
                    let at = at.max(0.0);
                    notes.push(format!(
                        "the performance's time 0 ({} s in the project, {} s before the span) is {at} s into every render: give it to enth phrase as target_offset_s, or to enth gesture as --target RENDER.wav@{at}",
                        ns(r.perf_start_s),
                        ns(r.lead_in_s)
                    ));
                } else {
                    notes.push(format!(
                        "a note held into the span started {} s before it, before the window: REAPER plays it from the window's start (an attack the performance does not have), so the clips and the capture differ there; give --pre {} or more",
                        ns(r.lead_in_s),
                        ns(r.lead_in_s)
                    ));
                }
            }
            if let Some(fp) = &perf.patch_fingerprint
                && *fp != inst.fingerprint()
            {
                notes.push(format!(
                    "the performance was captured with patch {fp}; the project's instance has {}",
                    inst.fingerprint()
                ));
            }
            Some(perf)
        }
        None => None,
    };
    let mut patches = vec![HostPatchOut {
        label: "baseline".to_owned(),
        file: None,
        fingerprint: inst.fingerprint(),
        changes: Vec::new(),
        same_as_baseline: true,
    }];
    let mut texts = vec![None];
    // The bend range each patch proposes (ADR-0009 B): a candidate's renders take it, as `enth rpp apply` would.
    let mut ranges: Vec<Option<u8>> = vec![None];
    for (path, label) in a.candidates.iter().zip(&names) {
        let (patch, n) = patchio::load(path)?;
        ranges.push(patch.bend_range);
        notes.extend(n.into_iter().map(|x| format!("{label}: {x}")));
        let mut norm = patch.clone();
        norm.engine.clone_from(&baseline.engine);
        let ops = enth_patch::ops_between(&baseline, &norm);
        let changes = ops
            .as_ref()
            .map(|o| common::changes(&baseline, o))
            .unwrap_or_default();
        let json = patch.to_json();
        let same = {
            let mut named = norm.clone();
            named.meta.clone_from(&baseline.meta);
            named == baseline
        };
        if same {
            notes.push(format!(
                "{label} sounds the same as the baseline (only its name or engine version differs)"
            ));
        }
        patches.push(HostPatchOut {
            label: label.clone(),
            file: Some(patchio::show(&absolute(path))),
            fingerprint: inst.fingerprint_of(&json),
            changes,
            same_as_baseline: same,
        });
        texts.push(Some(json));
    }

    // The sources: what the synth render bypasses tells whether it differs from the track's.
    std::fs::create_dir_all(&renders_dir)
        .map_err(|e| error::write_failed(&patchio::show(&renders_dir), &e))?;
    let probe = |source: Source| {
        rpp_render::prepare(
            &p.text,
            inst,
            &Plan {
                dir: "",
                name: "render",
                start_s: from,
                end_s: to,
                sample_rate: a.render_rate,
                source,
            },
        )
        .map_err(|e| {
            error::invalid(
                "bad_rpp",
                format!("{}: {e}", p.name),
                "save the project from REAPER again",
            )
            .in_file(p.name.clone())
        })
    };
    let mut kept_sources = Vec::new();
    let mut alone_noted = false;
    let mut sources_out = Vec::new();
    for &s in &asked {
        let prepared = probe(s)?;
        if s == Source::Synth && prepared.bypassed.is_empty() {
            if asked.contains(&Source::Track) {
                notes.push(
                    "no FX follows the instance on its track: the synth would be the track, so it was rendered once, as `track`"
                        .to_owned(),
                );
                continue;
            }
            notes.push(
                "no FX follows the instance on its track: `synth` is the track as it is".to_owned(),
            );
        }
        if s != Source::Mix && !alone_noted {
            alone_noted = true;
            if prepared.track_muted {
                notes.push("the instance's track is muted in the project: its synth and track renders are silent".to_owned());
            }
            if prepared.no_master_send {
                notes.push("the instance's track does not send to its parent or the master: its synth and track renders are silent".to_owned());
            }
            if prepared.unsoloed > 0 {
                notes.push(format!(
                    "{} other track{} soloed in the project: the mix plays what REAPER plays (the soloed tracks), the synth and track renders unsolo them",
                    prepared.unsoloed,
                    if prepared.unsoloed == 1 { " is" } else { "s are" }
                ));
            }
            if prepared.undefeated > 0 {
                notes.push(format!(
                    "{} other track{} solo defeat on in the project (a return, click or guide track plays through any solo): the synth and track renders clear it, so only the instance's track is heard there; the mix plays it as the project does",
                    prepared.undefeated,
                    if prepared.undefeated == 1 { " has" } else { "s have" }
                ));
            }
        }
        sources_out.push(describe(s, &prepared, inst));
        kept_sources.push(s);
    }
    if let Some(c) = a.reaper_config.as_deref().filter(|c| !c.exists()) {
        notes.push(format!(
            "{} did not exist: REAPER made a new configuration there (its default plugin folders; the first run copies its resources, about 100 MB, and may scan plugins)",
            patchio::show(c)
        ));
    }
    if inst.bypassed || inst.offline {
        notes.push(format!(
            "the instance is {} in the project: every render of it is silent",
            if inst.offline { "offline" } else { "bypassed" }
        ));
    }
    if let Some(u) = &inst.patch_unloaded {
        notes.push(format!(
            "{}: {}",
            super::rpp::unloaded_text(u),
            if u.played_this() {
                "REAPER's renders load the saved state with the round or the lesson in it: the baseline is the patch it played, and a candidate with an experimental module is refused there too, so its render plays the plugin's init patch (not measured): end the round or the lesson and save first to hear one"
            } else if u.refused_in_round() {
                "REAPER's renders load the saved state with the round or the lesson in it, so expect the same refusal there (the baseline holds the refused patch, and a refused patch's render plays the plugin's init patch, not the round's or the lesson's; not measured): end the round or the lesson and save first"
            } else {
                "REAPER's renders load each patch afresh, so with that plugin build the baseline renders its init patch (and so does a candidate it cannot load), with a newer one the patch"
            }
        ));
    }
    if !inst.envelopes.is_empty() {
        notes.push(format!(
            "automation on {} plays in every render, over each patch: an envelope sets its parameter whatever the patch says",
            inst.envelopes.join(", ")
        ));
    }

    // The renders: each source's patches side by side.
    let mut jobs = Vec::new();
    for &s in &kept_sources {
        for (i, pt) in patches.iter().enumerate() {
            jobs.push(Job {
                patch: i,
                source: s,
                label: format!("{} {}", pt.label, s.name()),
            });
        }
    }
    let timeout = Duration::from_secs(a.timeout);
    let mut wavs = Vec::with_capacity(jobs.len());
    let mut copies = Vec::with_capacity(jobs.len());
    let mut times = Vec::with_capacity(jobs.len());
    // Per patch, what its copies did with the bend range it proposes: `Ok(range)` taken, `Err((range, why))` not.
    let mut range_taken: Vec<Option<Result<u8, (u8, String)>>> = vec![None; patches.len()];
    for (n, job) in jobs.iter().enumerate() {
        let slug = format!(
            "{:02}-{}-{}",
            n + 1,
            patches[job.patch]
                .label
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>(),
            job.source.name()
        );
        let dir = renders_dir.join(&slug);
        if dir.exists() {
            std::fs::remove_dir_all(&dir)
                .map_err(|e| error::write_failed(&patchio::show(&dir), &e))?;
        }
        std::fs::create_dir_all(&dir).map_err(|e| error::write_failed(&patchio::show(&dir), &e))?;
        let (with_patch, midi) = match &texts[job.patch] {
            None => (p.text.clone(), inst.midi),
            Some(json) => {
                let range = ranges[job.patch];
                let (text, refused) = rpp::write_patch_with_range(&p.text, inst, json, range)
                    .map_err(|e| {
                        error::invalid(
                            "bad_rpp",
                            format!("{}: {e}", p.name),
                            "save the project from REAPER again",
                        )
                        .in_file(p.name.clone())
                    })?;
                let midi = match (range, refused) {
                    (Some(r), None) => {
                        range_taken[job.patch] = Some(Ok(r));
                        rpp::Midi {
                            bend_range: r,
                            ..inst.midi
                        }
                    }
                    (Some(r), Some(why)) => {
                        range_taken[job.patch] = Some(Err((r, why)));
                        inst.midi
                    }
                    (None, _) => inst.midi,
                };
                (text, midi)
            }
        };
        let dir_text = paths.path(&dir).map_err(unmapped)?;
        let prepared = rpp_render::prepare(
            &with_patch,
            inst,
            &Plan {
                dir: &dir_text,
                name: "render",
                start_s: from,
                end_s: to,
                sample_rate: a.render_rate,
                source: job.source,
            },
        )
        .map_err(|e| {
            error::invalid(
                "bad_rpp",
                format!("{}: {e}", p.name),
                "save the project from REAPER again",
            )
        })?;
        // Read back before it is written: the instance holds the patch (and the range it was given), every instance
        // is where it was.
        let again = rpp::instances(&prepared.text).map_err(|e| {
            error::failed(
                "verify_failed",
                format!("the copy would not read back: {e}"),
                "nothing was rendered; report this with the project",
            )
        })?;
        let want = texts[job.patch].as_deref().unwrap_or(&inst.patch);
        if again.len() != p.instances.len()
            || again
                .get(k)
                .is_none_or(|x| x.patch != want || x.fx_guid != inst.fx_guid || x.midi != midi)
        {
            return Err(error::failed(
                "verify_failed",
                format!("the copy for {} would not hold its patch", job.label),
                "nothing was rendered; report this with the project",
            ));
        }
        let copy = copy_path(&project_abs, n);
        let given = paths.path(&copy).map_err(unmapped)?;
        if copy.exists() && !a.overwrite {
            return Err(error::usage(
                "out_exists",
                format!(
                    "{} exists (a copy an earlier run kept?)",
                    patchio::show(&copy)
                ),
                "remove it, or --overwrite",
            ));
        }
        std::fs::write(&copy, prepared.text.as_bytes())
            .map_err(|e| error::write_failed(&patchio::show(&copy), &e))?;
        let log = renders_dir.join(format!("{slug}.log"));
        let ran = launch(&reaper, &copy, (&given, config.as_deref()), &log, timeout);
        if !a.keep_copies {
            let _ = std::fs::remove_file(&copy);
        }
        times.push(ran?);
        wavs.push(rendered(&dir, &dir_text, &log, &reaper, &paths)?);
        copies.push(a.keep_copies.then(|| patchio::show(&copy)));
    }
    for (pt, taken) in patches.iter().zip(&range_taken) {
        match taken {
            Some(Ok(r)) if *r != inst.midi.bend_range => notes.push(format!(
                "{} proposes a pitch-bend range of +-{r} semitones: its renders play the project's bends at +-{r}, as `enth rpp apply` would set the instance (the baseline keeps the instance's +-{}); an RPN 0 in the MIDI, or MPE, still sets its own",
                pt.label, inst.midi.bend_range
            )),
            Some(Err((r, why))) => notes.push(format!(
                "{} proposes a pitch-bend range of +-{r} semitones, but its renders keep the instance's +-{} ({why})",
                pt.label, inst.midi.bend_range
            )),
            _ => {}
        }
    }
    let unchanged = std::fs::read(&a.project).is_ok_and(|b| b == original);
    if !unchanged {
        notes.push(format!(
            "{} changed on disk while the renders ran (saved by REAPER?): the clips are of the project as it was read",
            p.name
        ));
    }

    // The clips: one window, every source's patches side by side.
    let args = audition::Args {
        sources: wavs.iter().map(|w| format!("{}@0", w.display())).collect(),
        labels: Some(
            jobs.iter()
                .map(|j| j.label.clone())
                .collect::<Vec<_>>()
                .join(","),
        ),
        signals: Some(
            jobs.iter()
                .map(|j| j.source.name())
                .collect::<Vec<_>>()
                .join(","),
        ),
        perf: PerfArgs {
            dur: Some(format!("{window_s}")),
            ..PerfArgs::default()
        },
        bpm: None,
        seed: None,
        rate: a.rate,
        no_match: a.no_match,
        gain: None,
        band: None,
        side: false,
        concat: false,
        gap: None,
        out: Some(out_dir.clone()),
        embed: false,
        workers: None,
    };
    let reply = audition::run(&args, "")?;
    let heard: AuditionOut = serde_json::from_value(reply.value).map_err(|e| {
        error::failed(
            "verify_failed",
            format!("enth audition's answer did not read back: {e}"),
            "report this",
        )
    })?;
    notes.extend(heard.notes.iter().cloned());
    let clips: Vec<HostClipOut> = jobs
        .iter()
        .zip(&heard.clips)
        .zip(wavs.iter().zip(copies).zip(&times))
        .map(|((job, c), ((wav, copy), t))| HostClipOut {
            label: job.label.clone(),
            patch: patches[job.patch].label.clone(),
            source: job.source.name().to_owned(),
            file: c.file.clone().unwrap_or_default(),
            render: patchio::show(wav),
            copy,
            original: c.original,
            gain_db: c.gain_db,
            render_s: *t,
        })
        .collect();
    let manifest = heard
        .manifest
        .clone()
        .unwrap_or_else(|| patchio::show(&out_dir.join(audition::MANIFEST)));
    let fx = inst.fx_guid.clone().unwrap_or_else(|| format!("{}", k + 1));
    let hint = if patches.len() > 1 {
        format!(
            "listen to the clips in {}; to keep a candidate: enth rpp apply {} CANDIDATE.patch.json --fx {fx} --fingerprint {} (a copy), or the \"enth: apply patch\" action in REAPER (one undo step)",
            patchio::show(&out_dir),
            p.name,
            patches[0].fingerprint
        )
    } else {
        format!(
            "listen to the clips in {}; give candidate patches after the project to hear them beside it",
            patchio::show(&out_dir)
        )
    };
    let record = out_dir.join(RECORD);
    let out = RppAuditionOut {
        schema: ids::RPP_AUDITION.to_owned(),
        project: patchio::show(&project_abs),
        project_unchanged: unchanged,
        instance: instance_out(k, inst),
        span: HostSpanOut {
            start_s: start,
            end_s: end,
        },
        window: HostWindowOut {
            start_s: from,
            end_s: to,
            pre_s: ns(start - from),
            tail_s: tail,
        },
        patches,
        sources: sources_out,
        clips,
        renders: HostRendersOut {
            count: times.len(),
            seconds: times.iter().sum(),
            reaper: reaper.shown(),
            sample_rate: a.render_rate,
            paths: if paths.is_windows() {
                "windows"
            } else {
                "native"
            }
            .to_owned(),
            path_map: paths.shown(),
            config,
        },
        performance,
        time0_s,
        played: Some(played),
        record: patchio::show(&record),
        out: patchio::show(&out_dir),
        manifest,
        notes,
        hint,
    };
    // The record keeps every number exact (the spans `enth rpp check` compares); the reply rounds as usual, except
    // the spans and the window.
    let text = serde_json::to_string_pretty(&crate::out::to_exact_value(&out))
        .unwrap_or_else(|e| unreachable!("{e}"));
    std::fs::write(&record, format!("{text}\n"))
        .map_err(|e| error::write_failed(&patchio::show(&record), &e))?;
    let mut reply = Reply::keeping(&out, &["span", "window", "time0_s", "played"]);
    for n in &out.notes {
        reply = reply.note(&format!("note: {n}"));
    }
    Ok(reply)
}

/// How a source is rendered, and what else is in it.
fn describe(s: Source, p: &rpp_render::Prepared, inst: &Instance) -> HostSourceOut {
    let track = if inst.track.is_empty() {
        format!("track {}", inst.track_index)
    } else {
        format!("track {} ({})", inst.track_index, inst.track)
    };
    let master = if p.master_fx.is_empty() {
        "the master's FX off (it has none)".to_owned()
    } else {
        format!("the master's FX off ({})", p.master_fx.join(", "))
    };
    let solo = format!(
        "the master mix of a copy in which {track} is soloed (solo, not in place, so its sends are not heard) and every other track unsoloed, {master}, the master's fader at 0 dB and centred and its volume, pan and width envelopes inactive"
    );
    let mut includes: Vec<String> = Vec::new();
    let mut bypassed: Vec<String> = Vec::new();
    let how = match s {
        Source::Synth => {
            bypassed.clone_from(&p.bypassed);
            includes.push("the track's fader, pan and width, and their automation".to_owned());
            includes.push(
                "the FX before the instance on the track (MIDI FX shape what it plays)".to_owned(),
            );
            if p.bypassed.is_empty() {
                format!("{solo} (no FX follows the instance: this is the track)")
            } else {
                format!(
                    "{solo}, and the FX after the instance bypassed ({})",
                    p.bypassed.join(", ")
                )
            }
        }
        Source::Track => {
            includes.push("the track's FX, fader, pan and width, and their automation".to_owned());
            solo
        }
        Source::Mix => {
            includes.push(
                "every track REAPER plays (mutes and solos as saved), the sends and buses, the master's FX, fader and automation"
                    .to_owned(),
            );
            "the master mix of a copy with only its render settings changed".to_owned()
        }
    };
    if s != Source::Mix {
        bypassed.extend(p.master_fx.iter().map(|f| format!("master: {f}")));
        includes.push(
            "what other tracks send to the track (a MIDI send was measured; audio receives were not)"
                .to_owned(),
        );
        if !p.folders.is_empty() {
            includes.push(format!(
                "the folder track{} it sits in ({}): their FX and faders",
                if p.folders.len() == 1 { "" } else { "s" },
                p.folders.join(" > ")
            ));
        }
        if p.folder_parent {
            includes.push("its child tracks, which play into it (it is a folder)".to_owned());
        }
        includes.push(
            "not its sends (an effect bus it feeds is heard in the mix only), nor the master's processing"
                .to_owned(),
        );
    }
    HostSourceOut {
        name: s.name().to_owned(),
        how,
        bypassed,
        includes,
    }
}
