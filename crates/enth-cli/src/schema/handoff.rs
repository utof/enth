//! **Owner: lane PRF** (2026-12-14). The performance and patch handoff between a DAW and the CLI: `enth perf
//! from-midi` (`enth.perf-from-midi/1`), and the REAPER project exchange `enth rpp list|export|apply`
//! (`enth.rpp-list/1`, `enth.rpp-export/1`, `enth.rpp-apply/1`). These objects are printed exactly (no 4-digit
//! rounding), so a performance or a fingerprint in them can be passed on as it is.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::types::PerfFile;

/// `enth.perf-from-midi/1`: a performance read from a Standard MIDI File, with what was kept, cut and dropped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PerfFromMidiOut {
    /// `enth.perf-from-midi/1`.
    pub schema: String,
    /// The MIDI file read.
    pub source: String,
    /// The file's SMF format, 0 or 1.
    pub format: u16,
    /// What a tick is: `480 ticks per quarter note`, or an SMPTE rate.
    pub division: String,
    /// Every track, and whether it was read (`--track` picks one).
    pub tracks: Vec<MidiTrackOut>,
    /// The window of the file the performance covers (s): `--start` and the clip's length.
    pub window: MidiWindowOut,
    /// The tempo at the window's start (beats per minute): the performance's `bpm`.
    pub bpm: f64,
    /// Tempo changes inside the window. Note times follow every one of them; the performance carries only the first
    /// tempo, which is what a tempo-synced module follows.
    pub tempo_changes: usize,
    /// How pitch bend was carried: `none`, `bend` (every note on one channel: the performance's `bend`) or `pitch`
    /// (notes on several channels: each note's own `pitch` curve, from its channel's bends).
    pub bend: String,
    /// The bend range the bends were read with (semitones, `--bend-range`): set the plugin's to the same.
    pub bend_range: f64,
    /// The MIDI channels (1-16) of the notes kept.
    pub channels: Vec<u8>,
    /// What was kept and cut.
    pub counts: MidiCountsOut,
    /// What the performance cannot carry, by kind, inside the window of the tracks read.
    pub dropped: Vec<DroppedOut>,
    /// The performance (`enth.perf/1`): pass it as `--perf`.
    pub perf: PerfFile,
    /// The performance file written (`--out`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// What a listener should know.
    pub notes: Vec<String>,
    /// What to do next.
    pub hint: String,
}

/// A track of the MIDI file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MidiTrackOut {
    /// Its number, from 1, in file order.
    pub index: usize,
    /// Its name (meta event 3), if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Note-ons in the whole track.
    pub notes: usize,
    /// Read into the performance.
    pub used: bool,
}

/// The window of the file.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MidiWindowOut {
    /// Where it starts in the file (s): the performance's time 0.
    pub start_s: f64,
    /// Its length (s): the performance's `dur_s`.
    pub dur_s: f64,
}

/// What was kept and cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MidiCountsOut {
    /// Notes in the performance.
    pub notes: usize,
    /// Notes that started before the window and still sounded at its start: left out, or started at 0 with
    /// `--held-notes start`.
    pub held_at_start: usize,
    /// Of those, the ones started at 0.
    pub started_at_zero: usize,
    /// Notes whose note-off is after the window's end: the clip ends with them held.
    pub held_past_end: usize,
    /// Notes the file never releases: held to the end.
    pub never_released: usize,
    /// Mod-wheel moves (MIDI CC 1, any channel; the value at the window's start included).
    pub mod_wheel_moves: usize,
    /// Pitch-bend changes carried (the value at the window's start included).
    pub bends: usize,
}

/// Events of one kind the performance does not carry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DroppedOut {
    /// What they are: `CC 7`, `program change`, `channel pressure`, `pitch bend on a channel with no note`, ...
    pub what: String,
    /// How many.
    pub count: usize,
}
