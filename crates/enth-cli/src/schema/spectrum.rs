//! **Owner: lane SNP** (2026-12-14). The object `enth spectrum` prints, `enth.spectrum/1`: a harmonic snapshot of a
//! window of a sound (`enth_analysis::snapshot`), with the list of levels and the op that put it into a `spectrum`
//! module's `a` or `b`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `enth.spectrum/1`: the harmonics of a pitch in one window of a sound, the noise beside them, the peaks off their
/// grid, how sure the reading is, and the op that puts the levels into a `spectrum` module.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpectrumSnapshotOut {
    /// `enth.spectrum/1`.
    pub schema: String,
    /// The window read.
    pub source: SnapshotSourceOut,
    /// The pitch the harmonics are read against.
    pub pitch: SnapshotPitchOut,
    /// A harmonic further than this from `k × f0` does not track the pitch (cents; `--tolerance`).
    pub tolerance_ct: f64,
    /// Harmonics 1 to 24, in order.
    pub harmonics: Vec<HarmonicOut>,
    /// The levels as a `spectrum` list: dB against the loudest harmonic that tracks, harmonic 1 first, `off` where a
    /// harmonic does not track, is below the noise or below -60 dB; the trailing offs left out. Edit it by hand
    /// before setting it.
    pub list: String,
    /// Where the list goes: a `spectrum` module's `a` or `b` (`--into`).
    pub into: String,
    /// The op that sets it (`enth apply PATCH --ops` takes it as is).
    pub op: SnapshotOpOut,
    /// The same as `--set` sugar: `enth apply PATCH --set '<this>'`.
    pub set: String,
    /// The diffuse noise beside the harmonics.
    pub noise: SnapshotNoiseOut,
    /// The spectral peaks against the harmonic grid.
    pub peaks: SnapshotPeaksOut,
    /// How sure the reading is.
    pub confidence: ConfidenceOut,
    /// With `--partials`: the window's strongest peaks as a `partials` module's bank (ratios, levels, decays).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partials: Option<PartialBankOut>,
    /// What else to know (a short file, a window moved to fit it).
    pub notes: Vec<String>,
    /// What to do next.
    pub hint: String,
}

/// `--partials`: the strongest spectral peaks of the window as the partials of a `partials` module, each one's
/// ratio to the pitch, its level, and its decay from a second window later in the sound.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartialBankOut {
    /// The `partials` module the lists go to (`--partials ID`; default `partials1`).
    pub into: String,
    /// The pitch the ratios are read against: the snapshot's (Hz).
    pub f0_hz: f64,
    /// Where the second window starts (s; `--decay-at`), when one was read.
    pub decay_at_s: Option<f64>,
    /// The partials, at most 16, in rising frequency.
    pub partials: Vec<PartialOut>,
    /// Peaks left out: weaker than the 16 strongest, or with a ratio outside 0.25 to 32.
    pub dropped: u32,
    /// The ratios as a `partials` list (`<into>.ratios`).
    pub ratios: String,
    /// The onset levels as a `partials` list (`<into>.levels`): dB against the loudest, `off` at or below -60.
    pub levels: String,
    /// The decays as a `partials` list (`<into>.decays`): the T60 of each, `hold` for none; absent without a second
    /// window.
    pub decays: Option<String>,
    /// The ops that set the lists (`enth apply PATCH --ops` takes them as they are).
    pub ops: Vec<SnapshotOpOut>,
    /// The same as `--set` sugar, one per list.
    pub set: Vec<String>,
    /// How the partials, levels and decays were read.
    pub method: String,
}

/// One partial.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartialOut {
    /// Its frequency in the first window (Hz).
    pub hz: f64,
    /// Its frequency over the pitch.
    pub ratio: f64,
    /// Its level in the first window, dB against the loudest there.
    pub window_db: f64,
    /// Its level at the window's start (the decay inside the window added back), dB against the loudest there: what
    /// the list holds.
    pub onset_db: f64,
    /// How it decays: `t60` (it falls 60 dB in `t60_s`), `holds` (less than 0.1 dB over the gap), `gone` (under the
    /// second window's floor: it falls 60 dB in at most `t60_s`), `unread` (no second window).
    pub decay: String,
    /// Seconds to fall 60 dB (at most this for `gone`).
    pub t60_s: Option<f64>,
}

/// The window read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotSourceOut {
    /// The file.
    pub file: String,
    /// How it decoded ("WAV, 32-bit, 48000 Hz, stereo").
    pub decoded: String,
    /// The analysis rate (Hz).
    pub sample_rate: u32,
    /// Where the window starts (s).
    pub start_s: f64,
    /// Its length (s).
    pub window_s: f64,
    /// `mid`: the mean of the channels.
    pub view: String,
}

/// The pitch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotPitchOut {
    /// The fundamental the harmonics are read against (Hz), refined through the harmonics that track it.
    pub f0_hz: f64,
    /// Its nearest note.
    pub note: String,
    /// Its offset from that note (cents).
    pub cents_dev: f64,
    /// Where it came from: `note` or `hz` (given), `yin` (YIN's median over the window), `peaks` (the series that
    /// best explains the spectral peaks) or `lowest_peak` (the detected pitch was a sparse series without its
    /// fundamental, so the lowest strong peak was taken instead).
    pub from: String,
    /// YIN's reading of the window (Hz), when it heard a period.
    pub yin_hz: Option<f64>,
    /// The peaks' reading (Hz), when a series explains half their power.
    pub peaks_hz: Option<f64>,
    /// YIN's steadiness over the window, 0 to 1 (1: steady), when it heard a period.
    pub stability: Option<f64>,
    /// The window's length in periods of `f0_hz` (8 or more keep the harmonics apart).
    pub periods: f64,
}

/// One harmonic.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HarmonicOut {
    /// Its number, 1 to 24.
    pub k: u32,
    /// `k × f0` (Hz).
    pub expected_hz: f64,
    /// The peak found for it (Hz), tracking or off pitch.
    pub hz: Option<f64>,
    /// The peak's distance from `k × f0` (cents).
    pub cents_off: Option<f64>,
    /// `tracks` (within the tolerance: this source's harmonic), `off_pitch` (the nearest peak is outside the
    /// tolerance: an inharmonic partial or another sound, left off the list), `below_noise` or `above_band`.
    pub status: String,
    /// The peak's level (dB against the loudest harmonic that tracks), tracking or off pitch.
    pub level_db: Option<f64>,
    /// The noise in a band one harmonic spacing wide around `k × f0`, on the same scale (dB).
    pub noise_db: f64,
    /// Its entry in `list`: a level in dB rounded to 0.1, or `off`.
    pub listed: String,
}

/// The op that sets the list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotOpOut {
    /// The address: `<id>.a` or `<id>.b`.
    pub set: String,
    /// The list.
    pub to: String,
}

/// The diffuse noise beside the harmonics.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotNoiseOut {
    /// The noise in the bands of harmonics 1 to 24 (below the top of the band read), together, in dB against the
    /// loudest harmonic that tracks.
    pub level_db: f64,
    /// The tracking harmonics' power over that noise's (dB); absent when no harmonic tracks.
    pub hnr_db: Option<f64>,
    /// How the noise was read.
    pub method: String,
}

/// The spectral peaks against the harmonic grid of `f0`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapshotPeaksOut {
    /// Peaks found (at most 64, the strongest).
    pub count: u32,
    /// Share of their power on harmonics 1 to 24 of `f0`.
    pub grid_share: f64,
    /// Share on harmonics above 24 (this source's, but beyond what `spectrum` plays).
    pub beyond_share: f64,
    /// Share off the grid.
    pub off_grid_share: f64,
    /// The strongest off-grid peaks (at most 12), strongest first.
    pub off_grid: Vec<OffGridPeakOut>,
    /// A second harmonic series among the off-grid peaks, when one explains half their power.
    pub other_series: Option<OtherSeriesOut>,
}

/// An off-grid peak.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OffGridPeakOut {
    /// Its frequency (Hz).
    pub hz: f64,
    /// Its frequency over `f0`.
    pub ratio: f64,
    /// Its level (dB against the loudest harmonic that tracks).
    pub level_db: f64,
}

/// A second harmonic series.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OtherSeriesOut {
    /// Its fundamental (Hz).
    pub f0_hz: f64,
    /// Its nearest note.
    pub note: String,
    /// Its share of every peak's power.
    pub share: f64,
    /// The off-grid peaks it explains.
    pub peaks: u32,
}

/// How sure a reading is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConfidenceOut {
    /// `high` (nothing to say), `medium` (something to know) or `low` (a weak reading: read the reasons first).
    pub level: String,
    /// Why, most important first.
    pub reasons: Vec<String>,
}
