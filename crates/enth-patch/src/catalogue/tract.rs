//! `tract`: a vocal tract per voice whose pitched vowel, breath and consonant each pass through a filter of their own
//! (lane V3F, 2026-12-20; `docs/dsp/tract.md`). Its DSP is `enth_dsp::tract`. **Hidden**
//! ([`ModuleSpec::hidden`](super::ModuleSpec::hidden)): patches, the engine and the CLI accept it by key and address,
//! and no list shows it until a listing lane gives it a lesson, an answer-code row and a guide page.
//!
//! **Why a new kind and not parameters on `vocal`:** `vocal` (lane VOX) shapes the voice and the breath with ONE
//! filter (the breath enters the vowel's own formants), has one bandwidth mode for all three formants, weights its
//! formants only in its parallel structure, and has one consonant band. The project's rule for new behaviour
//! (lane VOX's, `docs/dsp/vocal.md`, "Why a new kind") is a new kind appended at the end: a parameter on an existing
//! kind rehashes every patch of it and moves the slots a shipped sound-to-patch bank decodes.
//!
//! The signal path the meanings assume (Klatt 1980's cascade for voicing; Klatt and Klatt 1990's KLSYN88 for noise
//! shaped by its own resonators, each with its own gain and bandwidth):
//!
//! ```text
//! n       = white noise, one stream per note (the voice's seed), drawn every sample whatever the amounts
//! c_i     = f_i · 2^(shift/12), i = 1…4, each at least 2 semitones above the one below; F5 3750 Hz · 2^(shift/12)
//! vowel   = voice · lp(F5) ← lp(c4, bw4) ← lp(c3, bw3) ← lp(c2, bw2) ← lp(c1, bw1) ← G·x   (Klatt's cascade)
//! breath  = breath · Σ ±g_i · bp(c_i, bw_i · breath_width)[n]                      (its own bank at the same centres)
//! cons    = consonant · (g_c1 · bp(cons1)[n] + g_c2 · bp(cons2)[n])                 (two bands beside the tract)
//! out     = (1 − mix)·x + mix·(vowel + breath + cons)
//! ```
//!
//! Widths are in Hz and scale with `shift`; the consonant bands are absolute and their −3 dB edges are exactly
//! `width` octaves apart at every sample rate (both edges pre-warped). At its defaults it is an 'a' through Klatt's
//! cascade with Klatt's median formant widths and no noise: a gentle useful setting (rule 3).

use enth_params::{ParamSpec, Scale, Unit, params};

use super::SMOOTH;

/// A breath or consonant level at or below this turns its band off (its weight is exactly 0).
pub const TRACT_LEVEL_OFF_DB: f32 = -60.0;

params! {
    /// Parameters of the `tract` module, in spec order.
    pub enum TractParam in TRACT_PARAMS {
        F1 = ParamSpec::float("f1", "Formant 1", Unit::Hz, 100.0, 1_000.0, Scale::Log, 850.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("The first formant: how open the vowel is, from 'ee' and 'oo' (about 250 Hz) to 'ah' (about 850 Hz). The breath's first band follows it.")
            .moves("spectrum.centroid_hz"),
        F2 = ParamSpec::float("f2", "Formant 2", Unit::Hz, 400.0, 4_000.0, Scale::Log, 1_610.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("The second formant: how far forward the vowel is, from 'oo' (about 600 Hz) through 'ah' (1.6 kHz) to 'ee' (2.4 kHz).")
            .moves("spectrum.centroid_hz"),
        F3 = ParamSpec::float("f3", "Formant 3", Unit::Hz, 1_000.0, 4_000.0, Scale::Log, 2_700.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The third formant: the vowel's edge, about 3 kHz in 'ee' and 'y', 2.2 kHz in 'oo', 1.4 kHz in an 'r'.")
            .moves("spectrum.centroid_hz"),
        F4 = ParamSpec::float("f4", "Formant 4", Unit::Hz, 2_000.0, 5_000.0, Scale::Log, 3_300.0)
            .modulatable()
            .smoothing(SMOOTH)
            .advanced("The fourth formant: presence above the vowel, about 3.3 kHz; a fifth stays fixed above it.")
            .moves("spectrum.centroid_hz"),
        Bw1 = ParamSpec::float("bw1", "Width 1", Unit::Hz, 20.0, 1_000.0, Scale::Log, 70.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How wide the first formant is, in Hz: narrow is a ringing, focused vowel, wide a soft, damped one (speech: about 50-100 Hz)."),
        Bw2 = ParamSpec::float("bw2", "Width 2", Unit::Hz, 20.0, 1_000.0, Scale::Log, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How wide the second formant is, in Hz (speech: about 60-150 Hz)."),
        Bw3 = ParamSpec::float("bw3", "Width 3", Unit::Hz, 20.0, 1_000.0, Scale::Log, 140.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How wide the third formant is, in Hz (speech: about 100-200 Hz)."),
        Bw4 = ParamSpec::float("bw4", "Width 4", Unit::Hz, 20.0, 1_000.0, Scale::Log, 250.0)
            .modulatable()
            .smoothing(SMOOTH)
            .advanced("How wide the fourth formant is, in Hz (speech: about 250 Hz)."),
        Shift = ParamSpec::float("shift", "Shift", Unit::Semitones, -24.0, 24.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("Moves every formant and its width up or down together, keeping the vowel: a smaller, brighter voice or a bigger, darker one. The breath follows; the consonant bands stay where they are."),
        Voice = ParamSpec::float("voice", "Voice", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("How much of the pitched sound passes through the vowel: 0 % leaves only the breath and the consonant (a whisper)."),
        Breath = ParamSpec::float("breath", "Breath", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Breath noise through formants of its own at the vowel's frequencies: the 'h' before a word, or air in the tone; route an envelope or MSEG here.")
            .moves("noise_ratio"),
        BreathWidth = ParamSpec::float("breath_width", "Breath width", Unit::None, 1.0, 8.0, Scale::Log, 2.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How much wider the breath's formants are than the vowel's: 1 is the vowel's own widths, higher a more diffuse, airier breath."),
        BreathLevel1 = ParamSpec::float("breath_level1", "Breath 1 level", Unit::Db, -60.0, 12.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The breath's level at the first formant: lower it for a breath without the low 'throat'; -60 dB turns it off."),
        BreathLevel2 = ParamSpec::float("breath_level2", "Breath 2 level", Unit::Db, -60.0, 12.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The breath's level at the second formant; -60 dB turns it off."),
        BreathLevel3 = ParamSpec::float("breath_level3", "Breath 3 level", Unit::Db, -60.0, 12.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The breath's level at the third formant; -60 dB turns it off."),
        BreathLevel4 = ParamSpec::float("breath_level4", "Breath 4 level", Unit::Db, -60.0, 12.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The breath's level at the fourth formant: raise it for an airy top; -60 dB turns it off."),
        Consonant = ParamSpec::float("consonant", "Consonant", Unit::Percent, 0.0, 100.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .basic("Hiss beside the vowel through two bands of its own, never through the formants: 'th', 'f', 's', 'sh'; route an envelope or MSEG here.")
            .moves("noise_ratio"),
        Cons1Freq = ParamSpec::float("cons1_freq", "Cons 1 freq", Unit::Hz, 1_000.0, 16_000.0, Scale::Log, 6_000.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The centre of the consonant's first band: about 6 kHz and wide for 'th' and 'f', 7 kHz and narrow for 's'."),
        Cons1Width = ParamSpec::float("cons1_width", "Cons 1 width", Unit::Octaves, 0.5, 6.0, Scale::Linear, 4.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How wide the first band is between its -3 dB edges: 4 octaves or more is a flat, soft hiss, 1 octave a focused one."),
        Cons1Level = ParamSpec::float("cons1_level", "Cons 1 level", Unit::Db, -60.0, 12.0, Scale::Linear, 0.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The first band's level; -60 dB turns it off."),
        Cons2Freq = ParamSpec::float("cons2_freq", "Cons 2 freq", Unit::Hz, 1_000.0, 16_000.0, Scale::Log, 3_000.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The centre of the consonant's second band: about 2.5-3 kHz with the first band higher for 'sh'."),
        Cons2Width = ParamSpec::float("cons2_width", "Cons 2 width", Unit::Octaves, 0.5, 6.0, Scale::Linear, 1.5)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How wide the second band is between its -3 dB edges."),
        Cons2Level = ParamSpec::float("cons2_level", "Cons 2 level", Unit::Db, -60.0, 12.0, Scale::Linear, -60.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("The second band's level: off (-60 dB) by default, so the consonant starts as one band."),
        Mix = ParamSpec::float("mix", "Mix", Unit::Percent, 0.0, 100.0, Scale::Linear, 100.0)
            .modulatable()
            .smoothing(SMOOTH)
            .intermediate("How much of the effect is heard: at 0 % the input passes unchanged; lower values keep some of the unfiltered body."),
    }
}
