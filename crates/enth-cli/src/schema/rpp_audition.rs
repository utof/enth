//! **Owner: lane CAP** (2026-12-14). `enth rpp audition` (`enth.rpp-audition/4`): a passage of a REAPER project
//! rendered by REAPER itself (its command-line render of copies of the project) with the project's patch and with
//! candidates, as the synth alone, its track or the mix, handed to `enth audition` as aligned, labelled clips. Small
//! on purpose: what changed, the window, the levels and gains, and where the clips are; the audio stays in files.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::audition::LevelOut;
use super::handoff::{RppInstanceOut, RppMidiOut, RppUnloadedOut};
use super::types::ChangeOut;

/// `enth.rpp-audition/4`: the project's patch and candidates, rendered by REAPER over one window, as clips. Version 3
/// (lane ENV, 2026-12-15) adds `time0_s` and `played`; version 4 (lane FXE, 2026-12-19, A3 of the fourth review)
/// records the instance's MIDI settings (`instance.midi`, left out at the defaults, so a version 3 record, which never
/// has it, cannot be told from one at the defaults). `enth rpp check` still reads version 2 and 3 records.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppAuditionOut {
    /// `enth.rpp-audition/4`.
    pub schema: String,
    /// The project read. It is never written: every render is of a copy.
    pub project: String,
    /// The project's bytes were the same after the renders as before. False only when something else (REAPER, the
    /// owner) saved it meanwhile: the clips are then of the project as it was read.
    pub project_unchanged: bool,
    /// The instance whose patch is swapped, with its bypass and MIDI settings at the audition.
    pub instance: RppInstanceOut,
    /// The span asked for (project seconds).
    pub span: HostSpanOut,
    /// The one window every clip covers (project seconds): the span with `pre_s` before it and `tail_s` after it,
    /// so it starts before the passage and carries the release. Every render is of exactly this range.
    pub window: HostWindowOut,
    /// The project's patch (`baseline`, first) and each candidate, with what it changes.
    pub patches: Vec<HostPatchOut>,
    /// The sources rendered: how each was made and what else is in it.
    pub sources: Vec<HostSourceOut>,
    /// One clip per patch and source, in the order heard (each source's patches side by side).
    pub clips: Vec<HostClipOut>,
    /// How REAPER was run.
    pub renders: HostRendersOut,
    /// The performance the clips were made against (`--receipt` or `--perf`; lane EXC), or null when none was given:
    /// `enth rpp check` then cannot say whether the playing changed since.
    pub performance: Option<HostPerfOut>,
    /// Where the performance's time 0 falls in every render, in seconds from the render's start (lane ENV): the
    /// receipt's `window.start_s` less the window's start. Give it to `enth phrase` as `target_offset_s` or to
    /// `enth gesture` as `--target RENDER.wav@T`. Negative when the performance starts before the window (a note held
    /// into the span from before it: give `--pre` the lead-in); null without a receipt of this span.
    #[serde(default)]
    pub time0_s: Option<f64>,
    /// What the project plays the instance over the window, as one fingerprint (lane ENV): its envelopes there, the
    /// MIDI that reaches it, the tempo. `enth rpp check` computes it again from the project, so a moved point or an
    /// edited note makes the clips stale without a new capture. Null in a version 2 record.
    #[serde(default)]
    pub played: Option<PlayedOut>,
    /// This object, saved in `out` as `rpp-audition.json`: what `enth rpp check` reads to say whether the clips still
    /// stand for the project (lane EXC).
    pub record: String,
    /// The folder holding the clips, the manifest and REAPER's own files (`renders/`).
    pub out: String,
    /// `enth audition`'s manifest (`audition.json`) in `out`: the clips' full description.
    pub manifest: String,
    /// What to know before listening.
    pub notes: Vec<String>,
    /// The next step.
    pub hint: String,
}

/// A span (project seconds).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostSpanOut {
    pub start_s: f64,
    pub end_s: f64,
}

/// The common window (project seconds).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostWindowOut {
    pub start_s: f64,
    pub end_s: f64,
    /// Before the span (`--pre`; less when the span starts within it of the project's start).
    pub pre_s: f64,
    /// After the span (`--tail`): the release, and the tails of the effects.
    pub tail_s: f64,
}

/// One patch rendered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostPatchOut {
    /// `baseline` (the project's own patch), or the candidate's label (`--labels`, else its file name).
    pub label: String,
    /// The candidate's file; absent for the baseline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Its fingerprint in the instance, as `enth rpp export` gives it (the baseline's is what `enth rpp apply`
    /// checks; a candidate's is what the instance has once it is applied).
    pub fingerprint: String,
    /// What it changes from the baseline, in real units (`enth diff`'s); empty for the baseline.
    pub changes: Vec<ChangeOut>,
    /// The same sound as the baseline (no change but its name or engine version).
    pub same_as_baseline: bool,
}

/// One source: how its renders are made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostSourceOut {
    /// `synth`, `track` or `mix` (also the clips' `--signals`).
    pub name: String,
    /// How the copy is rendered.
    pub how: String,
    /// The FX bypassed in the copy, as the project names them: for `synth`, those after the instance on its track; for
    /// `synth` and `track`, the master's (`master: <name>`).
    pub bypassed: Vec<String>,
    /// What else is in it, which a command-line render of a copy cannot take out.
    pub includes: Vec<String>,
}

/// One clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostClipOut {
    /// What `enth audition` calls it: `<patch> <source>`.
    pub label: String,
    /// The patch's label.
    pub patch: String,
    /// The source's name.
    pub source: String,
    /// The clip (`enth audition`'s WAV: mono, 16-bit, its rate, level-matched unless `--no-match`).
    pub file: String,
    /// REAPER's own render (32-bit float WAV at the render rate, both channels, no gain).
    pub render: String,
    /// The copy of the project REAPER rendered (absent once removed; `--keep-copies` keeps it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    /// REAPER's render as it is, over the window: its loudness and peak.
    pub original: LevelOut,
    /// The gain the clip got (dB): the level match (to `enth audition`'s target) and any common cut.
    pub gain_db: f64,
    /// REAPER's run (s, wall clock: start, render, quit).
    pub render_s: f64,
}

/// How REAPER was run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostRendersOut {
    /// The runs (one per clip).
    pub count: usize,
    /// All of them (s, wall clock).
    pub seconds: f64,
    /// The REAPER binary (`--reaper`) or the command template (`--reaper-command`).
    pub reaper: String,
    /// The renders' sample rate (Hz).
    pub sample_rate: u32,
    /// How REAPER was given paths: `native` (this system's), or `windows` (a Windows REAPER under Wine: `--wine`,
    /// `--path-map`).
    pub paths: String,
    /// For `windows`, each folder's Windows path as `POSIX=WINDOWS`, the longest first, `/=Z:\` (Wine's default
    /// drive) last unless moved; empty for `native`.
    pub path_map: Vec<String>,
    /// The configuration file REAPER ran with (`--reaper-config`, as REAPER was given it: `-cfgfile`), or null for
    /// its own.
    pub config: Option<String>,
}

/// What a saved project plays an instance over a window (lane ENV, 2026-12-15; `crate::rpp_played`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayedOut {
    /// The window (project seconds).
    pub from_s: f64,
    /// Its end.
    pub to_s: f64,
    /// The scheme's name and FNV-1a 64 of what plays there, 16 hex digits (review 8, 2026-12-20: `played3:` for
    /// scheme 3, `played2:` for scheme 2; records before wrote `fnv1a64:`, scheme 1 in a version 3 record, scheme 2 in
    /// a version 4 one; `enth rpp check` computes it again in the record's own scheme): the instance's envelopes (identifier, active, range, automation items, and the
    /// points that set its values in the window: the last before it, those inside, the first after, with their bezier
    /// tension; not their selection), the MIDI items overlapping the window on its track and on the tracks that send to it (position,
    /// length, loop, mute, offset, rate, takes, events, a pooled item's with its pool's; not selection, editor views or
    /// GUIDs), those sends and tracks' mutes, and the tempo (the tempo envelope's points with their tension); each
    /// automation item on the instance's envelopes (where it sits and plays, its pool's points), REAPER's parameter
    /// modulation and MIDI learn on its parameters, and the FX before it in its chain (not the lines that only show, arm,
    /// identify or name it or its envelopes, scheme 3). Audio items and other tracks'
    /// effects and envelopes are not in it.
    pub fingerprint: String,
    /// The instance's envelopes counted.
    pub envelopes: usize,
    /// Their points counted.
    pub points: usize,
    /// The MIDI items counted.
    pub items: usize,
    /// The tracks whose MIDI counted (from 1): the instance's and those sending to it.
    pub tracks: Vec<usize>,
}

/// The performance an audition was made against (lane EXC, 2026-12-15).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HostPerfOut {
    /// `receipt` (`enth perf from-reaper`'s receipt, as the export action writes it with a time selection) or `perf`
    /// (an `enth.perf/1` file).
    pub from: String,
    /// The file read.
    pub file: String,
    /// The performance fingerprint (`fnv1a64:`, as the receipt's `fingerprints.perf`).
    pub fingerprint: String,
    /// The span it was captured over (project seconds); null for a performance file, which has none.
    pub span: Option<HostSpanOut>,
    /// The patch fingerprint the receipt was captured with; null for a performance file.
    pub patch_fingerprint: Option<String>,
}

/// `enth.rpp-check/3` (lane EXC, 2026-12-15; version 2 lane ENV; version 3 lane FXE, 2026-12-19): whether an
/// audition's clips still stand for the project, clip by clip. A clip is stale when what it rendered is not what would
/// be rendered now: its patch (the project's for the baseline, the candidate file's for a candidate, with the automated
/// values left out as the fingerprint does), the instance's bypass or MIDI settings (version 3), the performance (by
/// its fingerprint, or by what the project plays the instance: `played_now`) or the span.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppCheckOut {
    /// `enth.rpp-check/3`.
    pub schema: String,
    /// The audition record read (`rpp-audition.json`).
    pub audition: String,
    /// The instance's FX GUID (or its number when it has none), as the audition names it.
    pub instance: String,
    /// The instance's patch now, and where that comes from.
    pub patch_now: CheckPatchNowOut,
    /// The performance now (`--receipt` or `--perf`), or null when none was given.
    pub performance_now: Option<HostPerfOut>,
    /// What the saved project plays the instance over the audition's window now (lane ENV), or null: when the patch
    /// now comes from the exchange record, or the audition recorded none (a version 2 record).
    pub played_now: Option<PlayedOut>,
    /// One entry per clip, in the audition's order.
    pub clips: Vec<CheckClipOut>,
    /// How many clips are fresh and how many stale.
    pub fresh: usize,
    pub stale: usize,
    /// Every clip is fresh (nothing that was checked changed; see each clip's `unchecked`).
    pub all_fresh: bool,
    /// What to know.
    pub notes: Vec<String>,
    /// The next step.
    pub hint: String,
}

/// The instance's patch as it is now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckPatchNowOut {
    /// `project` (the saved project: `--project`, else the one the audition rendered) or `exchange` (the record the
    /// live actions keep, `--exchange`: as of its last export or apply).
    pub from: String,
    /// The file read.
    pub file: String,
    /// The instance's patch fingerprint (`fp2:`), or null when the project no longer holds the instance.
    pub fingerprint: Option<String>,
    /// For `exchange`: `export`, `apply`, `undone` (the apply was undone in REAPER), `changed` (the instance's patch
    /// changed in REAPER since the apply) or `not_loaded` (lane FXA: the plugin could not load the patch it holds and
    /// plays its init patch, so every clip is `patch_changed`), and when (UTC) the live actions wrote the record.
    pub event: Option<String>,
    pub at: Option<String>,
    /// For `exchange` after an apply: the label of the audition's patch that the instance holds now, when it is one of
    /// them.
    pub applied: Option<String>,
    /// For `project`: the instance's bypass and MIDI settings now (version 3, lane FXE); null with `exchange` (the
    /// record has none) or when the project no longer holds the instance.
    pub instance: Option<CheckInstanceOut>,
}

/// The instance's settings outside its patch that change what a clip holds (lane FXE, A3 of the fourth review).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckInstanceOut {
    /// Bypassed in REAPER (its clips are silent).
    pub bypassed: bool,
    /// Offline in REAPER (its clips are silent).
    pub offline: bool,
    /// Its MIDI input settings when they are not the defaults (a bend of ±2 semitones, MPE off), else null.
    pub midi: Option<RppMidiOut>,
    /// The plugin's flag in the saved state that it could not load the instance's patch (it played its init patch
    /// when the project was saved), or null: with it, every clip is `patch_changed`.
    pub patch_unloaded: Option<RppUnloadedOut>,
}

/// One clip's verdict.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CheckClipOut {
    pub label: String,
    /// The patch's label (`baseline` or a candidate's).
    pub patch: String,
    pub source: String,
    /// The clip's file.
    pub file: String,
    /// `fresh` (nothing checked changed) or `stale`.
    pub state: String,
    /// Why it is stale: `patch_changed` (the instance's patch, for the baseline; the candidate file, for a candidate),
    /// `instance_changed` (version 3: the instance was bypassed or offline at the audition and is not now, or the
    /// reverse, or its MIDI settings changed: its bend range or MPE layout; `patch_now.instance` and a note say which),
    /// `performance_changed` (the performance given now has another fingerprint, or the project plays the instance
    /// something else over the window: `played_now`), `span_changed` (the performance now covers another span than the
    /// clips), `instance_missing` (the project has no such instance now).
    pub why: Vec<String>,
    /// What could not be checked: `performance` (none recorded at the audition, or none given now), `span` (a
    /// performance file has no span), `played` (what the project plays was not compared: a version 2 record, or the
    /// patch now from the exchange record), `instance` (the instance's bypass and MIDI settings were not compared: the
    /// patch now from the exchange record), `midi` (its MIDI settings were not compared: a record before version 4).
    pub unchecked: Vec<String>,
    /// Its patch is the instance's patch now (the baseline before any edit, or the candidate applied since).
    pub is_patch_now: bool,
}
