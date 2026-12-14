//! **Owner: lane CAP** (2026-12-14). `enth rpp audition` (`enth.rpp-audition/2`): a passage of a REAPER project
//! rendered by REAPER itself (its command-line render of copies of the project) with the project's patch and with
//! candidates, as the synth alone, its track or the mix, handed to `enth audition` as aligned, labelled clips. Small
//! on purpose: what changed, the window, the levels and gains, and where the clips are; the audio stays in files.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::audition::LevelOut;
use super::handoff::RppInstanceOut;
use super::types::ChangeOut;

/// `enth.rpp-audition/2`: the project's patch and candidates, rendered by REAPER over one window, as clips.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppAuditionOut {
    /// `enth.rpp-audition/2`.
    pub schema: String,
    /// The project read. It is never written: every render is of a copy.
    pub project: String,
    /// The project's bytes were the same after the renders as before. False only when something else (REAPER, the
    /// owner) saved it meanwhile: the clips are then of the project as it was read.
    pub project_unchanged: bool,
    /// The instance whose patch is swapped.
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
