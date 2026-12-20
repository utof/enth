//! **Owner: lane PRF** (2026-12-14). `enth rpp`: patches in and out of a REAPER project file, safely
//! (docs/agent-cli.md, "Patches in a REAPER project"; the file format in `crate::rpp`).
//!
//! ```text
//! enth rpp list    PROJECT.rpp
//! enth rpp export  PROJECT.rpp [--fx N|{GUID}] [--out p.patch.json [--overwrite]]
//! enth rpp apply   PROJECT.rpp CANDIDATE.patch.json [--fx N|{GUID}] (--fingerprint fp2:… | --force)
//!                  [--out COPY.rpp [--overwrite] | --in-place]
//! enth rpp audition PROJECT.rpp [CANDIDATE.patch.json …] (--start S --end E | --performance RECEIPT.json)
//!                  (--reaper PATH | --reaper-command T) --out DIR
//! enth rpp automate PROJECT.rpp PERF.json (--performance RECEIPT.json | --at T) [--controls …] [--replace]
//!                  [--out COPY.rpp | --in-place | --live]
//! enth rpp scripts --to DIR [--force]
//! ```
//!
//! `audition` (lane CAP) is in `cmd/rpp_audition.rs`, `check` (lane EXC) in `cmd/rpp_check.rs`, `automate` (lane ENV)
//! in `cmd/rpp_automate.rs`.
//!
//! `apply` reads the candidate as every command does (validated and migrated), writes it as `Patch::to_json()` (what
//! the plugin saves, so the next export gives the same text) into one instance, and writes the result to a copy
//! (`PROJECT.enth.rpp` beside the project unless `--out`); `--in-place` writes the project itself, its old bytes kept
//! in `PROJECT.rpp.enth-backup`, or the first free `PROJECT.rpp.enth-backup-2`, `-3`, … when that exists (a backup
//! is never overwritten: [`write_backup`]). Only that instance's state lines change. The fingerprint `export` printed must still
//! be the project's (else `stale_fingerprint`: the owner changed the sound in REAPER since), unless `--force`. The
//! copy is read back before the command answers (`verified`).
//!
//! `apply` is a deliberate load (lane BND, ADR-0009 B): a candidate that proposes a pitch-bend range (`"bend_range"`)
//! gives it to the instance, as the editor's preset load does ([`rpp::write_patch_with_range`]: the `midi` object of
//! the plugin's own state, its MPE layout kept), and a note says so; a candidate that proposes none leaves the
//! instance's range alone. `audition` writes only the patch, so it plays a candidate at the instance's range.
//!
//! An instance inside a REAPER 7 FX container is read (`list`, `export`) but never written: `apply`, `automate` and
//! `audition` refuse it with `in_container` ([`refuse_in_container`], F3 of the second review) until the format is
//! checked against a project REAPER saved.
//!
//! **Errors:** exit 2 `which_fx`, `unknown_fx`, `fingerprint_required`, `fingerprint_scheme`, `out_exists`,
//! `same_file`, `usage`; exit 3
//! `bad_rpp`, `no_instance`, `in_container`, `stale_fingerprint`, a candidate patch's own codes; exit 4 `write_failed`,
//! `verify_failed`; exit 5 `file_not_found`.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use super::{Reply, Res};
use crate::error::{self, CliError};
use crate::patchio;
use crate::rpp::{self, Instance};
use crate::schema::{
    RppApplyOut, RppExportOut, RppInstanceOut, RppLinesOut, RppListOut, RppMidiOut, RppMpeOut,
    RppUnloadedOut, ids,
};

/// `enth rpp`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct Args {
    #[command(subcommand)]
    pub cmd: Sub,
}

/// `enth rpp`'s subcommands.
#[derive(Clone, Debug, PartialEq, Eq, clap::Subcommand)]
pub enum Sub {
    /// The enth instances in a REAPER project (or FX chain): track, FX index and GUID, format, automation envelopes,
    /// patch name and fingerprint.
    List {
        /// The project (`.rpp`) or FX chain (`.RfxChain`).
        #[arg(value_name = "PROJECT.rpp")]
        project: PathBuf,
    },
    /// One instance's patch, exactly as the plugin saved it, with the fingerprint `apply` checks.
    Export {
        /// The project (`.rpp`) or FX chain (`.RfxChain`).
        #[arg(value_name = "PROJECT.rpp")]
        project: PathBuf,
        /// Which instance: its number in `list` (from 1) or its FX GUID (`{…}`). Needed when there are several.
        #[arg(long, value_name = "N|{GUID}")]
        fx: Option<String>,
        /// Write the patch here (else it is printed as `patch`). Never the project itself, and not a file that
        /// exists unless `--overwrite`.
        #[arg(long, value_name = "p.patch.json")]
        out: Option<PathBuf>,
        /// Replace an existing file at `--out`.
        #[arg(long, requires = "out")]
        overwrite: bool,
    },
    /// Write a patch into one instance, in a copy of the project: only that instance's state changes (MIDI,
    /// envelopes, slots and every other line stay), and a stale fingerprint is refused. The instance takes the
    /// pitch-bend range the patch proposes, if any.
    Apply {
        /// The project (`.rpp`) or FX chain (`.RfxChain`).
        #[arg(value_name = "PROJECT.rpp")]
        project: PathBuf,
        /// The patch to write.
        #[arg(value_name = "CANDIDATE.patch.json")]
        candidate: PathBuf,
        /// Which instance: its number in `list` (from 1) or its FX GUID (`{…}`). Needed when there are several.
        #[arg(long, value_name = "N|{GUID}")]
        fx: Option<String>,
        /// The fingerprint `export` (or `list`) gave: the write is refused if the project's patch has changed since.
        #[arg(long, value_name = "fp2:…")]
        fingerprint: Option<String>,
        /// Write even without a fingerprint, or over one that no longer matches.
        #[arg(long)]
        force: bool,
        /// Where to write the copy (default: `PROJECT.enth.rpp` beside the project).
        #[arg(long, value_name = "COPY.rpp", conflicts_with = "in_place")]
        out: Option<PathBuf>,
        /// Replace an existing copy at `--out` (or the default copy).
        #[arg(long)]
        overwrite: bool,
        /// Write the project itself (close it in REAPER first); its old bytes go to `PROJECT.rpp.enth-backup`, or to
        /// the first free `…-2`, `-3`, … when that exists (a backup is never overwritten).
        #[arg(long)]
        in_place: bool,
    },
    /// A passage rendered by REAPER itself from copies of the project (never the project), with its patch and with
    /// candidates, as the synth alone, its track or the mix, handed to `enth audition` as aligned, labelled clips.
    Audition(super::rpp_audition::Args),
    /// Whether an audition's clips still stand for the project, clip by clip: fresh, or stale because the patch, the
    /// instance's bypass or MIDI settings, the performance or the span changed since.
    Check(super::rpp_check::Args),
    /// A performance's macro moves (an `enth gesture` curve) written as the instance's automation envelopes, in a copy
    /// of the project (or, with `--live`, as a plan for the running REAPER's "enth: write automation" action): the
    /// envelope's points outside the range stay, and the edges join its old curve.
    Automate(super::rpp_automate::Args),
    /// Write the five REAPER scripts (embedded in this binary) into a folder REAPER can open: the three actions and
    /// the two helpers they load, to be kept together. A file that differs is refused unless `--force`.
    Scripts(super::rpp_scripts::Args),
}

/// Run `enth rpp`.
pub fn run(args: &Args) -> Res {
    match &args.cmd {
        Sub::List { project } => list(project),
        Sub::Audition(a) => super::rpp_audition::run(a),
        Sub::Check(a) => super::rpp_check::run(a),
        Sub::Automate(a) => super::rpp_automate::run(a),
        Sub::Scripts(a) => super::rpp_scripts::run(a),
        Sub::Export {
            project,
            fx,
            out,
            overwrite,
        } => export(project, fx.as_deref(), out.as_deref(), *overwrite),
        Sub::Apply {
            project,
            candidate,
            fx,
            fingerprint,
            force,
            out,
            overwrite,
            in_place,
        } => apply(&Apply {
            project,
            candidate,
            fx: fx.as_deref(),
            fingerprint: fingerprint.as_deref(),
            force: *force,
            out: out.as_deref(),
            overwrite: *overwrite,
            in_place: *in_place,
        }),
    }
}

/// A project read: its text and instances.
pub(super) struct Project {
    pub name: String,
    pub text: String,
    pub instances: Vec<Instance>,
}

pub(super) fn read(path: &Path) -> Result<Project, CliError> {
    let name = patchio::show(path);
    let bytes = patchio::read_bytes(path)?;
    let text = String::from_utf8(bytes).map_err(|_| {
        error::invalid(
            "bad_rpp",
            format!("{name} is not text (a REAPER project is UTF-8 lines)"),
            "give a REAPER project (.rpp) or FX chain (.RfxChain)",
        )
        .in_file(name.clone())
    })?;
    let instances = rpp::instances(&text).map_err(|e| {
        error::invalid(
            "bad_rpp",
            format!("{name}: {e}"),
            "give a project REAPER saved (File > Save project); a damaged file is not written to",
        )
        .in_file(name.clone())
    })?;
    Ok(Project {
        name,
        text,
        instances,
    })
}

pub(super) fn instance_out(index: usize, i: &Instance) -> RppInstanceOut {
    let patch_name = serde_json::from_str::<serde_json::Value>(&i.patch)
        .ok()
        .and_then(|v| v["meta"]["name"].as_str().map(str::to_owned));
    RppInstanceOut {
        index: index + 1,
        format: i.format.name().to_owned(),
        chain: i.chain.to_owned(),
        track_index: i.track_index,
        track: i.track.clone(),
        fx_index: i.fx_index,
        container: i.container.clone(),
        fx_name: i.fx_name.clone(),
        fx_guid: i.fx_guid.clone(),
        bypassed: i.bypassed,
        offline: i.offline,
        midi: midi_out(i.midi),
        patch_unloaded: i.patch_unloaded.as_ref().map(unloaded_out),
        envelopes: i.envelopes.clone(),
        host_driven: rpp::describe_driven(&i.patch, &i.driven),
        patch_name,
        fingerprint: i.fingerprint(),
    }
}

/// An instance's MIDI settings as the outputs give them: `None` at the defaults (lane FXE, A3 of the fourth review).
pub(super) fn midi_out(m: rpp::Midi) -> Option<RppMidiOut> {
    (!m.is_default()).then_some(RppMidiOut {
        bend_range: m.bend_range,
        mpe: m.mpe().then_some(RppMpeOut {
            lower: m.mpe_lower,
            upper: m.mpe_upper,
        }),
    })
}

/// The plugin's flag that the stored patch did not load, as the outputs give it.
pub(super) fn unloaded_out(u: &rpp::Unloaded) -> RppUnloadedOut {
    RppUnloadedOut {
        code: u.code.clone(),
        error: u.error.clone(),
        hint: u.hint.clone(),
        engine: u.engine.clone(),
        kinds: u.kinds,
        refused: u.refused.clone(),
    }
}

/// The flag in words, for a note: what the instance played when the project was saved.
pub(super) fn unloaded_text(u: &rpp::Unloaded) -> String {
    let build = format!(
        "{}: {}; plugin engine {}, {} module kinds",
        u.code,
        u.error,
        if u.engine.is_empty() { "?" } else { &u.engine },
        u.kinds.map_or_else(|| "?".to_owned(), |k| k.to_string())
    );
    if u.played_this() {
        format!(
            "the instance's saved state says a Recreate round or a lesson open in it refused a patch written into it ({build}): the patch it holds is the round's or the lesson's own, which it played when the project was saved"
        )
    } else if u.refused_in_round() {
        format!(
            "the instance's saved state says a Recreate round or a lesson open in it refused the patch it holds ({build}): it played the round's or the lesson's own patch when the project was saved, not this one"
        )
    } else {
        format!(
            "the instance's saved state says its plugin could not load the patch it holds ({build}) and played its init patch when the project was saved"
        )
    }
}

/// `N` (from 1) or a GUID (braces optional, any case).
pub(super) fn pick(p: &Project, fx: Option<&str>) -> Result<usize, CliError> {
    if p.instances.is_empty() {
        return Err(error::invalid(
            "no_instance",
            format!("{} holds no enth instance (CLAP or VST3)", p.name),
            "add enth to a track in REAPER, save, and try again; `enth rpp list` shows what a project holds",
        )
        .in_file(p.name.clone()));
    }
    let known = || {
        p.instances
            .iter()
            .enumerate()
            .map(|(k, i)| {
                format!(
                    "{} ({}{}, FX {}, {})",
                    k + 1,
                    if i.track.is_empty() {
                        format!("track {}", i.track_index)
                    } else {
                        i.track.clone()
                    },
                    if i.chain == "track" {
                        String::new()
                    } else {
                        format!(" {}", i.chain)
                    },
                    i.fx_index,
                    i.fx_guid.as_deref().unwrap_or("no GUID")
                )
            })
            .collect::<Vec<_>>()
    };
    let Some(sel) = fx.map(str::trim) else {
        if p.instances.len() == 1 {
            return Ok(0);
        }
        return Err(error::usage(
            "which_fx",
            format!("{} holds {} enth instances", p.name, p.instances.len()),
            "pick one with --fx N (its number) or --fx {GUID}",
        )
        .known(known()));
    };
    let bare = |g: &str| g.trim_matches(['{', '}']).to_ascii_uppercase();
    let found = match sel.parse::<usize>() {
        Ok(n) => (1..=p.instances.len()).contains(&n).then(|| n - 1),
        Err(_) => p
            .instances
            .iter()
            .position(|i| i.fx_guid.as_deref().is_some_and(|g| bare(g) == bare(sel))),
    };
    found.ok_or_else(|| {
        error::usage(
            "unknown_fx",
            format!("--fx {sel}: {} has no such enth instance", p.name),
            "give a number from `enth rpp list` or an FX GUID it shows",
        )
        .known(known())
    })
}

/// Refuses instance `k` when it sits inside an FX container (F3 of the second review, 2026-12-15): its envelopes and
/// `FXID` are read from a layout no project REAPER saved has confirmed, so nothing is written into one.
pub(super) fn refuse_in_container(p: &Project, k: usize) -> Result<(), CliError> {
    let inst = &p.instances[k];
    if inst.container.is_empty() {
        return Ok(());
    }
    let at = inst
        .container
        .iter()
        .map(|i| format!("FX {i}"))
        .collect::<Vec<_>>()
        .join(" > ");
    Err(error::invalid(
        "in_container",
        format!(
            "instance {} of {} is inside an FX container ({at} of its {} chain): enth does not write into a container yet",
            k + 1,
            p.name,
            inst.chain
        ),
        "move enth out of the container in REAPER (drag it into the track's FX chain) and save; list and export read it as it is; nothing was written",
    )
    .in_file(p.name.clone()))
}

fn list(path: &Path) -> Res {
    let p = read(path)?;
    let instances: Vec<RppInstanceOut> = p
        .instances
        .iter()
        .enumerate()
        .map(|(k, i)| instance_out(k, i))
        .collect();
    let hint = if instances.is_empty() {
        "no enth instance: add enth to a track in REAPER and save".to_owned()
    } else {
        format!(
            "enth rpp export {} --fx N --out p.patch.json gives a patch and its fingerprint",
            p.name
        )
    };
    let mut reply = Reply::exact(&RppListOut {
        schema: ids::RPP_LIST.to_owned(),
        project: p.name.clone(),
        instances,
        hint,
    });
    for (k, i) in p.instances.iter().enumerate() {
        if let Some(u) = &i.patch_unloaded {
            reply = reply.note(&format!("note: instance {}: {}", k + 1, unloaded_text(u)));
        }
    }
    Ok(reply)
}

fn export(path: &Path, fx: Option<&str>, out: Option<&Path>, overwrite: bool) -> Res {
    let p = read(path)?;
    let k = pick(&p, fx)?;
    let inst = &p.instances[k];
    let written = match out {
        Some(o) => {
            // F5 (review 2): `--out song.rpp`, a slip of the arguments, replaced the project with the patch.
            if same_file(o, path) {
                return Err(error::usage(
                    "same_file",
                    format!("--out {} is the project itself", patchio::show(o)),
                    "export writes the patch to its own file: give another --out (p.patch.json)",
                ));
            }
            if o.exists() && !overwrite {
                return Err(error::usage(
                    "out_exists",
                    format!("{} exists", patchio::show(o)),
                    "give another --out, or --overwrite to replace it",
                ));
            }
            std::fs::write(o, &inst.patch)
                .map_err(|e| error::write_failed(&patchio::show(o), &e))?;
            Some(patchio::show(o))
        }
        None => None,
    };
    let patch = if written.is_none() {
        Some(serde_json::from_str(&inst.patch).map_err(|e| {
            error::invalid(
                "bad_rpp",
                format!("{}: instance {}'s patch is not JSON: {e}", p.name, k + 1),
                "save the project from REAPER again",
            )
        })?)
    } else {
        None
    };
    let fp = inst.fingerprint();
    let hint = format!(
        "edit it with enth (apply, step, match …), then: enth rpp apply {} CANDIDATE.patch.json --fx {} --fingerprint {fp}",
        p.name,
        inst.fx_guid.clone().unwrap_or_else(|| format!("{}", k + 1))
    );
    let mut reply = Reply::exact(&RppExportOut {
        schema: ids::RPP_EXPORT.to_owned(),
        project: p.name.clone(),
        instance: instance_out(k, inst),
        fingerprint: fp,
        out: written,
        patch,
        hint,
    });
    if let Some(u) = &inst.patch_unloaded {
        reply = reply.note(&if u.played_this() {
            format!("note: {}", unloaded_text(u))
        } else {
            format!(
                "note: {}: the patch exported is the one it holds, not what it played",
                unloaded_text(u)
            )
        });
    }
    Ok(reply)
}

/// A `--fingerprint` of another scheme, or none at all: refused before anything is compared (scheme 1's
/// `fnv1a64:` counted automated values, so comparing it with a scheme-2 one would only ever say "stale").
pub(super) fn scheme_error(fp: &str, project: &str, k: usize) -> CliError {
    let message = match rpp::fingerprint_scheme(fp) {
        Some(1) => format!(
            "{fp} is a fingerprint of scheme 1 (fnv1a64:, from an enth before 2026-12-15), which counted the values REAPER's automation puts into the patch; this enth gives and checks fp2: fingerprints"
        ),
        _ => format!("'{fp}' is not a fingerprint enth gives (fp2: and 16 hex digits)"),
    };
    error::usage(
        "fingerprint_scheme",
        message,
        format!(
            "export it again (enth rpp export {project} --fx {}) and give the fp2: fingerprint it prints; nothing was written",
            k + 1
        ),
    )
}

struct Apply<'a> {
    project: &'a Path,
    candidate: &'a Path,
    fx: Option<&'a str>,
    fingerprint: Option<&'a str>,
    force: bool,
    out: Option<&'a Path>,
    overwrite: bool,
    in_place: bool,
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

/// `bytes` written to `out`. A file that is there (and not a link) is replaced through a temporary file beside it
/// and a rename, so a write that fails (a full disk) leaves the old project whole instead of a truncated one; a link
/// or a new file is written directly. A failure names the backup when there is one (`--in-place`).
fn write_project(out: &Path, bytes: &[u8], backup: Option<&Path>) -> Result<(), CliError> {
    let replace = std::fs::symlink_metadata(out).is_ok_and(|m| m.file_type().is_file());
    let result = if replace {
        write_through_temp(out, bytes)
    } else {
        std::fs::write(out, bytes)
    };
    result.map_err(|e| {
        let shown = patchio::show(out);
        let Some(backup) = backup else {
            return error::write_failed(&shown, &e);
        };
        let kept = if replace {
            format!("{shown} is as it was")
        } else {
            format!("{shown} may be incomplete")
        };
        error::failed(
            "write_failed",
            format!(
                "cannot write {shown}: {e}; {kept}, and its old bytes are in the backup {}",
                patchio::show(backup)
            ),
            format!(
                "check the disk and try again, or copy {} back over the project",
                patchio::show(backup)
            ),
        )
        .in_file(shown)
    })
}

/// `bytes` written to a new file beside `out` (same permissions as `out`), flushed, then renamed over it. The
/// temporary file is removed when anything fails.
fn write_through_temp(out: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut name = out.as_os_str().to_owned();
    name.push(".enth-tmp");
    let temp = PathBuf::from(name);
    let written = (|| {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        f.write_all(bytes)?;
        f.flush()?;
        f.set_permissions(std::fs::metadata(out)?.permissions())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, out)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// The most numbered backups looked for before giving up.
const MAX_BACKUPS: usize = 999;

/// `bytes` written to the first free backup name of `project`: `PROJECT.rpp.enth-backup`, then
/// `PROJECT.rpp.enth-backup-2`, `-3`, … (F4 of the second review, 2026-12-15: a second `--in-place` wrote over the
/// backup, the only copy of the project from before enth first touched it). Each name is created new (`create_new`),
/// so a file or link that is there, or that appears meanwhile, is never written over. The name written is returned.
pub(super) fn write_backup(project: &Path, bytes: &[u8]) -> Result<PathBuf, CliError> {
    let mut base = project.as_os_str().to_owned();
    base.push(".enth-backup");
    for n in 1..=MAX_BACKUPS {
        let mut name = base.clone();
        if n > 1 {
            name.push(format!("-{n}"));
        }
        let path = PathBuf::from(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                f.write_all(bytes)
                    .and_then(|()| f.flush())
                    .map_err(|e| error::write_failed(&patchio::show(&path), &e))?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(error::write_failed(&patchio::show(&path), &e)),
        }
    }
    Err(error::failed(
        "write_failed",
        format!(
            "{} and {} numbered backups after it all exist",
            patchio::show(Path::new(&base)),
            MAX_BACKUPS - 1
        ),
        "move the old backups somewhere else; nothing was written",
    ))
}

/// The module kinds a patch's JSON names in its four sections (F2 of the second review). Read from the text, not
/// through the CLI's catalogue, so a kind this build does not know is still counted.
fn module_kinds(patch: &str) -> BTreeSet<String> {
    let v: serde_json::Value = serde_json::from_str(patch).unwrap_or_default();
    enth_patch::Section::ALL
        .iter()
        .filter_map(|s| v[s.key()].as_array())
        .flatten()
        .filter_map(|m| m["kind"].as_str().map(str::to_owned))
        .collect()
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "read, check, write, read back and say what happened, in order"
)]
fn apply(a: &Apply<'_>) -> Res {
    let p = read(a.project)?;
    let k = pick(&p, a.fx)?;
    refuse_in_container(&p, k)?;
    let inst = &p.instances[k];
    let before = inst.fingerprint();
    // The fingerprint first: a stale one costs nothing else.
    let forced = match a.fingerprint.map(str::trim) {
        Some(fp) if fp == before => false,
        _ if a.force => true,
        Some(fp) if rpp::fingerprint_scheme(fp) != Some(2) => {
            return Err(scheme_error(fp, &p.name, k));
        }
        Some(fp) => {
            return Err(error::invalid(
                "stale_fingerprint",
                format!(
                    "instance {} of {} has fingerprint {before}, not {fp}: its patch changed since that export (an edit in REAPER: a knob, a route, a slot, a macro's name, a preset; automated values do not count)",
                    k + 1,
                    p.name
                ),
                format!(
                    "export it again (enth rpp export {} --fx {}) and merge your change into what REAPER has, or --force to overwrite it",
                    p.name,
                    k + 1
                ),
            )
            .in_file(p.name.clone()));
        }
        None => {
            return Err(error::usage(
                "fingerprint_required",
                "apply needs the fingerprint the export gave (--fingerprint fp2:…), so a newer edit in REAPER is never overwritten",
                format!(
                    "enth rpp export {} --fx {} prints it; --force writes without one",
                    p.name,
                    k + 1
                ),
            ));
        }
    };
    let (patch, mut notes) = patchio::load(a.candidate)?;
    let text = patch.to_json();
    let out = if a.in_place {
        a.project.to_path_buf()
    } else {
        let out = a
            .out
            .map_or_else(|| default_copy(a.project), Path::to_path_buf);
        if same_file(&out, a.project) {
            return Err(error::usage(
                "same_file",
                format!("--out {} is the project itself", patchio::show(&out)),
                "apply writes a copy; give another --out, or --in-place to write the project (close it in REAPER first)",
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
    // Lane BND (ADR-0009 B): a deliberate load, so the instance adopts the bend range the patch proposes.
    let (written, range_refused) =
        rpp::write_patch_with_range(&p.text, inst, &text, patch.bend_range).map_err(|e| {
            error::invalid(
                "bad_rpp",
                format!("{}: {e}", p.name),
                "save the project from REAPER again",
            )
            .in_file(p.name.clone())
        })?;
    let midi = match (patch.bend_range, &range_refused) {
        (Some(bend_range), None) => rpp::Midi {
            bend_range,
            ..inst.midi
        },
        _ => inst.midi,
    };
    // Read it back before anything is written: the instance holds the new patch, and every other line is the
    // project's.
    let verify_failed = |why: String| {
        error::failed(
            "verify_failed",
            format!("the written project would not be right: {why}"),
            "nothing was written; report this with the project",
        )
    };
    let again = rpp::instances(&written).map_err(|e| verify_failed(e.to_string()))?;
    let new = again
        .get(k)
        .filter(|n| {
            n.patch == text
                && n.format == inst.format
                && n.fx_guid == inst.fx_guid
                && n.midi == midi
                && n.patch_unloaded.is_none()
        })
        .ok_or_else(|| verify_failed(format!("instance {} does not hold the new patch", k + 1)))?;
    let (first, end) = inst.state_lines();
    let (_, new_end) = new.state_lines();
    let old_lines: Vec<&str> = p.text.split_inclusive('\n').collect();
    let new_lines: Vec<&str> = written.split_inclusive('\n').collect();
    let kept = old_lines[..first] == new_lines[..first] && old_lines[end..] == new_lines[new_end..];
    let others = p
        .instances
        .iter()
        .zip(&again)
        .enumerate()
        .all(|(j, (x, y))| j == k || instance_out(j, x) == instance_out(j, y));
    if !kept || !others || again.len() != p.instances.len() {
        return Err(verify_failed("other lines changed".to_owned()));
    }
    let backup = if a.in_place {
        Some(write_backup(a.project, p.text.as_bytes())?)
    } else {
        None
    };
    write_project(&out, written.as_bytes(), backup.as_deref())?;
    // And from the disk.
    let on_disk =
        std::fs::read_to_string(&out).map_err(|e| error::write_failed(&patchio::show(&out), &e))?;
    if on_disk != written {
        return Err(error::failed(
            "verify_failed",
            format!("{} does not read back as written", patchio::show(&out)),
            "check the disk and write again",
        ));
    }
    let fingerprint = new.fingerprint();
    if !new.envelopes.is_empty() {
        notes.push(format!(
            "automation on {} keeps playing over the new patch: an envelope sets its parameter whatever the patch says",
            new.envelopes.join(", ")
        ));
    }
    if new.bypassed || new.offline {
        notes.push(format!(
            "the instance is {} in REAPER: it will not sound until that is undone",
            if new.offline { "offline" } else { "bypassed" }
        ));
    }
    if let Some(u) = &inst.patch_unloaded {
        notes.push(format!(
            "{}; the copy drops that flag, since it holds the new patch, which the plugin decides on afresh when the project opens",
            unloaded_text(u)
        ));
    }
    match (patch.bend_range, &range_refused) {
        (Some(r), None) if r != inst.midi.bend_range => notes.push(format!(
            "the instance's pitch-bend range is now +-{r} semitones, as the patch proposes (it was +-{}): a full MIDI bend in the project now bends {r} semitones; an RPN 0 in the MIDI, or MPE, still sets its own",
            inst.midi.bend_range
        )),
        (Some(r), Some(why)) => notes.push(format!(
            "the patch proposes a pitch-bend range of +-{r} semitones, but the instance keeps +-{} ({why}): set it in the plugin window's MIDI menu",
            inst.midi.bend_range
        )),
        _ => {}
    }
    // F2: a plugin build that does not know a kind keeps the text it cannot load and plays its init patch, and the
    // read-back above cannot tell (it reads the text). Say which kinds the plugin must know.
    let new_kinds: Vec<String> = module_kinds(&text)
        .difference(&module_kinds(&inst.patch))
        .cloned()
        .collect();
    if !new_kinds.is_empty() {
        notes.push(format!(
            "the candidate uses module kinds the instance's patch does not: {}; the plugin in the project must be a build that knows them (an older one keeps the patch text but plays its init patch, and this read-back cannot tell): open the project in REAPER and check the instance sounds",
            new_kinds.join(", ")
        ));
    }
    if forced {
        notes.push(if a.fingerprint.is_some() {
            format!("--force wrote over a patch whose fingerprint was {before}, not the one given")
        } else {
            "--force wrote without a fingerprint check".to_owned()
        });
    }
    let shown = patchio::show(&out);
    let hint = if a.in_place {
        format!(
            "reopen {shown} in REAPER (File > Open; a project open in REAPER is saved over it on its next save); the next apply checks --fingerprint {fingerprint}"
        )
    } else {
        format!(
            "open {shown} in REAPER (File > Open) to hear it; the next apply on it checks --fingerprint {fingerprint}"
        )
    };
    Ok(Reply::exact(&RppApplyOut {
        schema: ids::RPP_APPLY.to_owned(),
        project: p.name.clone(),
        candidate: patchio::show(a.candidate),
        out: shown,
        backup: backup.as_deref().map(patchio::show),
        instance: instance_out(k, new),
        fingerprint_before: before,
        changed: inst.patch != text,
        new_kinds,
        fingerprint,
        forced,
        lines: RppLinesOut {
            first: first + 1,
            before: end - first,
            after: new_end - first,
        },
        verified: true,
        notes,
        hint,
    }))
}

#[cfg(test)]
mod write_project_tests {
    use super::*;

    #[test]
    fn a_failed_in_place_write_names_the_backup_and_leaves_the_project() {
        let dir = std::env::temp_dir().join(format!("enth-wp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let project = dir.join("a.rpp");
        std::fs::write(&project, b"old").unwrap();
        // A directory in the way of the temporary file makes the write fail.
        std::fs::create_dir(dir.join("a.rpp.enth-tmp")).unwrap();
        let err =
            write_project(&project, b"new", Some(&dir.join("a.rpp.enth-backup"))).unwrap_err();
        assert!(
            err.0.message.contains("a.rpp.enth-backup"),
            "{}",
            err.0.message
        );
        assert_eq!(std::fs::read(&project).unwrap(), b"old");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_good_write_replaces_the_project_and_leaves_no_temporary_file() {
        let dir = std::env::temp_dir().join(format!("enth-wp-ok-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let project = dir.join("b.rpp");
        std::fs::write(&project, b"old").unwrap();
        write_project(&project, b"new", None).unwrap();
        assert_eq!(std::fs::read(&project).unwrap(), b"new");
        assert!(!dir.join("b.rpp.enth-tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
