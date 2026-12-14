//! `glottis`: a voiced source for the `vocal` filter, a glottal pulse shaped by one control, from pressed to breathy.
//! Lane GLO built it (2026-12-15), **hidden** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): patches, the
//! engine and the CLI accept it by key and address, and no list shows it until a listing lane gives it a lesson, an
//! answer-code row and a guide page. The DSP is `enth_dsp::glottis`; `docs/dsp/glottis.md` has the measurements.
//!
//! # The description, as the meanings assume it
//!
//! - **`rd`** is Fant's `Rd` (1995), the one shape control of the LF glottal pulse: 0.3 is pressed (a short open
//!   phase and a sharp closure: bright, the fundamental weaker than the second harmonic), about 1 modal, 2.7 breathy
//!   (a long, rounded pulse: the fundamental 19 dB above the second harmonic and the highs steeply down). The pulse is
//!   the flow's derivative (what the lips radiate), band-limited, at the same loudness from `rd` 1 up and up to 6 dB
//!   below it toward 0.3 (its peak stays at full scale there).
//! - **`tilt`** is Klatt's `TL`: a one-pole low-pass that is this many dB down at 3 kHz, on the pulse only. Up to
//!   about 12 dB it darkens the top and leaves the low harmonics' balance to `rd` (the fundamental moves less than a
//!   quarter of a dB at 190 Hz); beyond that its corner comes down among the low harmonics (24 dB: 3 dB down at
//!   190 Hz).
//! - **`breath`** is noise that pulses with the voicing: white noise gathered into the open phase of each cycle by the
//!   glottal flow, by `breath_pulse` (0 % a steady hiss, 50 % Klatt's half-and-half, 100 % only while the glottis is
//!   open). Its power is set by `breath` alone: 10 % is as much noise as a `noise` generator at 10 %. The `vocal`
//!   filter's own `breath` is the unvoiced air (an `h` before the vowel); this one is the air leaking through a
//!   breathy voice.
//! - **`flutter`, `jitter`, `shimmer`**: slight cycle-to-cycle irregularity, seeded like the phase. `flutter` is
//!   Klatt's slow wobble (three sines at 12.7, 7.1 and 4.7 Hz, 25 % about 11 cents RMS); `jitter` is the local
//!   jitter of the periods (the mean change from one period to the next, as a percentage of the period, as Praat
//!   measures it); `shimmer` the local shimmer of the cycles' amplitudes in dB.
//!
//! **Defaults** play a plain modal pulse (`rd` 1, no tilt, breath or irregularity; rule 3); `docs/dsp/glottis.md`
//! gives voice-like starting values.
//!
//! **Seeds.** `phase_mode` picks the note's start phase as `osc`'s does, and the randomness with it: free and reset
//! draw the flutter phases, the periods, the amplitudes and the breath from the note's voice seed (the render seed),
//! seeded from `seed`, so a seeded voice is the same in every render.
//!
//! 13 parameters, all but the phase controls modulatable.

use enth_params::{ParamSpec, Scale, Unit, params};

use super::{PHASE_MODES, PhaseMode, SMOOTH};

params! {
    /// Parameters of the `glottis` module, in spec order.
    pub enum GlottisParam in GLOTTIS_PARAMS {
        Rd = ParamSpec::float("rd", "Rd", Unit::None, 0.3, 2.7, Scale::Log, 1.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("The voice's shape, from pressed (0.3: bright, tense) through modal (about 1) to breathy (2.7: soft, dark, the fundamental strong).")
            .moves("spectrum.tilt_db_oct"),
        Semi = ParamSpec::float("semi", "Semitones", Unit::Semitones, -48.0, 48.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Transposition in semitones from the played note.")
            .moves("pitch.f0_hz"),
        Fine = ParamSpec::float("fine", "Fine", Unit::Cents, -100.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Fine tuning in cents; against another oscillator a few cents make it beat.")
            .moves("detune.beating_hz"),
        Level = ParamSpec::float("level", "Level", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Output level into the voice, as a linear percentage.")
            .moves("loudness.lufs_i"),
        Tilt = ParamSpec::float("tilt", "Tilt", Unit::Db, 0.0, 40.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("Darkens the voice by this many dB at 3 kHz with a gentle slope; up to about 12 dB the low harmonics stay as rd set them.")
            .moves("spectrum.tilt_db_oct"),
        Breath = ParamSpec::float("breath", "Breath", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Air in the voice: noise that pulses with each cycle, as through a breathy glottis; 10 % is as loud as a noise generator at 10 %.")
            .moves("noise_ratio"),
        BreathPulse = ParamSpec::float("breath_pulse", "Breath pulse", Unit::Percent, 0.0, 100.0, Scale::Linear, 50.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How much the breath follows the voice's cycles: 0 % a steady hiss, 100 % noise only while the glottis is open."),
        Flutter = ParamSpec::float("flutter", "Flutter", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("A slow, irregular pitch wobble, as in a held human note (Klatt's flutter): 25 % is about 11 cents.")
            .moves("pitch.f0_hz"),
        Jitter = ParamSpec::float("jitter", "Jitter", Unit::Percent, 0.0, 5.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .advanced("How much each cycle's length differs from the last, as a percentage of the period (local jitter): healthy voices measure about 0.2 to 1 %, rough ones more."),
        Shimmer = ParamSpec::float("shimmer", "Shimmer", Unit::Db, 0.0, 3.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .advanced("How much each cycle's loudness differs from the last, in dB (local shimmer): healthy voices measure about 0.1 to 0.35 dB."),
        PhaseMode = ParamSpec::enumeration("phase_mode", "Phase mode", &PHASE_MODES, PhaseMode::Free.index())
            .advanced("How each note's start phase and irregularity are chosen: free (random per render seed), reset (the phase knob, the same start every note) or seeded (all of it from seed)."),
        Phase = ParamSpec::float("phase", "Start phase", Unit::Degrees, 0.0, 360.0, Scale::Linear, 0.0)
            .periodic()
            .advanced("The start phase in reset mode; 0 is where the glottis is closed, so a note starts quietly."),
        Seed = ParamSpec::int("seed", "Seed", Unit::None, 0, 65_535, 0)
            .not_automatable()
            .advanced("The random seed used in seeded phase mode; part of the patch, unlike the render seed."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thirteen_parameters_with_neutral_defaults() {
        assert_eq!(GLOTTIS_PARAMS.len(), 13);
        assert_eq!(GlottisParam::Rd.spec().default, 1.0);
        for p in [
            GlottisParam::Tilt,
            GlottisParam::Breath,
            GlottisParam::Flutter,
            GlottisParam::Jitter,
            GlottisParam::Shimmer,
        ] {
            assert_eq!(p.spec().default, 0.0, "{}", p.spec().key);
        }
    }
}
