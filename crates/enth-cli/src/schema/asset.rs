//! **Owner: lane TEX** (2026-12-15). `enth asset`: the audio assets a patch carries (docs/assets.md, ADR-0008). Every
//! output names each entry the same way ([`AssetOut`]), so `list`, `add`, `verify` and `strip` read alike.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One asset entry of a patch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetOut {
    /// The id: 64 hex digits, SHA-256 of the canonical PCM (`enth-asset-a1`, rate, frames, samples).
    pub id: String,
    /// Its first 12 digits, for people (8 or more name it in `--ops` and here).
    pub short: String,
    /// Samples per second.
    pub rate: u32,
    /// Frames (mono).
    pub frames: u32,
    /// Seconds.
    pub seconds: f64,
    /// `present` (the data is in the patch), `missing` (a reference: the modules that play it are silent) or
    /// `damaged` (the file held data that does not hash to the id, so it loaded as missing).
    pub status: String,
    /// The display name, if any.
    pub name: Option<String>,
    /// Where the sound comes from, if said.
    pub source: Option<String>,
    /// Its licence, if said.
    pub licence: Option<String>,
    /// The modules that play it.
    pub used_by: Vec<String>,
    /// Peak level in dBFS, when the data is present.
    pub peak_db: Option<f64>,
}

/// `enth asset list` (`enth.asset-list/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetListOut {
    /// `enth.asset-list/1`.
    pub schema: String,
    /// The patch, as given.
    pub patch: String,
    /// The entries, in id order.
    pub assets: Vec<AssetOut>,
    /// Frames of data the patch holds, all entries together (references count 0).
    pub embedded_frames: u64,
    /// The most a patch holds (131,072).
    pub max_embedded_frames: u64,
    /// The most entries a patch holds (8).
    pub max_assets: u32,
    /// How many entries are missing or damaged.
    pub missing: u32,
}

/// `enth asset add` (`enth.asset-add/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetAddOut {
    /// `enth.asset-add/1`.
    pub schema: String,
    /// The patch written (none with `--dry-run`).
    pub patch: Option<String>,
    /// The sound file read.
    pub sound: String,
    /// How it decoded ("WAV, 24-bit, 48000 Hz, stereo").
    pub decoded: String,
    /// The entry as the patch now holds it.
    pub asset: AssetOut,
    /// `added` (a new entry), `recovered` (the data of a missing entry put back), `unchanged` (the entry was there with
    /// its data; provenance given replaces the old).
    pub outcome: String,
    /// The module given the asset with `--to`, if any.
    pub to: Option<String>,
    /// The ops applied, in the `--ops` form (the `asset` op carries the data).
    pub ops: usize,
    /// What the user should know: the downmix, a trimmed window, missing provenance (`provenance_missing: ...`).
    pub warnings: Vec<String>,
}

/// One entry checked by `enth asset verify`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetCheckOut {
    /// The entry.
    pub asset: AssetOut,
    /// For a missing or damaged entry: the command that puts its data back, given the sound.
    pub recover: Option<String>,
}

/// `enth asset verify` (`enth.asset-verify/1`). Exit 1 when an entry is missing or damaged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetVerifyOut {
    /// `enth.asset-verify/1`.
    pub schema: String,
    /// The patch, as given.
    pub patch: String,
    /// True when every entry's data is there and hashes to its id.
    pub ok: bool,
    /// Every entry.
    pub assets: Vec<AssetCheckOut>,
    /// What a missing entry means for the sound.
    pub notes: Vec<String>,
}

/// `enth asset extract` (`enth.asset-extract/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetExtractOut {
    /// `enth.asset-extract/1`.
    pub schema: String,
    /// The entry.
    pub asset: AssetOut,
    /// The WAV written: mono 16-bit PCM at the asset's rate, the samples exactly (adding it back gives the same id).
    pub wav: String,
}

/// `enth asset strip` (`enth.asset-strip/1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetStripOut {
    /// `enth.asset-strip/1`.
    pub schema: String,
    /// The patch written (none with `--dry-run`).
    pub patch: Option<String>,
    /// The ids whose data was removed (each stays as a reference).
    pub stripped: Vec<String>,
    /// The patch text's size before, in bytes.
    pub bytes_before: u64,
    /// And after.
    pub bytes_after: u64,
    /// What the stripped patch sounds like now, and how to put the data back.
    pub notes: Vec<String>,
}
