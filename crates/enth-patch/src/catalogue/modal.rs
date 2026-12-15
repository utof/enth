//! `modal`: a bank of 16 ringing modes per voice that the voice's own sound excites, for impacts, mallets, bars and
//! bells (a struck string's modes too). Lane RES built it (2026-12-15), **hidden**
//! ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): patches, the engine and the CLI accept it by key and address,
//! and no list shows it until a listing lane gives it a lesson, an answer-code row and a guide page. The DSP is
//! `enth_dsp::modal` (Mathews and Smith's phasor filter, Rings' shaping laws); `docs/dsp/modal.md` has the
//! measurements.
//!
//! # The description, as the meanings assume it
//!
//! - **A per-voice effect.** What the voice's generators make (a `noise` burst, an oscillator's first cycles, later
//!   a sample) enters the bank; each mode rings at its own frequency and dies at its own rate. `strike` limits the
//!   input to the first milliseconds of each note (by default 1 ms, then a 1 ms fade), so any generator strikes the
//!   bank; at its top (10 s) the bank takes the whole input (a continuous exciter: noise for a bowed or blown ring).
//!   The dry signal is never windowed.
//! - **16 modes**, each `r1` … `r16` (its frequency as a ratio to the note's, 0.25 to 32), `l1` … `l16` (its level in
//!   dB after a strike, −60 dB, the bottom of the range, meaning off) and `d1` … `d16` (the time its ring takes to fall
//!   60 dB, 10 ms to 60 s). The layout and the ranges are `partials`' own, index for index, so the lists
//!   (`modal1.ratios`, `.levels`, `.decays`) and `enth spectrum --partials modal1` fill it the same way: a measured
//!   bell rings as the bell. The levels are **relative**: they are scaled so that `Σ amp²` is 1, and a click of height
//!   1 at `gain` 0 dB rings every mode at its level, exactly as a `partials` bank with the same lists plays.
//! - **Rings' shapers** (Mutable Instruments, MIT; each is neutral at its default, so the lists play as written):
//!   `structure` stretches the ratios (positive: apart, as a stiff string and then a bar; negative: together, bell-
//!   like); `brightness` below 100 % shortens each mode's decay more than the one before; `damping` shortens every
//!   decay, by up to a hundredfold; `position` weights the modes as a strike along a string or bar, from the end (0 %,
//!   every mode) to the middle (50 %, the even-numbered modes silent).
//! - **Pitch** follows the note (bends, glide) by `keytrack`, from middle C, plus `semi`; a mode above 0.40 of the
//!   sample rate fades out linearly to silence at 0.45, so nothing aliases and nothing clicks.
//! - **Level** (S2 rule 3, a documented exception like `delay`'s): a resonance cannot be normalised to 0 dB peak gain
//!   and still ring at the levels given after a strike (a mode with a 2 s ring would strike 77 dB down). So the bank
//!   rings a click at `gain` and the wet output goes through a soft ceiling: the identity up to full scale, at most
//!   +6 dBFS. At the defaults (a 1 ms strike, `gain` −36 dB) `Patch::init()`'s saw peaks at −5 to −13 dBFS; a held
//!   oscillator on a mode's pitch with `strike` at the top builds up 40 dB or more louder and wants `gain` near −80 dB.
//!
//! None of the parameters is structural: a change takes effect at the next segment (32 samples) without a recompile.
//! The nine controls are modulatable except `keytrack` and `strike`; the lists are automatable.
//!
//! 57 parameters: 9, then the 16 ratios, the 16 levels and the 16 decays (the answer code's limit is 63).

use enth_params::{ParamSpec, Scale, Unit, params};

use super::SMOOTH;
use super::partials::{PARTIALS, PARTIALS_BASE};

/// The modes in a bank (`partials`' count, so the lists fill both kinds).
pub const MODAL_MODES: usize = PARTIALS;

/// The parameters before the first ratio (`semi` … `gain`): `partials`' count, so `r1` sits at the same index.
pub const MODAL_BASE: usize = PARTIALS_BASE;

/// The `strike` that means the bank takes the whole input (the top of its range), ms.
pub const MODAL_OPEN_MS: f32 = 10_000.0;

params! {
    /// Parameters of the `modal` module, in spec order: 9, then the 16 ratios, levels and decays.
    pub enum ModalParam in MODAL_PARAMS {
        Semi = ParamSpec::float("semi", "Semitones", Unit::Semitones, -48.0, 48.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("The bank's pitch in semitones from the played note (from middle C when keytrack is 0 %); every mode moves with it.")
            .moves("pitch.f0_hz"),
        Keytrack = ParamSpec::float("keytrack", "Key tracking", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .intermediate("How much the modes follow the played note: 100 % rings each note at its pitch, 0 % holds one pitch, a fixed body every note strikes."),
        Strike = ParamSpec::float("strike", "Strike", Unit::Ms, 1.0, 10_000.0, Scale::Log, 1.0)
            .intermediate("How long the bank takes the voice's sound after each note starts (then a 1 ms fade): the default 1 ms turns any sound into a strike; the top (10 s) takes all of it, about 40 dB louder on a held tone.")
            .moves("envelope.attack_ms"),
        Structure = ParamSpec::float("structure", "Structure", Unit::Percent, -100.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("Moves the modes apart (positive: a stiff string, then a bar) or together (negative: bell-like) from the ratios given; 0 plays them as written.")
            .moves("spectrum.centroid_hz"),
        Brightness = ParamSpec::float("brightness", "Brightness", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("Below 100 % each higher mode dies sooner than the one before: wood and nylon toward the bottom, glass and steel at the top.")
            .moves("spectrum.centroid_hz"),
        Damping = ParamSpec::float("damping", "Damping", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Shortens every mode's ring: 50 % rings a tenth as long, 100 % a hundredth, a muted thud.")
            .moves("envelope.decay_ms"),
        Position = ParamSpec::float("position", "Position", Unit::Percent, 0.0, 50.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("Where the bank is struck, from the end (0 %, every mode) toward the middle (50 %, the even-numbered modes silent, hollow).")
            .moves("spectrum.odd_even_ratio"),
        Mix = ParamSpec::float("mix", "Mix", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How much of the ringing is heard: at 0 % the input passes unchanged; lower values blend the dry strike back in."),
        Gain = ParamSpec::float("gain", "Gain", Unit::Db, -80.0, 24.0, Scale::Linear, GAIN_DEFAULT)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("The ringing's level in dB: at 0 dB a one-sample click of full scale rings each mode at its level; longer strikes ring louder.")
            .moves("loudness.lufs_i"),
        R1 = ParamSpec::float("r1", "Ratio 1", Unit::None, 0.25, 32.0, Scale::Log, 1.0)
            .advanced("Mode 1's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R2 = ParamSpec::float("r2", "Ratio 2", Unit::None, 0.25, 32.0, Scale::Log, 2.0)
            .advanced("Mode 2's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R3 = ParamSpec::float("r3", "Ratio 3", Unit::None, 0.25, 32.0, Scale::Log, 3.0)
            .advanced("Mode 3's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R4 = ParamSpec::float("r4", "Ratio 4", Unit::None, 0.25, 32.0, Scale::Log, 4.0)
            .advanced("Mode 4's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R5 = ParamSpec::float("r5", "Ratio 5", Unit::None, 0.25, 32.0, Scale::Log, 5.0)
            .advanced("Mode 5's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R6 = ParamSpec::float("r6", "Ratio 6", Unit::None, 0.25, 32.0, Scale::Log, 6.0)
            .advanced("Mode 6's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R7 = ParamSpec::float("r7", "Ratio 7", Unit::None, 0.25, 32.0, Scale::Log, 7.0)
            .advanced("Mode 7's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R8 = ParamSpec::float("r8", "Ratio 8", Unit::None, 0.25, 32.0, Scale::Log, 8.0)
            .advanced("Mode 8's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R9 = ParamSpec::float("r9", "Ratio 9", Unit::None, 0.25, 32.0, Scale::Log, 9.0)
            .advanced("Mode 9's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R10 = ParamSpec::float("r10", "Ratio 10", Unit::None, 0.25, 32.0, Scale::Log, 10.0)
            .advanced("Mode 10's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R11 = ParamSpec::float("r11", "Ratio 11", Unit::None, 0.25, 32.0, Scale::Log, 11.0)
            .advanced("Mode 11's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R12 = ParamSpec::float("r12", "Ratio 12", Unit::None, 0.25, 32.0, Scale::Log, 12.0)
            .advanced("Mode 12's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R13 = ParamSpec::float("r13", "Ratio 13", Unit::None, 0.25, 32.0, Scale::Log, 13.0)
            .advanced("Mode 13's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R14 = ParamSpec::float("r14", "Ratio 14", Unit::None, 0.25, 32.0, Scale::Log, 14.0)
            .advanced("Mode 14's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R15 = ParamSpec::float("r15", "Ratio 15", Unit::None, 0.25, 32.0, Scale::Log, 15.0)
            .advanced("Mode 15's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        R16 = ParamSpec::float("r16", "Ratio 16", Unit::None, 0.25, 32.0, Scale::Log, 16.0)
            .advanced("Mode 16's frequency as a ratio to the note's (1 is the note; a free bar rings at 1, 2.756, 5.404).")
            .moves("spectrum.centroid_hz"),
        L1 = ParamSpec::float("l1", "Level 1", Unit::Db, -60.0, 0.0, Scale::Linear, 0.0)
            .advanced("Mode 1's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L2 = ParamSpec::float("l2", "Level 2", Unit::Db, -60.0, 0.0, Scale::Linear, -6.0)
            .advanced("Mode 2's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L3 = ParamSpec::float("l3", "Level 3", Unit::Db, -60.0, 0.0, Scale::Linear, -9.5)
            .advanced("Mode 3's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L4 = ParamSpec::float("l4", "Level 4", Unit::Db, -60.0, 0.0, Scale::Linear, -12.0)
            .advanced("Mode 4's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L5 = ParamSpec::float("l5", "Level 5", Unit::Db, -60.0, 0.0, Scale::Linear, -14.0)
            .advanced("Mode 5's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L6 = ParamSpec::float("l6", "Level 6", Unit::Db, -60.0, 0.0, Scale::Linear, -15.6)
            .advanced("Mode 6's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L7 = ParamSpec::float("l7", "Level 7", Unit::Db, -60.0, 0.0, Scale::Linear, -16.9)
            .advanced("Mode 7's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L8 = ParamSpec::float("l8", "Level 8", Unit::Db, -60.0, 0.0, Scale::Linear, -18.1)
            .advanced("Mode 8's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L9 = ParamSpec::float("l9", "Level 9", Unit::Db, -60.0, 0.0, Scale::Linear, -19.1)
            .advanced("Mode 9's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L10 = ParamSpec::float("l10", "Level 10", Unit::Db, -60.0, 0.0, Scale::Linear, -20.0)
            .advanced("Mode 10's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L11 = ParamSpec::float("l11", "Level 11", Unit::Db, -60.0, 0.0, Scale::Linear, -20.8)
            .advanced("Mode 11's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L12 = ParamSpec::float("l12", "Level 12", Unit::Db, -60.0, 0.0, Scale::Linear, -21.6)
            .advanced("Mode 12's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L13 = ParamSpec::float("l13", "Level 13", Unit::Db, -60.0, 0.0, Scale::Linear, -22.3)
            .advanced("Mode 13's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L14 = ParamSpec::float("l14", "Level 14", Unit::Db, -60.0, 0.0, Scale::Linear, -22.9)
            .advanced("Mode 14's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L15 = ParamSpec::float("l15", "Level 15", Unit::Db, -60.0, 0.0, Scale::Linear, -23.5)
            .advanced("Mode 15's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        L16 = ParamSpec::float("l16", "Level 16", Unit::Db, -60.0, 0.0, Scale::Linear, -24.1)
            .advanced("Mode 16's level in dB after a strike, relative to the others; -60 dB is off. The bank rings at the same loudness whatever the levels.")
            .moves("spectrum.harmonics_db"),
        D1 = ParamSpec::float("d1", "Decay 1", Unit::Ms, 10.0, 60_000.0, Scale::Log, 2_000.0)
            .advanced("How long mode 1's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D2 = ParamSpec::float("d2", "Decay 2", Unit::Ms, 10.0, 60_000.0, Scale::Log, 1_000.0)
            .advanced("How long mode 2's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D3 = ParamSpec::float("d3", "Decay 3", Unit::Ms, 10.0, 60_000.0, Scale::Log, 667.0)
            .advanced("How long mode 3's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D4 = ParamSpec::float("d4", "Decay 4", Unit::Ms, 10.0, 60_000.0, Scale::Log, 500.0)
            .advanced("How long mode 4's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D5 = ParamSpec::float("d5", "Decay 5", Unit::Ms, 10.0, 60_000.0, Scale::Log, 400.0)
            .advanced("How long mode 5's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D6 = ParamSpec::float("d6", "Decay 6", Unit::Ms, 10.0, 60_000.0, Scale::Log, 333.0)
            .advanced("How long mode 6's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D7 = ParamSpec::float("d7", "Decay 7", Unit::Ms, 10.0, 60_000.0, Scale::Log, 286.0)
            .advanced("How long mode 7's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D8 = ParamSpec::float("d8", "Decay 8", Unit::Ms, 10.0, 60_000.0, Scale::Log, 250.0)
            .advanced("How long mode 8's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D9 = ParamSpec::float("d9", "Decay 9", Unit::Ms, 10.0, 60_000.0, Scale::Log, 222.0)
            .advanced("How long mode 9's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D10 = ParamSpec::float("d10", "Decay 10", Unit::Ms, 10.0, 60_000.0, Scale::Log, 200.0)
            .advanced("How long mode 10's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D11 = ParamSpec::float("d11", "Decay 11", Unit::Ms, 10.0, 60_000.0, Scale::Log, 182.0)
            .advanced("How long mode 11's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D12 = ParamSpec::float("d12", "Decay 12", Unit::Ms, 10.0, 60_000.0, Scale::Log, 167.0)
            .advanced("How long mode 12's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D13 = ParamSpec::float("d13", "Decay 13", Unit::Ms, 10.0, 60_000.0, Scale::Log, 154.0)
            .advanced("How long mode 13's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D14 = ParamSpec::float("d14", "Decay 14", Unit::Ms, 10.0, 60_000.0, Scale::Log, 143.0)
            .advanced("How long mode 14's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D15 = ParamSpec::float("d15", "Decay 15", Unit::Ms, 10.0, 60_000.0, Scale::Log, 133.0)
            .advanced("How long mode 15's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
        D16 = ParamSpec::float("d16", "Decay 16", Unit::Ms, 10.0, 60_000.0, Scale::Log, 125.0)
            .advanced("How long mode 16's ring takes to fall by 60 dB (10 ms to 60 s).")
            .moves("envelope.decay_ms"),
    }
}

/// The default `gain`, dB: struck for the default 1 ms, `Patch::init()`'s saw (the worst case: its harmonics sit on
/// the default bank's modes) peaks at −5 to −13 dBFS from A2 to A5, and white noise at about −20 dBFS
/// (docs/dsp/modal.md, "Level").
pub const GAIN_DEFAULT: f32 = -36.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalogue::{PartialField, partial_param};

    /// The lists of `partials` fill a `modal` bank: the same keys at the same indices, with the same units, ranges and
    /// scales (the defaults of the levels too; the decays default to a ring, not a hold).
    #[test]
    fn the_modes_sit_where_the_partials_do() {
        assert_eq!(MODAL_PARAMS.len(), MODAL_BASE + 3 * MODAL_MODES);
        for k in 1..=MODAL_MODES {
            for field in PartialField::ALL {
                let p = partial_param(field, k).unwrap();
                let m = &MODAL_PARAMS[p.index()];
                let s = p.spec();
                assert_eq!(m.key, s.key);
                assert_eq!(m.unit, s.unit, "{}", s.key);
                assert_eq!(m.kind, s.kind, "{}", s.key);
                assert!(!m.flags.structural && !m.flags.modulatable, "{}", s.key);
                if field != PartialField::Decay {
                    assert_eq!(m.default.to_bits(), s.default.to_bits(), "{}", s.key);
                }
            }
        }
        assert_eq!(ModalParam::R1.index(), MODAL_BASE);
        assert_eq!(ModalParam::D16.index(), MODAL_PARAMS.len() - 1);
        assert_eq!(
            ModalParam::Strike.spec().max().to_bits(),
            MODAL_OPEN_MS.to_bits()
        );
    }
}
