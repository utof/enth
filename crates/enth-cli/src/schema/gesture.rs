//! **Owner: lane MOM** (2026-12-15). `enth gesture` (`enth.gesture/2` since lane GFT added `settings.fit` and
//! `rendered_s`): a few moments of a target sound turned into editable automation. The controls fitted at the
//! moments and along a grid, the curves simplified to a few points, what the simplification costs, and the two
//! editable forms (performance moves, an MSEG proposal).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::types::{PerfFile, PerfOut};

/// `enth.gesture/2`: the gesture fitted to a target, simplified, and offered as performance moves or an MSEG.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureOut {
    /// `enth.gesture/2`.
    pub schema: String,
    /// The patch, as given. Never written: the forms below are what to apply.
    pub patch: String,
    /// What was imitated.
    pub target: GestureTargetOut,
    /// The performance every render plays: its notes, timing and tuning are never changed.
    pub perf: PerfOut,
    /// How the fit and the simplification ran.
    pub settings: GestureSettingsOut,
    /// The moments, marked (`--at`) or picked (`--auto`), in time order.
    pub moments: Vec<GestureMomentOut>,
    /// The controls, each with its simplified curve.
    pub controls: Vec<GestureControlOut>,
    /// The judged distance to the target, mean over the frames' windows.
    pub distances: GestureDistancesOut,
    /// What the simplification lost against the dense fit, in the descriptors' own units.
    pub loss: GestureLossOut,
    /// How many points the player keeps.
    pub lanes: GestureLanesOut,
    /// The two editable forms.
    pub forms: GestureFormsOut,
    /// Moves of other controls in the performance, kept exactly as they were.
    pub kept: Vec<GestureKeptOut>,
    /// Renders in all (the fit, the played versions, the refinement).
    pub renders: usize,
    /// Seconds of audio rendered in all (lane GFT): what the fit's candidates rendered (from frame 0, from a kept
    /// render's pause, or from the fitted curve's pause in the causal fit, which also carries that curve forward once),
    /// and each whole play of the phrase.
    pub rendered_s: f64,
    /// The flags that repeat this run after the same inputs (`PATCH`, `--target`, `--target-perf` and the performance
    /// flags), quoted for `sh`: the moments as `--at` (picked ones too) and every setting given other than its default
    /// (`--controls`, `--pin`, `--fit held`, `--sweeps`, `--max-points`, …; lane FIX, 2026-12-15: before, only `--at` and
    /// `--pin`). Edit a time and run again to shift a moment.
    pub rerun: String,
    /// The `enth audition` command that plays the target window, the dense fit and the simplified result side by
    /// side, when `--out` wrote them; null otherwise.
    pub audition: Option<String>,
    /// Files written (`--out`).
    pub wrote: Vec<String>,
    /// Every frame (`--full`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<Vec<GestureFrameOut>>,
    /// What to do next.
    pub hint: String,
}

/// The target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureTargetOut {
    /// `file` (a sound file's window) or `patch` (a patch played with a performance).
    pub kind: String,
    /// The file or patch, as given.
    pub source: String,
    /// Where the window starts in the file, seconds (0 for a patch).
    pub start_s: f64,
    /// Where the performance came from: `--perf`, `--target-perf`, the file's own (`enth render`'s chunk), or the
    /// default.
    pub perf_from: String,
}

/// The settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureSettingsOut {
    /// The judged distance: `window-logmel-l1/1`, the match metric's log-mel L1 on one window, unnormalised (the
    /// level counts), in natural-log units (0.1 is about 0.9 dB on average over the mel bands).
    pub metric: String,
    /// The window each frame judges, ms.
    pub window_ms: f64,
    /// The most time between frames of the dense grid, ms (0: the moments and pins only).
    pub hop_ms: f64,
    /// How curves are simplified.
    pub simplify: String,
    /// The simplification's bound: no dense point further than this from the simplified curve, in % of the
    /// control's range (a macro's knob, a parameter's normalised range).
    pub tolerance_pct: f64,
    /// The most points per control (`--max-points`), if capped.
    pub max_points: Option<usize>,
    /// The bound on the judged distance (`--max-loss`): points are added back until no window's distance grows by
    /// more than this over the dense fit's, if given.
    pub max_loss: Option<f64>,
    /// Renders per moment.
    pub budget: usize,
    /// Renders per grid frame.
    pub frame_budget: usize,
    /// The search seed.
    pub seed: u64,
    /// How a candidate played the time before its window (`--fit`, lane GFT): `held` (its setting from time 0) or
    /// `causal` (the curve fitted so far, then a ramp to it).
    pub fit: String,
    /// The causal fit's passes over the phrase (`--sweeps`); null for the held fit.
    pub sweeps: Option<usize>,
}

/// A moment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureMomentOut {
    /// Seconds.
    pub time_s: f64,
    /// Its label (`--at 1.2=closing`).
    pub label: Option<String>,
    /// `marked` (`--at`) or `auto`.
    pub picked: String,
    /// Why an automatic moment was picked: the descriptors that turn most there (each one's departure from the
    /// straight line between its neighbours, in its unit).
    pub why: Option<String>,
    /// Each control's fitted position there (0-1, in `controls` order).
    pub values: Vec<f64>,
    /// The judged distance of that setting held still.
    pub distance: f64,
}

/// A control and its simplified curve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureControlOut {
    /// `macro1`…`macro8`, or a parameter address.
    pub control: String,
    /// The macro's name, if it has one.
    pub name: Option<String>,
    /// What it moves: a macro's destinations, or the parameter itself.
    pub drives: Vec<String>,
    /// The macro that plays a parameter's curve in the performance (a new route from a macro nothing used); null for
    /// a macro, or when the curve is flat or no macro is free.
    pub carrier: Option<String>,
    /// The simplified curve: the first point holds from the start of the performance, each later one is reached by
    /// a straight line from the one before.
    pub points: Vec<GesturePointOut>,
    /// Points of the dense fit.
    pub dense_points: usize,
    /// The largest deviations of the simplified curve from the dense fit, the largest first (at most 3).
    pub deviations: Vec<GestureDeviationOut>,
    /// The performance had moves of this control, replaced by these (`--replace`, or the target file's own).
    pub replaced: bool,
}

/// A point of a simplified curve.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GesturePointOut {
    /// Seconds.
    pub time_s: f64,
    /// The macro position that plays it, 0-1 (the control's own knob, or its carrier's); null when no macro plays
    /// it.
    pub macro_value: Option<f64>,
    /// What that means in real units, per destination (`spectrum1.morph 42 %`).
    pub real: Vec<String>,
    /// How it is reached: `hold` (the first point, from the start) or `linear` (from the point before).
    pub shape: String,
    /// The moment's label, when the point is at a moment.
    pub label: Option<String>,
    /// Pinned (`--pin`).
    pub pinned: bool,
}

/// A deviation of the simplified curve from the dense fit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureDeviationOut {
    /// Seconds.
    pub time_s: f64,
    /// Simplified minus dense, in % of the control's range.
    pub off_pct: f64,
    /// The dense fit there, in real units.
    pub dense: Vec<String>,
    /// The simplified curve there, in real units.
    pub simplified: Vec<String>,
}

/// The judged distances, mean over the frames' windows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureDistancesOut {
    /// The patch as it is, the controls never moving.
    pub unmoved: f64,
    /// Each frame's own best setting held still (what the fit found, frame by frame).
    pub fit: f64,
    /// The dense curves played (a move at every frame).
    pub dense: f64,
    /// The simplified curves played: what the forms below play.
    pub simplified: f64,
    /// The window whose distance grew most from dense to simplified: by how much.
    pub worst_growth: f64,
    /// Where, seconds.
    pub worst_growth_at_s: f64,
}

/// The loss report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureLossOut {
    /// Per descriptor, the largest growth of its distance to the target from dense to simplified first (the 4 worst;
    /// all with `--full`).
    pub descriptors: Vec<GestureDescriptorLossOut>,
    /// The windows whose judged distance grew most, the worst first (3; all with `--full`).
    pub windows: Vec<GestureWindowLossOut>,
    /// Points added back to meet `--max-loss`.
    pub refined: usize,
    /// Whether every window is within `--max-loss`; null without it.
    pub within: Option<bool>,
}

/// One descriptor's loss.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureDescriptorLossOut {
    /// `level`, `centroid`, `harmonic N` (of the note playing), `between harmonics`.
    pub descriptor: String,
    /// `dB` or `oct`.
    pub unit: String,
    /// What a difference in it sounds like.
    pub sounds_like: String,
    /// The largest growth of `|version − target|` from dense to simplified, in its unit.
    pub max_growth: f64,
    /// Where, seconds.
    pub at_s: f64,
    /// The mean growth.
    pub mean_growth: f64,
    /// The mean `|dense − target|`.
    pub dense_off: f64,
    /// The mean `|simplified − target|`.
    pub simplified_off: f64,
}

/// One window's loss.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureWindowLossOut {
    /// The window's centre, seconds.
    pub time_s: f64,
    /// The judged distance of the dense version.
    pub dense: f64,
    /// Of the simplified version.
    pub simplified: f64,
    /// The descriptors that moved furthest from the target there (`harmonic 3 +2.1 dB`), at most 2.
    pub grew: Vec<String>,
}

/// How many points the player keeps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureLanesOut {
    /// Controls (automation lanes).
    pub controls: usize,
    /// Points over all of them.
    pub points: usize,
    /// Points the dense fit had.
    pub dense_points: usize,
    /// In words.
    pub text: String,
}

/// The editable forms.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureFormsOut {
    /// Performance moves.
    pub perf: GesturePerfFormOut,
    /// An MSEG per control, restarted by each note.
    pub mseg: GestureMsegFormOut,
}

/// The performance form.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GesturePerfFormOut {
    /// When it fits.
    pub fits_when: String,
    /// Moves added.
    pub moves: usize,
    /// The performance with the moves merged (exact numbers): every other control's moves as they were.
    pub perf_json: PerfFile,
    /// The ops a parameter's carrier needs (its base, the new route, the macro's name), applied to the patch before
    /// the performance plays; empty when every control is a macro. Existing routes and assignments are untouched.
    pub ops: Vec<Value>,
}

/// The MSEG form.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureMsegFormOut {
    /// Whether it fits: `yes` (the curve repeats with each note), `no` (it does not), `unknown` (one note).
    pub fits: String,
    /// Why, in words.
    pub why: String,
    /// One shape per control.
    pub shapes: Vec<GestureMsegShapeOut>,
    /// The ops that add the MSEGs and their routes (and set a replaced macro's knob to 0): `enth edit --ops`.
    pub ops: Vec<Value>,
    /// Controls left out, and why.
    pub skipped: Vec<String>,
}

/// One MSEG shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureMsegShapeOut {
    /// The control it replaces.
    pub control: String,
    /// The new MSEG's id.
    pub id: String,
    /// Its length from the note-on, seconds.
    pub length_s: f64,
    /// Its points.
    pub points: usize,
    /// The largest difference from the dense curve, in % of the control's range.
    pub worst_pct: f64,
}

/// Moves of a control the gesture leaves alone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureKeptOut {
    /// `macroN` or `modwheel`.
    pub control: String,
    /// Its moves, unchanged in the merged performance.
    pub moves: usize,
}

/// One frame (`--full`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GestureFrameOut {
    /// Seconds.
    pub time_s: f64,
    /// The moment it is (index into `moments`), if any.
    pub moment: Option<usize>,
    /// Each control's fitted position, 0-1.
    pub values: Vec<f64>,
    /// The judged distance of the fitted setting held still.
    pub fit: f64,
    /// Of the dense version played.
    pub dense: f64,
    /// Of the simplified version played.
    pub simplified: f64,
    /// Renders the frame's fit used.
    pub renders: usize,
}
