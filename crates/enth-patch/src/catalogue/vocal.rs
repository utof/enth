//! `vocal`: a vowel filter per voice that shapes the pitched vowel, the breath and the consonant separately (lane VOX,
//! 2026-12-14; `docs/dsp/vocal.md`). Its DSP is `enth_dsp::vocal`, which runs `formant`'s bank.
//!
//! **A new kind, not parameters on `formant`** (docs/dsp/vocal.md, "Why a new kind"): the S2a bank (`ENTHBANK`
//! format 2) stores each entry by value slots that flatten every template-1 module's parameters in spec order, and
//! pins the SHA-256 of template 1's dense JSON; template 1 holds `formant1` (and `noise1`), so one appended `formant`
//! (or `noise`) parameter would move every later slot and refuse the shipped bank. A new kind moves nothing: no
//! existing patch, golden, layout, bank or model reads it. It is **hidden** ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)):
//! patches, the engine and the CLI accept it by key, and the Add menu, `enth modules`, the generator and
//! `lesson-coverage` do not list it until a later step clears the flag with a lesson and an answer-code row.
//!
//! The signal path the meanings assume (Klatt, *Software for a cascade/parallel formant synthesizer*, JASA 67(3),
//! 1980, Fig. 6: one noise generator feeds aspiration through the vocal tract and frication through its own parallel
//! path that never excites F1, with a bypass for the flat fricatives "f" and "th"):
//!
//! ```text
//! noise n  = white, one stream per note (the voice's seed)
//! tract in = x + breath · n                                       (aspiration, Klatt's AH)
//! parallel: y = M(Q) · ( g1·bp(f1') − g2·bp(f2') + ½·g3·bp(f3') )  (formant's bank; g = the levels in dB)
//! cascade:  y = ½ · lp(f1') → lp(f2') → lp(f3') → lp(F4') → lp(F5')  (Klatt's all-pole tract, F4/F5 3.3/3.75 kHz)
//! wet      = y + consonant · bp_c(n)                                (its own band: consonant_freq, consonant_width)
//! out      = (1 − mix)·x + mix·wet
//! ```
//!
//! **The shared keys mean what `formant`'s mean** (same units, ranges, scales, defaults and flags), and with `f3`
//! 2.7 kHz, `structure` parallel, `bandwidth` relative, the levels at 0 dB and no breath or consonant **it renders
//! `formant`'s bits**, so a
//! patch can swap one for the other. At its defaults it is therefore `formant`'s **gentle useful setting**: the vowel
//! "a" at a moderate resonance, with no noise.

use enth_params::{ParamSpec, Scale, Unit, enum_items, params};

use super::SMOOTH;

enum_items! {
    /// How the formant sections are joined.
    pub enum VocalStructure in VOCAL_STRUCTURES {
        /// Three band-passes side by side with their own levels, as `formant` (Klatt's parallel branch).
        Parallel = ("parallel", "Parallel", "Three peaks side by side with their own levels, as in the formant filter: a bright, synthetic vowel."),
        /// Five all-pole resonators in series, F4 and F5 fixed (Klatt's cascade): the vowel's own balance.
        Cascade = ("cascade", "Cascade", "Five resonances in a row, as in a throat (the top two fixed): the low harmonics stay full and the peaks balance as in speech; the levels do nothing."),
    }
}

enum_items! {
    /// How wide the three formant peaks are.
    pub enum VocalBandwidth in VOCAL_BANDWIDTHS {
        /// Constant Q, as `formant`: every peak a fixed share of its frequency wide.
        Relative = ("relative", "Relative", "Every peak is a fixed share of its frequency wide, as in the formant filter, so shift keeps the vowel's shape."),
        /// Constant Hz, as speech: 70, 100 and 140 Hz at 50 % resonance (Klatt 1980, Table II's medians).
        Speech = ("speech", "Speech", "Every peak is a fixed number of hertz wide, as in speech (70, 100 and 140 Hz at 50 % resonance): a softer 'ee', a clearer 'oo'."),
    }
}

params! {
    /// Parameters of the `vocal` module, in spec order.
    pub enum VocalParam in VOCAL_PARAMS {
        F1 = ParamSpec::float("f1", "Formant 1", Unit::Hz, 100.0, 1_000.0, Scale::Log, 850.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("The first formant: how open the vowel is, from 'ee' and 'oo' (about 250 Hz) to 'ah' (about 850 Hz).")
            .moves("spectrum.centroid_hz"),
        F2 = ParamSpec::float("f2", "Formant 2", Unit::Hz, 400.0, 4_000.0, Scale::Log, 1_610.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("The second formant: how far forward the vowel is, from 'oo' (about 600 Hz) through 'ah' (1.6 kHz) to 'ee' (2.4 kHz); sweep it for 'yoi' and 'wow'.")
            .moves("spectrum.centroid_hz"),
        F3 = ParamSpec::float("f3", "Formant 3", Unit::Hz, 1_000.0, 4_000.0, Scale::Log, 2_700.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The third formant: the vowel's edge, about 3 kHz in 'ee' and 'y', 2.2 kHz in 'oo', 1.4 kHz in an 'r'; the formant filter fixes it at 2.7 kHz.")
            .moves("spectrum.centroid_hz"),
        Shift = ParamSpec::float("shift", "Shift", Unit::Semitones, -24.0, 24.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("Moves every formant up or down together, keeping the vowel: a smaller, brighter voice or a bigger, darker one."),
        Resonance = ParamSpec::float("resonance", "Resonance", Unit::Percent, 0.0, 100.0, Scale::Linear, 50.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How narrow and strong the formant peaks are: low is a soft, breathy vowel, high a sharp, whistling one."),
        Structure = ParamSpec::enumeration("structure", "Structure", &VOCAL_STRUCTURES, VocalStructure::Parallel.index())
            .intermediate("How the formants are joined: parallel (as the formant filter, each peak with its own level) or cascade (in a row, as in a throat: fuller low harmonics and speech's balance of peaks)."),
        Bandwidth = ParamSpec::enumeration("bandwidth", "Bandwidth", &VOCAL_BANDWIDTHS, VocalBandwidth::Relative.index())
            .intermediate("How the peaks' widths follow their frequencies: relative (as the formant filter) or speech (fixed widths in Hz, as measured in speech)."),
        Level1 = ParamSpec::float("level1", "Formant 1 level", Unit::Db, -60.0, 12.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The first formant's level against the others: lower it for a thinner, more distant vowel; -60 dB turns it off (parallel only)."),
        Level2 = ParamSpec::float("level2", "Formant 2 level", Unit::Db, -60.0, 12.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The second formant's level: it carries most of which vowel you hear; -60 dB turns it off (parallel only)."),
        Level3 = ParamSpec::float("level3", "Formant 3 level", Unit::Db, -60.0, 12.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The third formant's level: presence and edge; lower it to soften the vowel without touching the consonant; -60 dB turns it off (parallel only).")
            .moves("spectrum.centroid_hz"),
        Breath = ParamSpec::float("breath", "Breath", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Breath noise through the vowel's formants, as air through the throat: the 'h' before a word or a breathy tone; route an envelope or MSEG here."),
        Consonant = ParamSpec::float("consonant", "Consonant", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Hiss beside the vowel through its own band, not the formants: 'th', 'f', 's' or 'sh'; it brightens the consonant without brightening the vowel."),
        ConsonantFreq = ParamSpec::float("consonant_freq", "Consonant freq", Unit::Hz, 1_000.0, 16_000.0, Scale::Log, 6_000.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The centre of the consonant's band: about 6 kHz and wide for 'th' and 'f', 7 kHz and narrower for 's', 3 kHz for 'sh'."),
        ConsonantWidth = ParamSpec::float("consonant_width", "Consonant width", Unit::Octaves, 0.5, 6.0, Scale::Linear, 4.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How wide the consonant's band is: 4 octaves or more is a flat, soft hiss ('th', 'f'), 1 octave a focused one ('s', 'sh')."),
        Mix = ParamSpec::float("mix", "Mix", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How much of the effect is heard: at 0 % the input passes unchanged; lower values keep some of the unfiltered body."),
    }
}
