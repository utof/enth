//! **Owner: lane JRN** (2026-12-15). `enth journal`: an optional, local, append-only record of listening decisions.
//! The file is JSON Lines, one record per line: a decision (`enth.journal-entry/2`, or `/1` from before lane FIX) or
//! the withdrawal of an earlier one (`enth.journal-withdraw/1`). Nothing else in the CLI reads it. The command outputs (`-add`, `-list`, `-show`,
//! `-forget`) carry the same records, with every number printed exactly, so what a command shows is what the file holds.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One decision, as a line of the journal (`enth.journal-entry/2`; version 1, without `host_params`, is still read): the
/// take that was chosen, those it was chosen over, and why, with what identifies the sound.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalEntry {
    /// `enth.journal-entry/2` (`/1` for a line an enth before 2026-12-15's lane FIX wrote).
    pub schema: String,
    /// `j-` and 10 hex digits: FNV-1a 64 of the entry with this field empty, so the same decision at the same second is
    /// the same id.
    pub id: String,
    /// When it was recorded: UTC, `2026-12-15T09:30:00Z` (`--at` sets it, for scripts and tests).
    pub at: String,
    /// Why the preferred take won, in the listener's words ("more edge in the gap, less under the singer").
    pub reason: String,
    /// Short lower-case tags, sorted.
    pub tags: Vec<String>,
    /// The take that was chosen.
    pub preferred: JournalTake,
    /// The takes it was chosen over (may be empty).
    pub rejected: Vec<JournalTake>,
    /// The passage that was listened to; null when none was given or found in the manifest.
    pub excerpt: Option<JournalExcerpt>,
    /// The performance the takes were made against; null when none was given or recorded.
    pub performance: Option<JournalPerformance>,
    /// The audition manifest the entry was filled from, when there was one.
    pub source: Option<JournalSource>,
}

/// One take: a patch and/or the clips rendered from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalTake {
    /// What the listener called it: a clip or patch label of the manifest, else the file's name.
    pub label: String,
    /// The patch; null for a take that is only a sound file.
    pub patch: Option<JournalPatch>,
    /// The clips heard.
    pub clips: Vec<JournalClip>,
}

/// A patch, by file and fingerprint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalPatch {
    /// The patch file, relative to the journal's folder, with `..` for a file outside it (since 2026-12-15, lane FXB;
    /// before, a file outside it was stored absolute, and such entries are still read); as typed when no relative
    /// path exists (another drive); null for the project's own patch in an `enth rpp audition`.
    pub file: Option<String>,
    /// The patch fingerprint (`fp2:`, `enth rpp`'s definition, over the patch's text with the `host_params` values as
    /// `null`); null when the file could not be read and the manifest gave none.
    pub fingerprint: Option<String>,
    /// The host parameters (REAPER's indices: 0-7 the macros, 8-71 the slots) whose values automation drove in the
    /// instance the patch was heard in, so the fingerprint leaves them out, as `enth rpp` does (an `enth rpp audition`
    /// manifest's instance); left out for a patch file on its own, whose fingerprint counts every value (version 2,
    /// lane FIX: `find --patch FILE` takes the file's fingerprint with these left out too).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub host_params: Vec<usize>,
}

/// A clip, by file and content hash.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalClip {
    /// The clip file (same path rule as the patch's).
    pub file: String,
    /// FNV-1a 64 of the file's bytes (`fnv1a64:` and 16 hex digits); null when the file was not there when recorded.
    pub hash: Option<String>,
}

/// The passage listened to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalExcerpt {
    /// A project (`.rpp`) the passage is in (path rule as above).
    pub project: Option<String>,
    /// A sound file the passage is in.
    pub file: Option<String>,
    /// Where it starts (s).
    pub start_s: f64,
    /// How long it is (s); null when unknown.
    pub length_s: Option<f64>,
}

/// The performance the takes were made against.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalPerformance {
    /// The performance fingerprint (`fnv1a64:`), as the receipt's `fingerprints.perf` and `enth rpp audition` give it.
    pub fingerprint: String,
    /// `receipt`, `perf` or `manifest` (taken from an audition manifest).
    pub from: String,
    /// The file it was read from, if any.
    pub file: Option<String>,
}

/// The manifest an entry was filled from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalSource {
    /// The manifest file (`audition.json` or `rpp-audition.json`).
    pub manifest: String,
    /// Its schema id.
    pub schema: String,
}

/// The line that withdraws an entry (`enth.journal-withdraw/1`): the entry stays in the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalWithdraw {
    /// `enth.journal-withdraw/1`.
    pub schema: String,
    /// The entry withdrawn.
    pub id: String,
    /// When (UTC).
    pub at: String,
    /// Why, if said.
    pub reason: Option<String>,
}

/// A line that could not be read; it is skipped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalDamage {
    /// The line's number in the file (from 1).
    pub line: usize,
    /// What is wrong with it.
    pub why: String,
}

/// `enth.journal-add/2`: the entry appended (version 2: the entry's version 2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalAddOut {
    /// `enth.journal-add/2`.
    pub schema: String,
    /// The journal file appended to.
    pub journal: String,
    /// The entry, as written.
    pub entry: JournalEntry,
    /// What to know (a file that could not be fingerprinted, a source that is not an alternative).
    pub notes: Vec<String>,
    /// The next step.
    pub hint: String,
}

/// One entry in a list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalRow {
    /// The entry's id.
    pub id: String,
    /// When it was recorded.
    pub at: String,
    /// Its tags.
    pub tags: Vec<String>,
    /// Its reason.
    pub reason: String,
    /// The preferred take's label.
    pub preferred: String,
    /// The preferred take's patch fingerprint, if it has one.
    pub patch: Option<String>,
    /// The rejected takes' labels.
    pub rejected: Vec<String>,
    /// The excerpt, as `project-or-file @start +length`, if there is one.
    pub excerpt: Option<String>,
    /// Withdrawn by a later line (listed only with `--withdrawn`).
    pub withdrawn: bool,
    /// For `find`: why this entry matches (`patch preferred`, `patch rejected: <label>`, `excerpt overlaps 2.5 s`,
    /// `same performance`).
    pub why: Vec<String>,
    /// The whole entry (`--full`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<JournalEntry>,
}

/// `enth.journal-list/2`: entries newest first, from `list` or `find` (version 2: the entries' version 2 with `--full`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalListOut {
    /// `enth.journal-list/2`.
    pub schema: String,
    /// The journal file read.
    pub journal: String,
    /// `list` or `find`.
    pub mode: String,
    /// Entries in the journal that are not withdrawn.
    pub total: usize,
    /// Entries withdrawn.
    pub withdrawn: usize,
    /// Entries that matched (before `--limit`).
    pub matched: usize,
    /// The entries, newest first, at most `--limit`.
    pub entries: Vec<JournalRow>,
    /// Lines that could not be read (skipped).
    pub damaged: Vec<JournalDamage>,
    /// The next step.
    pub hint: String,
}

/// The state of a file an entry names, now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalFileOut {
    /// `preferred` or `rejected: <label>`, then `patch`, `clip`, `project` or `file`.
    pub role: String,
    /// The path as recorded.
    pub file: String,
    /// `ok` (there, same fingerprint or hash), `changed` (there, another one), `missing`, or `unchecked` (nothing was
    /// recorded to compare with).
    pub state: String,
}

/// `enth.journal-show/2`: one entry, whole, with whether the files it names are still there (version 2: the entry's
/// version 2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalShowOut {
    /// `enth.journal-show/2`.
    pub schema: String,
    /// The journal file read.
    pub journal: String,
    /// The entry.
    pub entry: JournalEntry,
    /// The line that withdrew it, if one did.
    pub withdrawn: Option<JournalWithdraw>,
    /// Every file it names and its state now (a missing file is information, not an error).
    pub files: Vec<JournalFileOut>,
    /// Lines that could not be read (skipped).
    pub damaged: Vec<JournalDamage>,
}

/// `enth.journal-forget/1`: an entry withdrawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JournalForgetOut {
    /// `enth.journal-forget/1`.
    pub schema: String,
    /// The journal file appended to.
    pub journal: String,
    /// The line appended. The entry's own line is still in the file.
    pub withdraw: JournalWithdraw,
    /// The next step.
    pub hint: String,
}
