//! `width`: stereo width by frequency, the bass kept mono (lane WID, 2026-12-14; `docs/dsp/width.md`). **A hidden
//! kind** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): accepted by key in patches, the engine and the CLI,
//! listed nowhere until a listener has heard it.
//!
//! What the table's meanings assume (the engine's `modules/width.rs` and `enth_dsp::width` implement it):
//!
//! - The stage works on mid and side. Only the **side** is split, by a Linkwitz–Riley crossover (LR4) at `crossover`;
//!   `low_width` scales the side below it and `high_width` above it. The mid passes the crossover's matching
//!   all-pass, so the **mono fold-down (`L + R`) never depends on `low_width`, `high_width` or `stereoize`**: it is the
//!   input's mid through that all-pass, whatever the settings.
//! - `stereoize` adds a decorrelated copy of the mid (a fixed velvet-noise filter, 30 ms) to the side, before the
//!   split: it widens a mono or narrow sound without a Haas delay, cancels exactly in mono, and `low_width` decides
//!   how much of it reaches the bass.
//! - Zero latency. Every parameter is modulatable: the crossover's coefficients and the gains ramp per sample.
//! - **No `mix`, the one effect without it (catalogue rule 4).** A dry/wet blend would add the untouched input to its
//!   all-passed copy, which notches the sum at the crossover; `low_width = high_width = 100 %` with no `stereoize` is
//!   the neutral setting instead (the image unchanged, the all-pass only shifting phase around the crossover).
//!
//! At its defaults it is **a gentle useful setting**: the side below 120 Hz removed (mono bass), the highs as they
//! were.

use enth_params::{ParamSpec, Scale, Unit, params};

use super::SMOOTH;

params! {
    /// Parameters of the `width` module, in spec order.
    pub enum WidthParam in WIDTH_PARAMS {
        Crossover = ParamSpec::float("crossover", "Crossover", Unit::Hz, 40.0, 1_000.0, Scale::Log, 120.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Where the bass ends: below this the low width applies, above it the high width (120 Hz keeps kick and sub mono)."),
        LowWidth = ParamSpec::float("low_width", "Low width", Unit::Percent, 0.0, 200.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Stereo width below the crossover: 0 % is mono bass, 100 % as it was, 200 % twice as wide.")
            .moves("stereo.width"),
        HighWidth = ParamSpec::float("high_width", "High width", Unit::Percent, 0.0, 200.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Stereo width above the crossover: 0 % is mono, 100 % as it was, 200 % twice as wide.")
            .moves("stereo.width"),
        Stereoize = ParamSpec::float("stereoize", "Stereoize", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("Spreads a mono or narrow sound into stereo with a decorrelated copy that cancels exactly in mono; the low width limits it in the bass.")
            .moves("stereo.width"),
    }
}
