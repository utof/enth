//! `pad`: a `PADsynth` generator (lane PAD, 2026-12-15), **hidden** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)):
//! patches, the engine and the CLI accept it by key and address, and no list shows it until a listing lane gives it a
//! lesson, an answer-code row and a guide page. Each harmonic of an editable profile is spread into a narrow band of
//! frequencies with random phases and baked into one long, looping table, so one voice per note sounds like an
//! ensemble (a choir, a string section) at the cost of a table read. The DSP is `enth_dsp::pad`; `docs/dsp/pad.md`
//! has the algorithm, its provenance and the measurements.
//!
//! # The description, as the meanings assume it
//!
//! - **Two profiles** of 24 harmonics, `a1` … `a24` and `b1` … `b24`: **the same parameters as `spectrum`'s** (the
//!   same keys, ranges and defaults, at the same indices, [`SPECTRUM_LEVEL_BASE`]), so the list syntax
//!   (`pad1.a = "0 -6 off -12"`, `enth spectrum FILE --into pad1.a`) and the three macros (`tilt`, `odd_even`,
//!   `formant`/`formant_gain`, at `spectrum`'s indices too) work alike. Each profile is scaled to the same power.
//! - **The band law**: harmonic `k` is a Gaussian band `width · k^width_scale` cents wide (between its `1/e`
//!   points; `width` at the fundamental). `width_scale` 1 gives every harmonic the same width in cents (the upper
//!   harmonics spread over more hertz, an ensemble's natural spread), 0 the same width in hertz. Width 0 is a
//!   plain, static tone of those harmonics with random phases.
//! - **`morph`** (0 % plays A, 100 % B) is the performance control: modulatable. A and B are built with the same
//!   random phases, and the voice blends A, B and their equal-power half-way table so the level stays flat.
//! - **`spread`**: the right channel is the left turned towards its quadrature by `spread · 90°`, so the
//!   correlation of the channels is `cos(spread · 90°)`, 1 at 0 % (mono), 0 at 100 %, and the mono sum never combs.
//!   An enabled `pad` makes the voice path stereo, as a unison `wt` does.
//! - **The start**: each note starts reading the loop at a position chosen by `phase_mode`: free (random per note,
//!   from the render seed), reset (`start`, the same for every note) or seeded (from `seed`, the same for every
//!   render).
//!
//! The profiles, the macros, `width`, `width_scale` and `seed` (which also sets the table's random phases) are
//! **structural**: changing one builds new tables when the plan compiles (off the audio thread; 30 to 90 ms on a
//! laptop, shared when the same settings repeat), so none of them can be modulated; `morph`, `spread`, `semi`,
//! `fine` and `level` can.
//!
//! 62 parameters: 12, the 48 levels, then `width_scale` and `spread` (the answer code's limit is 63).

use enth_params::{ParamSpec, Scale, Unit, params};

use super::{PHASE_MODES, PhaseMode, SMOOTH};
#[cfg(test)]
use super::{SPECTRUM_HARMONICS, SPECTRUM_LEVEL_BASE, SpectrumParam, spectrum_level_param};

params! {
    /// Parameters of the `pad` module, in spec order: 12, the 48 levels at `spectrum`'s indices, then 2.
    pub enum PadParam in PAD_PARAMS {
        Morph = ParamSpec::float("morph", "Morph", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Where between the two profiles to play: 0 % is A, 100 % is B; every harmonic fades between its two levels at a steady loudness.")
            .moves("spectrum.harmonics_db"),
        Semi = ParamSpec::float("semi", "Semitones", Unit::Semitones, -48.0, 48.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Transposition in semitones from the played note.")
            .moves("pitch.f0_hz"),
        Fine = ParamSpec::float("fine", "Fine", Unit::Cents, -100.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Fine tuning in cents.")
            .moves("pitch.f0_hz"),
        Level = ParamSpec::float("level", "Level", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Output level into the voice, as a linear percentage.")
            .moves("loudness.lufs_i"),
        Tilt = ParamSpec::float("tilt", "Tilt", Unit::Db, -12.0, 12.0, Scale::Linear, 0.0)
            .structural()
            .intermediate("Tilts both profiles by this many dB per octave above the fundamental: negative is darker, positive brighter.")
            .moves("spectrum.tilt_db_oct"),
        OddEven = ParamSpec::float("odd_even", "Odd/even", Unit::Percent, -100.0, 100.0, Scale::Linear, 0.0)
            .structural()
            .intermediate("Thins out one family of harmonics in both profiles: toward -100 % the even ones fade (hollow), toward +100 % the odd ones above the fundamental (an octave up).")
            .moves("spectrum.odd_even_ratio"),
        Formant = ParamSpec::float("formant", "Formant", Unit::None, 1.0, 24.0, Scale::Log, 6.0)
            .structural()
            .intermediate("The harmonic the formant bump is centred on (it moves with the note); formant gain sets how strong it is.")
            .moves("spectrum.centroid_hz"),
        FormantGain = ParamSpec::float("formant_gain", "Formant gain", Unit::Db, -24.0, 24.0, Scale::Linear, 0.0)
            .structural()
            .intermediate("Boosts (or cuts) the harmonics around formant by up to this many dB in both profiles, half an octave wide: a vocal or nasal resonance.")
            .moves("spectrum.centroid_hz"),
        Width = ParamSpec::float("width", "Width", Unit::Cents, 0.0, 200.0, Scale::Power(2.0), 25.0)
            .structural()
            .basic("How far each harmonic spreads, in cents at the fundamental: a few cents is a slow, gentle shimmer, 20 to 50 a choir or a string section, more a breathy, noisy wash. 0 is one plain tone.")
            .moves("detune.beating_hz"),
        PhaseMode = ParamSpec::enumeration("phase_mode", "Start mode", &PHASE_MODES, PhaseMode::Free.index())
            .advanced("Where in the loop each note starts: free (random per note, from the render seed), reset (the start knob, the same every note) or seeded (from seed, the same every render)."),
        Start = ParamSpec::float("start", "Start", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .periodic()
            .advanced("Where in the loop a note starts in reset mode, as a share of the loop."),
        Seed = ParamSpec::int("seed", "Seed", Unit::None, 0, 65_535, 0)
            .structural()
            .advanced("The random seed of the table's phases (another seed is another ensemble with the same spectrum) and of each note's start in seeded mode."),
        A1 = ParamSpec::float("a1", "A harmonic 1", Unit::Db, -60.0, 0.0, Scale::Linear, 0.0)
            .structural()
            .advanced("Profile A's fundamental, in dB; -60 dB is off. Levels are relative: each profile is played at the same loudness."),
        A2 = ParamSpec::float("a2", "A harmonic 2", Unit::Db, -60.0, 0.0, Scale::Linear, -6.0)
            .structural()
            .advanced("Profile A's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off."),
        A3 = ParamSpec::float("a3", "A harmonic 3", Unit::Db, -60.0, 0.0, Scale::Linear, -9.5)
            .structural()
            .advanced("Profile A's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off."),
        A4 = ParamSpec::float("a4", "A harmonic 4", Unit::Db, -60.0, 0.0, Scale::Linear, -12.0)
            .structural()
            .advanced("Profile A's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off."),
        A5 = ParamSpec::float("a5", "A harmonic 5", Unit::Db, -60.0, 0.0, Scale::Linear, -14.0)
            .structural()
            .advanced("Profile A's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off."),
        A6 = ParamSpec::float("a6", "A harmonic 6", Unit::Db, -60.0, 0.0, Scale::Linear, -15.6)
            .structural()
            .advanced("Profile A's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off."),
        A7 = ParamSpec::float("a7", "A harmonic 7", Unit::Db, -60.0, 0.0, Scale::Linear, -16.9)
            .structural()
            .advanced("Profile A's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off."),
        A8 = ParamSpec::float("a8", "A harmonic 8", Unit::Db, -60.0, 0.0, Scale::Linear, -18.1)
            .structural()
            .advanced("Profile A's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off."),
        A9 = ParamSpec::float("a9", "A harmonic 9", Unit::Db, -60.0, 0.0, Scale::Linear, -19.1)
            .structural()
            .advanced("Profile A's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off."),
        A10 = ParamSpec::float("a10", "A harmonic 10", Unit::Db, -60.0, 0.0, Scale::Linear, -20.0)
            .structural()
            .advanced("Profile A's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off."),
        A11 = ParamSpec::float("a11", "A harmonic 11", Unit::Db, -60.0, 0.0, Scale::Linear, -20.8)
            .structural()
            .advanced("Profile A's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off."),
        A12 = ParamSpec::float("a12", "A harmonic 12", Unit::Db, -60.0, 0.0, Scale::Linear, -21.6)
            .structural()
            .advanced("Profile A's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off."),
        A13 = ParamSpec::float("a13", "A harmonic 13", Unit::Db, -60.0, 0.0, Scale::Linear, -22.3)
            .structural()
            .advanced("Profile A's harmonic 13 (13× the note's frequency), in dB relative to the others; -60 dB is off."),
        A14 = ParamSpec::float("a14", "A harmonic 14", Unit::Db, -60.0, 0.0, Scale::Linear, -22.9)
            .structural()
            .advanced("Profile A's harmonic 14 (14× the note's frequency), in dB relative to the others; -60 dB is off."),
        A15 = ParamSpec::float("a15", "A harmonic 15", Unit::Db, -60.0, 0.0, Scale::Linear, -23.5)
            .structural()
            .advanced("Profile A's harmonic 15 (15× the note's frequency), in dB relative to the others; -60 dB is off."),
        A16 = ParamSpec::float("a16", "A harmonic 16", Unit::Db, -60.0, 0.0, Scale::Linear, -24.1)
            .structural()
            .advanced("Profile A's harmonic 16 (16× the note's frequency), in dB relative to the others; -60 dB is off."),
        A17 = ParamSpec::float("a17", "A harmonic 17", Unit::Db, -60.0, 0.0, Scale::Linear, -24.6)
            .structural()
            .advanced("Profile A's harmonic 17 (17× the note's frequency), in dB relative to the others; -60 dB is off."),
        A18 = ParamSpec::float("a18", "A harmonic 18", Unit::Db, -60.0, 0.0, Scale::Linear, -25.1)
            .structural()
            .advanced("Profile A's harmonic 18 (18× the note's frequency), in dB relative to the others; -60 dB is off."),
        A19 = ParamSpec::float("a19", "A harmonic 19", Unit::Db, -60.0, 0.0, Scale::Linear, -25.6)
            .structural()
            .advanced("Profile A's harmonic 19 (19× the note's frequency), in dB relative to the others; -60 dB is off."),
        A20 = ParamSpec::float("a20", "A harmonic 20", Unit::Db, -60.0, 0.0, Scale::Linear, -26.0)
            .structural()
            .advanced("Profile A's harmonic 20 (20× the note's frequency), in dB relative to the others; -60 dB is off."),
        A21 = ParamSpec::float("a21", "A harmonic 21", Unit::Db, -60.0, 0.0, Scale::Linear, -26.4)
            .structural()
            .advanced("Profile A's harmonic 21 (21× the note's frequency), in dB relative to the others; -60 dB is off."),
        A22 = ParamSpec::float("a22", "A harmonic 22", Unit::Db, -60.0, 0.0, Scale::Linear, -26.8)
            .structural()
            .advanced("Profile A's harmonic 22 (22× the note's frequency), in dB relative to the others; -60 dB is off."),
        A23 = ParamSpec::float("a23", "A harmonic 23", Unit::Db, -60.0, 0.0, Scale::Linear, -27.2)
            .structural()
            .advanced("Profile A's harmonic 23 (23× the note's frequency), in dB relative to the others; -60 dB is off."),
        A24 = ParamSpec::float("a24", "A harmonic 24", Unit::Db, -60.0, 0.0, Scale::Linear, -27.6)
            .structural()
            .advanced("Profile A's harmonic 24 (24× the note's frequency), in dB relative to the others; -60 dB is off."),
        B1 = ParamSpec::float("b1", "B harmonic 1", Unit::Db, -60.0, 0.0, Scale::Linear, 0.0)
            .structural()
            .advanced("Profile B's fundamental, in dB; -60 dB is off. Levels are relative: each profile is played at the same loudness."),
        B2 = ParamSpec::float("b2", "B harmonic 2", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off."),
        B3 = ParamSpec::float("b3", "B harmonic 3", Unit::Db, -60.0, 0.0, Scale::Linear, -9.5)
            .structural()
            .advanced("Profile B's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off."),
        B4 = ParamSpec::float("b4", "B harmonic 4", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off."),
        B5 = ParamSpec::float("b5", "B harmonic 5", Unit::Db, -60.0, 0.0, Scale::Linear, -14.0)
            .structural()
            .advanced("Profile B's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off."),
        B6 = ParamSpec::float("b6", "B harmonic 6", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off."),
        B7 = ParamSpec::float("b7", "B harmonic 7", Unit::Db, -60.0, 0.0, Scale::Linear, -16.9)
            .structural()
            .advanced("Profile B's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off."),
        B8 = ParamSpec::float("b8", "B harmonic 8", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off."),
        B9 = ParamSpec::float("b9", "B harmonic 9", Unit::Db, -60.0, 0.0, Scale::Linear, -19.1)
            .structural()
            .advanced("Profile B's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off."),
        B10 = ParamSpec::float("b10", "B harmonic 10", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off."),
        B11 = ParamSpec::float("b11", "B harmonic 11", Unit::Db, -60.0, 0.0, Scale::Linear, -20.8)
            .structural()
            .advanced("Profile B's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off."),
        B12 = ParamSpec::float("b12", "B harmonic 12", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off."),
        B13 = ParamSpec::float("b13", "B harmonic 13", Unit::Db, -60.0, 0.0, Scale::Linear, -22.3)
            .structural()
            .advanced("Profile B's harmonic 13 (13× the note's frequency), in dB relative to the others; -60 dB is off."),
        B14 = ParamSpec::float("b14", "B harmonic 14", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 14 (14× the note's frequency), in dB relative to the others; -60 dB is off."),
        B15 = ParamSpec::float("b15", "B harmonic 15", Unit::Db, -60.0, 0.0, Scale::Linear, -23.5)
            .structural()
            .advanced("Profile B's harmonic 15 (15× the note's frequency), in dB relative to the others; -60 dB is off."),
        B16 = ParamSpec::float("b16", "B harmonic 16", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 16 (16× the note's frequency), in dB relative to the others; -60 dB is off."),
        B17 = ParamSpec::float("b17", "B harmonic 17", Unit::Db, -60.0, 0.0, Scale::Linear, -24.6)
            .structural()
            .advanced("Profile B's harmonic 17 (17× the note's frequency), in dB relative to the others; -60 dB is off."),
        B18 = ParamSpec::float("b18", "B harmonic 18", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 18 (18× the note's frequency), in dB relative to the others; -60 dB is off."),
        B19 = ParamSpec::float("b19", "B harmonic 19", Unit::Db, -60.0, 0.0, Scale::Linear, -25.6)
            .structural()
            .advanced("Profile B's harmonic 19 (19× the note's frequency), in dB relative to the others; -60 dB is off."),
        B20 = ParamSpec::float("b20", "B harmonic 20", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 20 (20× the note's frequency), in dB relative to the others; -60 dB is off."),
        B21 = ParamSpec::float("b21", "B harmonic 21", Unit::Db, -60.0, 0.0, Scale::Linear, -26.4)
            .structural()
            .advanced("Profile B's harmonic 21 (21× the note's frequency), in dB relative to the others; -60 dB is off."),
        B22 = ParamSpec::float("b22", "B harmonic 22", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 22 (22× the note's frequency), in dB relative to the others; -60 dB is off."),
        B23 = ParamSpec::float("b23", "B harmonic 23", Unit::Db, -60.0, 0.0, Scale::Linear, -27.2)
            .structural()
            .advanced("Profile B's harmonic 23 (23× the note's frequency), in dB relative to the others; -60 dB is off."),
        B24 = ParamSpec::float("b24", "B harmonic 24", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .structural()
            .advanced("Profile B's harmonic 24 (24× the note's frequency), in dB relative to the others; -60 dB is off."),
        WidthScale = ParamSpec::float("width_scale", "Width scale", Unit::None, 0.0, 2.0, Scale::Linear, 1.0)
            .structural()
            .advanced("How the spread grows with the harmonic number: 1 gives every harmonic the same width in cents (an ensemble's natural spread), 0 the same width in hertz (the upper harmonics stay purer), 2 much wider upper harmonics (airy)."),
        Spread = ParamSpec::float("spread", "Spread", Unit::Percent, 0.0, 100.0, Scale::Linear, 50.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("How different the left and right channels are: 0 % is mono, 100 % two unrelated ensembles; every harmonic keeps its level in both, and the mono sum never combs.")
            .moves("stereo.width"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_and_macros_are_spectrum_s_at_the_same_indices() {
        assert_eq!(PAD_PARAMS.len(), 62);
        assert_eq!(
            PadParam::A1.index(),
            SPECTRUM_LEVEL_BASE,
            "enth-patch::spectra reads a pad's levels by spectrum's indices"
        );
        for b in [false, true] {
            for k in 1..=SPECTRUM_HARMONICS {
                let s = spectrum_level_param(b, k).unwrap();
                let p = &PAD_PARAMS[s.index()];
                let q = s.spec();
                assert_eq!(p.key, q.key);
                assert_eq!(p.flags, q.flags);
                assert_eq!(p.min().to_bits(), q.min().to_bits());
                assert_eq!(p.max().to_bits(), q.max().to_bits());
                assert_eq!(p.default.to_bits(), q.default.to_bits(), "{}", p.key);
            }
        }
        for (pad, spectrum) in [
            (PadParam::Morph, SpectrumParam::Morph),
            (PadParam::Semi, SpectrumParam::Semi),
            (PadParam::Fine, SpectrumParam::Fine),
            (PadParam::Level, SpectrumParam::Level),
            (PadParam::Tilt, SpectrumParam::Tilt),
            (PadParam::OddEven, SpectrumParam::OddEven),
            (PadParam::Formant, SpectrumParam::Formant),
            (PadParam::FormantGain, SpectrumParam::FormantGain),
            (PadParam::PhaseMode, SpectrumParam::PhaseMode),
            (PadParam::Seed, SpectrumParam::Seed),
        ] {
            assert_eq!(pad.index(), spectrum.index());
            assert_eq!(pad.spec().key, spectrum.spec().key);
        }
    }
}
