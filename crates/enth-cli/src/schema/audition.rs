//! **Owner: lane AUD** (2026-12-14). The object `enth audition` prints, `enth.audition/2`, which is also the manifest
//! it writes beside its clips (`audition.json`) and the `listen` field `enth create --listen DIR` adds to
//! `enth.create/1`. The clips are made by `crate::listen` (see its docs for the steps and the numbers).
//!
//! `/2` (lane PRF, 2026-12-14): every clip's `source.signal` (what the sound is: a dry synth, a track after its
//! effects, a full mix, a reference; the caller states it for files), `render.engine`, and a patch clip's `perf` as
//! played (its tempo and seed in it) with `perf` and `render` printed exactly, so a clip can be made again bit for
//! bit. `/1` had none of the three and rounded `perf` like every other number.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::types::{PerfFile, WavMeta};

/// The keys `enth.audition/2` prints exactly (lane PRF): a patch clip's performance and render settings, so it can be
/// made again bit for bit. Every other number is rounded to 4 significant digits as everywhere.
pub const AUDITION_EXACT: &[&str] = &["perf", "render"];

/// `enth.audition/2`: labelled listening clips of the same length, level-matched by default, each with its source and
/// its levels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuditionOut {
    /// `enth.audition/2`.
    pub schema: String,
    /// What every clip is: mono 16-bit PCM WAV at `sample_rate`.
    pub format: ClipFormatOut,
    /// The window every clip has (s): `--dur`, else the performance's length, else the shortest file's rest.
    pub window_s: f64,
    /// Which signal the clips carry: `mid` (the mean of the channels) or `side` (`(L - R) / 2`, `--side`).
    pub view: String,
    /// The ear zoom (`--band`); absent without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub band: Option<BandOut>,
    /// How the levels were set.
    pub level: LevelSetOut,
    /// The fades at a cut window's edges (ms): in where the window starts inside the sound, out where the source fills
    /// the window. A patch's attack at its first frame is never faded.
    pub fade_ms: f64,
    /// The clips, in the order given.
    pub clips: Vec<ClipOut>,
    /// The clips joined into one (`--concat`): then the clips carry `at_s` and no file of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concat: Option<ConcatOut>,
    /// The manifest written (`--out DIR`): `DIR/audition.json`, this object without `data_uri`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest: Option<String>,
    /// What a listener should know (a source that ends inside the window, a silent view, a cut, an untested rate).
    pub notes: Vec<String>,
    /// How to listen.
    pub hint: String,
}

/// The clip format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipFormatOut {
    /// `WAV`.
    pub container: String,
    /// `PCM`.
    pub encoding: String,
    /// 16.
    pub bits: u16,
    /// 1.
    pub channels: u16,
    /// The clip rate (Hz): 24000 unless `--rate`.
    pub sample_rate: u32,
    /// `audio/wav`.
    pub mime: String,
}

/// The band view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BandOut {
    /// The high-pass corner (Hz); null when the band is open below.
    pub lo_hz: Option<f64>,
    /// The low-pass corner (Hz); null when the band is open above.
    pub hi_hz: Option<f64>,
    /// The filter: 2 cascaded 2-pole Butterworth sections per edge (24 dB/oct, -6 dB at the corner).
    pub filter: String,
}

/// How the levels were set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LevelSetOut {
    /// Level-matched (the default; `--no-match` turns it off).
    pub matched: bool,
    /// What the match measures: BS.1770-4 integrated loudness (LUFS) of each clip as heard (view, band, clip rate).
    pub measure: String,
    /// The loudness every matched clip is brought to (LUFS); null with `--no-match`.
    pub target_lufs: Option<f64>,
    /// The largest boost the match gives (dB).
    pub max_boost_db: f64,
    /// `--gain`: extra dB on every clip.
    pub extra_db: f64,
    /// No sample passes this (dBFS).
    pub ceiling_dbfs: f64,
    /// The common cut every clip got so that none passes the ceiling (dB, 0 or below).
    pub cut_db: f64,
}

/// A level reading.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LevelOut {
    /// Integrated loudness (LUFS, BS.1770-4); null when silent (-70 LUFS or below).
    pub lufs: Option<f64>,
    /// The largest absolute sample (dBFS); null when every sample is 0.
    pub peak_dbfs: Option<f64>,
}

/// One clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipOut {
    /// What to call it beside the audio (`--labels`, or `A: <file name>`, …).
    pub label: String,
    /// Where it came from.
    pub source: ClipSourceOut,
    /// Where its window starts in the source (s). Below 0 for `enth create --listen`'s target when the intake put
    /// silence before an onset near the file's start (its `lead_pad_s`).
    pub start_s: f64,
    /// The source's seconds inside the window: less than `window_s` when it ends inside it (silence follows).
    pub source_s: f64,
    /// Faded in: the window starts inside the sound.
    pub fade_in: bool,
    /// Faded out: the source fills the window (its sound is cut there).
    pub fade_out: bool,
    /// The source's own level over the window: the mean of its channels, full band, at its own rate, before any gain.
    pub original: LevelOut,
    /// The clip as heard (view, band, clip rate) before the gain: what the match measures.
    pub heard: LevelOut,
    /// The gain applied (dB): the match, `--gain` and the common cut.
    pub gain_db: f64,
    /// The level of the 16-bit samples written (matched clips read `target_lufs` plus the cut).
    pub out: LevelOut,
    /// The WAV written (`--out`; absent with `--concat`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The WAV as a `data:audio/wav;base64,…` URI (`--embed`; absent with `--concat`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_uri: Option<String>,
    /// Where it starts in the joined clip (s; `--concat`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_s: Option<f64>,
}

/// Where a clip came from: a patch rendered here, or a sound file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipSourceOut {
    /// `patch` (rendered here) or `audio` (a sound file).
    pub kind: String,
    /// What the sound is (lane PRF): `synth` (the synth alone, no effects after it: every patch rendered here, and a
    /// WAV `enth render` wrote), `track` (a synth's track after its effects), `mix` (a full mix), `reference` (a
    /// sound to match, not made with enth), or `unstated` (a file nobody said; `--signals` says it).
    pub signal: String,
    /// The path given; null for a candidate of `enth create --listen` (its patch is in the create record).
    pub file: Option<String>,
    /// A patch's exact hash (64 hex digits, `enth.wavmeta/1`'s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch_hash: Option<String>,
    /// The performance a patch was rendered with, as played (`enth.perf/1` with its `bpm` and `seed` when they are not
    /// the defaults): pass it as `--perf` and nothing else to render the same samples. Printed exactly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perf: Option<PerfFile>,
    /// How a patch was rendered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render: Option<RenderSettingsOut>,
    /// How a sound file was read: `FLAC, 16-bit, 44100 Hz, stereo`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decoded: Option<String>,
    /// The rate the file was read at (Hz; a file at 192 kHz or above is decimated 2:1 first).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// The `enth` chunk of a WAV that `enth render` wrote: the patch hash, the performance and the seed behind it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wavmeta: Option<WavMeta>,
    /// `enth create --listen`: which candidate it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<ListenCandidateOut>,
    /// `enth create --listen`: the target's scored window (the intake's clip of the file, `start_s` into it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scored: Option<bool>,
}

/// How a patch was rendered. Printed exactly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderSettingsOut {
    /// The render rate (Hz): 48000 for `enth audition`, the file's own for `enth create`.
    pub sample_rate: u32,
    /// The render seed.
    pub seed: u64,
    /// The tempo (beats per minute) a tempo-synced module follows.
    pub bpm: f64,
    /// The engine version that rendered it (`enth.wavmeta/1`'s `engine`; lane PRF).
    pub engine: String,
}

/// A candidate of `enth create --listen`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListenCandidateOut {
    /// `best` (the objective's closest), `pick` (the held-out pick, when it differs) or `rank` (the next by distance).
    pub role: String,
    /// Its rank among the final candidates by distance, from 1 (null for a pick that is an earlier checkpoint).
    pub rank: Option<usize>,
    /// Its branch: `candidates[branch]` in the create record.
    pub branch: usize,
    /// Its distance (the objective's, `settings.objective`).
    pub distance: f64,
    /// For a pick that is an earlier checkpoint: the archive's marks it was the incumbent at.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<usize>,
}

/// The joined clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConcatOut {
    /// The silence between parts (s).
    pub gap_s: f64,
    /// Its length (s).
    pub dur_s: f64,
    /// Every part's label and where it starts: `A: ref.flac at 0 s | B: v7.wav at 12.6 s`.
    pub label: String,
    /// The WAV written (`--out`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The WAV as a data URI (`--embed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_uri: Option<String>,
}
