//! `spectrum`: an oscillator that morphs between two editable harmonic spectra, A and B, with one smooth, modulatable
//! `morph`. Lane SPC (2026-12-14) built it, **hidden** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): patches,
//! the engine and the CLI accept it by key and address, and no list shows it until a listing lane gives it a lesson,
//! an answer-code row and a guide page. The DSP is `enth_dsp::spectral` (the table compiler) and the `wt` voice;
//! `docs/dsp/spectrum.md` has the measurements.
//!
//! # The description, as the meanings assume it
//!
//! - **Two spectra** of 24 harmonics each: `a1` … `a24` and `b1` … `b24`, the level of harmonic `k` (k times the
//!   note's frequency) in dB, −60 dB (the bottom of the range) meaning off. The levels are **relative**: each
//!   spectrum is scaled to the same power before the morph, so A and B play at the same loudness and only the balance
//!   of the harmonics matters. At the defaults A is a saw's spectrum (−20·log10 k dB, rounded to 0.1 dB) and B a
//!   square's (the odd harmonics of the same levels).
//! - **Three macros act on both spectra alike** before the morph: `tilt` adds `tilt · log2 k` dB to harmonic `k`;
//!   `odd_even` scales the even harmonics (negative) or the odd ones above the fundamental (positive) by
//!   `1 − |odd_even| / 100` in amplitude, so ±100 % removes them; `formant_gain` adds a bump of that many dB centred on
//!   harmonic `formant`, `formant_gain · exp(−½ · (log2(k / formant) / 0.5)²)` (half an octave wide), which moves
//!   with the note. A harmonic set to off stays off whatever the macros add.
//! - **`morph`** (0 % plays A, 100 % B) is the performance control: modulatable and automatable. Harmonic `k`'s
//!   amplitude along the morph follows the equal-power law `√((1 − m)·A_k² + m·B_k²)`, so the total power stays the
//!   same at every position, and no harmonic swap dips the level. The law is baked into 13 frames at
//!   `m = 0, 1/12, …, 1`, read with the `wt` voice's linear cross-fade between neighbouring frames.
//! - **Phases**: every harmonic has one fixed phase in all frames, so a cross-fade between frames is a per-harmonic
//!   interpolation (no cancellation): `sine` puts every harmonic in sine phase (a saw's spectrum is a saw's shape),
//!   `soft` uses Newman's low-crest phases, `(k − 1)² / 48` of a turn, for a smoother wave that is louder at the same
//!   peak when many harmonics are strong.
//!
//! Every harmonic level, macro and `phases` is **structural**: changing one compiles a new table (a few milliseconds,
//! off the audio thread), so none of them can be modulated; `morph` can. `semi`, `fine`, `level` and the phase
//! modes are `osc`'s.
//!
//! **Why these macros and not stretch:** a stretched (inharmonic) partial is not a harmonic, so a single-cycle table
//! cannot hold it; that needs a partial bank (`docs/dsp/spectrum.md`, "Next"). The three kept each move a descriptor
//! the analysis reports over a wide range in one knob (measured in `docs/dsp/spectrum.md`).
//!
//! 60 parameters: 12, then the 48 levels (the answer code's limit is 63).

use enth_params::{ParamSpec, Scale, Unit, enum_items, params};

use super::{PHASE_MODES, PhaseMode, SMOOTH};

/// The harmonics per spectrum.
pub const SPECTRUM_HARMONICS: usize = 24;

/// The parameters before the first harmonic level (`morph` … `seed`).
pub const SPECTRUM_LEVEL_BASE: usize = 12;

/// The level that means off (the bottom of every harmonic level's range), dB.
pub const SPECTRUM_OFF_DB: f32 = -60.0;

enum_items! {
    /// The fixed phase every harmonic has in every frame.
    pub enum SpectrumPhases in SPECTRUM_PHASES {
        /// Every harmonic in sine phase.
        Sine = ("sine", "Sine", "Every harmonic starts in sine phase: a saw's spectrum gives a saw's shape and a square's a square."),
        /// Newman's low-crest phases.
        Soft = ("soft", "Soft", "Phases spread so the wave has no sharp peak: smoother and louder at the same peak when many harmonics are strong."),
    }
}

params! {
    /// Parameters of the `spectrum` module, in spec order: 12, then spectrum A's 24 levels and spectrum B's.
    pub enum SpectrumParam in SPECTRUM_PARAMS {
        Morph = ParamSpec::float("morph", "Morph", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Where between the two spectra to play: 0 % is A, 100 % is B; every harmonic fades between its two levels at a steady loudness.")
            .moves("spectrum.harmonics_db"),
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
        Tilt = ParamSpec::float("tilt", "Tilt", Unit::Db, -12.0, 12.0, Scale::Linear, 0.0)
            .structural()
            .intermediate("Tilts both spectra by this many dB per octave above the fundamental: negative is darker, positive brighter.")
            .moves("spectrum.tilt_db_oct"),
        OddEven = ParamSpec::float("odd_even", "Odd/even", Unit::Percent, -100.0, 100.0, Scale::Linear, 0.0)
            .structural()
            .intermediate("Thins out one family of harmonics in both spectra: toward -100 % the even ones fade (hollow, clarinet-like), toward +100 % the odd ones above the fundamental (an octave-up, organ-like sound).")
            .moves("spectrum.odd_even_ratio"),
        Formant = ParamSpec::float("formant", "Formant", Unit::None, 1.0, 24.0, Scale::Log, 6.0)
            .structural()
            .intermediate("The harmonic the formant bump is centred on (it moves with the note); formant gain sets how strong it is.")
            .moves("spectrum.centroid_hz"),
        FormantGain = ParamSpec::float("formant_gain", "Formant gain", Unit::Db, -24.0, 24.0, Scale::Linear, 0.0)
            .structural()
            .intermediate("Boosts (or cuts) the harmonics around formant by up to this many dB in both spectra, half an octave wide: a vocal or nasal resonance.")
            .moves("spectrum.centroid_hz"),
        Phases = ParamSpec::enumeration("phases", "Phases", &SPECTRUM_PHASES, SpectrumPhases::Sine.index())
            .structural()
            .advanced("The fixed phase of every harmonic: sine (a saw's spectrum gives a saw) or soft (no sharp peak, louder when many harmonics are strong)."),
        PhaseMode = ParamSpec::enumeration("phase_mode", "Phase mode", &PHASE_MODES, PhaseMode::Free.index())
            .advanced("How each note's start phase is chosen: free (random per render seed), reset (the phase knob, the same every note) or seeded (from seed)."),
        Phase = ParamSpec::float("phase", "Start phase", Unit::Degrees, 0.0, 360.0, Scale::Linear, 0.0)
            .periodic()
            .advanced("The start phase in reset mode."),
        Seed = ParamSpec::int("seed", "Seed", Unit::None, 0, 65_535, 0)
            .not_automatable()
            .advanced("The random seed used in seeded phase mode; part of the patch, unlike the render seed."),
        A1 = ParamSpec::float("a1", "A harmonic 1", Unit::Db, -60.0, 0.0, Scale::Linear, 0.0)
            .structural()
            .advanced("Spectrum A's fundamental, in dB; -60 dB is off. Levels are relative: each spectrum is played at the same loudness."),
        A2 = ParamSpec::float("a2", "A harmonic 2", Unit::Db, -60.0, 0.0, Scale::Linear, -6.0)
            .structural()
            .advanced("Spectrum A's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off."),
        A3 = ParamSpec::float("a3", "A harmonic 3", Unit::Db, -60.0, 0.0, Scale::Linear, -9.5)
            .structural()
            .advanced("Spectrum A's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off."),
        A4 = ParamSpec::float("a4", "A harmonic 4", Unit::Db, -60.0, 0.0, Scale::Linear, -12.0)
            .structural()
            .advanced("Spectrum A's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off."),
        A5 = ParamSpec::float("a5", "A harmonic 5", Unit::Db, -60.0, 0.0, Scale::Linear, -14.0)
            .structural()
            .advanced("Spectrum A's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off."),
        A6 = ParamSpec::float("a6", "A harmonic 6", Unit::Db, -60.0, 0.0, Scale::Linear, -15.6)
            .structural()
            .advanced("Spectrum A's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off."),
        A7 = ParamSpec::float("a7", "A harmonic 7", Unit::Db, -60.0, 0.0, Scale::Linear, -16.9)
            .structural()
            .advanced("Spectrum A's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off."),
        A8 = ParamSpec::float("a8", "A harmonic 8", Unit::Db, -60.0, 0.0, Scale::Linear, -18.1)
            .structural()
            .advanced("Spectrum A's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off."),
        A9 = ParamSpec::float("a9", "A harmonic 9", Unit::Db, -60.0, 0.0, Scale::Linear, -19.1)
            .structural()
            .advanced("Spectrum A's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off."),
        A10 = ParamSpec::float("a10", "A harmonic 10", Unit::Db, -60.0, 0.0, Scale::Linear, -20.0)
            .structural()
            .advanced("Spectrum A's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off."),
        A11 = ParamSpec::float("a11", "A harmonic 11", Unit::Db, -60.0, 0.0, Scale::Linear, -20.8)
            .structural()
            .advanced("Spectrum A's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off."),
        A12 = ParamSpec::float("a12", "A harmonic 12", Unit::Db, -60.0, 0.0, Scale::Linear, -21.6)
            .structural()
            .advanced("Spectrum A's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off."),
        A13 = ParamSpec::float("a13", "A harmonic 13", Unit::Db, -60.0, 0.0, Scale::Linear, -22.3)
            .structural()
            .advanced("Spectrum A's harmonic 13 (13× the note's frequency), in dB relative to the others; -60 dB is off."),
        A14 = ParamSpec::float("a14", "A harmonic 14", Unit::Db, -60.0, 0.0, Scale::Linear, -22.9)
            .structural()
            .advanced("Spectrum A's harmonic 14 (14× the note's frequency), in dB relative to the others; -60 dB is off."),
        A15 = ParamSpec::float("a15", "A harmonic 15", Unit::Db, -60.0, 0.0, Scale::Linear, -23.5)
            .structural()
            .advanced("Spectrum A's harmonic 15 (15× the note's frequency), in dB relative to the others; -60 dB is off."),
        A16 = ParamSpec::float("a16", "A harmonic 16", Unit::Db, -60.0, 0.0, Scale::Linear, -24.1)
            .structural()
            .advanced("Spectrum A's harmonic 16 (16× the note's frequency), in dB relative to the others; -60 dB is off."),
        A17 = ParamSpec::float("a17", "A harmonic 17", Unit::Db, -60.0, 0.0, Scale::Linear, -24.6)
            .structural()
            .advanced("Spectrum A's harmonic 17 (17× the note's frequency), in dB relative to the others; -60 dB is off."),
        A18 = ParamSpec::float("a18", "A harmonic 18", Unit::Db, -60.0, 0.0, Scale::Linear, -25.1)
            .structural()
            .advanced("Spectrum A's harmonic 18 (18× the note's frequency), in dB relative to the others; -60 dB is off."),
        A19 = ParamSpec::float("a19", "A harmonic 19", Unit::Db, -60.0, 0.0, Scale::Linear, -25.6)
            .structural()
            .advanced("Spectrum A's harmonic 19 (19× the note's frequency), in dB relative to the others; -60 dB is off."),
        A20 = ParamSpec::float("a20", "A harmonic 20", Unit::Db, -60.0, 0.0, Scale::Linear, -26.0)
            .structural()
            .advanced("Spectrum A's harmonic 20 (20× the note's frequency), in dB relative to the others; -60 dB is off."),
        A21 = ParamSpec::float("a21", "A harmonic 21", Unit::Db, -60.0, 0.0, Scale::Linear, -26.4)
            .structural()
            .advanced("Spectrum A's harmonic 21 (21× the note's frequency), in dB relative to the others; -60 dB is off."),
        A22 = ParamSpec::float("a22", "A harmonic 22", Unit::Db, -60.0, 0.0, Scale::Linear, -26.8)
            .structural()
            .advanced("Spectrum A's harmonic 22 (22× the note's frequency), in dB relative to the others; -60 dB is off."),
        A23 = ParamSpec::float("a23", "A harmonic 23", Unit::Db, -60.0, 0.0, Scale::Linear, -27.2)
            .structural()
            .advanced("Spectrum A's harmonic 23 (23× the note's frequency), in dB relative to the others; -60 dB is off."),
        A24 = ParamSpec::float("a24", "A harmonic 24", Unit::Db, -60.0, 0.0, Scale::Linear, -27.6)
            .structural()
            .advanced("Spectrum A's harmonic 24 (24× the note's frequency), in dB relative to the others; -60 dB is off."),
        B1 = ParamSpec::float("b1", "B harmonic 1", Unit::Db, -60.0, 0.0, Scale::Linear, 0.0)
            .structural()
            .advanced("Spectrum B's fundamental, in dB; -60 dB is off. Levels are relative: each spectrum is played at the same loudness."),
        B2 = ParamSpec::float("b2", "B harmonic 2", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off."),
        B3 = ParamSpec::float("b3", "B harmonic 3", Unit::Db, -60.0, 0.0, Scale::Linear, -9.5)
            .structural()
            .advanced("Spectrum B's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off."),
        B4 = ParamSpec::float("b4", "B harmonic 4", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off."),
        B5 = ParamSpec::float("b5", "B harmonic 5", Unit::Db, -60.0, 0.0, Scale::Linear, -14.0)
            .structural()
            .advanced("Spectrum B's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off."),
        B6 = ParamSpec::float("b6", "B harmonic 6", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off."),
        B7 = ParamSpec::float("b7", "B harmonic 7", Unit::Db, -60.0, 0.0, Scale::Linear, -16.9)
            .structural()
            .advanced("Spectrum B's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off."),
        B8 = ParamSpec::float("b8", "B harmonic 8", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off."),
        B9 = ParamSpec::float("b9", "B harmonic 9", Unit::Db, -60.0, 0.0, Scale::Linear, -19.1)
            .structural()
            .advanced("Spectrum B's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off."),
        B10 = ParamSpec::float("b10", "B harmonic 10", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off."),
        B11 = ParamSpec::float("b11", "B harmonic 11", Unit::Db, -60.0, 0.0, Scale::Linear, -20.8)
            .structural()
            .advanced("Spectrum B's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off."),
        B12 = ParamSpec::float("b12", "B harmonic 12", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off."),
        B13 = ParamSpec::float("b13", "B harmonic 13", Unit::Db, -60.0, 0.0, Scale::Linear, -22.3)
            .structural()
            .advanced("Spectrum B's harmonic 13 (13× the note's frequency), in dB relative to the others; -60 dB is off."),
        B14 = ParamSpec::float("b14", "B harmonic 14", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 14 (14× the note's frequency), in dB relative to the others; -60 dB is off."),
        B15 = ParamSpec::float("b15", "B harmonic 15", Unit::Db, -60.0, 0.0, Scale::Linear, -23.5)
            .structural()
            .advanced("Spectrum B's harmonic 15 (15× the note's frequency), in dB relative to the others; -60 dB is off."),
        B16 = ParamSpec::float("b16", "B harmonic 16", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 16 (16× the note's frequency), in dB relative to the others; -60 dB is off."),
        B17 = ParamSpec::float("b17", "B harmonic 17", Unit::Db, -60.0, 0.0, Scale::Linear, -24.6)
            .structural()
            .advanced("Spectrum B's harmonic 17 (17× the note's frequency), in dB relative to the others; -60 dB is off."),
        B18 = ParamSpec::float("b18", "B harmonic 18", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 18 (18× the note's frequency), in dB relative to the others; -60 dB is off."),
        B19 = ParamSpec::float("b19", "B harmonic 19", Unit::Db, -60.0, 0.0, Scale::Linear, -25.6)
            .structural()
            .advanced("Spectrum B's harmonic 19 (19× the note's frequency), in dB relative to the others; -60 dB is off."),
        B20 = ParamSpec::float("b20", "B harmonic 20", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 20 (20× the note's frequency), in dB relative to the others; -60 dB is off."),
        B21 = ParamSpec::float("b21", "B harmonic 21", Unit::Db, -60.0, 0.0, Scale::Linear, -26.4)
            .structural()
            .advanced("Spectrum B's harmonic 21 (21× the note's frequency), in dB relative to the others; -60 dB is off."),
        B22 = ParamSpec::float("b22", "B harmonic 22", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 22 (22× the note's frequency), in dB relative to the others; -60 dB is off."),
        B23 = ParamSpec::float("b23", "B harmonic 23", Unit::Db, -60.0, 0.0, Scale::Linear, -27.2)
            .structural()
            .advanced("Spectrum B's harmonic 23 (23× the note's frequency), in dB relative to the others; -60 dB is off."),
        B24 = ParamSpec::float("b24", "B harmonic 24", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Spectrum B's harmonic 24 (24× the note's frequency), in dB relative to the others; -60 dB is off."),
    }
}

/// The parameter of harmonic `k` (1 ..= [`SPECTRUM_HARMONICS`]) of spectrum A (`b` false) or B (`b` true).
#[must_use]
pub fn level_param(b: bool, k: usize) -> Option<SpectrumParam> {
    if !(1..=SPECTRUM_HARMONICS).contains(&k) {
        return None;
    }
    let i = SPECTRUM_LEVEL_BASE + usize::from(b) * SPECTRUM_HARMONICS + (k - 1);
    SpectrumParam::ALL.get(i).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_follow_the_base_in_order() {
        assert_eq!(
            SPECTRUM_PARAMS.len(),
            SPECTRUM_LEVEL_BASE + 2 * SPECTRUM_HARMONICS
        );
        assert_eq!(SpectrumParam::A1.index(), SPECTRUM_LEVEL_BASE);
        assert_eq!(
            SpectrumParam::B1.index(),
            SPECTRUM_LEVEL_BASE + SPECTRUM_HARMONICS
        );
        for k in 1..=SPECTRUM_HARMONICS {
            assert_eq!(level_param(false, k).unwrap().spec().key, format!("a{k}"));
            assert_eq!(level_param(true, k).unwrap().spec().key, format!("b{k}"));
            for b in [false, true] {
                let spec = level_param(b, k).unwrap().spec();
                assert_eq!(spec.flags, enth_params::Flags::STRUCTURAL);
                assert_eq!(spec.min().to_bits(), SPECTRUM_OFF_DB.to_bits());
            }
        }
        assert_eq!(level_param(false, 0), None);
        assert_eq!(level_param(true, SPECTRUM_HARMONICS + 1), None);
    }

    #[test]
    fn the_defaults_are_a_saw_and_a_square() {
        for k in 1..=SPECTRUM_HARMONICS {
            let saw = (-20.0 * libm::log10(k as f64)) as f32;
            let a = level_param(false, k).unwrap().spec().default;
            let b = level_param(true, k).unwrap().spec().default;
            assert!((a - saw).abs() <= 0.05, "a{k}: {a}");
            if k % 2 == 1 {
                assert_eq!(a.to_bits(), b.to_bits(), "b{k}");
            } else {
                assert_eq!(b.to_bits(), SPECTRUM_OFF_DB.to_bits(), "b{k}");
            }
        }
    }
}
