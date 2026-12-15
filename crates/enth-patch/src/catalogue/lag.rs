//! `lag`: a slew (lag) modulator, per voice or global (lane LAG, 2026-12-15; hidden; ADR-0010, `docs/dsp/lag.md`).
//!
//! Its output follows its own `input` parameter, which any route may move: a macro, the mod wheel, pressure,
//! velocity, another modulator or a host automation lane. Upward moves take `rise`, downward ones `fall`, so a
//! source that jumps (a macro, a stepped automation point) reaches its destinations as a movement with its own timing.
//!
//! - `linear`: a constant rate; `rise` is the time a full-range rise (0 → 100 % of `input`) takes, a smaller step
//!   proportionally less. The output arrives exactly.
//! - `exponential`: a one-pole approach with time constant `rise / ln 1000`; `rise` is the time any step takes to come
//!   within 0.1 % (60 dB) of its target (the `Lag`/`LagUD` convention of `SuperCollider`).
//!
//! Neutral as added (rule 3): `input` 0 and no route, so the output is 0 and nothing moves until it is routed. The
//! times run 1 ms to 10 s on a log taper (100 ms at the knob's middle, 5 to 500 ms in its middle half). `input` has no
//! smoothing: the lag is the smoother.

use enth_params::{ParamSpec, Scale, Unit, enum_items, params};

use super::{POLARITIES, Polarity};

/// The log taper of `rise` and `fall`: 1 ms to 10 s.
const TIME: Scale = Scale::Log;

enum_items! {
    /// How the lag's output moves toward its input.
    pub enum LagShape in LAG_SHAPES {
        /// A constant rate: a straight line that arrives and stops.
        Linear = ("linear", "Linear", "Moves at a constant rate and arrives exactly: rise and fall are the times a full-range move takes, a smaller one takes less."),
        /// A one-pole approach: fast at first, slowing as it nears the input.
        Exponential = ("exponential", "Exponential", "Moves fast at first and slows as it nears its target, like an RC circuit: rise and fall are the times any move takes to come within 0.1 %."),
    }
}

enum_items! {
    /// Where a fresh voice's lag starts (a global lag: the render start).
    pub enum LagStart in LAG_STARTS {
        /// At its input: a note played while the input rests does not move; only later moves are slewed.
        Input = ("input", "At input", "Each note starts at the input's value, so nothing moves until the input does."),
        /// At an output of 0 (the middle, when bipolar), then it moves to the input by rise or fall.
        Zero = ("zero", "From zero", "Each note starts at an output of 0 and moves to the input by rise or fall, like a glide in."),
    }
}

enum_items! {
    /// Whether one lag runs per voice or one is shared by all voices (as `lfo`'s and `mseg`'s scope).
    pub enum LagScope in LAG_SCOPES {
        /// One lag per voice, started at each fresh voice.
        Voice = ("voice", "Per voice", "Each note gets its own lag; it may follow per-note sources such as velocity, pressure or an envelope."),
        /// One lag for the whole engine, started at the render start.
        Global = ("global", "Global", "One lag shared by every note, running from the start; the only kind that may modulate effects, and it follows global sources only."),
    }
}

params! {
    /// Parameters of the `lag` module, in spec order.
    pub enum LagParam in LAG_PARAMS {
        Input = ParamSpec::float("input", "Input", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .basic("The value the lag follows: route a macro, the mod wheel or any source here (a depth of 100 % carries its whole range); the output moves toward it at the rise and fall times."),
        Rise = ParamSpec::float("rise", "Rise", Unit::Ms, 1.0, 10_000.0, TIME, 100.0)
            .modulatable()
            .basic("How long the output takes to move up: linear, the time of a full-range rise; exponential, the time any rise takes to come within 0.1 %."),
        Fall = ParamSpec::float("fall", "Fall", Unit::Ms, 1.0, 10_000.0, TIME, 100.0)
            .modulatable()
            .basic("How long the output takes to move down, read as rise is."),
        Shape = ParamSpec::enumeration("shape", "Shape", &LAG_SHAPES, LagShape::Linear.index())
            .intermediate("Linear moves at a constant rate and arrives exactly; exponential starts fast and slows as it nears its target."),
        Start = ParamSpec::enumeration("start", "Start", &LAG_STARTS, LagStart::Input.index())
            .intermediate("Where each note's lag starts: at the input (nothing moves until the input does) or at 0, moving to the input like a glide in. A legato or mono retrigger keeps it moving."),
        Polarity = ParamSpec::enumeration("polarity", "Polarity", &POLARITIES, Polarity::Unipolar.index())
            .intermediate("Unipolar outputs 0 to 1 as the input reads (0 to 100 %); bipolar outputs -1 to +1 with 50 % as 0, so a bipolar source stays bipolar."),
        Scope = ParamSpec::enumeration("scope", "Scope", &LAG_SCOPES, LagScope::Voice.index())
            .structural()
            .intermediate("One lag per voice or one global lag; only a global lag can modulate effects, and it follows global sources only. Changing it rebuilds the plan."),
    }
}

/// `ln 1000`: an exponential lag's time is `ln 1000` time constants (the 60 dB time).
pub const LAG_LN_1000: f64 = 6.907_755_278_982_137;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_neutral_as_added() {
        assert_eq!(LagParam::COUNT, 7);
        let keys: Vec<&str> = LAG_PARAMS.iter().map(|p| p.key).collect();
        assert_eq!(
            keys,
            [
                "input", "rise", "fall", "shape", "start", "polarity", "scope"
            ]
        );
        assert_eq!(LagParam::Input.spec().default, 0.0);
        assert!(LagParam::Input.spec().flags.modulatable);
        assert!(LagParam::Rise.spec().flags.modulatable);
        assert!(LagParam::Fall.spec().flags.modulatable);
        assert!(LagParam::Scope.spec().flags.structural);
        assert_eq!(
            LagParam::Input.spec().smoothing,
            enth_params::Smoothing::None
        );
        // 100 ms at the knob's middle; 5 to 500 ms from 17.5 % to 67.5 % of its travel (half of it).
        let rise = LagParam::Rise.spec();
        assert!((rise.to_norm(100.0) - 0.5).abs() < 1e-6);
        assert!((rise.to_norm(5.0) - 0.174_743).abs() < 1e-4);
        assert!((rise.to_norm(500.0) - 0.674_743).abs() < 1e-4);
        assert!((LAG_LN_1000 - libm::log(1000.0)).abs() < 1e-15);
    }
}
