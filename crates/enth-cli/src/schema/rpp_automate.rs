//! **Owner: lane ENV** (2026-12-15). `enth rpp automate` (`enth.rpp-automate/1`): a performance's macro moves written
//! into a REAPER project as the instance's automation envelopes, and the plan the live action "enth: write automation"
//! reads (`enth.rpp-automation/1`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::handoff::RppInstanceOut;

/// `enth.rpp-automate/1`: what was written into which envelopes, over which range, and how the edges join.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppAutomateOut {
    /// `enth.rpp-automate/1`.
    pub schema: String,
    /// The project read.
    pub project: String,
    /// The performance whose moves were written, and its fingerprint (`fnv1a64:`, as a receipt's `fingerprints.perf`).
    pub performance: AutomatePerfOut,
    /// The instance as written (its envelopes and fingerprint after the write).
    pub instance: RppInstanceOut,
    /// Where the performance's time 0 is in the project (s): the receipt's `window.start_s`, or `--at`.
    pub time0_s: f64,
    /// The range written, project seconds `[from_s, to_s)`: the performance's window (its lead-in and the span) unless
    /// `--from` / `--to` narrowed it. Every point outside it is kept.
    pub range: AutomateRangeOut,
    /// One per envelope written, in parameter order.
    pub envelopes: Vec<AutomateEnvelopeOut>,
    /// The instance's fingerprint before the write.
    pub fingerprint_before: String,
    /// Its fingerprint after: an envelope added on a macro that had none changes it (the macro's value becomes
    /// REAPER's, which the fingerprint leaves out); the next `enth rpp apply --fingerprint` checks this one.
    pub fingerprint: String,
    /// The project written: a copy, the project itself with `--in-place`, or null with `--live`.
    pub out: Option<String>,
    /// `--in-place`: where the project's old bytes are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
    /// `--live`: the plan written for the "enth: write automation" action (`<fx-guid>.automation.json` in the exchange
    /// folder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// The written file was read back: every envelope holds the planned points, plays the performance's curve inside
    /// the range and its old curve outside, and every other line is the project's. With `--live`, the same was checked
    /// on the saved project in memory.
    pub verified: bool,
    /// What the musician should know.
    pub notes: Vec<String>,
    /// What to do next.
    pub hint: String,
}

/// The performance read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutomatePerfOut {
    /// The file.
    pub file: String,
    /// Its fingerprint (`fnv1a64:` of its compact JSON, as a receipt's `fingerprints.perf`).
    pub fingerprint: String,
    /// Its length (s).
    pub dur_s: f64,
    /// The receipt that placed it (`--performance`), or null with `--at`.
    pub receipt: Option<String>,
}

/// A range in project seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutomateRangeOut {
    /// Where it starts (s): points at and after it are replaced.
    pub from_s: f64,
    /// Where it ends (s): points from here on are kept.
    pub to_s: f64,
    /// It starts before the receipt's span: it covers the lead-in (a note held into the span, replayed from its
    /// note-on), whose automation the performance also holds.
    pub lead_in: bool,
}

/// One envelope written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutomateEnvelopeOut {
    /// `macro1` … `macro8`.
    pub control: String,
    /// The macro's name in the instance's patch, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// What the macro drives in the instance's patch (`filter1.cutoff +40%`); empty: nothing yet.
    pub routes: Vec<String>,
    /// The host parameter (0-7 the macros).
    pub param_index: usize,
    /// REAPER's identifier for it in the project (`0:825615486`: its index and nice-plug's hash of its id, the same in
    /// CLAP and VST3 projects).
    pub ident: String,
    /// The envelope was made (the parameter had none).
    pub created: bool,
    /// The performance's moves of this control.
    pub moves: usize,
    /// The points written inside the range, the joins at its edges included.
    pub points: usize,
    /// How the moves' shapes were written: `exact` (jumps as square points, glides as linear ones: REAPER plays both
    /// as the performance does).
    pub shapes: String,
    /// The envelope's points removed from inside the range.
    pub replaced: usize,
    /// Its points kept before the range.
    pub kept_before: usize,
    /// Its points kept from the range's end on.
    pub kept_after: usize,
    /// The two edges: the old curve's value outside and the new one's inside (0-1).
    pub joins: Vec<AutomateJoinOut>,
}

/// An edge of the range.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutomateJoinOut {
    /// `start` or `end`.
    pub edge: String,
    /// Where (s).
    pub at_s: f64,
    /// The envelope's value just outside the range there, kept (0-1; the patch's value where it had no envelope).
    pub outside: f64,
    /// The new curve's value just inside it (0-1).
    pub inside: f64,
}

/// `enth.rpp-automation/2`: what the live action "enth: write automation" writes into the running project's instance
/// (`<fx-guid>.automation.json` in the exchange folder). It cuts the live envelopes at the edges itself, by the same
/// rules, so an edit made in REAPER since the save is joined and not lost. Version 2 (lane FXA, 2026-12-15) adds
/// `base` and `written_at`: the action refuses a plan made for another patch than the instance has, says how old the
/// plan is, and renames a plan it wrote to `<fx-guid>.automation.done.json`; it refuses a version 1 plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppAutomationPlan {
    /// `enth.rpp-automation/2`.
    pub schema: String,
    /// The instance's FX GUID (`{…}`): the action refuses another instance.
    pub fx_guid: String,
    /// The instance's patch fingerprint in the saved project the plan was made from (`fp2:`, the output's
    /// `fingerprint_before`): the action refuses the plan when the running instance has another (its patch changed in
    /// REAPER since that save).
    pub base: String,
    /// When the plan was written (UTC, `2026-12-15T09:30:00Z`): the action says how old it is.
    pub written_at: String,
    /// The performance.
    pub performance: String,
    /// Its fingerprint.
    pub perf_fingerprint: String,
    /// The range's start, project seconds: points at and after it are replaced.
    pub from_s: f64,
    /// The range's end: points from here on are kept.
    pub to_s: f64,
    /// Points already on an envelope may be replaced inside the range (`--replace`); otherwise such an envelope is
    /// refused.
    pub replace: bool,
    /// The envelopes, in parameter order.
    pub envelopes: Vec<AutomationPlanEnvelope>,
}

/// One envelope of a plan.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutomationPlanEnvelope {
    /// The host parameter (0-7 the macros).
    pub param_index: usize,
    /// Its name (`macro1`).
    pub control: String,
    /// The new points inside the range, without the joins: `[time_s, value 0-1, shape]` (0 linear, 1 square), the
    /// first at `from_s`, the last square.
    pub points: Vec<[f64; 3]>,
}
