//! `partials`: a bank of 16 real sine partials per voice, each with its own ratio to the note, level and decay time,
//! for tones a harmonic spectrum cannot hold (glass, bells, bars, metal). Lane SNP (2026-12-15) built it, **hidden**
//! ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): patches, the engine and the CLI accept it by key and address,
//! and no list shows it until a listing lane gives it a lesson, an answer-code row and a guide page. The DSP is
//! `enth-engine/src/modules/partials.rs` (complex rotators); `docs/dsp/partials.md` has the measurements.
//!
//! # The description, as the meanings assume it
//!
//! - **16 partials**, each `r1` … `r16` (its frequency as a ratio to the note's, 0.25 to 32), `l1` … `l16` (its
//!   level in dB, −60 dB, the bottom of the range, meaning off) and `d1` … `d16` (the time it takes to fall by
//!   60 dB after the note starts, 10 ms to 60 s; 60 s, the top of the range, means it holds). The levels are
//!   **relative**: the bank is scaled so that `Σ amp²` is 1 at the note's start (a full-scale sine's power), so only
//!   their balance matters. At the defaults the bank is a saw's first 16 harmonics (ratios 1 to 16, levels
//!   `−20·log10 k` dB rounded to 0.1 dB), holding.
//! - **Three global controls** act on every partial: `stretch` moves a partial at ratio `r` by `stretch · log2 r`
//!   cents (`r^(1 + stretch/1200)`: positive spreads the upper partials apart, as a stiff string or bar does);
//!   `decay_tilt` shortens the decays of the upper partials, `d · r^(−decay_tilt/100)` (100 % gives every partial the
//!   same number of cycles to fall, a constant Q); `detune` moves each partial by a fixed random amount within ±that
//!   many cents, drawn from `seed`, so the bank beats a little against itself.
//! - **Pitch** follows the note (bends, glide) plus `semi` and `fine`; a partial above 0.40 of the sample rate fades
//!   out linearly to silence at 0.45, so nothing aliases and nothing clicks.
//! - **Phases**: `phase_mode` as `osc`'s, per partial: `free` draws each partial's start phase from the render seed,
//!   `reset` starts every partial at `phase`, `seeded` draws them from `seed`.
//!
//! None of the parameters is structural: a change takes effect at the next segment (32 samples) without a recompile.
//! `semi`, `fine` and `level` are modulatable; the others are automatable.
//!
//! 57 parameters: 9, then the 16 ratios, the 16 levels and the 16 decays (the answer code's limit is 63).

use enth_params::{ParamSpec, Scale, Unit, params};

use super::{PHASE_MODES, PhaseMode, SMOOTH};

/// The partials in a bank.
pub const PARTIALS: usize = 16;

/// The parameters before the first ratio (`semi` … `seed`).
pub const PARTIALS_BASE: usize = 9;

/// The level that means off (the bottom of every partial level's range), dB.
pub const PARTIALS_OFF_DB: f32 = -60.0;

/// The decay that means hold (the top of every partial decay's range), ms.
pub const PARTIALS_HOLD_MS: f32 = 60_000.0;

/// The lowest and highest ratio.
pub const PARTIALS_RATIO_RANGE: (f32, f32) = (0.25, 32.0);

params! {
    /// Parameters of the `partials` module, in spec order: 9, then the 16 ratios, levels and decays.
    pub enum PartialsParam in PARTIALS_PARAMS {
        Semi = ParamSpec::float("semi", "Semitones", Unit::Semitones, -48.0, 48.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Transposition in semitones from the played note; every partial moves with it.")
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
        Stretch = ParamSpec::float("stretch", "Stretch", Unit::Cents, -100.0, 100.0, Scale::Linear, 0.0)
            .intermediate("Spreads the partials apart (positive) or squeezes them together (negative) by this many cents per octave above the note, as a stiff string or a bar does.")
            .moves("spectrum.centroid_hz"),
        DecayTilt = ParamSpec::float("decay_tilt", "Decay tilt", Unit::Percent, 0.0, 200.0, Scale::Linear, 0.0)
            .intermediate("Makes the upper partials die away sooner: at 100 % a partial twice as high rings half as long (every partial falls over the same number of cycles).")
            .moves("envelope.decay_ms"),
        Detune = ParamSpec::float("detune", "Detune", Unit::Cents, 0.0, 50.0, Scale::Linear, 0.0)
            .intermediate("Moves each partial by its own fixed random amount within this many cents, drawn from seed: a little makes the bank shimmer and beat against itself.")
            .moves("detune.beating_hz"),
        PhaseMode = ParamSpec::enumeration("phase_mode", "Phase mode", &PHASE_MODES, PhaseMode::Free.index())
            .advanced("How each note's start phases are chosen: free (random per render seed), reset (every partial at the phase knob, the same every note) or seeded (from seed)."),
        Phase = ParamSpec::float("phase", "Start phase", Unit::Degrees, 0.0, 360.0, Scale::Linear, 0.0)
            .periodic()
            .advanced("Every partial's start phase in reset mode (0: sine phase, so a note starts from silence)."),
        Seed = ParamSpec::int("seed", "Seed", Unit::None, 0, 65_535, 0)
            .not_automatable()
            .advanced("The random seed of detune and of the seeded phase mode; part of the patch, unlike the render seed."),
        R1 = ParamSpec::float("r1", "Ratio 1", Unit::None, 0.25, 32.0, Scale::Log, 1.0)
            .advanced("Partial 1's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R2 = ParamSpec::float("r2", "Ratio 2", Unit::None, 0.25, 32.0, Scale::Log, 2.0)
            .advanced("Partial 2's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R3 = ParamSpec::float("r3", "Ratio 3", Unit::None, 0.25, 32.0, Scale::Log, 3.0)
            .advanced("Partial 3's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R4 = ParamSpec::float("r4", "Ratio 4", Unit::None, 0.25, 32.0, Scale::Log, 4.0)
            .advanced("Partial 4's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R5 = ParamSpec::float("r5", "Ratio 5", Unit::None, 0.25, 32.0, Scale::Log, 5.0)
            .advanced("Partial 5's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R6 = ParamSpec::float("r6", "Ratio 6", Unit::None, 0.25, 32.0, Scale::Log, 6.0)
            .advanced("Partial 6's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R7 = ParamSpec::float("r7", "Ratio 7", Unit::None, 0.25, 32.0, Scale::Log, 7.0)
            .advanced("Partial 7's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R8 = ParamSpec::float("r8", "Ratio 8", Unit::None, 0.25, 32.0, Scale::Log, 8.0)
            .advanced("Partial 8's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R9 = ParamSpec::float("r9", "Ratio 9", Unit::None, 0.25, 32.0, Scale::Log, 9.0)
            .advanced("Partial 9's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R10 = ParamSpec::float("r10", "Ratio 10", Unit::None, 0.25, 32.0, Scale::Log, 10.0)
            .advanced("Partial 10's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R11 = ParamSpec::float("r11", "Ratio 11", Unit::None, 0.25, 32.0, Scale::Log, 11.0)
            .advanced("Partial 11's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R12 = ParamSpec::float("r12", "Ratio 12", Unit::None, 0.25, 32.0, Scale::Log, 12.0)
            .advanced("Partial 12's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R13 = ParamSpec::float("r13", "Ratio 13", Unit::None, 0.25, 32.0, Scale::Log, 13.0)
            .advanced("Partial 13's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R14 = ParamSpec::float("r14", "Ratio 14", Unit::None, 0.25, 32.0, Scale::Log, 14.0)
            .advanced("Partial 14's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R15 = ParamSpec::float("r15", "Ratio 15", Unit::None, 0.25, 32.0, Scale::Log, 15.0)
            .advanced("Partial 15's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        R16 = ParamSpec::float("r16", "Ratio 16", Unit::None, 0.25, 32.0, Scale::Log, 16.0)
            .advanced("Partial 16's frequency as a ratio to the note's (1 is the note, 2 an octave up, 2.32 a wine glass's second mode).")
            .moves("spectrum.centroid_hz"),
        L1 = ParamSpec::float("l1", "Level 1", Unit::Db, -60.0, 0.0, Scale::Linear, 0.0)
            .advanced("Partial 1's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L2 = ParamSpec::float("l2", "Level 2", Unit::Db, -60.0, 0.0, Scale::Linear, -6.0)
            .advanced("Partial 2's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L3 = ParamSpec::float("l3", "Level 3", Unit::Db, -60.0, 0.0, Scale::Linear, -9.5)
            .advanced("Partial 3's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L4 = ParamSpec::float("l4", "Level 4", Unit::Db, -60.0, 0.0, Scale::Linear, -12.0)
            .advanced("Partial 4's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L5 = ParamSpec::float("l5", "Level 5", Unit::Db, -60.0, 0.0, Scale::Linear, -14.0)
            .advanced("Partial 5's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L6 = ParamSpec::float("l6", "Level 6", Unit::Db, -60.0, 0.0, Scale::Linear, -15.6)
            .advanced("Partial 6's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L7 = ParamSpec::float("l7", "Level 7", Unit::Db, -60.0, 0.0, Scale::Linear, -16.9)
            .advanced("Partial 7's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L8 = ParamSpec::float("l8", "Level 8", Unit::Db, -60.0, 0.0, Scale::Linear, -18.1)
            .advanced("Partial 8's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L9 = ParamSpec::float("l9", "Level 9", Unit::Db, -60.0, 0.0, Scale::Linear, -19.1)
            .advanced("Partial 9's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L10 = ParamSpec::float("l10", "Level 10", Unit::Db, -60.0, 0.0, Scale::Linear, -20.0)
            .advanced("Partial 10's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L11 = ParamSpec::float("l11", "Level 11", Unit::Db, -60.0, 0.0, Scale::Linear, -20.8)
            .advanced("Partial 11's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L12 = ParamSpec::float("l12", "Level 12", Unit::Db, -60.0, 0.0, Scale::Linear, -21.6)
            .advanced("Partial 12's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L13 = ParamSpec::float("l13", "Level 13", Unit::Db, -60.0, 0.0, Scale::Linear, -22.3)
            .advanced("Partial 13's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L14 = ParamSpec::float("l14", "Level 14", Unit::Db, -60.0, 0.0, Scale::Linear, -22.9)
            .advanced("Partial 14's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L15 = ParamSpec::float("l15", "Level 15", Unit::Db, -60.0, 0.0, Scale::Linear, -23.5)
            .advanced("Partial 15's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L16 = ParamSpec::float("l16", "Level 16", Unit::Db, -60.0, 0.0, Scale::Linear, -24.1)
            .advanced("Partial 16's level in dB relative to the others; -60 dB is off. The bank plays at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        D1 = ParamSpec::float("d1", "Decay 1", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 1 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D2 = ParamSpec::float("d2", "Decay 2", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 2 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D3 = ParamSpec::float("d3", "Decay 3", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 3 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D4 = ParamSpec::float("d4", "Decay 4", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 4 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D5 = ParamSpec::float("d5", "Decay 5", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 5 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D6 = ParamSpec::float("d6", "Decay 6", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 6 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D7 = ParamSpec::float("d7", "Decay 7", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 7 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D8 = ParamSpec::float("d8", "Decay 8", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 8 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D9 = ParamSpec::float("d9", "Decay 9", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 9 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D10 = ParamSpec::float("d10", "Decay 10", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 10 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D11 = ParamSpec::float("d11", "Decay 11", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 11 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D12 = ParamSpec::float("d12", "Decay 12", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 12 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D13 = ParamSpec::float("d13", "Decay 13", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 13 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D14 = ParamSpec::float("d14", "Decay 14", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 14 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D15 = ParamSpec::float("d15", "Decay 15", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 15 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
        D16 = ParamSpec::float("d16", "Decay 16", Unit::Ms, 10.0, 60_000.0, Scale::Log, 60_000.0)
            .advanced("How long partial 16 takes to fall by 60 dB after the note starts; 60 s (the top) holds it.")
            .moves("envelope.decay_ms"),
    }
}

/// Which of a partial's three values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartialField {
    /// `r1` … `r16`.
    Ratio,
    /// `l1` … `l16`.
    Level,
    /// `d1` … `d16`.
    Decay,
}

impl PartialField {
    /// Every field, in spec order.
    pub const ALL: [PartialField; 3] = [
        PartialField::Ratio,
        PartialField::Level,
        PartialField::Decay,
    ];

    /// The list key (`ratios`, `levels`, `decays`).
    #[must_use]
    pub const fn list_key(self) -> &'static str {
        match self {
            PartialField::Ratio => "ratios",
            PartialField::Level => "levels",
            PartialField::Decay => "decays",
        }
    }

    const fn offset(self) -> usize {
        match self {
            PartialField::Ratio => 0,
            PartialField::Level => PARTIALS,
            PartialField::Decay => 2 * PARTIALS,
        }
    }
}

/// The parameter of partial `k` (1 ..= [`PARTIALS`]) for `field`.
#[must_use]
pub fn partial_param(field: PartialField, k: usize) -> Option<PartialsParam> {
    if !(1..=PARTIALS).contains(&k) {
        return None;
    }
    PartialsParam::ALL
        .get(PARTIALS_BASE + field.offset() + (k - 1))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_partials_follow_the_base_in_order() {
        assert_eq!(PARTIALS_PARAMS.len(), PARTIALS_BASE + 3 * PARTIALS);
        assert_eq!(PartialsParam::R1.index(), PARTIALS_BASE);
        assert_eq!(PartialsParam::L1.index(), PARTIALS_BASE + PARTIALS);
        assert_eq!(PartialsParam::D1.index(), PARTIALS_BASE + 2 * PARTIALS);
        for k in 1..=PARTIALS {
            for (field, prefix) in [
                (PartialField::Ratio, "r"),
                (PartialField::Level, "l"),
                (PartialField::Decay, "d"),
            ] {
                let spec = partial_param(field, k).unwrap().spec();
                assert_eq!(spec.key, format!("{prefix}{k}"));
                assert!(
                    !spec.flags.structural && !spec.flags.modulatable,
                    "{}",
                    spec.key
                );
            }
            let r = partial_param(PartialField::Ratio, k).unwrap().spec();
            assert_eq!(r.default.to_bits(), (k as f32).to_bits());
            assert_eq!((r.min(), r.max()), PARTIALS_RATIO_RANGE);
            let l = partial_param(PartialField::Level, k).unwrap().spec();
            assert_eq!(l.min().to_bits(), PARTIALS_OFF_DB.to_bits());
            assert!(
                (f64::from(l.default) + 20.0 * libm::log10(k as f64)).abs() <= 0.05,
                "l{k}"
            );
            let d = partial_param(PartialField::Decay, k).unwrap().spec();
            assert_eq!(d.max().to_bits(), PARTIALS_HOLD_MS.to_bits());
            assert_eq!(d.default.to_bits(), PARTIALS_HOLD_MS.to_bits());
        }
        assert_eq!(partial_param(PartialField::Ratio, 0), None);
        assert_eq!(partial_param(PartialField::Decay, PARTIALS + 1), None);
    }
}
