//! The `width` module (lane WID, 2026-12-14): the engine wrapper around `enth_dsp::width::Width`
//! (`docs/dsp/width.md`). A hidden kind.
//!
//! A global processor on the stereo bus: zero latency, one 30 ms decorrelator ring allocated in [`Width::new`] from the
//! sample rate alone (8 KB at 48 kHz), one call per 32-frame segment.
//!
//! | Catalogue | Core | Conversion |
//! | --- | --- | --- |
//! | `crossover` (Hz) | `crossover_hz` | as it is; the core ramps the crossover's coefficients per sample from the previous segment's |
//! | `low_width`, `high_width`, `stereoize` (%) | `low`, `high`, `stereoize` | `/ 100`, ramped per sample from the previous segment's |
//!
//! Every parameter reads `cur` (the engine's 10 ms smoothing, then the core's per-sample ramp within the segment).
//!
//! **Idle**: [`GlobalProcessor::is_silent`] is the core's idleness (the decorrelator ring all zeros, the four filter
//! sections at rest), and the core's idle path with silent input does nothing, so the engine's skip gives the bits
//! that running would. A wake-up starts from the segment's own values.

use enth_dsp::width::{Width as Core, WidthParams};
use enth_patch::catalogue::WidthParam;

use crate::module::{GlobalCx, GlobalParams, GlobalProcessor, GlobalStart, PrepareCfg, SEG};

/// The core's settings for one segment: the catalogue's `cur` values, percentages as fractions.
#[must_use]
pub fn core_params(p: GlobalParams<'_>) -> WidthParams {
    WidthParams {
        crossover_hz: p.cur(WidthParam::Crossover),
        low: p.cur(WidthParam::LowWidth) / 100.0,
        high: p.cur(WidthParam::HighWidth) / 100.0,
        stereoize: p.cur(WidthParam::Stereoize) / 100.0,
    }
}

/// The width stage.
#[derive(Clone, Debug)]
pub struct Width {
    core: Core,
}

impl Width {
    /// Prepare a width stage for `cfg.sample_rate`: allocates the decorrelator's ring. Starts idle.
    #[must_use]
    pub fn new(_values: &[f32], cfg: &PrepareCfg) -> Self {
        Self {
            core: Core::new(cfg.sample_rate),
        }
    }

    /// The core, for tests and tools.
    #[must_use]
    pub fn core(&self) -> &Core {
        &self.core
    }
}

impl GlobalProcessor for Width {
    fn reset(&mut self, _start: &GlobalStart<'_>) {
        self.core.reset();
    }

    fn process(&mut self, cx: &mut GlobalCx<'_>) {
        self.core
            .process::<SEG>(&core_params(cx.params), cx.left, cx.right);
    }

    fn is_silent(&self) -> bool {
        self.core.is_idle()
    }

    fn copy_state_from(&mut self, other: &Self) {
        self.core.copy_state_from(&other.core);
    }

    fn take_state_from(&mut self, other: &mut Self) {
        self.core.take_state_from(&mut other.core);
    }

    fn subnormals(&self) -> usize {
        self.core.count_subnormals()
    }
}
