//! **Owner: lane CAP** (2026-12-14). What REAPER's capture action writes (`enth.reaper-capture/1`, read by `enth perf
//! from-reaper`) and what that command prints (`enth.perf-from-reaper/1`, also its receipt file). Both are printed
//! and read exactly (no 4-digit rounding): times in seconds and values are passed on as they are.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::types::PerfFile;

/// `enth.reaper-capture/1`: the facts REAPER gave about the passage an enth instance plays, written by
/// `scripts/reaper/enth_capture.lua` (the "enth: export patch" action with a time selection). Only REAPER's own
/// answers, in project seconds: every MIDI event of the items that can reach the instance, the sends between the
/// tracks, the instance's automation envelopes, its chain, the tempo map and its saved state. `enth perf from-reaper`
/// interprets them (`crate::capture`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ReaperCapture {
    /// `enth.reaper-capture/1`.
    pub schema: String,
    /// REAPER's version (`GetAppVersion`).
    #[serde(default)]
    pub reaper: String,
    /// The project's file name, without its folder (empty when unsaved).
    #[serde(default)]
    pub project: String,
    /// The project's sample rate (Hz; 0 when REAPER did not say).
    #[serde(default)]
    pub sample_rate: f64,
    /// The time selection (project seconds).
    pub span: CaptureSpan,
    /// Items were read from here on (project seconds): the earliest start of an item that sounds in the span or
    /// leads into it.
    pub lookback_s: f64,
    /// The instance.
    pub instance: CaptureInstance,
    /// The instance's saved state.
    pub state: CaptureState,
    /// The instance's track and every track that sends MIDI to it (directly or through others), with their items.
    pub tracks: Vec<CaptureTrack>,
    /// The sends between those tracks, the instance track's other receives, and its own sends.
    #[serde(default)]
    pub sends: Vec<CaptureSend>,
    /// The instance's automation envelopes.
    #[serde(default)]
    pub envelopes: Vec<CaptureEnvelope>,
    /// Parameters of the instance driven by something other than an envelope (REAPER's parameter modulation, link
    /// or MIDI learn).
    #[serde(default)]
    pub driven: Vec<CaptureDriven>,
    /// The tempo map.
    pub tempo: CaptureTempo,
}

/// A time span (project seconds).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureSpan {
    pub start_s: f64,
    pub end_s: f64,
}

/// The captured instance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureInstance {
    /// Its track's number, from 1.
    pub track_index: usize,
    /// Its place in the track's chain, from 0.
    pub fx_index: usize,
    /// Its FX GUID (`{…}`).
    pub fx_guid: String,
    /// The name REAPER shows for it.
    #[serde(default)]
    pub fx_name: String,
    /// `CLAP` or `VST3`.
    pub format: String,
    /// Not bypassed.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Offline.
    #[serde(default)]
    pub offline: bool,
    /// REAPER's wet/dry for it (1 = all wet), when REAPER gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wet: Option<f64>,
}

const fn yes() -> bool {
    true
}

/// The instance's saved state (its `clap_chunk` / `vst_chunk`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureState {
    /// The `patch` field: the patch file's text.
    pub patch: String,
    /// The patch fingerprint as `enth rpp` and the exchange record compute it (`fp2:`, scheme 2: the values of the
    /// parameters an active envelope drives left out; an older action's `fnv1a64:`, scheme 1, is read too).
    pub fingerprint: String,
    /// The `enth` field (`enth.plugin-state/1`: the bend range lives in its `midi` object); empty when absent.
    #[serde(default)]
    pub enth: String,
}

/// A track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureTrack {
    /// Its number, from 1.
    pub index: usize,
    /// Its name.
    #[serde(default)]
    pub name: String,
    /// Muted.
    #[serde(default)]
    pub muted: bool,
    /// Its FX chain, in order.
    #[serde(default)]
    pub fx: Vec<CaptureFx>,
    /// Its items that overlap the capture's range (from `lookback_s` to the span's end).
    #[serde(default)]
    pub items: Vec<CaptureItem>,
}

/// An FX in a chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureFx {
    /// Its place, from 0.
    pub index: usize,
    /// The name REAPER shows.
    pub name: String,
    /// Not bypassed.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Offline.
    #[serde(default)]
    pub offline: bool,
}

/// An item: its active take's MIDI events in project seconds.
#[expect(
    clippy::struct_excessive_bools,
    reason = "REAPER's own item and take flags, one field each, as the script reads them"
)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureItem {
    /// Its number on its track, from 1.
    pub index: usize,
    /// Its active take's name.
    #[serde(default)]
    pub take: String,
    /// Where it starts and ends (project seconds).
    pub start_s: f64,
    pub end_s: f64,
    /// Muted.
    #[serde(default)]
    pub muted: bool,
    /// The take is MIDI (an audio take has no events).
    #[serde(default = "yes")]
    pub midi: bool,
    /// The source loops within the item (its events are repeated per loop in `events`).
    #[serde(default)]
    pub looped: bool,
    /// The take's play rate.
    #[serde(default = "one")]
    pub playrate: f64,
    /// REAPER chases CC and pitch before the take's start offset (`CHASE_CC_TAKEOFFS`, on for new items).
    #[serde(default = "yes")]
    pub chase: bool,
    /// The source plays at its own tempo, not the project's.
    #[serde(default)]
    pub ignores_tempo: bool,
    /// The take's FX, by name.
    #[serde(default)]
    pub take_fx: Vec<String>,
    /// Every event, in the take's order (loops unrolled), timed by `MIDI_GetProjTimeFromPPQPos`.
    #[serde(default)]
    pub events: Vec<CaptureEvent>,
}

const fn one() -> f64 {
    1.0
}

/// One MIDI event as `MIDI_GetAllEvts` gives it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureEvent {
    /// Project seconds.
    pub t: f64,
    /// The message's bytes (status first).
    pub m: Vec<u8>,
    /// REAPER's flags: 1 selected, 2 muted, bits 4-7 the CC shape (0 square, 1 linear, 2 slow start/end, 3 fast
    /// start, 4 fast end, 5 bezier).
    #[serde(default)]
    pub f: u8,
    /// The bezier tension (-1 to 1), for shape 5.
    #[serde(default)]
    pub z: f64,
}

/// A send between two tracks (REAPER's send settings, as `GetTrackSendInfo_Value` gives them).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureSend {
    /// The sending track's number, from 1.
    pub from: usize,
    /// The receiving track's number, from 1.
    pub to: usize,
    /// `I_MIDIFLAGS`: the low 5 bits the source channel (0 all, 1-16, 31 no MIDI), the next 5 the destination
    /// channel (0 the original, 1-16).
    pub midi_flags: i64,
    /// `I_SENDMODE`: 0 post-fader, 1 pre-FX, 3 post-FX (pre-fader).
    #[serde(default)]
    pub mode: i64,
    /// Muted.
    #[serde(default)]
    pub muted: bool,
    /// It carries audio (`I_SRCCHAN` is not -1).
    #[serde(default)]
    pub audio: bool,
    /// The MIDI buses (`I_MIDI_SRCBUS`, `I_MIDI_DSTBUS`; 0 the first).
    #[serde(default)]
    pub src_bus: i64,
    #[serde(default)]
    pub dst_bus: i64,
}

/// One automation envelope of the instance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureEnvelope {
    /// The parameter's index in the instance (0-7 the macros, 8-71 the slots).
    pub param_index: usize,
    /// The parameter's identifier as REAPER reports it (`0:825615486` for a CLAP's macro 1; empty when REAPER gave
    /// none). Informative: the index tells macros (0-7) from slots (8-71).
    #[serde(default)]
    pub ident: String,
    /// The parameter's name now (`TrackFX_GetParamName`).
    #[serde(default)]
    pub param_name: String,
    /// The envelope lane's name (`GetEnvelopeName`: `<parameter> / <FX>`). REAPER keeps the parameter's name from when
    /// the lane was made: after a macro is renamed, the lane still reads the old name (REAPER 7.82, measured).
    #[serde(default)]
    pub lane_name: String,
    /// Active (REAPER plays it).
    #[serde(default = "yes")]
    pub active: bool,
    /// The parameter's range: values are mapped to 0-1 by it.
    #[serde(default)]
    pub min: f64,
    #[serde(default = "one")]
    pub max: f64,
    /// Automation items on the lane (when there are any, `samples` cover the whole range and replace `points`).
    #[serde(default)]
    pub automation_items: usize,
    /// The lane's points (shapes: 0 linear, 1 square, 2 slow start/end, 3 fast start, 4 fast end, 5 bezier).
    #[serde(default)]
    pub points: Vec<CaptureEnvPoint>,
    /// REAPER's own value (`Envelope_Evaluate`) every 5 ms over each curved segment inside the capture's range, or
    /// over the whole range with automation items: `[time, value]`.
    #[serde(default)]
    pub samples: Vec<[f64; 2]>,
    /// The value at the span's start, as REAPER evaluates it.
    pub at_span_start: f64,
}

/// One envelope point.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureEnvPoint {
    pub t: f64,
    pub v: f64,
    #[serde(default)]
    pub shape: u8,
    #[serde(default)]
    pub tension: f64,
}

/// A parameter driven by something other than an envelope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureDriven {
    pub param_index: usize,
    #[serde(default)]
    pub param_name: String,
    /// `modulation` (REAPER's parameter modulation), `link` (a parameter link) or `learn` (MIDI or OSC learn).
    pub by: String,
}

/// The tempo map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureTempo {
    /// The project's tempo without markers.
    pub project_bpm: f64,
    /// REAPER's tempo at the span's start (`TimeMap2_GetDividedBpmAtTime`).
    pub bpm_at_span_start: f64,
    /// Every tempo marker.
    #[serde(default)]
    pub markers: Vec<CaptureTempoMarker>,
}

/// A tempo marker.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CaptureTempoMarker {
    pub t: f64,
    pub bpm: f64,
    /// The tempo glides from here to the next marker.
    #[serde(default)]
    pub ramp: bool,
}

/// `enth.perf-from-reaper/1`: the performance an instance played over a REAPER time selection, and its receipt:
/// where the notes came from, the window with its lead-in, the starting values, both fingerprints and everything
/// the performance cannot carry. `--receipt` writes this object without `perf`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PerfFromReaperOut {
    /// `enth.perf-from-reaper/1`.
    pub schema: String,
    /// The capture file read.
    pub capture: String,
    /// REAPER's version.
    pub reaper: String,
    /// The project's file name.
    pub project: String,
    /// The instance.
    pub instance: ReaperInstanceOut,
    /// The time selection (project seconds).
    pub span: CaptureSpan,
    /// How long before the span the performance starts (s): a note held at the span's start is replayed from its
    /// own note-on.
    pub lead_in_s: f64,
    /// The performance's window (project seconds): `start_s` is its time 0, `dur_s` its length.
    pub window: ReaperWindowOut,
    /// Where the notes came from.
    pub sources: Vec<ReaperSourceOut>,
    /// How pitch bend was carried: `none`, `bend` or `pitch` (as `enth perf from-midi`).
    pub bend: String,
    /// The bend range (semitones), from the instance's state.
    pub bend_range: f64,
    /// Where the range came from: `state` (the `enth` field's `midi` object) or `default` (none saved: 2).
    pub bend_range_from: String,
    /// The MIDI channels (1-16) of the notes kept, as the instance receives them.
    pub channels: Vec<u8>,
    /// What was kept.
    pub counts: ReaperCountsOut,
    /// The values in effect at the span's start (not the window's).
    pub at_span_start: ReaperStartOut,
    /// Every automation envelope of the instance: what it drives and whether the performance carries it.
    pub envelopes: Vec<ReaperEnvelopeOut>,
    /// The tempo.
    pub tempo: ReaperTempoOut,
    /// The render seed: the plugin's, which the performance leaves at the default.
    pub seed: u64,
    /// The fingerprints, each FNV-1a 64: of the patch (`fp2:`, as `enth rpp` and the exchange record: automated
    /// values left out, so the edit cursor does not move it), and of the performance (`fnv1a64:`, its compact JSON).
    /// A patch unchanged with a performance changed means the playing changed.
    pub fingerprints: ReaperFingerprintsOut,
    /// Everything in REAPER that shapes what is heard but is not in the patch or the performance.
    pub unrepresented: Vec<UnrepresentedOut>,
    /// The performance (`enth.perf/1`): pass it as `--perf`. Left out of the receipt file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perf: Option<PerfFile>,
    /// The performance file written (`--out`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// The receipt file written (`--receipt`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt: Option<String>,
    /// What a listener should know.
    pub notes: Vec<String>,
    /// What to do next.
    pub hint: String,
}

/// A window in project seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperWindowOut {
    pub start_s: f64,
    pub dur_s: f64,
}

/// The instance, as REAPER reported it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperInstanceOut {
    pub track_index: usize,
    pub track: String,
    pub fx_index: usize,
    pub fx_guid: String,
    pub fx_name: String,
    pub format: String,
}

/// A source of notes: a track and the route its MIDI takes to the instance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperSourceOut {
    pub track_index: usize,
    pub track: String,
    /// `own` (items on the instance's track) or the sends, `send 4 -> 10`, `send 3 -> 4 -> 10`.
    pub route: String,
    /// The channels the route lets through and where it puts them: `all`, `2`, `all -> 5`.
    pub channels: String,
    /// The items read, with the notes each gave the performance.
    pub items: Vec<ReaperItemOut>,
}

/// An item read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperItemOut {
    /// Its number on its track, from 1.
    pub index: usize,
    pub take: String,
    pub start_s: f64,
    pub end_s: f64,
    /// Notes it gave the performance.
    pub notes: usize,
}

/// What was kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperCountsOut {
    /// Notes in the performance.
    pub notes: usize,
    /// Notes sounding at the span's start, replayed from their own note-on (the lead-in).
    pub held_at_span_start: usize,
    /// Notes whose note-off is after the span's end: the clip ends with them held.
    pub held_past_end: usize,
    /// Notes that started before the window and sounded into it, not at the span's start: left out.
    pub cut_at_window_start: usize,
    /// Mod-wheel moves (CC 1; the value at the start included).
    pub mod_wheel_moves: usize,
    /// Pitch-bend changes (the value at the start included).
    pub bends: usize,
    /// Macro moves from automation envelopes.
    pub macro_moves: usize,
}

/// The values in effect at the span's start.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperStartOut {
    /// The bend of each channel of the notes kept, in cents (`channel`, `cents`).
    pub bend: Vec<ReaperChannelBendOut>,
    /// The mod wheel, 0-1.
    pub mod_wheel: f64,
    /// Each automated macro, 0-1 (REAPER's own evaluation).
    pub macros: Vec<ReaperControlValueOut>,
}

/// A channel's bend.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperChannelBendOut {
    pub channel: u8,
    pub cents: f64,
}

/// A control's value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperControlValueOut {
    pub control: String,
    pub value: f64,
}

/// An automation envelope of the instance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperEnvelopeOut {
    /// The parameter's index in the instance.
    pub param_index: usize,
    /// What it drives: `macro1`..`macro8`, `slot 7`, or REAPER's name for another parameter.
    pub target: String,
    /// The parameter's name now, as the instance reports it.
    pub param_name: String,
    /// The lane's name in REAPER (`<parameter> / <FX>`, with the parameter's name from when the lane was made).
    pub lane_name: String,
    /// For a macro: its name in the patch (when it has one) and what it drives (`osc1.level -100%`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<String>,
    /// The lane's name, the parameter's name and the macro's name in the patch disagree, or (with the previous
    /// receipt) the macro's name or routes changed since the last capture: it may mean something else now than when
    /// the lane was drawn.
    pub renamed: bool,
    /// The performance carries it (macros only).
    pub carried: bool,
    /// How it was carried: `exact` (straight lines and steps), `sampled` (REAPER's own curve every 5 ms), or why
    /// not.
    pub how: String,
    /// Points inside the window.
    pub points_in_window: usize,
}

/// The tempo.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperTempoOut {
    /// At the window's start: the performance's `bpm`.
    pub bpm: f64,
    /// At the span's start (REAPER's).
    pub at_span_start: f64,
    /// Tempo markers inside the window: the note times follow them, the performance carries the first tempo only.
    pub changes_inside: usize,
}

/// The two fingerprints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReaperFingerprintsOut {
    pub patch: String,
    pub perf: String,
}

/// Something in REAPER the patch and the performance do not carry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UnrepresentedOut {
    /// A short code: `fx_before`, `fx_after`, `source_fx`, `take_fx`, `audio_receive`, `audio_send`, `muted_send`,
    /// `midi_bus`, `tempo_change`, `dropped_events`, `slot_automation`, `param_automation`, `inactive_envelope`,
    /// `driven_param`, `macro_renamed`, `macro_changed`, `instance_bypassed`, `instance_offline`, `instance_wet`, `track_muted`,
    /// `released_before`, `curve_approximated`, `duplicate_route`, `before_item`, `ignores_tempo`, `bend_ignored`,
    /// `not_chased`.
    pub what: String,
    /// What it is, in words.
    pub detail: String,
}
