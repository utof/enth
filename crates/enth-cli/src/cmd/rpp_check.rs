//! **Owner: lane EXC** (2026-12-15). `enth rpp check`: whether the clips of an earlier `enth rpp audition` still stand
//! for the project, clip by clip (docs/agent-cli.md, "Are the clips still current?").
//!
//! ```text
//! enth rpp check AUDITION [--project PROJECT.rpp | --exchange FX.exchange.json] [--performance RECEIPT.json|PERF.json]
//! ```
//!
//! `AUDITION` is the audition's `--out` folder or the `rpp-audition.json` in it. A clip is **stale** when what it
//! rendered is not what would be rendered now:
//!
//! - `patch_changed`: for the baseline, the instance's patch fingerprint now (the saved project, or the exchange record
//!   the live actions keep) is not the one rendered; for a candidate, its file's (missing, or another fingerprint,
//!   counted with the parameters automation drives now). Every clip, when the plugin could not load the patch the
//!   instance holds (the exchange record's `not_loaded`, lane FXA; the saved state's `patch_unloaded` flag, lane FXE).
//! - `instance_changed` (lane FXE, A3 of the fourth review): in the saved project the instance is bypassed or offline
//!   now and was not at the audition, or the reverse (its clips were, or would be, silent), or its MIDI settings
//!   changed (the bend range or the MPE layout in its state's `enth` field: the same bend plays another pitch).
//! - `performance_changed`: the performance given now (`--performance`) has another fingerprint than the one recorded,
//!   or the saved project plays the instance something else over the window than at the audition (lane ENV: the
//!   record's `played`, computed again by `crate::rpp_played`: its envelopes there and their automation items, the
//!   modulation of its parameters and the FX before it (lane FXE), the MIDI reaching it, the tempo; in the record's
//!   own scheme, review 8 F3, so a record is never stale for what it did not fingerprint).
//! - `span_changed`: that performance covers another span than the clips.
//! - `instance_missing`: the project no longer holds the instance.
//!
//! What cannot be checked is said per clip (`unchecked`): the performance, when the audition recorded none or none is
//! given now; the span, for a performance file (it has none); `played`, for a version 2 record, with `--exchange`, or
//! for a fingerprint of a scheme this build does not know (a newer enth's);
//! `instance` (bypass and MIDI settings) with `--exchange`; `midi`, for a record before `enth.rpp-audition/4` (it did
//! not record them). Everything else about the project (other tracks, their effects, the master) is not compared: a
//! `mix` clip can be out of date for reasons this does not see.
//!
//! **Errors:** exit 2 `other_instance`, `fingerprint_scheme` (an exchange record by an older script), `usage`; exit 3
//! `bad_audition`, `bad_record`, `bad_performance`, `bad_rpp`; exit 5 `file_not_found`.

use std::path::{Path, PathBuf};

use super::rpp::read;
use super::rpp_audition::{RECORD, bare_guid, read_performance, same_span};
use super::{Reply, Res};
use crate::error::{self, CliError};
use crate::patchio;
use crate::rpp;
use crate::rpp_played;
use crate::schema::{
    CheckClipOut, CheckInstanceOut, CheckPatchNowOut, PlayedOut, RppAuditionOut, RppCheckOut,
    RppMidiOut, ids,
};

/// `enth rpp check`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct Args {
    /// The audition's `--out` folder, or the `rpp-audition.json` in it.
    #[arg(value_name = "AUDITION")]
    pub audition: PathBuf,
    /// The project as it is now (default: the one the audition rendered).
    #[arg(long, value_name = "PROJECT.rpp", conflicts_with = "exchange")]
    pub project: Option<PathBuf>,
    /// The exchange record the live actions keep for the instance (`<fx-guid>.exchange.json`): the instance's patch as
    /// of its last export or apply in the running REAPER, instead of the saved project.
    #[arg(long, value_name = "FX.exchange.json")]
    pub exchange: Option<PathBuf>,
    /// The performance now: a new receipt from the export action (same time selection) or an `enth.perf/1` file.
    #[arg(long, value_name = "RECEIPT.json|PERF.json")]
    pub performance: Option<PathBuf>,
}

/// The instance's patch now: its fingerprint (none when the instance is gone) and the parameters automation drives;
/// from a saved project, also what it plays the instance over the recorded window.
struct Now {
    out: CheckPatchNowOut,
    driven: Vec<usize>,
    played: Option<PlayedOut>,
    /// The exchange record's `not_loaded` (lane FXA, review F2): the plugin could not load the patch the record
    /// names and plays its init patch, so no clip stands for the instance.
    not_loaded: Option<serde_json::Value>,
    /// The same from the saved project: the plugin's `patch_unloaded` flag in the instance's state (lane FXE; also a
    /// load refused in a round or a lesson, lane FXC, when the round's or the lesson's patch played).
    flag: Option<rpp::Unloaded>,
}

/// Whether an exchange record's `not_loaded` is a round's or a lesson's refusal that kept the instance's own patch
/// (a plugin built since review 8, F1: the flag names the refused text): the record's fingerprint is then what plays.
fn kept_own(not_loaded: &serde_json::Value) -> bool {
    not_loaded.get("code").and_then(serde_json::Value::as_str) == Some("experimental_refused")
        && not_loaded
            .get("refused")
            .is_some_and(serde_json::Value::is_string)
}

fn read_audition(path: &Path) -> Result<(PathBuf, RppAuditionOut), CliError> {
    let file = if path.is_dir() {
        path.join(RECORD)
    } else {
        path.to_path_buf()
    };
    let bytes = patchio::read_bytes(&file)?;
    let shown = patchio::show(&file);
    let bad = |why: String| {
        error::invalid(
            "bad_audition",
            format!("{shown}: {why}"),
            "give the --out folder of an enth rpp audition run (it holds rpp-audition.json)",
        )
        .in_file(shown.clone())
    };
    let v: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| bad(format!("not JSON: {e}")))?;
    match v.get("schema").and_then(serde_json::Value::as_str) {
        Some(ids::RPP_AUDITION | ids::RPP_AUDITION_3 | ids::RPP_AUDITION_2) => {}
        Some(other) => {
            return Err(bad(format!(
                "its schema is {other}, not {}: an audition before 2026-12-15 recorded no fingerprints this can check; render it again",
                ids::RPP_AUDITION
            )));
        }
        None => return Err(bad("no schema".to_owned())),
    }
    let a: RppAuditionOut = serde_json::from_value(v).map_err(|e| bad(e.to_string()))?;
    Ok((file, a))
}

/// The instance's patch in the saved project, and what it plays the instance over the recorded window.
fn from_project(path: &Path, a: &RppAuditionOut) -> Result<Now, CliError> {
    let p = read(path)?;
    let found = match a.instance.fx_guid.as_deref() {
        Some(g) => p.instances.iter().find(|i| {
            i.fx_guid
                .as_deref()
                .is_some_and(|x| bare_guid(x) == bare_guid(g))
        }),
        None => p.instances.get(a.instance.index.saturating_sub(1)),
    };
    Ok(Now {
        out: CheckPatchNowOut {
            from: "project".to_owned(),
            file: patchio::show(path),
            fingerprint: found.map(rpp::Instance::fingerprint),
            event: None,
            at: None,
            applied: None,
            instance: found.map(|i| CheckInstanceOut {
                bypassed: i.bypassed,
                offline: i.offline,
                midi: super::rpp::midi_out(i.midi),
                patch_unloaded: i.patch_unloaded.as_ref().map(super::rpp::unloaded_out),
            }),
        },
        driven: found.map(|i| i.driven.clone()).unwrap_or_default(),
        // In the record's own scheme (review 8, F3): `None` when this build does not know it.
        played: a.played.as_ref().zip(found).and_then(|(was, i)| {
            let now = rpp_played::played_as_recorded(
                &p.text,
                i,
                was.from_s,
                was.to_s,
                &a.schema,
                &was.fingerprint,
            )?;
            Some(PlayedOut {
                from_s: was.from_s,
                to_s: was.to_s,
                fingerprint: now.fingerprint,
                envelopes: now.envelopes,
                points: now.points,
                items: now.items,
                tracks: now.tracks,
            })
        }),
        not_loaded: None,
        flag: found.and_then(|i| i.patch_unloaded.clone()),
    })
}

/// The module kinds `patch` uses that a build knowing only the first `known` of [`enth_patch::ModuleKind::ALL`] does not (kinds
/// are only ever appended), by key, each once.
fn newer_kinds(patch: &enth_patch::Patch, known: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, m) in patch.modules() {
        let index = enth_patch::ModuleKind::ALL
            .iter()
            .position(|k| *k == m.kind);
        let key = m.kind.key().to_owned();
        if index.is_some_and(|i| i >= known) && !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

/// The instance's patch as the live actions' exchange record has it (`enth.exchange/2`, or /3 with `undone` and
/// `changed` events, and since lane FXA `base` and `not_loaded`: the record's `fingerprint` is still the instance's
/// now, which is what a clip is compared with; `not_loaded` says the plugin plays its init patch instead).
fn from_exchange(path: &Path, a: &RppAuditionOut) -> Result<Now, CliError> {
    let bytes = patchio::read_bytes(path)?;
    let shown = patchio::show(path);
    let bad = |why: String| {
        error::invalid(
            "bad_record",
            format!("{shown}: {why}"),
            "give the <fx-guid>.exchange.json the export or apply action wrote",
        )
        .in_file(shown.clone())
    };
    let v: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| bad(format!("not JSON: {e}")))?;
    let text = |k: &str| v.get(k).and_then(serde_json::Value::as_str);
    match text("schema") {
        Some("enth.exchange/2" | "enth.exchange/3") => {}
        Some("enth.exchange/1") => {
            return Err(error::usage(
                "fingerprint_scheme",
                format!(
                    "{shown} was written by an older enth action (enth.exchange/1): its fingerprint is of scheme 1, which counted automated values"
                ),
                "run the \"enth: export patch\" action again (scripts/reaper of this enth), then check",
            ));
        }
        other => return Err(bad(format!("not an exchange record ({other:?})"))),
    }
    let fingerprint = text("fingerprint")
        .filter(|f| rpp::fingerprint_scheme(f) == Some(2))
        .ok_or_else(|| bad("no fp2: fingerprint".to_owned()))?
        .to_owned();
    let guid = text("fx_guid").unwrap_or("");
    if let Some(g) = a.instance.fx_guid.as_deref()
        && bare_guid(g) != bare_guid(guid)
    {
        return Err(error::usage(
            "other_instance",
            format!("{shown} is the record of instance {guid}, not {g}"),
            "give the record named after the audition's instance (its FX GUID)",
        ));
    }
    let driven = v
        .get("host_params")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| bad("no host_params".to_owned()))?
        .iter()
        .map(|x| {
            x.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| *n < rpp::HOST_PARAMS)
                .ok_or_else(|| bad(format!("host_params holds {x}")))
        })
        .collect::<Result<Vec<usize>, CliError>>()?;
    let applied = a
        .patches
        .iter()
        .find(|p| p.fingerprint == fingerprint)
        .map(|p| p.label.clone())
        .filter(|_| text("event") == Some("apply"));
    Ok(Now {
        out: CheckPatchNowOut {
            from: "exchange".to_owned(),
            file: shown,
            fingerprint: Some(fingerprint),
            event: text("event").map(str::to_owned),
            at: text("at").map(str::to_owned),
            applied,
            instance: None,
        },
        driven,
        played: None,
        not_loaded: v.get("not_loaded").filter(|n| n.is_object()).cloned(),
        flag: None,
    })
}

/// MIDI settings in words.
fn midi_text(m: Option<&RppMidiOut>) -> String {
    let (range, mpe) = m.map_or((2, None), |m| (m.bend_range, m.mpe));
    let mpe = match mpe {
        None => "MPE off".to_owned(),
        Some(z) => format!(
            "MPE with {} lower and {} upper member channels",
            z.lower, z.upper
        ),
    };
    format!("a bend of ±{range} semitones, {mpe}")
}

/// What changed about the instance outside its patch since the audition (A3 of the fourth review), in words; empty
/// when nothing did. `midi`: the record holds the MIDI settings (version 4).
fn instance_changes(was: &RppAuditionOut, now: &CheckInstanceOut, midi: bool) -> Vec<String> {
    let state = |bypassed: bool, offline: bool| match (bypassed, offline) {
        (_, true) => "offline",
        (true, false) => "bypassed",
        (false, false) => "on",
    };
    let (before, after) = (
        state(was.instance.bypassed, was.instance.offline),
        state(now.bypassed, now.offline),
    );
    let mut out = Vec::new();
    if before != after {
        out.push(format!(
            "it was {before} at the audition and is {after} now{}",
            if before == "on" {
                " (the clips have it playing; REAPER now plays it silent)"
            } else {
                " (the clips are silent)"
            }
        ));
    }
    if midi && was.instance.midi != now.midi {
        out.push(format!(
            "its MIDI settings were {} and are {} now",
            midi_text(was.instance.midi.as_ref()),
            midi_text(now.midi.as_ref())
        ));
    }
    out
}

/// What the check knew about the playing.
struct Playing<'a> {
    audition: &'a RppAuditionOut,
    /// The patch came from `--exchange` (the saved project's playing is then not compared).
    exchange: bool,
    /// The instance is not in the project now.
    instance_gone: bool,
    /// A performance was given now (`--performance`).
    given_now: bool,
    /// What the saved project plays the instance changed (`None`: not compared).
    played_changed: Option<bool>,
    /// The record's `played` fingerprint when its scheme is one this build does not know (review 8, F3: a newer
    /// enth's), so it was not compared.
    unknown_scheme: Option<&'a str>,
}

/// The notes about the playing (lane FIX, 2026-12-15): one true statement per case. The playing is checked from the
/// saved project whenever the record has `played` (an `enth.rpp-audition/3` record) and the instance is still there,
/// with or without `--performance`; otherwise only a performance given now and recorded at the audition checks it.
fn playing_notes(p: &Playing<'_>) -> Vec<String> {
    let a = p.audition;
    let window = format!("{}-{} s", a.window.start_s, a.window.end_s);
    let recorded = a.performance.is_some();
    let mut notes = Vec::new();
    match p.played_changed {
        Some(true) => notes.push(format!(
            "the project plays the instance something else over {window} than at the audition (its envelopes and their automation items, the modulation of its parameters, the FX before it, the MIDI reaching it or the tempo there): the clips' performance is out of date"
        )),
        Some(false) => notes.push(format!(
            "of what the saved project plays the instance over {window} that this compares (its envelopes and their automation items, the modulation of its parameters, the FX before it, the MIDI reaching it, the tempo), nothing changed since the audition: it is what it played at the audition"
        )),
        None => {}
    }
    if p.played_changed.is_some() {
        if recorded && !p.given_now {
            notes.push("no --performance given now: the playing is checked from the saved project alone (the capture's own fingerprint and span are compared only with a new receipt)".to_owned());
        } else if !recorded && p.given_now {
            notes.push("the audition recorded no performance, so the one given now is not compared: the playing is checked from the saved project".to_owned());
        }
        return notes;
    }
    if p.instance_gone {
        return notes;
    }
    let unknown;
    let why = if p.exchange {
        "with --exchange what the saved project plays is not compared (the patch comes from the running REAPER, the project from its last save)"
    } else if let Some(fp) = p.unknown_scheme {
        unknown = format!(
            "the audition's played fingerprint ({fp}) is of a scheme this enth does not know (a newer enth recorded it), so what the project plays is not compared"
        );
        &unknown
    } else {
        "the audition recorded nothing of what the project plays (an enth.rpp-audition/2 record)"
    };
    notes.push(match (recorded, p.given_now) {
        (true, true) => format!("{why}: the playing is checked through --performance alone"),
        (true, false) => format!(
            "{why}, and no --performance is given now: whether the playing changed is not checked (capture the same span again with the export action and give its receipt)"
        ),
        (false, _) => format!(
            "{why}, and the audition recorded no performance (rpp audition --performance): whether the playing changed is not checked"
        ),
    });
    notes
}

pub fn run(args: &Args) -> Res {
    let (file, a) = read_audition(&args.audition)?;
    let now = match (&args.exchange, &args.project) {
        (Some(x), _) => from_exchange(x, &a)?,
        (None, Some(p)) => from_project(p, &a)?,
        (None, None) => from_project(Path::new(&a.project), &a)?,
    };
    let performance_now = args
        .performance
        .as_deref()
        .map(|f| read_performance(f, a.instance.fx_guid.as_deref()))
        .transpose()?;
    let mut notes = Vec::new();
    if now.out.from == "project" {
        notes.push(format!(
            "the patch now is {}'s as saved: edits in REAPER since its last save are not in it",
            now.out.file
        ));
    } else {
        notes.push(format!(
            "the patch now is the live action's record ({} at {}): it follows an undo or an edit only while the project stays open after an apply; run the export action for the newest",
            now.out.event.as_deref().unwrap_or("?"),
            now.out.at.as_deref().unwrap_or("?")
        ));
        // Lane ENV: a project saved after the record with another patch says the record may be behind (REAPER was
        // closed or reopened since the apply, so no watch followed it).
        let project = Path::new(&a.project);
        let newer = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        if let Some(x) = &args.exchange
            && let (Some(pm), Some(rm)) = (newer(project), newer(x))
            && pm > rm
            && let Ok(saved) = from_project(project, &a)
            && saved.out.fingerprint != now.out.fingerprint
        {
            notes.push(format!(
                "{} was saved after {} and holds {} for the instance: the record may be behind (an undo or edit is followed only while the project stays open after an apply); check with --project",
                a.project,
                patchio::show(x),
                saved.out.fingerprint.as_deref().unwrap_or("no such instance")
            ));
        }
    }
    if let Some(u) = now.flag.as_ref().filter(|u| u.played_this()) {
        notes.push(format!(
            "{}: the clips compare with that patch as usual; a candidate with an experimental module stays refused while the round or the lesson is open in the instance",
            super::rpp::unloaded_text(u)
        ));
    } else if let Some(u) = &now.flag {
        notes.push(format!(
            "{}: no clip here is what the instance played then; {}",
            super::rpp::unloaded_text(u),
            if u.refused_in_round() {
                "end the round or the lesson in the instance (or take the experimental modules out of the patch), save, and check again"
            } else {
                "a plugin build that knows the patch loads it when the project opens (the flag is never read back), so open the project in REAPER with a newer enth, or write a patch it can load with enth rpp apply"
            }
        ));
    }
    if let Some(n) = now.not_loaded.as_ref().filter(|n| kept_own(n)) {
        let text = |k: &str| n.get(k).and_then(serde_json::Value::as_str).unwrap_or("?");
        notes.push(format!(
            "the record says a Recreate round or a lesson open in the instance refused the patch applied ({}: {}) and kept its own, whose fingerprint the record has: the clips compare with that patch as usual (plugin engine {}, {} module kinds)",
            text("code"),
            text("error"),
            text("engine"),
            n.get("kinds").map_or_else(|| "?".to_owned(), ToString::to_string)
        ));
    } else if let Some(n) = &now.not_loaded {
        let text = |k: &str| n.get(k).and_then(serde_json::Value::as_str).unwrap_or("?");
        notes.push(format!(
            "the record says the plugin could not load the instance's patch ({}: {}) and plays its init patch: no clip here is what the instance plays; in REAPER, Edit > Undo brings the patch from before the apply back (plugin engine {}, {} module kinds)",
            text("code"),
            text("error"),
            text("engine"),
            n.get("kinds").map_or_else(|| "?".to_owned(), ToString::to_string)
        ));
    }
    // The instance's settings outside its patch (A3): from a saved project; a record before version 4 has no MIDI.
    let midi_recorded = a.schema == ids::RPP_AUDITION;
    let changes = now
        .out
        .instance
        .as_ref()
        .map(|i| instance_changes(&a, i, midi_recorded));
    match &changes {
        Some(c) if !c.is_empty() => notes.push(format!(
            "the instance changed outside its patch since the audition: {}; no clip is what it plays now",
            c.join("; ")
        )),
        Some(_) if !midi_recorded => notes.push(format!(
            "the audition record ({}) did not record the instance's MIDI settings: a changed bend range or MPE layout is not seen (each clip's unchecked: midi); its bypass is compared",
            a.schema
        )),
        None if now.out.fingerprint.is_some() => notes.push("with --exchange the instance's bypass and MIDI settings are not compared (the record has none; each clip's unchecked: instance)".to_owned()),
        Some(_) | None => {}
    }
    notes.push("other tracks, their effects and the master are not compared: a track or mix clip can be out of date for reasons this does not see".to_owned());

    // Each patch's fingerprint now: the instance's for the baseline, the file's for a candidate.
    let mut patch_now: Vec<(String, Option<String>)> = Vec::new();
    // The plugin's build, when the record says (it could not load a patch): how many module kinds it knows.
    let kinds = now
        .not_loaded
        .as_ref()
        .and_then(|n| n.get("kinds"))
        .and_then(serde_json::Value::as_u64)
        .and_then(|k| usize::try_from(k).ok())
        .or_else(|| now.flag.as_ref().and_then(|u| u.kinds));
    // The instance plays its init patch (or a round's or a lesson's own), not the one it holds (the exchange record's
    // or the saved state's flag); not after a refusal that kept the round's or the lesson's patch (review 8, F1).
    let unloaded = now.not_loaded.as_ref().is_some_and(|n| !kept_own(n))
        || now.flag.as_ref().is_some_and(|u| !u.played_this());
    for p in &a.patches {
        let loaded = p
            .file
            .as_ref()
            .and_then(|f| patchio::load(Path::new(f)).ok());
        if let (Some(k), Some((patch, _))) = (kinds, &loaded) {
            let newer = newer_kinds(patch, k);
            if !newer.is_empty() {
                notes.push(format!(
                    "{}: the plugin cannot load it either: it uses {}, which the plugin's build (it knows {k} module kinds) does not know; it needs a newer plugin build",
                    p.label,
                    newer.join(", ")
                ));
            }
        }
        let fp = match &p.file {
            None => now.out.fingerprint.clone(),
            Some(_) => loaded.map(|(patch, _)| rpp::fingerprint(&patch.to_json(), &now.driven)),
        };
        if p.file.is_some() && fp.is_none() {
            notes.push(format!(
                "{}: {} cannot be read now",
                p.label,
                p.file.as_deref().unwrap_or("")
            ));
        }
        patch_now.push((p.label.clone(), fp));
    }
    let perf_changed = match (&a.performance, &performance_now) {
        (Some(was), Some(is)) => Some(was.fingerprint != is.fingerprint),
        _ => None,
    };
    let played_changed = match (&a.played, &now.played) {
        (Some(was), Some(is)) => Some(was.fingerprint != is.fingerprint),
        _ => None,
    };
    notes.extend(playing_notes(&Playing {
        audition: &a,
        exchange: args.exchange.is_some(),
        instance_gone: now.out.fingerprint.is_none(),
        given_now: performance_now.is_some(),
        played_changed,
        unknown_scheme: a
            .played
            .as_ref()
            .map(|p| p.fingerprint.as_str())
            .filter(|fp| rpp_played::Scheme::of_record(&a.schema, fp).is_none()),
    }));
    let span_changed = performance_now
        .as_ref()
        .and_then(|p| p.span.as_ref())
        .map(|s| !same_span(s, &a.span));
    let mut clips = Vec::with_capacity(a.clips.len());
    for c in &a.clips {
        let rendered = a.patches.iter().find(|p| p.label == c.patch);
        let fp_now = patch_now
            .iter()
            .find(|(l, _)| *l == c.patch)
            .and_then(|(_, f)| f.clone());
        let mut why = Vec::new();
        let mut unchecked = Vec::new();
        if now.out.fingerprint.is_none() {
            why.push("instance_missing".to_owned());
        } else if unloaded
            || rendered.is_none_or(|p| fp_now.as_deref() != Some(p.fingerprint.as_str()))
        {
            why.push("patch_changed".to_owned());
        }
        if changes.as_ref().is_some_and(|c| !c.is_empty()) {
            why.push("instance_changed".to_owned());
        }
        match perf_changed {
            Some(true) => why.push("performance_changed".to_owned()),
            Some(false) => {}
            None => unchecked.push("performance".to_owned()),
        }
        match played_changed {
            Some(true) if !why.iter().any(|w| w == "performance_changed") => {
                why.push("performance_changed".to_owned());
            }
            Some(_) => {}
            None => unchecked.push("played".to_owned()),
        }
        match span_changed {
            Some(true) => why.push("span_changed".to_owned()),
            None if performance_now.is_some() => unchecked.push("span".to_owned()),
            Some(false) | None => {}
        }
        if now.out.fingerprint.is_some() {
            match &changes {
                None => unchecked.push("instance".to_owned()),
                Some(_) if !midi_recorded => unchecked.push("midi".to_owned()),
                Some(_) => {}
            }
        }
        clips.push(CheckClipOut {
            label: c.label.clone(),
            patch: c.patch.clone(),
            source: c.source.clone(),
            file: c.file.clone(),
            state: if why.is_empty() { "fresh" } else { "stale" }.to_owned(),
            why,
            unchecked,
            is_patch_now: !unloaded
                && rendered.is_some_and(|p| {
                    now.out.fingerprint.as_deref() == Some(p.fingerprint.as_str())
                }),
        });
    }
    let stale = clips.iter().filter(|c| c.state == "stale").count();
    let fresh = clips.len() - stale;
    // The project to audition again: the one checked, or the audition's own (never the exchange record).
    let project = args
        .project
        .as_deref()
        .map_or_else(|| a.project.clone(), patchio::show);
    let hint = if stale == 0 {
        "the clips stand for the project as checked; listen on".to_owned()
    } else if now.out.fingerprint.is_none() {
        format!(
            "{project} no longer holds the instance: find it with enth rpp list {project}, then audition again with --fx"
        )
    } else {
        format!(
            "render them again from the project as it is now: enth rpp audition {project} … --out NEW (the same candidates and span{})",
            if a.performance.is_some() {
                ", --performance with a new receipt of the same span"
            } else {
                ""
            }
        )
    };
    let out = RppCheckOut {
        schema: ids::RPP_CHECK.to_owned(),
        audition: patchio::show(&file),
        instance: a
            .instance
            .fx_guid
            .clone()
            .unwrap_or_else(|| a.instance.index.to_string()),
        patch_now: now.out,
        performance_now,
        played_now: now.played,
        clips,
        fresh,
        stale,
        all_fresh: stale == 0,
        notes,
        hint,
    };
    let mut reply = Reply::keeping(&out, &["span", "played_now"]);
    for n in &out.notes {
        reply = reply.note(&format!("note: {n}"));
    }
    Ok(reply)
}
