//! `string`: a plucked or struck string per voice (an extended Karplus-Strong loop) that the voice's own sound excites.
//! Lane STR built it (2026-12-15), **hidden** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): patches, the engine
//! and the CLI accept it by key and address, and no list shows it until a listing lane gives it a lesson, an
//! answer-code row and a guide page. The DSP is `enth_dsp::string`; `docs/dsp/string.md` has the measurements.
//!
//! # The description, as the meanings assume it
//!
//! - **A per-voice effect.** What the voice's generators make (a `noise` burst for a pick, an oscillator's first
//!   cycles for a hammer) enters a delay loop one period long, which rings at the note with every harmonic. `strike`
//!   limits the input to the first milliseconds of each note (by default 1 ms, then a 1 ms fade), as `modal`'s does; at
//!   its top (10 s) the string takes the whole input (a continuous exciter). The dry signal is never windowed.
//! - **Pitch** follows the note (bends, glide) by `keytrack`, from middle C, plus `semi`; the fundamental sits on it to
//!   within 0.02 ct from C1 to C8 at every setting, and bends move the loop without a click. The string is held to
//!   20 Hz … fs/8 (6 kHz at 48 kHz).
//! - **`decay`** is the time the fundamental takes to fall 60 dB, at every pitch (to within 0.01 %).
//! - **`damping`** sets how much faster the upper partials die: at 0 % every partial rings as long as the fundamental
//!   (a wire); at 100 % partial `k` rings about `1/(1 + (k² − 1)/2)` as long (the 8th a 33rd), nylon or a felt mute. The
//!   loss filter is one pole, so where the fundamental loses much per period (low notes, short decays) the upper
//!   partials ring longer than that, never shorter.
//! - **`stiffness`** sharpens the upper partials as a stiff (piano) string's: the inharmonicity `B = 0.004·s³` (`s`
//!   the fraction), partial `k` at `k·f₀·√((1 + B k²)/(1 + B))`, exact at the 7th and within a few cents at the
//!   others up to 63 % (17 ct at 100 %), from C1 to C5 (above C5 up to about 27 ct off it). Below about C1 the
//!   higher settings ask for more stretch than the loop can make, and the upper partials fall short of the law.
//! - **`position`** is where the string is plucked, from the end (0 %, every partial) to the middle (50 %, the
//!   even-numbered partials silent): a comb on the input, fading in over the first 5 % so it never jumps.
//! - **`excite`** colours the pluck: a one-pole low-pass on the input (a soft finger or felt at the bottom, a pick at
//!   the top, which leaves the input as it is).
//! - **Level** (S2 rule 3, the same documented exception as `modal`'s): the input enters the loop unscaled, so a click
//!   of height 1 at `gain` 0 dB rings at height about 1; the wet output goes through `modal`'s soft ceiling (the
//!   identity up to full scale, at most +6 dBFS).
//!
//! None of the parameters is structural: a change takes effect at the next segment (32 samples) without a recompile.
//! All are modulatable except `keytrack` and `strike`.

use enth_params::{ParamSpec, Scale, Unit, params};

use super::SMOOTH;

/// The `strike` that means the string takes the whole input (the top of its range), ms (`modal`'s).
pub const STRING_OPEN_MS: f32 = 10_000.0;

/// The `excite` that means no input filter (the top of its range), Hz.
pub const STRING_EXCITE_OPEN_HZ: f32 = 20_000.0;

/// The default `gain`, dB (docs/dsp/string.md, "Level").
pub const GAIN_DEFAULT: f32 = -10.0;

params! {
    /// Parameters of the `string` module, in spec order.
    pub enum StringParam in STRING_PARAMS {
        Semi = ParamSpec::float("semi", "Semitones", Unit::Semitones, -48.0, 48.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("The string's pitch in semitones from the played note (from middle C when keytrack is 0 %).")
            .moves("pitch.f0_hz"),
        Keytrack = ParamSpec::float("keytrack", "Key tracking", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .intermediate("How much the string follows the played note: 100 % rings each note at its pitch, 0 % holds one pitch, a fixed string every note plucks."),
        Strike = ParamSpec::float("strike", "Strike", Unit::Ms, 1.0, 10_000.0, Scale::Log, 1.0)
            .intermediate("How long the string takes the voice's sound after each note starts (then a 1 ms fade): the default 1 ms turns any sound into a pluck; the top (10 s) takes all of it, much louder on a held tone.")
            .moves("envelope.attack_ms"),
        Decay = ParamSpec::float("decay", "Decay", Unit::Ms, 10.0, 60_000.0, Scale::Log, 3_000.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("How long the string rings: the time its fundamental takes to fall 60 dB, the same at every pitch.")
            .moves("envelope.decay_ms"),
        Damping = ParamSpec::float("damping", "Damping", Unit::Percent, 0.0, 100.0, Scale::Linear, 30.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("How much faster the high partials die than the fundamental: 0 % rings bright as a wire, 100 % dull as nylon or a muted string.")
            .moves("spectrum.centroid_hz"),
        Stiffness = ParamSpec::float("stiffness", "Stiffness", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("Sharpens the high partials as a stiff piano string's: 0 % is a harmonic string, 50 % a piano's middle, 100 % a short bass string's clang.")
            .moves("spectrum.centroid_hz"),
        Position = ParamSpec::float("position", "Position", Unit::Percent, 0.0, 50.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("Where the string is plucked, from the end (0 %, every partial) toward the middle (50 %, the even-numbered partials silent, hollow); a fifth silences every fifth partial.")
            .moves("spectrum.odd_even_ratio"),
        Mix = ParamSpec::float("mix", "Mix", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How much of the string is heard: at 0 % the input passes unchanged; lower values blend the dry pluck back in."),
        Gain = ParamSpec::float("gain", "Gain", Unit::Db, -80.0, 24.0, Scale::Linear, GAIN_DEFAULT)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("The string's level in dB: at 0 dB a one-sample click of full scale rings at about full scale; longer plucks ring louder.")
            .moves("loudness.lufs_i"),
        Excite = ParamSpec::float("excite", "Excite", Unit::Hz, 100.0, 20_000.0, Scale::Log, STRING_EXCITE_OPEN_HZ)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("A low-pass on what plucks the string: low is a soft finger or felt hammer, high a hard pick; 20 kHz leaves the pluck as it is.")
            .moves("spectrum.centroid_hz"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_parameters_in_the_design_pages_order() {
        let keys: Vec<&str> = STRING_PARAMS.iter().map(|s| s.key).collect();
        assert_eq!(
            keys,
            [
                "semi",
                "keytrack",
                "strike",
                "decay",
                "damping",
                "stiffness",
                "position",
                "mix",
                "gain",
                "excite"
            ]
        );
        assert_eq!(StringParam::Excite.index(), 9);
        assert_eq!(
            STRING_PARAMS[StringParam::Strike.index()].max().to_bits(),
            STRING_OPEN_MS.to_bits()
        );
        assert_eq!(
            STRING_PARAMS[StringParam::Excite.index()].max().to_bits(),
            STRING_EXCITE_OPEN_HZ.to_bits()
        );
        assert!(
            !STRING_PARAMS[StringParam::Keytrack.index()]
                .flags
                .modulatable
        );
        assert!(!STRING_PARAMS[StringParam::Strike.index()].flags.modulatable);
    }
}
