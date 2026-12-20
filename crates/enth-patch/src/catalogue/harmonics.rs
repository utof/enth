//! `harmonics`: a morph between two editable harmonic spectra, A and B, played as 12 real sine partials per voice,
//! each harmonic with its own level in each spectrum, its own small detune and its own decay, and one smooth,
//! modulatable `morph`. Lane MRF (2026-12-20) built it, **hidden** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)):
//! patches, the engine and the CLI accept it by key and address, and no list shows it until a listing lane gives it a
//! lesson, an answer-code row and a guide page. The DSP is `enth-engine/src/modules/harmonics.rs` (the `partials`
//! kernel: complex rotators); `docs/dsp/harmonics.md` has the design and what is still to be measured.
//!
//! # The description, as the meanings assume it
//!
//! - **12 harmonics**: harmonic `k` sounds at `k` times the note's frequency, moved by `t1` … `t12` (its detune,
//!   −50 … +50 cents). Each has a level in spectrum A (`a1` … `a12`) and in spectrum B (`b1` … `b12`), in dB, −60 dB
//!   (the bottom of the range) meaning off, and a decay (`d1` … `d12`: the time it takes to fall by 60 dB after the
//!   note starts, 10 ms to 60 s; 60 s, the top of the range, means it holds). The levels are **relative**: each
//!   spectrum is scaled so that `Σ amp²` is 1 (a full-scale sine's power) before the morph, so A and B play at the
//!   same loudness and only the balance of the harmonics matters. At the defaults A is a saw's first 12 harmonics
//!   (`−20·log10 k` dB, rounded to 0.1 dB, as `spectrum`'s) and B a square's (the odd harmonics at the same levels,
//!   the even ones off), no detune, every harmonic holding.
//! - **`morph`** (0 % plays A, 100 % B) is the performance control: modulatable and automatable. Harmonic `k`'s
//!   amplitude follows `spectrum`'s equal-power law `√((1 − m)·A_k² + m·B_k²)`, so the power stays 1 at every
//!   position and no harmonic handing over to another dips the level. Here the law is evaluated per voice for the
//!   morph's value at each segment (32 samples), with no frames, so it is exact at every position.
//! - The **detunes and decays belong to the harmonic**, not to a spectrum: a morph moves amplitudes only, so every
//!   harmonic keeps one continuous phase through it. A decay multiplies the morphed amplitude, from the note's start.
//! - **Pitch** follows the note (bends, glide) plus `semi` and `fine`; a harmonic above 0.40 of the sample rate fades
//!   out linearly to silence at 0.45 (`partials`' guard), so no harmonic plays above 0.45 of the sample rate and one
//!   that crosses the band fades with the pitch instead of switching.
//! - **Phases**: `phase_mode` as `partials`', per harmonic: `free` draws each start phase from the render seed,
//!   `reset` starts every harmonic at `phase`, `seeded` draws them from `seed`.
//!
//! None of the parameters is structural: a change takes effect at the next segment (32 samples) without a recompile.
//! `morph`, `semi`, `fine` and `level` are modulatable; the 48 per-harmonic values are automatable.
//!
//! 55 parameters: 7, then the 12 A levels, the 12 B levels, the 12 detunes and the 12 decays (the answer code's
//! limit is 63). Twelve harmonics, not 16 or 24: four values per harmonic times 16 is 64, over the limit on its own.

use enth_params::{ParamSpec, Scale, Unit, params};

use super::{PHASE_MODES, PhaseMode, SMOOTH};

/// The harmonics of a `harmonics` module.
pub const HARMONICS: usize = 12;

/// The parameters before the first A level (`morph` … `seed`).
pub const HARMONICS_BASE: usize = 7;

/// The level that means off (the bottom of every level's range), dB.
pub const HARMONICS_OFF_DB: f32 = -60.0;

/// The decay that means hold (the top of every decay's range), ms.
pub const HARMONICS_HOLD_MS: f32 = 60_000.0;

/// The detune range, cents (each end).
pub const HARMONICS_DETUNE_CENTS: f32 = 50.0;

params! {
    /// Parameters of the `harmonics` module, in spec order: 7, then the A levels, the B levels, the detunes and the
    /// decays, 12 each.
    pub enum HarmonicsParam in HARMONICS_PARAMS {
        Morph = ParamSpec::float("morph", "Morph", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Where between the two spectra to play: 0 % is A, 100 % is B; every harmonic fades between its two levels at a steady loudness.")
            .moves("spectrum.harmonics_db"),
        Semi = ParamSpec::float("semi", "Semitones", Unit::Semitones, -48.0, 48.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Transposition in semitones from the played note; every harmonic moves with it.")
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
        PhaseMode = ParamSpec::enumeration("phase_mode", "Phase mode", &PHASE_MODES, PhaseMode::Free.index())
            .advanced("How each note's start phases are chosen: free (random per render seed), reset (every harmonic at the phase knob, the same every note) or seeded (from seed)."),
        Phase = ParamSpec::float("phase", "Start phase", Unit::Degrees, 0.0, 360.0, Scale::Linear, 0.0)
            .periodic()
            .advanced("Every harmonic's start phase in reset mode (0: sine phase, so a note starts from silence)."),
        Seed = ParamSpec::int("seed", "Seed", Unit::None, 0, 65_535, 0)
            .not_automatable()
            .advanced("The random seed of the seeded phase mode; part of the patch, unlike the render seed."),
        A1 = ParamSpec::float("a1", "A harmonic 1", Unit::Db, -60.0, 0.0, Scale::Linear, 0.0)
            .advanced("Spectrum A's fundamental, in dB; -60 dB is off. Levels are relative: each spectrum plays at the same loudness.")
            .moves("spectrum.harmonics_db"),
        A2 = ParamSpec::float("a2", "A harmonic 2", Unit::Db, -60.0, 0.0, Scale::Linear, -6.0)
            .advanced("Spectrum A's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A3 = ParamSpec::float("a3", "A harmonic 3", Unit::Db, -60.0, 0.0, Scale::Linear, -9.5)
            .advanced("Spectrum A's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A4 = ParamSpec::float("a4", "A harmonic 4", Unit::Db, -60.0, 0.0, Scale::Linear, -12.0)
            .advanced("Spectrum A's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A5 = ParamSpec::float("a5", "A harmonic 5", Unit::Db, -60.0, 0.0, Scale::Linear, -14.0)
            .advanced("Spectrum A's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A6 = ParamSpec::float("a6", "A harmonic 6", Unit::Db, -60.0, 0.0, Scale::Linear, -15.6)
            .advanced("Spectrum A's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A7 = ParamSpec::float("a7", "A harmonic 7", Unit::Db, -60.0, 0.0, Scale::Linear, -16.9)
            .advanced("Spectrum A's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A8 = ParamSpec::float("a8", "A harmonic 8", Unit::Db, -60.0, 0.0, Scale::Linear, -18.1)
            .advanced("Spectrum A's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A9 = ParamSpec::float("a9", "A harmonic 9", Unit::Db, -60.0, 0.0, Scale::Linear, -19.1)
            .advanced("Spectrum A's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A10 = ParamSpec::float("a10", "A harmonic 10", Unit::Db, -60.0, 0.0, Scale::Linear, -20.0)
            .advanced("Spectrum A's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A11 = ParamSpec::float("a11", "A harmonic 11", Unit::Db, -60.0, 0.0, Scale::Linear, -20.8)
            .advanced("Spectrum A's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        A12 = ParamSpec::float("a12", "A harmonic 12", Unit::Db, -60.0, 0.0, Scale::Linear, -21.6)
            .advanced("Spectrum A's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B1 = ParamSpec::float("b1", "B harmonic 1", Unit::Db, -60.0, 0.0, Scale::Linear, 0.0)
            .advanced("Spectrum B's fundamental, in dB; -60 dB is off. Levels are relative: each spectrum plays at the same loudness.")
            .moves("spectrum.harmonics_db"),
        B2 = ParamSpec::float("b2", "B harmonic 2", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .advanced("Spectrum B's harmonic 2 (2× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B3 = ParamSpec::float("b3", "B harmonic 3", Unit::Db, -60.0, 0.0, Scale::Linear, -9.5)
            .advanced("Spectrum B's harmonic 3 (3× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B4 = ParamSpec::float("b4", "B harmonic 4", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .advanced("Spectrum B's harmonic 4 (4× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B5 = ParamSpec::float("b5", "B harmonic 5", Unit::Db, -60.0, 0.0, Scale::Linear, -14.0)
            .advanced("Spectrum B's harmonic 5 (5× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B6 = ParamSpec::float("b6", "B harmonic 6", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .advanced("Spectrum B's harmonic 6 (6× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B7 = ParamSpec::float("b7", "B harmonic 7", Unit::Db, -60.0, 0.0, Scale::Linear, -16.9)
            .advanced("Spectrum B's harmonic 7 (7× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B8 = ParamSpec::float("b8", "B harmonic 8", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .advanced("Spectrum B's harmonic 8 (8× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B9 = ParamSpec::float("b9", "B harmonic 9", Unit::Db, -60.0, 0.0, Scale::Linear, -19.1)
            .advanced("Spectrum B's harmonic 9 (9× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B10 = ParamSpec::float("b10", "B harmonic 10", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .advanced("Spectrum B's harmonic 10 (10× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B11 = ParamSpec::float("b11", "B harmonic 11", Unit::Db, -60.0, 0.0, Scale::Linear, -20.8)
            .advanced("Spectrum B's harmonic 11 (11× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        B12 = ParamSpec::float("b12", "B harmonic 12", Unit::Db, -60.0, 0.0, Scale::Linear, -60.0)
            .advanced("Spectrum B's harmonic 12 (12× the note's frequency), in dB relative to the others; -60 dB is off.")
            .moves("spectrum.harmonics_db"),
        T1 = ParamSpec::float("t1", "Detune 1", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 1 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T2 = ParamSpec::float("t2", "Detune 2", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 2 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T3 = ParamSpec::float("t3", "Detune 3", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 3 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T4 = ParamSpec::float("t4", "Detune 4", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 4 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T5 = ParamSpec::float("t5", "Detune 5", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 5 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T6 = ParamSpec::float("t6", "Detune 6", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 6 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T7 = ParamSpec::float("t7", "Detune 7", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 7 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T8 = ParamSpec::float("t8", "Detune 8", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 8 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T9 = ParamSpec::float("t9", "Detune 9", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 9 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T10 = ParamSpec::float("t10", "Detune 10", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 10 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T11 = ParamSpec::float("t11", "Detune 11", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 11 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        T12 = ParamSpec::float("t12", "Detune 12", Unit::Cents, -50.0, 50.0, Scale::Linear, 0.0)
            .advanced("Moves harmonic 12 off its exact multiple of the note by this many cents, in both spectra: a few cents make it drift against the others.")
            .moves("detune.beating_hz"),
        D1 = ParamSpec::float("d1", "Decay 1", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 1 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D2 = ParamSpec::float("d2", "Decay 2", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 2 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D3 = ParamSpec::float("d3", "Decay 3", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 3 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D4 = ParamSpec::float("d4", "Decay 4", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 4 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D5 = ParamSpec::float("d5", "Decay 5", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 5 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D6 = ParamSpec::float("d6", "Decay 6", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 6 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D7 = ParamSpec::float("d7", "Decay 7", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 7 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D8 = ParamSpec::float("d8", "Decay 8", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 8 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D9 = ParamSpec::float("d9", "Decay 9", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 9 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D10 = ParamSpec::float("d10", "Decay 10", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 10 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D11 = ParamSpec::float("d11", "Decay 11", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 11 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D12 = ParamSpec::float("d12", "Decay 12", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long harmonic 12 takes to fall by 60 dB after the note starts, whatever the morph; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
    }
}

/// Which of a harmonic's four values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HarmonicField {
    /// `a1` … `a12`: the level in spectrum A.
    A,
    /// `b1` … `b12`: the level in spectrum B.
    B,
    /// `t1` … `t12`: the detune.
    Detune,
    /// `d1` … `d12`: the decay.
    Decay,
}

impl HarmonicField {
    /// Every field, in spec order.
    pub const ALL: [HarmonicField; 4] = [
        HarmonicField::A,
        HarmonicField::B,
        HarmonicField::Detune,
        HarmonicField::Decay,
    ];

    /// The list key (`a`, `b`, `detunes`, `decays`): `harmonics1.a` stands for `a1` … `a12`.
    #[must_use]
    pub const fn list_key(self) -> &'static str {
        match self {
            HarmonicField::A => "a",
            HarmonicField::B => "b",
            HarmonicField::Detune => "detunes",
            HarmonicField::Decay => "decays",
        }
    }

    /// The first letter of the field's parameter keys (`a3`, `b3`, `t3`, `d3`).
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            HarmonicField::A => "a",
            HarmonicField::B => "b",
            HarmonicField::Detune => "t",
            HarmonicField::Decay => "d",
        }
    }

    const fn offset(self) -> usize {
        match self {
            HarmonicField::A => 0,
            HarmonicField::B => HARMONICS,
            HarmonicField::Detune => 2 * HARMONICS,
            HarmonicField::Decay => 3 * HARMONICS,
        }
    }
}

/// The parameter of harmonic `k` (1 ..= [`HARMONICS`]) for `field`.
#[must_use]
pub fn harmonic_param(field: HarmonicField, k: usize) -> Option<HarmonicsParam> {
    if !(1..=HARMONICS).contains(&k) {
        return None;
    }
    HarmonicsParam::ALL
        .get(HARMONICS_BASE + field.offset() + (k - 1))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_harmonics_follow_the_base_in_order() {
        assert_eq!(HARMONICS_PARAMS.len(), HARMONICS_BASE + 4 * HARMONICS);
        assert!(HARMONICS_PARAMS.len() <= 63, "the answer code's limit");
        assert_eq!(HarmonicsParam::A1.index(), HARMONICS_BASE);
        assert_eq!(HarmonicsParam::B1.index(), HARMONICS_BASE + HARMONICS);
        assert_eq!(HarmonicsParam::T1.index(), HARMONICS_BASE + 2 * HARMONICS);
        assert_eq!(HarmonicsParam::D1.index(), HARMONICS_BASE + 3 * HARMONICS);
        for k in 1..=HARMONICS {
            for field in HarmonicField::ALL {
                let spec = harmonic_param(field, k).unwrap().spec();
                assert_eq!(spec.key, format!("{}{k}", field.prefix()));
                assert!(
                    !spec.flags.structural && !spec.flags.modulatable && spec.flags.automatable,
                    "{}",
                    spec.key
                );
            }
            for field in [HarmonicField::A, HarmonicField::B] {
                let l = harmonic_param(field, k).unwrap().spec();
                assert_eq!(l.min().to_bits(), HARMONICS_OFF_DB.to_bits());
                assert_eq!(l.max().to_bits(), 0.0f32.to_bits());
            }
            let t = harmonic_param(HarmonicField::Detune, k).unwrap().spec();
            assert_eq!(
                (t.min(), t.max()),
                (-HARMONICS_DETUNE_CENTS, HARMONICS_DETUNE_CENTS)
            );
            assert_eq!(t.default.to_bits(), 0.0f32.to_bits());
            let d = harmonic_param(HarmonicField::Decay, k).unwrap().spec();
            assert_eq!(d.max().to_bits(), HARMONICS_HOLD_MS.to_bits());
            assert_eq!(d.default.to_bits(), HARMONICS_HOLD_MS.to_bits());
        }
        assert_eq!(harmonic_param(HarmonicField::A, 0), None);
        assert_eq!(harmonic_param(HarmonicField::Decay, HARMONICS + 1), None);
        // Only the performance controls are modulatable.
        let modulatable: Vec<&str> = HARMONICS_PARAMS
            .iter()
            .filter(|s| s.flags.modulatable)
            .map(|s| s.key)
            .collect();
        assert_eq!(modulatable, ["morph", "semi", "fine", "level"]);
    }

    /// A is a saw's first 12 harmonics and B a square's, at `spectrum`'s levels, so a `spectrum` description's first
    /// 12 levels carry over unchanged.
    #[test]
    fn the_defaults_are_a_saw_and_a_square_as_spectrums() {
        for k in 1..=HARMONICS {
            let a = harmonic_param(HarmonicField::A, k).unwrap().spec().default;
            let b = harmonic_param(HarmonicField::B, k).unwrap().spec().default;
            let sa = super::super::spectrum_level_param(false, k)
                .unwrap()
                .spec()
                .default;
            let sb = super::super::spectrum_level_param(true, k)
                .unwrap()
                .spec()
                .default;
            assert_eq!(a.to_bits(), sa.to_bits(), "a{k}");
            assert_eq!(b.to_bits(), sb.to_bits(), "b{k}");
            assert!(
                (f64::from(a) + 20.0 * libm::log10(k as f64)).abs() <= 0.05,
                "a{k}"
            );
            if k % 2 == 0 {
                assert_eq!(b.to_bits(), HARMONICS_OFF_DB.to_bits(), "b{k}");
            } else {
                assert_eq!(b.to_bits(), a.to_bits(), "b{k}");
            }
        }
    }
}
