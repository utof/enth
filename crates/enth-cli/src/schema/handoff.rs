//! **Owner: lane PRF** (2026-12-14). The performance and patch handoff between a DAW and the CLI: `enth perf
//! from-midi` (`enth.perf-from-midi/1`), and the REAPER project exchange `enth rpp list|export|apply`
//! (`enth.rpp-list/2`, `enth.rpp-export/2`, `enth.rpp-apply/2`). These objects are printed exactly (no 4-digit
//! rounding), so a performance or a patch in them can be passed on as it is.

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

/// An enth instance in a REAPER project (`enth rpp`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppInstanceOut {
    /// Its number in the file, from 1: `--fx N`.
    pub index: usize,
    /// `CLAP` or `VST3`.
    pub format: String,
    /// Which chain holds it: `track`, `take`, `input` (record input FX), `master` or `chain` (an FX chain file).
    pub chain: String,
    /// Its track's number from 1 (0: none).
    pub track_index: usize,
    /// Its track's name (empty when the track has none).
    pub track: String,
    /// Its place in its chain, from 0 (REAPER's FX index on a track); inside an FX container, its place in the
    /// container.
    pub fx_index: usize,
    /// When it is inside a REAPER 7 FX container: the FX index of each container around it in its chain, outermost
    /// first (`[1]`: inside the container that is FX 1 of the track's chain). Left out when it is in none (lane FXB,
    /// 2026-12-15, additive within version 2). `rpp apply`, `automate` and `audition` refuse such an instance
    /// (`in_container`) until the format is checked against REAPER.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub container: Vec<usize>,
    /// Its own name, when the owner renamed it in REAPER.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fx_name: String,
    /// Its FX GUID (`{…}`): `--fx {…}` picks it whatever moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_guid: Option<String>,
    /// Bypassed in REAPER.
    pub bypassed: bool,
    /// Offline in REAPER.
    pub offline: bool,
    /// Its MIDI input settings, from its saved state (the editor's MIDI menu), when they are not the defaults (a bend
    /// of ±2 semitones, MPE off); left out at the defaults (lane FXE, 2026-12-19, A3 of the fourth review: additive
    /// within version 2, so no existing output changed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi: Option<RppMidiOut>,
    /// The plugin's flag in its saved state that the stored patch did not load (lane FXA): when the project was saved,
    /// the instance played its init patch, not this one; with the code `experimental_refused` (lane FXC), a Recreate
    /// round or a lesson open in it refused a patch (a hidden module kind) and the round's or lesson's patch played:
    /// with `refused` (review 8) that is this patch, without it (an older plugin build) this is the refused one. Left out when absent, which is whenever the patch loaded
    /// (lane FXE, 2026-12-19, additive within version 2). A load decides afresh, so a newer plugin build may load it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_unloaded: Option<RppUnloadedOut>,
    /// The parameters its automation envelopes drive, as the project names them (`0:macro_1`, …): they keep
    /// playing over whatever patch is written.
    pub envelopes: Vec<String>,
    /// The host parameters an active envelope drives, by what they are in the patch (`macro1`,
    /// `slot3 filter1.cutoff`, `slot5 (empty)`): their values in the saved patch are REAPER's (the envelope at the
    /// edit cursor), so the fingerprint leaves them out (version 2).
    pub host_driven: Vec<String>,
    /// Its patch's `meta.name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_name: Option<String>,
    /// Its patch's fingerprint (`fp2:` and 16 hex digits: FNV-1a 64 of the saved patch with the `host_driven` values
    /// as `null`): give it to `enth rpp apply --fingerprint`.
    pub fingerprint: String,
}

/// An instance's MIDI input settings (lane FXE, A3 of the fourth review).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppMidiOut {
    /// What a full MIDI pitch bend means, in semitones (0 to 96; 2 when never set; 0 ignores bends).
    pub bend_range: u8,
    /// Its MPE layout when MPE is on, else left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mpe: Option<RppMpeOut>,
}

/// An MPE layout: the member channels of each zone (MPE 1.0 section 2), 0 for no such zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppMpeOut {
    /// The lower zone's (master channel 1, members from channel 2 up).
    pub lower: u8,
    /// The upper zone's (master channel 16, members from channel 15 down).
    pub upper: u8,
}

/// The plugin's flag that the stored patch did not load (`enth.plugin-state/1`'s `patch_unloaded`), as saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppUnloadedOut {
    /// The decode error's code (`unknown_kind`, `bad_json`, …), or `experimental_refused`.
    pub code: String,
    /// Why, in the plugin's words.
    pub error: String,
    /// What to do about it, in the plugin's words.
    pub hint: String,
    /// The engine version of the plugin build that saved it.
    pub engine: String,
    /// How many module kinds that build knows (kinds are only ever appended), or null when the flag does not say.
    pub kinds: Option<usize>,
    /// With `experimental_refused`, from a plugin built since review 8 (F1, 2026-12-20): `fnv1a64:` and FNV-1a 64 of
    /// the text the round or the lesson refused; the instance's patch is then the round's or the lesson's, the one
    /// that played. Without it (an older build) the instance's patch is the refused text, and the round's or the
    /// lesson's played. Left out otherwise (additive within each command's version).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

/// `enth.rpp-list/2`: the enth instances in a REAPER project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppListOut {
    /// `enth.rpp-list/2`.
    pub schema: String,
    /// The project read.
    pub project: String,
    /// Every enth instance, in file order.
    pub instances: Vec<RppInstanceOut>,
    /// What to do next.
    pub hint: String,
}

/// `enth.rpp-export/2`: one instance's patch, with the fingerprint that `apply` checks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppExportOut {
    /// `enth.rpp-export/2`.
    pub schema: String,
    /// The project read.
    pub project: String,
    /// The instance.
    pub instance: RppInstanceOut,
    /// Its patch's fingerprint, as in `instance`.
    pub fingerprint: String,
    /// The patch file written (`--out`): the plugin's saved text byte for byte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// The patch, when no `--out` was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<serde_json::Value>,
    /// What to do next.
    pub hint: String,
}

/// `enth.rpp-apply/2`: a patch written into one instance, in a copy of the project unless `--in-place`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppApplyOut {
    /// `enth.rpp-apply/2`.
    pub schema: String,
    /// The project read.
    pub project: String,
    /// The patch file written in.
    pub candidate: String,
    /// The project written: a copy, or the project itself with `--in-place` (its old bytes in `backup`).
    pub out: String,
    /// `--in-place`: where the project's old bytes are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup: Option<String>,
    /// The instance as written (its new fingerprint in it).
    pub instance: RppInstanceOut,
    /// The fingerprint the project had: what `--fingerprint` was checked against.
    pub fingerprint_before: String,
    /// The new fingerprint: the next `apply` gives this.
    pub fingerprint: String,
    /// Written over a fingerprint that did not match (`--force`), or without one.
    pub forced: bool,
    /// The patch differs from the one the instance had.
    pub changed: bool,
    /// The module kinds the candidate uses that the instance's patch did not, sorted (`["chorus", "wt"]`): the plugin
    /// in the project must be a build that knows them, or it plays its init patch while this apply still reads back as
    /// verified (F2 of the second review). Left out when there are none (lane FXB, 2026-12-15, additive within
    /// version 2).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub new_kinds: Vec<String>,
    /// The lines of the file replaced (`first` from 1, how many before and after); every other line is the project's.
    pub lines: RppLinesOut,
    /// The written file was read back: the instance's state holds the new patch text and every other line is
    /// unchanged. Checked by this `enth`'s own patch reader, not by the plugin: a plugin build older than this `enth`
    /// may not load the patch (it then plays its init patch and its saved state says `patch_unloaded`).
    pub verified: bool,
    /// What the owner should know.
    pub notes: Vec<String>,
    /// What to do next.
    pub hint: String,
}

/// The lines `apply` replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppLinesOut {
    /// The first replaced line, from 1.
    pub first: usize,
    /// How many there were.
    pub before: usize,
    /// How many there are.
    pub after: usize,
}
