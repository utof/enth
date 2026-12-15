//! **Owner: lane TEX** (2026-12-15). The object `enth spectrum FILE --cycle` prints, `enth.spectrum-cycle/1`: one
//! period of a wave (a single-cycle file, or one frame of a frame set) as the harmonic list a `spectrum` or `pad`
//! profile takes, what the list cannot hold, and the ops that set it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::SnapshotOpOut;

/// `enth.spectrum-cycle/1`: harmonics 1 to 24 of one period, as a list, and whether a list holds the wave.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SpectrumCycleOut {
    /// `enth.spectrum-cycle/1`.
    pub schema: String,
    /// The period read.
    pub source: CycleSourceOut,
    /// Harmonics 1 to 24, in order.
    pub harmonics: Vec<CycleHarmonicOut>,
    /// The levels as a `spectrum` list: dB against the loudest harmonic, harmonic 1 first, `off` from −60 dB, the
    /// trailing offs left out.
    pub list: String,
    /// Where the list goes: a `spectrum` or `pad` module's `a` or `b` (`--into`).
    pub into: String,
    /// The op that sets it (`enth apply PATCH --ops` takes it as is).
    pub op: SnapshotOpOut,
    /// The same as `--set` sugar: `enth apply PATCH --set '<this>'`.
    pub set: String,
    /// How much of the wave the list holds.
    pub band: CycleBandOut,
    /// True when the list holds the wave (no reason below).
    pub fits: bool,
    /// Why the wave needs a sampled cycle (a wavetable oscillator that plays the frames as drawn) rather than a list:
    /// empty when the list holds it.
    pub needs_sampled_cycle: Vec<String>,
    /// With `--partials`: the first 16 harmonics as a `partials` (or `modal`) bank.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partials: Option<CyclePartialsOut>,
    /// What else to know (channels averaged, samples after the last whole frame, a DC offset).
    pub notes: Vec<String>,
    /// What to do next.
    pub hint: String,
}

/// The period read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CycleSourceOut {
    /// The file.
    pub file: String,
    /// How it decoded ("WAV, 16-bit, 48000 Hz, mono").
    pub decoded: String,
    /// The rate the samples were read at (Hz).
    pub sample_rate: u32,
    /// Samples in the file (per channel, after any decimation).
    pub samples: u64,
    /// Samples per period: the whole file, or `--frame-length`.
    pub frame_length: u64,
    /// The frame read, from 1.
    pub frame: u32,
    /// Whole frames in the file (1 for a single cycle).
    pub frames: u32,
    /// The pitch the file plays at its own rate, one period per frame (Hz): the rate over the frame length.
    pub f0_hz: f64,
}

/// One harmonic.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CycleHarmonicOut {
    /// The harmonic number, 1 to 24.
    pub k: u32,
    /// Its level in dB against the loudest harmonic, to 0.01 dB; `None` when the period is too short to hold it
    /// (`k` at or above half the frame length) or it is exactly 0.
    pub level_db: Option<f64>,
    /// Its entry in the list (`off` from −60 dB).
    pub listed: String,
}

/// How much of the wave harmonics 1 to 24 hold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CycleBandOut {
    /// The share of the period's power (DC left out) above harmonic 24, 0 to 1: what a list cannot hold.
    pub above_24_share: f64,
    /// The same in dB (`None` when it is exactly 0).
    pub above_24_db: Option<f64>,
    /// The period's mean (DC), left out of the list.
    pub dc: f64,
    /// Peak over RMS of the period as drawn (dB, DC left out).
    pub crest_db: f64,
    /// Peak over RMS of harmonics 1 to 24 with the wave's own phases (dB).
    pub crest_24_db: f64,
    /// Peak over RMS of harmonics 1 to 24 in sine phase, as `spectrum` plays the list with `phases` at `sine` (dB).
    /// Far from `crest_24_db` (3 dB or more), the wave's shape is in its phases, which a list loses.
    pub crest_sine_db: f64,
}

/// `--partials`: the first 16 harmonics as the bank of a `partials` module (or a `modal` resonator's lists).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CyclePartialsOut {
    /// The module the lists go to (`--partials ID`; default `partials1`).
    pub into: String,
    /// `<id>.ratios`: 1 to 16, the harmonics.
    pub ratios: String,
    /// `<id>.levels`: the list's first 16 entries.
    pub levels: String,
    /// `<id>.decays`: `hold` (a cycle has no decay).
    pub decays: String,
    /// The three ops.
    pub ops: Vec<SnapshotOpOut>,
    /// The same as `--set` sugar, one per list.
    pub set: Vec<String>,
}
