//! The `safety` module (lane SAF, 2026-12-14): the engine wrapper around `enth_dsp::safety::Safety`, the master
//! safety stage (`docs/dsp/safety.md`).
//!
//! A zero-latency stereo peak limiter with a soft knee and a hard clamp at `ceiling`. **The plan runs every `safety`
//! module after the other effects and after `master.level`**, wherever it sits in `fx` (`plan.rs`, step 8 of the
//! segment in `engine.rs`), so the ceiling holds at the engine's output. Not `time_based`: the plugin's FX bypass
//! leaves it on.
//!
//! # Parameters
//!
//! `ceiling`, `knee`, `hold` and `release` go to the core as they are, once per 32-frame segment with the segment's
//! `cur` values (the engine smooths `ceiling` and `knee` over 10 ms, so a host automation step moves the curve in
//! small steps); the core recomputes its coefficients only when one changed.
//!
//! # Idle
//!
//! [`GlobalProcessor::is_silent`] is the core's `is_idle`: the envelope is exactly 0, so a silent segment gives a
//! silent segment and changes nothing (the meters included), and the engine may skip the module.

use enth_dsp::safety::{Safety as Core, SafetyParams, SafetyReading};
use enth_patch::catalogue::SafetyParam;

use crate::module::{GlobalCx, GlobalProcessor, GlobalStart, PrepareCfg};

/// The core's settings for the catalogue values `read` returns (a pure copy: same meanings, same units).
pub fn core_params(read: impl Fn(SafetyParam) -> f32) -> SafetyParams {
    SafetyParams {
        ceiling_db: read(SafetyParam::Ceiling),
        knee_db: read(SafetyParam::Knee),
        hold_ms: read(SafetyParam::Hold),
        release_ms: read(SafetyParam::Release),
    }
}

/// The safety stage.
#[derive(Clone, Debug)]
pub struct Safety {
    core: Core,
}

impl Safety {
    /// Prepare a stage for `cfg.sample_rate` with the patch `values`.
    #[must_use]
    pub fn new(values: &[f32], cfg: &PrepareCfg) -> Self {
        let params = core_params(|p| values.get(p.index()).copied().unwrap_or(p.spec().default));
        Self {
            core: Core::new(cfg.sample_rate, &params),
        }
    }

    /// What the stage has done since the engine started or was reset: the smallest gain, the frames it acted on,
    /// the non-finite samples it silenced.
    #[must_use]
    pub fn reading(&self) -> SafetyReading {
        self.core.reading()
    }

    /// The ceiling in use, dBFS.
    #[must_use]
    pub fn ceiling_db(&self) -> f32 {
        self.core.params().ceiling_db
    }
}

impl GlobalProcessor for Safety {
    /// Clear the envelope, the hold and the meters, and read the patch values (`base`).
    fn reset(&mut self, start: &GlobalStart<'_>) {
        self.core.set_params(&core_params(|p| start.params.base(p)));
        self.core.reset();
    }

    fn process(&mut self, cx: &mut GlobalCx<'_>) {
        self.core.set_params(&core_params(|p| cx.params.cur(p)));
        self.core.process_in_place(cx.left, cx.right);
    }

    fn is_silent(&self) -> bool {
        self.core.is_idle()
    }

    fn copy_state_from(&mut self, other: &Self) {
        self.core.clone_from(&other.core);
    }

    fn subnormals(&self) -> usize {
        self.core.count_subnormals()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enth_patch::ModuleKind;

    #[test]
    fn the_catalogue_defaults_are_the_cores_defaults() {
        let v = ModuleKind::Safety.defaults();
        assert_eq!(core_params(|p| v[p.index()]), SafetyParams::DEFAULT);
    }

    #[test]
    fn every_catalogue_value_lands_in_its_core_field() {
        let mut v = ModuleKind::Safety.defaults();
        for (p, x) in [
            (SafetyParam::Ceiling, -6.5),
            (SafetyParam::Knee, 0.0),
            (SafetyParam::Hold, 7.0),
            (SafetyParam::Release, 55.0),
        ] {
            v[p.index()] = x;
        }
        assert_eq!(
            core_params(|p| v[p.index()]),
            SafetyParams {
                ceiling_db: -6.5,
                knee_db: 0.0,
                hold_ms: 7.0,
                release_ms: 55.0,
            }
        );
    }
}
