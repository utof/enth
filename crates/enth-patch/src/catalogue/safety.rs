//! `safety`: the master safety stage (lane SAF, 2026-12-14), global, hidden. A zero-latency stereo peak limiter
//! with a soft knee and a hard clamp at `ceiling`: no output sample is ever above the ceiling, a non-finite sample
//! becomes silence, and while every sample stays at or below `ceiling − knee` the stage is the identity, bit for
//! bit. The core is `enth_dsp::safety`; `docs/dsp/safety.md` has the design and the measurements.
//!
//! **Wherever it sits in `fx`, the engine runs it last: after every other effect and after `master.level`** (which
//! can add 12 dB), so the ceiling holds at the engine's output. Several instances run in their `fx` order, all
//! after the master level.
//!
//! No parameter is modulatable (a safety ceiling that an LFO moves is not a safety ceiling); all four are automatable
//! and the engine smooths `ceiling` and `knee`. No `mix` (catalogue rule 4's documented exception): a dry share
//! would pass everything over the ceiling, which is the one thing the stage exists to stop.

use enth_params::{ParamSpec, Scale, Unit, params};

use super::SMOOTH;

params! {
    /// Parameters of the `safety` module, in spec order.
    pub enum SafetyParam in SAFETY_PARAMS {
        Ceiling = ParamSpec::float("ceiling", "Ceiling", Unit::Db, -24.0, 0.0, Scale::Linear, -1.0)
            .smoothing(SMOOTH)
            .intermediate("The highest level any output sample may reach; -1 dB leaves room for the peaks between samples.")
            .moves("loudness.peak_dbfs"),
        Knee = ParamSpec::float("knee", "Knee", Unit::Db, 0.0, 12.0, Scale::Linear, 3.0)
            .smoothing(SMOOTH)
            .advanced("How far below the ceiling the stage starts to act, rounding peaks off softly; below that it changes nothing. 0 dB is a hard limiter."),
        Hold = ParamSpec::float("hold", "Hold", Unit::Ms, 0.0, 100.0, Scale::Linear, 20.0)
            .advanced("How long a peak's gain reduction is held before it lets go; long enough to cover a bass note's cycle, so the gain does not wobble with it."),
        Release = ParamSpec::float("release", "Release", Unit::Ms, 10.0, 2_000.0, Scale::Log, 200.0)
            .advanced("How long a 20 dB gain reduction takes to recover completely once the hold is over."),
    }
}
