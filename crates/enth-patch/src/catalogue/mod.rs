//! The module catalogue: every P1a module kind with its `ParamSpec`s, plus the built-in `voice` and `master`
//! pseudo-modules, macros and route depth.
//!
//! One file per kind (`osc.rs`, `svf.rs`, …) holds that kind's parameter table, its index enum and the Rust enums
//! of its enum parameters, all declared with [`enth_params::params!`] / [`enth_params::enum_items!`] and checked at
//! compile time. A DSP lane that must change a range edits only its own kind's file (and the catalogue snapshot,
//! plus a migration if a persisted meaning changes; see below).
//!
//! **The catalogue is a persisted contract.** Patches store plain values, densely, in spec order, and route depths
//! are percentages of a destination's normalised range. So renaming a key, changing a unit, range or scale,
//! reordering a table, or changing a default needs a schema migration (design.md §2); adding a parameter needs a
//! default that reproduces the old sound. The insta snapshot `tests/snapshots/catalogue__catalogue.snap` makes every
//! such change visible in review. Module kinds and their indices are stable too: append new kinds at the end.
//!
//! | Kind | Section | Id prefix | Rate | Parameters, in spec order |
//! | --- | --- | --- | --- | --- |
//! | `osc` | `generators` | `osc` | voice | `wave`, `semi`, `fine`, `level`, `pw`, `sync`, `table`, `position`, `phase_mode`, `phase`, `seed` |
//! | `noise` | `generators` | `noise` | voice | `color`, `level` |
//! | `svf` | `voice_fx` | `filter` | voice | `mode`, `cutoff`, `resonance`, `keytrack`, `drive` |
//! | `adsr` | `modulators` | `env` | voice | `attack`, `decay`, `sustain`, `release`, `velocity` |
//! | `lfo` | `modulators` | `lfo` | voice or global (`scope`) | `shape`, `rate`, `polarity`, `scope`, `phase_mode`, `phase`, `seed`, `sync`, `beats`, `one_shot` |
//! | `reverb` | `fx` | `reverb` | global | `dry`, `wet`, `room`, `decay`, `early`, `detune`, `low_cut`, `high_cut`, `low_damp`, `high_damp` |
//! | `comp` | `fx` | `comp` | global | `threshold`, `ratio`, `attack`, `release`, `knee`, `makeup`, `mix` |
//! | `voice` (built-in) | — | — | voice | `mode`, `polyphony`, `glide`, `glide_mode`, `pan`; plus `amp_env`, a module id |
//! | `master` (built-in) | — | — | global | `level` |
//!
//! # The S2a kinds
//!
//! S2a (docs/phase-s2.md) appended its kinds at once (lane S0d, freeze F0m), so the order lanes merged in never set
//! a persisted discriminant ([`ModuleKind::S2A`]). Each was **hidden** ([`ModuleSpec::hidden`]) while its lane built
//! it; lane INT-S2a cleared every flag with engine 0.4.0 (2026-11-29), so the Add menu, `enth modules`,
//! `lesson-coverage` and suggestions list all eighteen kinds ([`ModuleKind::listed`]). The flag stays for the next
//! phase's kinds: a hidden kind is accepted by key in patches, the engine and the CLI, and listed nowhere. Generator
//! v1 never adds a module, so it still draws only from its pinned catalogue. The order follows the plan's (D1), with
//! the cut list's kinds last (`delay`, `ladder`). **Their
//! parameter tables are lane CAT's (freeze F1m)**: after F1m a key, unit, range, scale, default, section or flag changes
//! only through the coordinator, and a module lane implements its table as written (each kind's file states the signal
//! path its meanings assume). The decisions behind them are in `docs/dsp/catalogue.md`, "S2a decisions".
//!
//! | Discriminant | Kind | Section | Id prefix | Rate | Lane | Parameters, in spec order |
//! | --- | --- | --- | --- | --- | --- | --- |
//! | 7 | `dist` | `voice_fx` | `dist` | voice | DST | `mode`, `drive`, `bias`, `bits`, `rate`, `tone`, `keep_lows`, `oversample`, `mix` |
//! | 8 | `wt` | `generators` | `wt` | voice | WT, UNI | `table`, `position`, `warp`, `warp_amount`, `semi`, `fine`, `level`, `pm`, `pm_index`, `am`, `feedback`, `unison`, `detune`, `blend`, `spread`, `phase_mode`, `phase`, `seed` |
//! | 9 | `ott` | `fx` | `ott` | global | OTT | `depth`, `time`, `upward`, `downward`, `input`, `output`, `low_split`, `high_split`, `low_gain`, `mid_gain`, `high_gain`, `mix` |
//! | 10 | `comb` | `voice_fx` | `comb` | voice | FLT | `semi`, `keytrack`, `feedback`, `damping`, `mix` |
//! | 11 | `formant` | `voice_fx` | `formant` | voice | FLT | `f1`, `f2`, `shift`, `resonance`, `mix` |
//! | 12 | `mseg` | `modulators` | `mseg` | voice (global with `scope`, once MSEG wires it) | MSEG | `mode`, `sync`, `length`, `beats`, `polarity`, `scope`, `phase`, `velocity`, `points`, `loop_start`, `loop_end`, then `time1`, `level1`, `curve1` … `time16`, `level16`, `curve16` |
//! | 13 | `chorus` | `fx` | `chorus` | global | MOD | `mode`, `rate`, `sync`, `beats`, `depth`, `delay`, `feedback`, `width`, `mix` |
//! | 14 | `phaser` | `fx` | `phaser` | global | MOD | `stages`, `rate`, `sync`, `beats`, `depth`, `center`, `feedback`, `width`, `mix` |
//! | 15 | `eq` | `fx` | `eq` | global | EQ | `low_cut`, `low_freq`, `low_gain`, `bell1_freq`, `bell1_gain`, `bell1_q`, `bell2_freq`, `bell2_gain`, `bell2_q`, `high_freq`, `high_gain`, `high_cut`, `mix` |
//! | 16 | `delay` | `fx` | `delay` | global | DLY | `sync`, `time`, `beats`, `feedback`, `ping_pong`, `low_cut`, `high_cut`, `mix` |
//! | 17 | `ladder` | `voice_fx` | `ladder` | voice | FLT | `mode`, `cutoff`, `resonance`, `keytrack`, `drive`, `mix` |
//!
//! # Kinds after S2a (hidden)
//!
//! Appended one at a time, each **hidden** until a listing lane gives it a lesson, an answer-code row and a guide page.
//! A discriminant is taken when the lane merges: the next free one, after any kind that merged first.
//!
//! | Discriminant | Kind | Section | Id prefix | Rate | Lane | Parameters, in spec order |
//! | --- | --- | --- | --- | --- | --- | --- |
//! | 18 | `vocal` (hidden) | `voice_fx` | `vocal` | voice | VOX | `f1`, `f2`, `f3`, `shift`, `resonance`, `bandwidth`, `level1`, `level2`, `level3`, `breath`, `consonant`, `consonant_freq`, `consonant_width`, `mix` |
//! | 19 | `width` (hidden) | `fx` | `width` | global | WID | `crossover`, `low_width`, `high_width`, `stereoize` |
//! | 20 | `reverb_send` (hidden) | `fx` | `reverb_send` | global | WID | the `reverb`'s ten, then `pre_delay`, `pre_sync`, `pre_beats`, `duck`, `duck_threshold`, `duck_attack`, `duck_release` |
//! | 21 | `delay_send` (hidden) | `fx` | `delay_send` | global | WID | the `delay`'s first seven, then `pre_delay`, `pre_sync`, `pre_beats`, `duck`, `duck_threshold`, `duck_attack`, `duck_release`, `duck_feedback`, `mix` |
//! | 22 | `spectrum` (hidden) | `generators` | `spectrum` | voice | SPC | `morph`, `semi`, `fine`, `level`, `tilt`, `odd_even`, `formant`, `formant_gain`, `phases`, `phase_mode`, `phase`, `seed`, then `a1` … `a24`, `b1` … `b24` |
//! | 23 | `safety` (hidden) | `fx` | `safety` | global | SAF | `ceiling`, `knee`, `hold`, `release` |
//! | 24 | `glottis` (hidden) | `generators` | `glottis` | voice | GLO | `rd`, `semi`, `fine`, `level`, `tilt`, `breath`, `breath_pulse`, `flutter`, `jitter`, `shimmer`, `phase_mode`, `phase`, `seed` |
//! | 25 | `partials` (hidden) | `generators` | `partials` | voice | SNP | `semi`, `fine`, `level`, `stretch`, `decay_tilt`, `detune`, `phase_mode`, `phase`, `seed`, then `r1` … `r16`, `l1` … `l16`, `d1` … `d16` |
//! | 26 | `modal` (hidden) | `voice_fx` | `modal` | voice | RES | `semi`, `keytrack`, `strike`, `structure`, `brightness`, `damping`, `position`, `mix`, `gain`, then `r1` … `r16`, `l1` … `l16`, `d1` … `d16` (`partials`' layout from `r1` on) |
//! | 27 | `pad` (hidden) | `generators` | `pad` | voice | PAD | `morph`, `semi`, `fine`, `level`, `tilt`, `odd_even`, `formant`, `formant_gain`, `width`, `phase_mode`, `start`, `seed`, then `a1` … `a24`, `b1` … `b24` (`spectrum`'s, at its indices), then `width_scale`, `spread` |
//! | 28 | `string` (hidden) | `voice_fx` | `string` | voice | STR | `semi`, `keytrack`, `strike`, `decay`, `damping`, `stiffness`, `position`, `mix`, `gain`, `excite` |
//! | 29 | `attack` (hidden, plays an asset) | `generators` | `attack` | voice | TEX | `level`, `start`, `track`, `root`, `semi`, `fine`, `length`, `fade`, `velocity` |
//! | 30 | `grain` (hidden, plays an asset) | `generators` | `grain` | voice | TEX | `level`, `position`, `position_spread`, `length`, `density`, `track`, `root`, `semi`, `fine`, `pitch_spread`, `shape`, `stereo_spread`, `seed` |
//! | 31 | `lag` (hidden) | `modulators` | `lag` | voice or global (`scope`) | LAG | `input`, `rise`, `fall`, `shape`, `start`, `polarity`, `scope` |
//! | 32 | `tract` (hidden) | `voice_fx` | `tract` | voice | V3F | `f1`, `f2`, `f3`, `f4`, `bw1`, `bw2`, `bw3`, `bw4`, `shift`, `voice`, `breath`, `breath_width`, `breath_level1` … `breath_level4`, `consonant`, `cons1_freq`, `cons1_width`, `cons1_level`, `cons2_freq`, `cons2_width`, `cons2_level`, `mix` |
//! | 33 | `harmonics` (hidden) | `generators` | `harmonics` | voice | MRF | `morph`, `semi`, `fine`, `level`, `phase_mode`, `phase`, `seed`, then `a1` … `a12`, `b1` … `b12`, `t1` … `t12`, `d1` … `d12` |
//!
//! Lane WID's kinds stay hidden until a listener has heard them (`docs/dsp/width.md`, `docs/dsp/send.md`); the
//! sends start with their effect's own parameter table, spec for spec.
//!
//! `safety` has no `mix` (rule 4's second documented exception, beside `delay`'s own): a dry share would pass what the
//! stage exists to stop. The engine runs it after `master.level`, wherever it sits in `fx` (`safety.rs`).
//!
//! # Rules for new kinds and parameters (S2 rules 1–4; lane CAT, F1m)
//!
//! 1. **Never add an item to a pinned enum.** Generator v1 (`random/catalogue-v1.txt`) and R3b's layout 1 pin the
//!    items of `osc.wave`, `lfo.shape`, `svf.mode`, `noise.color` and `voice.mode`; one more item moves the v1 golden
//!    and the layout hash. A new response is a new kind (a ladder filter is `ladder`, not `svf.mode = ladder`; an MSEG
//!    is `mseg`, not an LFO shape). Nothing may change a field layout 1 reads (a range, scale, unit, item list or
//!    template-0 value of one of its 102 entries).
//! 2. **Prefer a new kind to a parameter on an existing kind.** A parameter on an existing kind rehashes every patch
//!    of that kind (render caches, `enth sound`'s `patch_hash`), so it goes in once, at a freeze, with a default that
//!    renders the old sound bit for bit (S2a: `lfo`'s `sync`, `beats` and `one_shot`, lane TMP). Envelope times above
//!    10 s are an `mseg`, not a new `adsr` parameter.
//! 3. **Neutral defaults, and a bounded level.** A freshly added module is harmless: a generator plays a plain tone, a
//!    modulator does nothing until it is routed, and an effect is either near-transparent or a gentle useful setting
//!    (each kind's file says which).
//!    - **A feedback path is normalised so its peak gain stays at or below 0 dB at every `feedback`**, for example by
//!      scaling the loop's input by `1 − |feedback|` (`comb`, `phaser` and `chorus` do): a bare `x + feedback · loop`
//!      peaks at `1 / (1 − |feedback|)`, +6 dB at 50 % and +40 dB at 99 %.
//!    - **Where 100 % sums the dry signal with the wet path, the sum is level-matched**, for example `(x + wet) / 2`
//!      (`phaser`, `chorus`), so a freshly added effect at its defaults is never louder than its input and at most
//!      about 5 dB quieter on a full-scale saw (lane MOD measured chorus −3.2, ensemble −4.8, phaser −4.7 dB; the
//!      coordinator relaxed "about 3 dB" to this on 2026-10-27).
//!    - **`delay` is the one documented exception**: its repeats are separate events in time that fall away with
//!      `feedback`, its dry signal passes unchanged and a soft clip bounds 100 % (the table's own text); it is not a
//!      resonance, so nothing is normalised.
//!    - **A range end that means "out of the way" keeps its stage in the signal path** (`eq.low_cut` at 10 Hz,
//!      `eq.high_cut` at 20 kHz): a modulated parameter must never switch a filter in and out at the end of its range,
//!      which would click. Only a parameter no source can modulate may skip its stage at a range end
//!      (`dist.keep_lows` at 20 Hz).
//! 4. **Every effect has `mix`** (0–100 %, default 100 %, the table's last parameter): at 0 % it returns its input bit
//!    for bit. An effect whose sound contains the dry signal (`comb`, `chorus`, `phaser`, `delay`) defines its 100 %
//!    with the dry signal in it, so the default is the full effect and never a dry-less wet signal. Two instances of a
//!    kind keep separate state, so chains repeat a kind ("resampling" as serial chains with `mix` blends).
//! 5. **A kind lives in one section.** A per-voice and a global version are two kinds, or one kind with a structural
//!    `scope` parameter that sets its rate within the section (`lfo`, `mseg`).
//! 6. **Effects in `fx` are global:** only global sources (a global `lfo` or `mseg`, macros, the mod wheel) modulate
//!    them, so a rhythm-critical effect belongs in `voice_fx`.
//! 7. **New enums are persisted, though not pinned:** order their items deliberately (as they read on the card, or by
//!    size), append only after the freeze, and keep room for one more item in the answer code's `item` field. Synced
//!    lengths use the shared [`BEATS`] (sorted by length), never a list of their own. **A modulatable enum is frozen
//!    once released, not append-only** (`lfo.beats` is the only one): `from_norm` spreads its range over `COUNT − 1`
//!    steps, so one more item anywhere would move the step every stored route and automation lane lands on. Its items
//!    are ordered so that neighbouring items are neighbours in effect.
//! 8. **Counts:** at most 63 parameters per kind (the answer code's parameter field, D3), and a `result-params-v1`
//!    row per kind in `enth-challenge`'s `answer.rs`, whose compile-time asserts fail the build past either.
//! 9. **Real units:** values are plain numbers in Hz, ms, dB, cents, semitones, percent or degrees; a parameter is
//!    named for what it does, not its unit (`cutoff`, never `cutoff_hz`).
//!
//! # Checked at compile time
//!
//! Each table is declared with `params!`, which evaluates [`enth_params::check_table`] in a `const` item. So this
//! table, written the way the kind files are, compiles:
//!
//! ```
//! use enth_params::{ParamSpec, Scale, Unit, params};
//! params! {
//!     pub enum MyFilterParam in MY_FILTER_PARAMS {
//!         Cutoff = ParamSpec::float("cutoff", "Cutoff", Unit::Hz, 20.0, 20_000.0, Scale::Log, 2_000.0)
//!             .modulatable()
//!             .basic("The corner frequency."),
//!     }
//! }
//! assert_eq!(MyFilterParam::Cutoff.spec().default, 2_000.0);
//! ```
//!
//! and the same table with a default below its range does not (`error[E0080]: evaluation panicked:
//! MY_FILTER_PARAMS.cutoff: default out of range`):
//!
//! ```compile_fail,E0080
//! use enth_params::{ParamSpec, Scale, Unit, params};
//! params! {
//!     pub enum MyFilterParam in MY_FILTER_PARAMS {
//!         Cutoff = ParamSpec::float("cutoff", "Cutoff", Unit::Hz, 20.0, 20_000.0, Scale::Log, 10.0)
//!             .modulatable()
//!             .basic("The corner frequency."),
//!     }
//! }
//! ```
//!
//! The module table itself ([`CATALOGUE`]) is checked the same way: one spec per kind in discriminant order,
//! valid and unique keys and id prefixes, no reserved prefix.

use core::fmt;

use enth_params::{LearnMeta, ParamSpec, Smoothing, Tier, enum_items, is_valid_key};

use crate::model::Section;

mod adsr;
mod builtin;
mod chorus;
mod comb;
mod comp;
mod delay;
mod dist;
mod eq;
mod formant;
mod ladder;
mod lfo;
mod mseg;
mod noise;
mod osc;
mod ott;
mod phaser;
mod reverb;
mod safety;
mod spectrum;
mod svf;
mod vocal;
mod wt;
// Lane WID (2026-12-14): hidden kinds 19-21.
mod delay_send;
// Lane GLO (2026-12-15): hidden kind 23.
mod glottis;
mod reverb_send;
mod width;
// Lane SNP (2026-12-15): the hidden partial bank.
mod partials;
// Lane RES (2026-12-15): the hidden bank of ringing modes.
mod modal;
// Lane PAD (2026-12-15): the hidden PADsynth generator.
mod pad;
// Lane STR (2026-12-15): the hidden plucked string.
mod string;
// Lane TEX (2026-12-15): the hidden attack layer, the first kind that plays an asset, and the grain cloud.
mod attack;
mod grain;
// Lane LAG (2026-12-15): the hidden slew modulator.
mod lag;
// Lane V3F (2026-12-20): the hidden vocal tract (vowel, breath and consonant each through a filter of its own).
mod tract;
// Lane MRF (2026-12-20): the hidden morph between two harmonic spectra with per-harmonic detune and decay.
mod harmonics;

pub use adsr::{ADSR_PARAMS, AdsrParam};
pub use builtin::{
    BEND_RANGE, Builtin, GLIDE_MODES, GlideMode, MACRO_VALUE, MASTER_PARAMS, MasterParam,
    VOICE_MODES, VOICE_PARAMS, VoiceMode, VoiceParam,
};
pub use chorus::{CHORUS_MODES, CHORUS_PARAMS, ChorusMode, ChorusParam};
pub use comb::{COMB_PARAMS, CombParam};
pub use comp::{COMP_PARAMS, CompParam};
pub use delay::{DELAY_BEATS, DELAY_PARAMS, DelayParam};
pub use dist::{DIST_MODES, DIST_PARAMS, DistMode, DistParam, OVERSAMPLES, Oversample};
pub use eq::{EQ_PARAMS, EqParam};
pub use formant::{FORMANT_PARAMS, FormantParam};
pub use ladder::{LADDER_MODES, LADDER_PARAMS, LadderMode, LadderParam};
pub use lfo::{
    LFO_PARAMS, LFO_SCOPES, LFO_SHAPES, LfoParam, LfoScope, LfoShape, POLARITIES, Polarity,
};
pub use mseg::{
    MSEG_MODES, MSEG_PARAMS, MSEG_POINT_BASE, MSEG_POINTS, MSEG_SCOPES, MsegMode, MsegParam,
    MsegScope,
};
pub use noise::{NOISE_COLORS, NOISE_PARAMS, NoiseColor, NoiseParam};
pub use osc::{OSC_PARAMS, OscParam, WAVES, WAVETABLES, Wave, Wavetable};
pub use ott::{OTT_PARAMS, OttParam};
pub use pad::{PAD_PARAMS, PadParam};
pub use partials::{
    PARTIALS, PARTIALS_BASE, PARTIALS_HOLD_MS, PARTIALS_OFF_DB, PARTIALS_PARAMS,
    PARTIALS_RATIO_RANGE, PartialField, PartialsParam, partial_param,
};
pub use phaser::{PHASER_PARAMS, PhaserParam};
pub use reverb::{REVERB_PARAMS, ReverbParam};
pub use safety::{SAFETY_PARAMS, SafetyParam};
pub use spectrum::{
    SPECTRUM_HARMONICS, SPECTRUM_LEVEL_BASE, SPECTRUM_OFF_DB, SPECTRUM_PARAMS, SPECTRUM_PHASES,
    SpectrumParam, SpectrumPhases, level_param as spectrum_level_param,
};
pub use svf::{FILTER_MODES, FilterMode, SVF_PARAMS, SvfParam};
pub use vocal::{
    VOCAL_BANDWIDTHS, VOCAL_PARAMS, VOCAL_STRUCTURES, VocalBandwidth, VocalParam, VocalStructure,
};
pub use wt::{WARPS, WT_PARAMS, WT_TABLES, Warp, WtParam, WtTable};
// Lane WID (2026-12-14).
pub use delay_send::{DELAY_SEND_PARAMS, DelaySendParam};
pub use reverb_send::{PRE_BEATS, REVERB_SEND_PARAMS, ReverbSendParam};
pub use width::{WIDTH_PARAMS, WidthParam};
// Lane GLO (2026-12-15).
pub use glottis::{GLOTTIS_PARAMS, GlottisParam};
// Lane RES (2026-12-15).
pub use modal::{
    GAIN_DEFAULT as MODAL_GAIN_DEFAULT, MODAL_BASE, MODAL_MODES, MODAL_OPEN_MS, MODAL_PARAMS,
    ModalParam,
};
// Lane STR (2026-12-15).
pub use string::{
    GAIN_DEFAULT as STRING_GAIN_DEFAULT, STRING_EXCITE_OPEN_HZ, STRING_OPEN_MS, STRING_PARAMS,
    StringParam,
};
// Lane TEX (2026-12-15).
pub use attack::{ATTACK_PARAMS, ATTACK_WHOLE_MS, AttackParam};
pub use grain::{GRAIN_PARAMS, GrainParam, MAX_GRAINS};
// Lane LAG (2026-12-15).
pub use lag::{
    LAG_LN_1000, LAG_PARAMS, LAG_SCOPES, LAG_SHAPES, LAG_STARTS, LagParam, LagScope, LagShape,
    LagStart,
};
// Lane V3F (2026-12-20).
pub use tract::{TRACT_LEVEL_OFF_DB, TRACT_PARAMS, TractParam};
// Lane MRF (2026-12-20).
pub use harmonics::{
    HARMONICS, HARMONICS_BASE, HARMONICS_DETUNE_CENTS, HARMONICS_HOLD_MS, HARMONICS_OFF_DB,
    HARMONICS_PARAMS, HarmonicField, HarmonicsParam, harmonic_param,
};

/// Smoothing for gains, mixes and other continuous controls on the audio path.
pub(crate) const SMOOTH: Smoothing = Smoothing::Linear { ms: 10.0 };

enum_items! {
    /// Where a module's start phase (and, for `seeded`, all its randomness) comes from at each note-on. Shared by
    /// `osc` and `lfo`. At 0 ct a phase *difference* between two oscillators is a timbre, so it must be explicit
    /// (design.md §2); the descriptors' noise estimate re-renders with another render seed, which moves `free`
    /// phases and nothing else.
    pub enum PhaseMode in PHASE_MODES {
        /// A start phase drawn per note from (render seed, module id, note index): like a free-running analog
        /// oscillator. A different render seed moves it.
        Free = ("free", "Free", "Each note starts at a random phase that changes with the render seed, like a free-running analog oscillator."),
        /// Every note starts at `phase`.
        Reset = ("reset", "Reset", "Every note starts at the phase knob, so attacks are identical and phase relationships are fixed."),
        /// A start phase drawn per note from the module's own `seed` parameter, so it is part of the patch and does
        /// not change with the render seed.
        Seeded = ("seeded", "Seeded", "Each note starts at a random phase drawn from this module's seed, so the patch itself fixes it."),
    }
}

enum_items! {
    /// A tempo-synced length as a note division (T triplet, D dotted), **sorted by length**, so a rising modulation
    /// always lengthens it. A bar is four beats (a quarter note is one beat), whatever the host's time signature.
    /// Shared by every synced parameter (S2a: `lfo.beats` from lane TMP, `mseg` and `delay` from lane CAT), so friends
    /// see one list. Not a pinned enum, but persisted, and `lfo.beats` is modulatable and automatable: **frozen at F1m**
    /// (`from_norm` spreads the range over `COUNT − 1` steps, so a new item, even an appended one, would move the
    /// step every stored route and automation lane lands on; the sorted-by-length test also forbids appending
    /// anything shorter than 16 bars).
    /// [`Beats::length`] gives each item as an exact rational number of beats.
    pub enum Beats in BEATS {
        /// 1/16 of a beat.
        SixtyFourth = ("sixty_fourth", "1/64", "A sixty-fourth note: a sixteenth of a beat, at the edge of audio rate."),
        /// 1/12 of a beat.
        ThirtySecondTriplet = ("thirty_second_triplet", "1/32T", "A thirty-second-note triplet: a twelfth of a beat."),
        /// 1/8 of a beat.
        ThirtySecond = ("thirty_second", "1/32", "A thirty-second note: an eighth of a beat."),
        /// 1/6 of a beat.
        SixteenthTriplet = ("sixteenth_triplet", "1/16T", "A sixteenth-note triplet: a sixth of a beat."),
        /// 3/16 of a beat.
        ThirtySecondDotted = ("thirty_second_dotted", "1/32D", "A dotted thirty-second note: three sixteenths of a beat."),
        /// 1/4 of a beat.
        Sixteenth = ("sixteenth", "1/16", "A sixteenth note: a quarter of a beat."),
        /// 1/3 of a beat.
        EighthTriplet = ("eighth_triplet", "1/8T", "An eighth-note triplet: a third of a beat."),
        /// 3/8 of a beat.
        SixteenthDotted = ("sixteenth_dotted", "1/16D", "A dotted sixteenth note: three eighths of a beat."),
        /// 1/2 of a beat.
        Eighth = ("eighth", "1/8", "An eighth note: half a beat."),
        /// 2/3 of a beat.
        QuarterTriplet = ("quarter_triplet", "1/4T", "A quarter-note triplet: two thirds of a beat."),
        /// 3/4 of a beat.
        EighthDotted = ("eighth_dotted", "1/8D", "A dotted eighth note: three quarters of a beat, a syncopated bounce."),
        /// 1 beat.
        Quarter = ("quarter", "1/4", "A quarter note: one beat."),
        /// 4/3 of a beat.
        HalfTriplet = ("half_triplet", "1/2T", "A half-note triplet: four thirds of a beat."),
        /// 3/2 of a beat.
        QuarterDotted = ("quarter_dotted", "1/4D", "A dotted quarter note: a beat and a half."),
        /// 2 beats.
        Half = ("half", "1/2", "A half note: two beats."),
        /// 8/3 of a beat.
        BarTriplet = ("bar_triplet", "1 bar T", "A whole-note triplet: two thirds of a bar."),
        /// 3 beats.
        HalfDotted = ("half_dotted", "1/2D", "A dotted half note: three beats."),
        /// 4 beats.
        Bar = ("bar", "1 bar", "A whole note: one bar of four beats."),
        /// 16/3 of a beat.
        TwoBarsTriplet = ("two_bars_triplet", "2 bars T", "A two-bar triplet: four thirds of a bar."),
        /// 6 beats.
        BarDotted = ("bar_dotted", "1 bar D", "A dotted whole note: a bar and a half."),
        /// 8 beats.
        TwoBars = ("two_bars", "2 bars", "Two bars: a slow swell."),
        /// 12 beats.
        TwoBarsDotted = ("two_bars_dotted", "2 bars D", "Three bars."),
        /// 16 beats.
        FourBars = ("four_bars", "4 bars", "Four bars: a whole phrase."),
        /// 32 beats.
        EightBars = ("eight_bars", "8 bars", "Eight bars: a riser or a long build."),
        /// 64 beats.
        SixteenBars = ("sixteen_bars", "16 bars", "Sixteen bars: the longest build."),
    }
}

impl Beats {
    /// The length as a rational number of beats, `(numerator, denominator)` in lowest terms: `(1, 1)` is a quarter
    /// note, `(3, 4)` a dotted eighth, `(2, 3)` a quarter-note triplet. Strictly increasing in the item order.
    #[must_use]
    pub const fn length(self) -> (u32, u32) {
        match self {
            Beats::SixtyFourth => (1, 16),
            Beats::ThirtySecondTriplet => (1, 12),
            Beats::ThirtySecond => (1, 8),
            Beats::SixteenthTriplet => (1, 6),
            Beats::ThirtySecondDotted => (3, 16),
            Beats::Sixteenth => (1, 4),
            Beats::EighthTriplet => (1, 3),
            Beats::SixteenthDotted => (3, 8),
            Beats::Eighth => (1, 2),
            Beats::QuarterTriplet => (2, 3),
            Beats::EighthDotted => (3, 4),
            Beats::Quarter => (1, 1),
            Beats::HalfTriplet => (4, 3),
            Beats::QuarterDotted => (3, 2),
            Beats::Half => (2, 1),
            Beats::BarTriplet => (8, 3),
            Beats::HalfDotted => (3, 1),
            Beats::Bar => (4, 1),
            Beats::TwoBarsTriplet => (16, 3),
            Beats::BarDotted => (6, 1),
            Beats::TwoBars => (8, 1),
            Beats::TwoBarsDotted => (12, 1),
            Beats::FourBars => (16, 1),
            Beats::EightBars => (32, 1),
            Beats::SixteenBars => (64, 1),
        }
    }
}

/// Whether a module, source or destination runs once per voice or once for the whole engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rate {
    /// Per voice (generators, `voice_fx`, envelopes, voice LFOs, velocity, key, `voice.*`).
    Voice,
    /// Once for all voices (`fx`, global LFOs, macros, mod wheel, `master.*`).
    Global,
}

/// A module kind. The discriminant is stable (it is hashed by `canonical_hash`): append new kinds at the end.
///
/// The engine's `ModuleImpl::new` is an exhaustive `match` on this enum, so a kind without an implementation is a
/// compile error (architecture.md, rule 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum ModuleKind {
    /// Oscillator: classic waves (Plaits variable-shape core with polyBLEP), hard sync, and a wavetable mode.
    Osc = 0,
    /// White or pink noise.
    Noise = 1,
    /// State-variable filter (Cytomic/Simper TPT): low-pass, band-pass, high-pass, notch.
    Svf = 2,
    /// ADSR envelope (RC-style exponential segments with exact segment times).
    Adsr = 3,
    /// Low-frequency oscillator, per voice or global.
    Lfo = 4,
    /// Stereo FDN reverb (port of Signalsmith Basics), global.
    Reverb = 5,
    /// Stereo compressor with soft knee and make-up gain, global.
    Comp = 6,
    // S2a's kinds (lane S0d, F0m; `ModuleKind::S2A`), listed since INT-S2a cleared `ModuleSpec::hidden` (2026-11-29).
    /// Distortion per voice (S2a lane DST).
    Dist = 7,
    /// Wavetable oscillator with PM, AM and ring modulation from other generators (S2a lane WT).
    Wt = 8,
    /// Three-band upward and downward compressor, global (S2a lane OTT).
    Ott = 9,
    /// Keytracked comb filter per voice (S2a lane FLT).
    Comb = 10,
    /// Formant (vowel) filter per voice (S2a lane FLT).
    Formant = 11,
    /// Multi-segment envelope with a fixed point count (S2a lane MSEG).
    Mseg = 12,
    /// Stereo chorus with a flanger mode, global (S2a lane MOD).
    Chorus = 13,
    /// Stereo phaser, global (S2a lane MOD).
    Phaser = 14,
    /// Parametric equaliser on the biquad, global (S2a lane EQ).
    Eq = 15,
    /// Stereo delay, synced in beats or in ms, global (S2a lane DLY).
    Delay = 16,
    /// Four-pole ladder low-pass per voice (S2a lane FLT; first on the cut list).
    Ladder = 17,
    // Kinds after S2a, hidden until a listing lane lists them.
    /// Vowel filter with its own breath and consonant noise per voice (lane VOX, 2026-12-14; hidden).
    Vocal = 18,
    // Lane WID's kinds (2026-12-14), hidden (`ModuleSpec::hidden`) until a listener has heard them.
    /// Stereo width by frequency with the bass kept mono: mid/side, an LR4 split of the side only, global (lane WID).
    Width = 19,
    /// The reverb as a ducked, pre-delayed return, global (lane WID).
    ReverbSend = 20,
    /// The delay as a ducked, pre-delayed return, global (lane WID).
    DelaySend = 21,
    /// An oscillator that morphs between two editable harmonic spectra (lane SPC, 2026-12-14; hidden).
    Spectrum = 22,
    /// The master safety stage, global, **hidden** (lane SAF, 2026-12-14): a zero-latency limiter that keeps every
    /// output sample under its ceiling; the engine runs it after every other effect and after `master.level`.
    Safety = 23,
    /// A voiced source for the `vocal` filter: an LF glottal pulse from pressed to breathy, with pulsed breath and
    /// cycle irregularity (lane GLO, 2026-12-15; hidden).
    Glottis = 24,
    /// A bank of 16 sine partials, each with its own ratio, level and decay (lane SNP, 2026-12-15; hidden).
    Partials = 25,
    /// A bank of 16 ringing modes per voice that the voice's sound excites, each with its own ratio, level and decay
    /// (lane RES, 2026-12-15; hidden).
    Modal = 26,
    /// A `PADsynth` generator: two harmonic profiles spread into narrow bands with random phases and baked into long
    /// looping tables, one voice sounding like an ensemble (lane PAD, 2026-12-15; hidden).
    Pad = 27,
    /// A plucked or struck string per voice (an extended Karplus-Strong loop) that the voice's sound excites, with a
    /// decay time, damping, stiffness and a pick position (lane STR, 2026-12-15; hidden).
    String = 28,
    /// A short sound from the patch's assets played once at each note's start, at its own speed or the note's pitch:
    /// an attack layer over a synthesised sustain (lane TEX, 2026-12-15; hidden; plays an asset).
    Attack = 29,
    /// A cloud of short grains read from a sound of the patch's assets, with seeded position, pitch and pan spreads
    /// (lane TEX, 2026-12-15; hidden; plays an asset; stereo).
    Grain = 30,
    /// A slew (lag) modulator that follows its own `input` parameter with separate rise and fall times, per voice or
    /// global (lane LAG, 2026-12-15; hidden; ADR-0010).
    Lag = 31,
    /// A vocal tract per voice whose pitched vowel, breath and consonant each pass through a filter of their own:
    /// Klatt's cascade with four movable formants and a width per formant for the voice, a breath bank of its own at
    /// the same centres, and two consonant bands beside them (lane V3F, 2026-12-20; hidden).
    Tract = 32,
    /// A morph between two editable harmonic spectra played as 12 sine partials, each harmonic with its own detune
    /// and decay (lane MRF, 2026-12-20; hidden).
    Harmonics = 33,
}

/// The kinds that play an audio asset ([`ModuleKind::takes_asset`]; lane TEX).
pub const ASSET_KINDS: &[ModuleKind] = &[ModuleKind::Attack, ModuleKind::Grain];

/// The descriptor of a module kind: identity, where it lives, and its parameter table.
#[derive(Clone, Copy, Debug)]
pub struct ModuleSpec {
    /// The kind this spec describes (`CATALOGUE[k as usize].kind == k`).
    pub kind: ModuleKind,
    /// Stable key used in files and the CLI (`"svf"`). Renaming one is a migration.
    pub key: &'static str,
    /// Display name (`"Filter"`).
    pub name: &'static str,
    /// Prefix for new module ids: `add` without an id takes the lowest free `<prefix><n>` (`filter1`), and
    /// `canonical_hash` relabels ids with it.
    pub id_prefix: &'static str,
    /// The section modules of this kind live in (in P1a each kind has exactly one).
    pub section: Section,
    /// A time-based effect (its tail outlives its input): the plugin's global FX bypass may mute it. The bypass is
    /// monitor state outside the patch, so renders and scores never see it (ADR-0006).
    pub time_based: bool,
    /// Parameters, in spec order: the order of `ModuleInstance::values`.
    pub params: &'static [ParamSpec],
    /// Tier and one plain sentence for learners and agents (`enth modules`).
    pub learn: LearnMeta,
    /// A reserved kind: the Add menu, `enth modules`, the generator and `lesson-coverage` never list it
    /// ([`ModuleKind::listed`]), and user-facing suggestions leave it out. Patches, the engine and the CLI still
    /// accept it by key. S2a's eleven kinds were built behind it (lane S0d) and lane INT-S2a cleared it for all of
    /// them (2026-11-29; docs/phase-s2.md, rule 6); `vocal` (lane VOX, 2026-12-14) is the first kind after them to use it,
    /// lane WID's `width`, `reverb_send` and `delay_send` (2026-12-14) use it until a listener has heard them, and so
    /// does lane SPC's `spectrum` (the same day) and lane GLO's `glottis` (2026-12-15), and every kind after them
    /// (lane LAG's `lag`, 31, is the first hidden modulator; lane MRF's `harmonics`, 33, 2026-12-20).
    pub hidden: bool,
}

/// Every module kind, indexed by `ModuleKind as usize`.
pub static CATALOGUE: [ModuleSpec; ModuleKind::ALL.len()] = [
    ModuleSpec {
        kind: ModuleKind::Osc,
        key: "osc",
        name: "Oscillator",
        id_prefix: "osc",
        section: Section::Generators,
        time_based: false,
        params: &OSC_PARAMS,
        learn: LearnMeta {
            tier: Tier::Basic,
            desc: "A pitched tone: sine, triangle, saw, pulse with width, or a wavetable, with hard sync to the first oscillator.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Noise,
        key: "noise",
        name: "Noise",
        id_prefix: "noise",
        section: Section::Generators,
        time_based: false,
        params: &NOISE_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "Unpitched hiss, white or pink, for breath, attack transients and texture.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Svf,
        key: "svf",
        name: "Filter",
        id_prefix: "filter",
        section: Section::VoiceFx,
        time_based: false,
        params: &SVF_PARAMS,
        learn: LearnMeta {
            tier: Tier::Basic,
            desc: "A resonant multimode filter per voice: shapes brightness, usually swept by an envelope.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Adsr,
        key: "adsr",
        name: "Envelope",
        id_prefix: "env",
        section: Section::Modulators,
        time_based: false,
        params: &ADSR_PARAMS,
        learn: LearnMeta {
            tier: Tier::Basic,
            desc: "An attack-decay-sustain-release envelope per note, 0 to 1; one of them is the voice's amplitude envelope.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Lfo,
        key: "lfo",
        name: "LFO",
        id_prefix: "lfo",
        section: Section::Modulators,
        time_based: false,
        params: &LFO_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A slow repeating modulator for vibrato, tremolo, sweeps and wobbles, per voice or shared by all voices; its rate is free in Hz or locked to the tempo (sync, beats).",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Reverb,
        key: "reverb",
        name: "Reverb",
        id_prefix: "reverb",
        section: Section::Fx,
        time_based: true,
        params: &REVERB_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A stereo room or hall after the voices: adds space, width and a tail.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Comp,
        key: "comp",
        name: "Compressor",
        id_prefix: "comp",
        section: Section::Fx,
        time_based: false,
        params: &COMP_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "Evens out loudness after the voices: turns loud parts down above a threshold, then makes up the gain.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Dist,
        key: "dist",
        name: "Distortion",
        id_prefix: "dist",
        section: Section::VoiceFx,
        time_based: false,
        params: &DIST_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "Per-voice distortion: clipping, wavefolding, bitcrushing and downsampling, blended with the dry signal.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Wt,
        key: "wt",
        name: "Wavetable",
        id_prefix: "wt",
        section: Section::Generators,
        time_based: false,
        params: &WT_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A wavetable oscillator whose phase or amplitude another source can modulate: FM, PM, AM and ring modulation.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Ott,
        key: "ott",
        name: "OTT",
        id_prefix: "ott",
        section: Section::Fx,
        time_based: false,
        params: &OTT_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "Three-band upward and downward compression after the voices: the loud, dense, bright bass-music sound.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Comb,
        key: "comb",
        name: "Comb filter",
        id_prefix: "comb",
        section: Section::VoiceFx,
        time_based: false,
        params: &COMB_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A keytracked comb filter per voice: metallic, resonant tones and plucked strings.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Formant,
        key: "formant",
        name: "Formant filter",
        id_prefix: "formant",
        section: Section::VoiceFx,
        time_based: false,
        params: &FORMANT_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A vowel filter per voice that morphs between vowel shapes: talking and growling basses.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Mseg,
        key: "mseg",
        name: "MSEG",
        id_prefix: "mseg",
        section: Section::Modulators,
        time_based: false,
        params: &MSEG_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A drawn multi-segment envelope or LFO, free or tempo-synced: the wobbles and rhythmic movement of bass music.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Chorus,
        key: "chorus",
        name: "Chorus",
        id_prefix: "chorus",
        section: Section::Fx,
        time_based: true,
        params: &CHORUS_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A stereo chorus or flanger after the voices: width and movement from short modulated delays.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Phaser,
        key: "phaser",
        name: "Phaser",
        id_prefix: "phaser",
        section: Section::Fx,
        time_based: true,
        params: &PHASER_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A phaser after the voices: sweeping notches from a chain of all-pass filters.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Eq,
        key: "eq",
        name: "EQ",
        id_prefix: "eq",
        section: Section::Fx,
        time_based: false,
        params: &EQ_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A parametric equaliser after the voices: boost or cut bands of the spectrum.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Delay,
        key: "delay",
        name: "Delay",
        id_prefix: "delay",
        section: Section::Fx,
        time_based: true,
        params: &DELAY_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "Echoes after the voices, timed in milliseconds or synced to the tempo in beats.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Ladder,
        key: "ladder",
        name: "Ladder filter",
        id_prefix: "ladder",
        section: Section::VoiceFx,
        time_based: false,
        params: &LADDER_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "A Moog-style four-pole ladder low-pass per voice: a fat, resonant sweep.",
        },
        hidden: false,
    },
    ModuleSpec {
        kind: ModuleKind::Vocal,
        key: "vocal",
        name: "Vocal filter",
        id_prefix: "vocal",
        section: Section::VoiceFx,
        time_based: false,
        params: &VOCAL_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A vowel filter per voice with its own breath and consonant noise: three formants with their own levels and widths, and a hiss that bypasses them.",
        },
        // Lane VOX (2026-12-14): built and accepted by key, listed nowhere until a lesson, an answer-code row and
        // the Add menu's tests come with it (docs/dsp/vocal.md, "Listing it").
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Width,
        key: "width",
        name: "Width",
        id_prefix: "width",
        section: Section::Fx,
        time_based: false,
        params: &WIDTH_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "Stereo width by frequency after the voices: keeps the bass mono and widens the highs, without changing the mono fold-down.",
        },
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::ReverbSend,
        key: "reverb_send",
        name: "Reverb send",
        id_prefix: "reverb_send",
        section: Section::Fx,
        time_based: true,
        params: &REVERB_SEND_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "The reverb with a pre-delay on its input and its tail ducked by the dry sound, so the tail blooms in the gaps.",
        },
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::DelaySend,
        key: "delay_send",
        name: "Delay send",
        id_prefix: "delay_send",
        section: Section::Fx,
        time_based: true,
        params: &DELAY_SEND_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "The delay with a pre-delay on its input and its echoes ducked by the dry sound, so they come up in the gaps.",
        },
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Spectrum,
        key: "spectrum",
        name: "Spectrum oscillator",
        id_prefix: "spectrum",
        section: Section::Generators,
        time_based: false,
        params: &SPECTRUM_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A pitched tone drawn as two sets of harmonic levels, A and B, with one morph knob that fades every harmonic from A to B at a steady loudness.",
        },
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Safety,
        key: "safety",
        name: "Safety limiter",
        id_prefix: "safety",
        section: Section::Fx,
        time_based: false,
        params: &SAFETY_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "Keeps every output sample under a ceiling with no delay, for ears and speakers; it runs last, after the master level, and changes nothing below its knee.",
        },
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Glottis,
        key: "glottis",
        name: "Glottal source",
        id_prefix: "glottis",
        section: Section::Generators,
        time_based: false,
        params: &GLOTTIS_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A singing voice's buzz before the mouth shapes it: one knob from pressed to breathy, with breath and the slight wobble of a real voice; play it into a vocal filter.",
        },
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Partials,
        key: "partials",
        name: "Partial bank",
        id_prefix: "partials",
        section: Section::Generators,
        time_based: false,
        params: &PARTIALS_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A pitched tone built from 16 sine partials, each at its own ratio to the note, level and decay: glass, bells, bars and other tones whose partials are not harmonics.",
        },
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Modal,
        key: "modal",
        name: "Modal resonator",
        id_prefix: "modal",
        section: Section::VoiceFx,
        time_based: false,
        params: &MODAL_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A bank of 16 ringing modes per voice that the voice's own sound strikes: mallets, bars, bells and struck strings, each mode with its own pitch ratio, level and ring time.",
        },
        // Lane RES (2026-12-15): built and accepted by key, listed nowhere until a lesson, an answer-code row and
        // the Add menu's tests come with it (docs/dsp/modal.md, "Listing it").
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Pad,
        key: "pad",
        name: "PADsynth pad",
        id_prefix: "pad",
        section: Section::Generators,
        time_based: false,
        params: &PAD_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "One voice that sounds like many: every harmonic of a profile spread into a narrow band of detuned copies, baked into a long loop, for choirs, string sections and slow, shimmering pads.",
        },
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::String,
        key: "string",
        name: "String",
        id_prefix: "string",
        section: Section::VoiceFx,
        time_based: false,
        params: &STRING_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A plucked or struck string per voice that the voice's own sound excites: guitar, harp and piano-like notes that ring at the note, with a decay time, damping, stiffness and a pick position.",
        },
        // Lane STR (2026-12-15): hidden as `modal` is, until a lesson, an answer-code row and the Add menu's tests
        // come with it (docs/dsp/string.md).
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Attack,
        key: "attack",
        name: "Attack",
        id_prefix: "attack",
        section: Section::Generators,
        time_based: false,
        params: &ATTACK_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A short recorded sound kept inside the patch, played once at each note's start: a click, a pick or a breath layered over a synthesised sustain, at its own speed or the note's pitch.",
        },
        // Lane TEX (2026-12-15): hidden until a listener has judged its comparison kit (content/tex/) and a listing
        // lane gives it a lesson, an answer-code row and the Add menu's tests (docs/dsp/attack.md).
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Grain,
        key: "grain",
        name: "Grain",
        id_prefix: "grain",
        section: Section::Generators,
        time_based: false,
        params: &GRAIN_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A cloud of short grains read from a sound kept inside the patch: evolving textures, shimmer and smeared pads from a short recording, with seeded position, pitch and stereo spreads.",
        },
        // Lane TEX (2026-12-15): hidden as `attack` is (docs/dsp/grain.md).
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Lag,
        key: "lag",
        name: "Lag",
        id_prefix: "lag",
        section: Section::Modulators,
        time_based: false,
        params: &LAG_PARAMS,
        learn: LearnMeta {
            tier: Tier::Intermediate,
            desc: "Turns a jump into a movement: its output follows whatever is routed into its input, rising and falling at their own times, so a macro or a stepped automation point moves its destinations with a timed gesture.",
        },
        // Lane LAG (2026-12-15): hidden until a listener has judged its comparison kit (content/lag/) and a listing
        // lane gives it a lesson, an answer-code row and the Add menu's tests (docs/dsp/lag.md, ADR-0010).
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Tract,
        key: "tract",
        name: "Vocal tract",
        id_prefix: "tract",
        section: Section::VoiceFx,
        time_based: false,
        params: &TRACT_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A vocal tract per voice that shapes the pitched vowel, the breath and the consonant apart: four formants with a width each for the voice, formants of its own for the breath, and two hiss bands beside them.",
        },
        // Lane V3F (2026-12-20): hidden until a listener has judged its comparison kit (content/tract/) and a listing
        // lane gives it a lesson, an answer-code row and the Add menu's tests (docs/dsp/tract.md).
        hidden: true,
    },
    ModuleSpec {
        kind: ModuleKind::Harmonics,
        key: "harmonics",
        name: "Harmonic morph",
        id_prefix: "harmonics",
        section: Section::Generators,
        time_based: false,
        params: &HARMONICS_PARAMS,
        learn: LearnMeta {
            tier: Tier::Advanced,
            desc: "A tone built from 12 harmonics with two sets of levels, A and B, and one morph between them at a steady loudness; each harmonic can also be detuned a few cents and set to die away on its own.",
        },
        // Lane MRF (2026-12-20): hidden until a listener has judged its comparison kit (content/mrf/) and a listing
        // lane gives it a lesson, an answer-code row and the Add menu's tests (docs/dsp/harmonics.md).
        hidden: true,
    },
];

impl ModuleKind {
    /// Every kind, in discriminant order.
    pub const ALL: &'static [ModuleKind] = &[
        ModuleKind::Osc,
        ModuleKind::Noise,
        ModuleKind::Svf,
        ModuleKind::Adsr,
        ModuleKind::Lfo,
        ModuleKind::Reverb,
        ModuleKind::Comp,
        ModuleKind::Dist,
        ModuleKind::Wt,
        ModuleKind::Ott,
        ModuleKind::Comb,
        ModuleKind::Formant,
        ModuleKind::Mseg,
        ModuleKind::Chorus,
        ModuleKind::Phaser,
        ModuleKind::Eq,
        ModuleKind::Delay,
        ModuleKind::Ladder,
        ModuleKind::Vocal,
        ModuleKind::Width,
        ModuleKind::ReverbSend,
        ModuleKind::DelaySend,
        ModuleKind::Spectrum,
        ModuleKind::Safety,
        ModuleKind::Glottis,
        ModuleKind::Partials,
        ModuleKind::Modal,
        ModuleKind::Pad,
        ModuleKind::String,
        ModuleKind::Attack,
        ModuleKind::Grain,
        ModuleKind::Lag,
        ModuleKind::Tract,
        ModuleKind::Harmonics,
    ];

    /// Lane WID's hidden kinds (2026-12-14), in discriminant order (19–21).
    pub const WID: [ModuleKind; 3] = [
        ModuleKind::Width,
        ModuleKind::ReverbSend,
        ModuleKind::DelaySend,
    ];

    /// S2a's eleven kinds, in discriminant order (7–17; lane S0d appended them at freeze F0m). Tests that hold for
    /// "every S2a kind" name them here now that none is hidden.
    pub const S2A: [ModuleKind; 11] = [
        ModuleKind::Dist,
        ModuleKind::Wt,
        ModuleKind::Ott,
        ModuleKind::Comb,
        ModuleKind::Formant,
        ModuleKind::Mseg,
        ModuleKind::Chorus,
        ModuleKind::Phaser,
        ModuleKind::Eq,
        ModuleKind::Delay,
        ModuleKind::Ladder,
    ];

    /// The descriptor of this kind.
    #[inline]
    pub const fn spec(self) -> &'static ModuleSpec {
        &CATALOGUE[self as usize]
    }

    /// The stable key (`"svf"`).
    #[inline]
    pub const fn key(self) -> &'static str {
        self.spec().key
    }

    /// The parameter table, in spec order.
    #[inline]
    pub const fn params(self) -> &'static [ParamSpec] {
        self.spec().params
    }

    /// The section modules of this kind live in.
    #[inline]
    pub const fn section(self) -> Section {
        self.spec().section
    }

    /// Whether this is a reserved kind that user-facing lists leave out ([`ModuleSpec::hidden`]).
    #[inline]
    pub const fn is_hidden(self) -> bool {
        self.spec().hidden
    }

    /// Whether a module of this kind plays an audio asset of the patch (lane TEX, docs/assets.md): only these kinds
    /// take an `asset` binding ([`crate::asset::Assets::uses`]); a binding on any other is `no_asset_input`.
    #[inline]
    pub fn takes_asset(self) -> bool {
        ASSET_KINDS.contains(&self)
    }

    /// Every kind the Add menu, `enth modules`, the generator, `lesson-coverage` and user-facing suggestions may
    /// list, in discriminant order: [`ModuleKind::ALL`] without the hidden (reserved) kinds.
    pub fn listed() -> impl Iterator<Item = ModuleKind> + Clone {
        ModuleKind::ALL.iter().copied().filter(|k| !k.is_hidden())
    }

    /// The kind with this key (exact match: keys are lowercase).
    pub fn from_key(key: &str) -> Option<ModuleKind> {
        ModuleKind::ALL.iter().copied().find(|k| k.key() == key)
    }

    /// The index of the parameter with this key.
    pub fn param_index(self, key: &str) -> Option<usize> {
        self.params().iter().position(|p| p.key == key)
    }

    /// The spec of the parameter with this key.
    pub fn param(self, key: &str) -> Option<&'static ParamSpec> {
        self.params().iter().find(|p| p.key == key)
    }

    /// Every parameter's default, in spec order: the values of a new module.
    pub fn defaults(self) -> Vec<f32> {
        self.params().iter().map(|p| p.default).collect()
    }

    /// Whether a module of this kind with these `values` runs per voice or globally: generators, `voice_fx` and
    /// envelopes are per voice, effects are global, and an LFO or an MSEG follows its `scope` parameter (which is
    /// structural, so the rate of a module only changes through a recompile).
    pub fn rate(self, values: &[f32]) -> Rate {
        match self {
            // S2a's reserved kinds run at their sections' rate.
            ModuleKind::Osc
            | ModuleKind::Noise
            | ModuleKind::Svf
            | ModuleKind::Adsr
            | ModuleKind::Dist
            | ModuleKind::Wt
            | ModuleKind::Comb
            | ModuleKind::Formant
            | ModuleKind::Ladder
            | ModuleKind::Vocal
            | ModuleKind::Spectrum
            | ModuleKind::Glottis
            | ModuleKind::Partials
            | ModuleKind::Modal
            | ModuleKind::Pad
            | ModuleKind::String
            | ModuleKind::Attack
            | ModuleKind::Grain
            | ModuleKind::Tract
            | ModuleKind::Harmonics => Rate::Voice,
            ModuleKind::Reverb
            | ModuleKind::Comp
            | ModuleKind::Ott
            | ModuleKind::Chorus
            | ModuleKind::Phaser
            | ModuleKind::Eq
            | ModuleKind::Delay
            | ModuleKind::Width
            | ModuleKind::ReverbSend
            | ModuleKind::DelaySend
            | ModuleKind::Safety => Rate::Global,
            ModuleKind::Lfo => match values
                .get(LfoParam::Scope.index())
                .copied()
                .and_then(LfoScope::from_value)
            {
                Some(LfoScope::Global) => Rate::Global,
                _ => Rate::Voice,
            },
            // Lane MSEG: the same rule as the LFO's.
            ModuleKind::Mseg => match values
                .get(MsegParam::Scope.index())
                .copied()
                .and_then(MsegScope::from_value)
            {
                Some(MsegScope::Global) => Rate::Global,
                _ => Rate::Voice,
            },
            // Lane LAG: the same rule again.
            ModuleKind::Lag => match values
                .get(LagParam::Scope.index())
                .copied()
                .and_then(LagScope::from_value)
            {
                Some(LagScope::Global) => Rate::Global,
                _ => Rate::Voice,
            },
        }
    }
}

impl fmt::Display for ModuleKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl core::str::FromStr for ModuleKind {
    type Err = UnknownKind;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ModuleKind::from_key(s).ok_or_else(|| UnknownKind(s.to_owned()))
    }
}

/// A module kind key that is not in the catalogue. Code `unknown_kind`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownKind(pub String);

impl UnknownKind {
    /// Stable code: `unknown_kind`.
    pub const fn code(&self) -> &'static str {
        "unknown_kind"
    }
}

impl fmt::Display for UnknownKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keys: Vec<&str> = ModuleKind::listed().map(ModuleKind::key).collect();
        write!(
            f,
            "unknown module kind '{}'; the kinds are {}",
            self.0,
            keys.join(", ")
        )
    }
}

impl std::error::Error for UnknownKind {}

impl serde::Serialize for ModuleKind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.key())
    }
}

impl<'de> serde::Deserialize<'de> for ModuleKind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

/// The static key of a module parameter, if any module kind has a parameter with this key. Lets an address
/// such as `filter1.cutoff` be parsed without the patch; whether `filter1`'s kind has `cutoff` is checked when
/// the address is resolved against a patch.
pub fn module_param_key(key: &str) -> Option<&'static str> {
    CATALOGUE
        .iter()
        .flat_map(|m| m.params.iter())
        .find(|p| p.key == key)
        .map(|p| p.key)
}

// ---------------------------------------------------------------------------------------------------------------
// Compile-time checks of the module table (each parameter table checks itself in its params! invocation)
// ---------------------------------------------------------------------------------------------------------------

const fn check_catalogue(c: &[ModuleSpec]) {
    assert!(
        c.len() == ModuleKind::ALL.len(),
        "CATALOGUE must list every ModuleKind"
    );
    let mut i = 0;
    while i < c.len() {
        let m = &c[i];
        assert!(
            m.kind as usize == i && ModuleKind::ALL[i] as usize == i,
            "CATALOGUE and ModuleKind::ALL must be in discriminant order"
        );
        assert!(
            is_valid_key(m.key) && is_valid_key(m.id_prefix) && m.id_prefix.len() <= 12,
            "a module key or id prefix is not a valid key (prefixes at most 12 characters)"
        );
        assert!(
            !m.name.is_empty() && !m.learn.desc.is_empty() && !m.params.is_empty(),
            "a module spec needs a name, a description and parameters"
        );
        assert!(
            !crate::addr::is_reserved_id(m.id_prefix),
            "an id prefix is a reserved word"
        );
        let mut j = i + 1;
        while j < c.len() {
            assert!(
                !enth_params::spec::str_eq(m.key, c[j].key)
                    && !enth_params::spec::str_eq(m.id_prefix, c[j].id_prefix),
                "duplicate module key or id prefix"
            );
            j += 1;
        }
        i += 1;
    }
}

const _: () = check_catalogue(&CATALOGUE);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip_through_keys() {
        for &k in ModuleKind::ALL {
            assert_eq!(ModuleKind::from_key(k.key()), Some(k));
            assert_eq!(k.key().parse::<ModuleKind>(), Ok(k));
            assert_eq!(k.spec().kind, k);
            assert_eq!(k.defaults().len(), k.params().len());
        }
        assert_eq!(
            "analog".parse::<ModuleKind>().unwrap_err().code(),
            "unknown_kind"
        );
    }

    #[test]
    fn lfo_rate_follows_scope() {
        let mut v = ModuleKind::Lfo.defaults();
        assert_eq!(ModuleKind::Lfo.rate(&v), Rate::Voice);
        v[LfoParam::Scope.index()] = LfoScope::Global.index() as f32;
        assert_eq!(ModuleKind::Lfo.rate(&v), Rate::Global);
        assert_eq!(
            ModuleKind::Reverb.rate(&ModuleKind::Reverb.defaults()),
            Rate::Global
        );
    }

    /// Lane MSEG: an MSEG's role follows its `scope` like the LFO's, and nothing else moves a kind's rate.
    #[test]
    fn mseg_rate_follows_scope() {
        let mut v = ModuleKind::Mseg.defaults();
        assert_eq!(ModuleKind::Mseg.rate(&v), Rate::Voice);
        v[MsegParam::Scope.index()] = MsegScope::Global.index() as f32;
        assert_eq!(ModuleKind::Mseg.rate(&v), Rate::Global);
        // A value table that is too short, or whose scope is no item, is per voice.
        assert_eq!(ModuleKind::Mseg.rate(&[]), Rate::Voice);
        v[MsegParam::Scope.index()] = 7.0;
        assert_eq!(ModuleKind::Mseg.rate(&v), Rate::Voice);
    }

    /// The shared `Beats` list: lengths strictly increase in item order (a rising modulation always lengthens) and each
    /// is in lowest terms, so two items never mean the same length.
    #[test]
    fn beats_are_sorted_by_length_in_lowest_terms() {
        const fn gcd(a: u32, b: u32) -> u32 {
            if b == 0 { a } else { gcd(b, a % b) }
        }
        let all = Beats::ALL;
        for b in all {
            let (n, d) = b.length();
            assert_eq!(gcd(n, d), 1, "{} is not in lowest terms", b.key());
        }
        for w in all.windows(2) {
            let ((n0, d0), (n1, d1)) = (w[0].length(), w[1].length());
            assert!(
                u64::from(n0) * u64::from(d1) < u64::from(n1) * u64::from(d0),
                "{} is not shorter than {}",
                w[0].key(),
                w[1].key()
            );
        }
        assert_eq!(Beats::Quarter.length(), (1, 1));
        assert_eq!(BEATS.len(), 25);
        // Frozen at F1m (not append-only): `lfo.beats` is modulatable, so `from_norm` spreads its range over
        // `COUNT − 1` steps and one more item anywhere moves the step every stored route and automation lane lands
        // on. If this fails, put the list back; a change goes through the coordinator.
        let keys: Vec<&str> = all.iter().map(|b| b.key()).collect();
        assert_eq!(
            keys,
            [
                "sixty_fourth",
                "thirty_second_triplet",
                "thirty_second",
                "sixteenth_triplet",
                "thirty_second_dotted",
                "sixteenth",
                "eighth_triplet",
                "sixteenth_dotted",
                "eighth",
                "quarter_triplet",
                "eighth_dotted",
                "quarter",
                "half_triplet",
                "quarter_dotted",
                "half",
                "bar_triplet",
                "half_dotted",
                "bar",
                "two_bars_triplet",
                "bar_dotted",
                "two_bars",
                "two_bars_dotted",
                "four_bars",
                "eight_bars",
                "sixteen_bars",
            ]
        );
    }

    /// F0m (lane S0d): every S2a kind's discriminant, key, section and id prefix are persisted from the freeze on.
    /// If this fails, a discriminant moved: put it back (append a new kind at the end instead).
    #[test]
    fn the_s2a_kinds_keep_their_discriminants() {
        let want: [(u8, &str, Section, &str); 11] = [
            (7, "dist", Section::VoiceFx, "dist"),
            (8, "wt", Section::Generators, "wt"),
            (9, "ott", Section::Fx, "ott"),
            (10, "comb", Section::VoiceFx, "comb"),
            (11, "formant", Section::VoiceFx, "formant"),
            (12, "mseg", Section::Modulators, "mseg"),
            (13, "chorus", Section::Fx, "chorus"),
            (14, "phaser", Section::Fx, "phaser"),
            (15, "eq", Section::Fx, "eq"),
            (16, "delay", Section::Fx, "delay"),
            (17, "ladder", Section::VoiceFx, "ladder"),
        ];
        for (index, key, section, prefix) in want {
            let k = ModuleKind::from_key(key).unwrap();
            assert_eq!(k as u8, index, "{key}");
            assert_eq!(k.section(), section, "{key}");
            assert_eq!(k.spec().id_prefix, prefix, "{key}");
            assert!(!k.is_hidden(), "{key} is listed since INT-S2a");
            assert_eq!(ModuleKind::S2A[index as usize - 7], k, "{key}");
        }
        // Lane VOX appended `vocal` (18) after them, lane WID its three (19-21), lane SPC `spectrum` (22), lane SAF
        // `safety` (23), lane GLO `glottis` (24), lane SNP `partials` (25), lane RES `modal` (26), lane PAD `pad` (27)
        // and lane STR `string` (28), lane TEX `attack` (29) and `grain` (30), lane LAG `lag` (31), lane V3F
        // `tract` (32) and lane MRF `harmonics` (33), each hidden until a listing lane lists it.
        assert_eq!(ModuleKind::ALL.len(), 34);
        assert_eq!(ModuleKind::Vocal as u8, 18);
        assert_eq!(ModuleKind::ALL[18], ModuleKind::Vocal);
        assert_eq!(ModuleKind::from_key("spectrum"), Some(ModuleKind::Spectrum));
        assert_eq!(ModuleKind::Spectrum as u8, 22);
        assert_eq!(ModuleKind::ALL[22], ModuleKind::Spectrum);
        assert_eq!(ModuleKind::Spectrum.section(), Section::Generators);
        assert!(ModuleKind::Spectrum.is_hidden());
        assert_eq!(ModuleKind::Safety as u8, 23);
        assert_eq!(ModuleKind::ALL[23], ModuleKind::Safety);
        assert_eq!(ModuleKind::from_key("safety"), Some(ModuleKind::Safety));
        assert_eq!(ModuleKind::from_key("glottis"), Some(ModuleKind::Glottis));
        assert_eq!(ModuleKind::Glottis as u8, 24);
        assert_eq!(ModuleKind::ALL[24], ModuleKind::Glottis);
        assert_eq!(ModuleKind::Glottis.section(), Section::Generators);
        assert!(ModuleKind::Glottis.is_hidden());
        assert_eq!(ModuleKind::from_key("partials"), Some(ModuleKind::Partials));
        assert_eq!(ModuleKind::Partials as u8, 25);
        assert_eq!(ModuleKind::ALL[25], ModuleKind::Partials);
        assert_eq!(ModuleKind::Partials.section(), Section::Generators);
        assert!(ModuleKind::Partials.is_hidden());
        assert_eq!(ModuleKind::from_key("modal"), Some(ModuleKind::Modal));
        assert_eq!(ModuleKind::Modal as u8, 26);
        assert_eq!(ModuleKind::ALL[26], ModuleKind::Modal);
        assert_eq!(ModuleKind::Modal.section(), Section::VoiceFx);
        assert!(ModuleKind::Modal.is_hidden());
        assert_eq!(ModuleKind::from_key("pad"), Some(ModuleKind::Pad));
        assert_eq!(ModuleKind::Pad as u8, 27);
        assert_eq!(ModuleKind::ALL[27], ModuleKind::Pad);
        assert_eq!(ModuleKind::Pad.section(), Section::Generators);
        assert!(ModuleKind::Pad.is_hidden());
        assert_eq!(ModuleKind::from_key("string"), Some(ModuleKind::String));
        assert_eq!(ModuleKind::String as u8, 28);
        assert_eq!(ModuleKind::ALL[28], ModuleKind::String);
        assert_eq!(ModuleKind::String.section(), Section::VoiceFx);
        assert!(ModuleKind::String.is_hidden());
        assert_eq!(ModuleKind::from_key("attack"), Some(ModuleKind::Attack));
        assert_eq!(ModuleKind::Attack as u8, 29);
        assert_eq!(ModuleKind::ALL[29], ModuleKind::Attack);
        assert_eq!(ModuleKind::Attack.section(), Section::Generators);
        assert!(ModuleKind::Attack.is_hidden());
        assert!(ModuleKind::Attack.takes_asset());
        assert!(!ModuleKind::String.takes_asset());
        assert_eq!(ModuleKind::from_key("grain"), Some(ModuleKind::Grain));
        assert_eq!(ModuleKind::Grain as u8, 30);
        assert_eq!(ModuleKind::ALL[30], ModuleKind::Grain);
        assert_eq!(ModuleKind::Grain.section(), Section::Generators);
        assert!(ModuleKind::Grain.is_hidden());
        assert!(ModuleKind::Grain.takes_asset());
        assert_eq!(ModuleKind::from_key("lag"), Some(ModuleKind::Lag));
        assert_eq!(ModuleKind::Lag as u8, 31);
        assert_eq!(ModuleKind::ALL[31], ModuleKind::Lag);
        assert_eq!(ModuleKind::Lag.section(), Section::Modulators);
        assert!(ModuleKind::Lag.is_hidden());
        assert!(!ModuleKind::Lag.takes_asset());
        assert_eq!(ModuleKind::from_key("tract"), Some(ModuleKind::Tract));
        assert_eq!(ModuleKind::Tract as u8, 32);
        assert_eq!(ModuleKind::ALL[32], ModuleKind::Tract);
        assert_eq!(ModuleKind::Tract.section(), Section::VoiceFx);
        assert!(ModuleKind::Tract.is_hidden());
        assert!(!ModuleKind::Tract.takes_asset());
        assert_eq!(
            ModuleKind::from_key("harmonics"),
            Some(ModuleKind::Harmonics)
        );
        assert_eq!(ModuleKind::Harmonics as u8, 33);
        assert_eq!(ModuleKind::ALL[33], ModuleKind::Harmonics);
        assert_eq!(ModuleKind::Harmonics.section(), Section::Generators);
        assert!(ModuleKind::Harmonics.is_hidden());
        assert!(!ModuleKind::Harmonics.takes_asset());
    }

    /// Lane WID's kinds (2026-12-14): appended after S2a's, hidden until a listener has heard them, global effects.
    #[test]
    fn the_wid_kinds_are_appended_hidden_and_global() {
        let want: [(u8, &str, &str, bool); 3] = [
            (19, "width", "width", false),
            (20, "reverb_send", "reverb_send", true),
            (21, "delay_send", "delay_send", true),
        ];
        for (i, (index, key, prefix, time_based)) in want.into_iter().enumerate() {
            let k = ModuleKind::from_key(key).unwrap();
            assert_eq!(k as u8, index, "{key}");
            assert_eq!(ModuleKind::WID[i], k, "{key}");
            assert_eq!(k.section(), Section::Fx, "{key}");
            assert_eq!(k.spec().id_prefix, prefix, "{key}");
            assert_eq!(k.spec().time_based, time_based, "{key}");
            assert!(k.is_hidden(), "{key}");
            assert_eq!(k.rate(&k.defaults()), Rate::Global, "{key}");
        }
        // The sends start with their effect's table, spec for spec, so the effect's conversions read them unchanged.
        assert_eq!(
            &REVERB_SEND_PARAMS[..REVERB_PARAMS.len()],
            &REVERB_PARAMS[..]
        );
        assert_eq!(
            &DELAY_SEND_PARAMS[..DELAY_PARAMS.len() - 1],
            &DELAY_PARAMS[..DELAY_PARAMS.len() - 1]
        );
        assert_eq!(DELAY_SEND_PARAMS.last(), DELAY_PARAMS.last());
    }

    /// The hide flag after INT-S2a: no S2a kind is hidden, so the listed kinds are every kind but lane VOX's `vocal`
    /// (hidden until a lesson, an answer-code row and the Add menu list it), lane WID's three (hidden until a
    /// listener has heard them), lane SPC's `spectrum`, lane SAF's `safety` and lane GLO's `glottis`, in discriminant
    /// order, and the unknown-kind message names them all.
    #[test]
    fn every_kind_is_listed_since_s2a() {
        let listed: Vec<ModuleKind> = ModuleKind::listed().collect();
        assert_eq!(listed, ModuleKind::ALL[..18]);
        assert!(ModuleKind::ALL[18..].iter().all(|k| k.is_hidden()));
        assert!(ModuleKind::WID.iter().all(|k| k.is_hidden()));
        assert_eq!("vocal".parse::<ModuleKind>(), Ok(ModuleKind::Vocal));
        assert_eq!("spectrum".parse::<ModuleKind>(), Ok(ModuleKind::Spectrum));
        assert_eq!("glottis".parse::<ModuleKind>(), Ok(ModuleKind::Glottis));
        assert_eq!("modal".parse::<ModuleKind>(), Ok(ModuleKind::Modal));
        assert_eq!("string".parse::<ModuleKind>(), Ok(ModuleKind::String));
        assert_eq!("attack".parse::<ModuleKind>(), Ok(ModuleKind::Attack));
        assert_eq!("grain".parse::<ModuleKind>(), Ok(ModuleKind::Grain));
        assert_eq!("lag".parse::<ModuleKind>(), Ok(ModuleKind::Lag));
        assert_eq!("tract".parse::<ModuleKind>(), Ok(ModuleKind::Tract));
        assert_eq!("harmonics".parse::<ModuleKind>(), Ok(ModuleKind::Harmonics));
        assert_eq!("wt".parse::<ModuleKind>(), Ok(ModuleKind::Wt));
        let msg = UnknownKind("analog".to_owned()).to_string();
        assert_eq!(
            msg,
            "unknown module kind 'analog'; the kinds are osc, noise, svf, adsr, lfo, reverb, comp, dist, wt, ott, \
             comb, formant, mseg, chorus, phaser, eq, delay, ladder"
        );
    }

    #[test]
    fn s2a_kinds_run_at_their_sections_rate() {
        for k in ModuleKind::S2A {
            let want = match k.section() {
                Section::Fx => Rate::Global,
                Section::Generators | Section::VoiceFx | Section::Modulators => Rate::Voice,
            };
            assert_eq!(k.rate(&k.defaults()), want, "{k}");
        }
    }

    #[test]
    fn only_wt_has_audio_parameters_so_far() {
        let audio: Vec<String> = CATALOGUE
            .iter()
            .flat_map(|m| {
                m.params
                    .iter()
                    .filter(|p| p.flags.audio)
                    .map(move |p| format!("{}.{}", m.key, p.key))
            })
            .collect();
        assert_eq!(audio, ["wt.pm", "wt.am"]);
    }

    #[test]
    fn spectrum_runs_per_voice() {
        let k = ModuleKind::Spectrum;
        assert_eq!(k.rate(&k.defaults()), Rate::Voice);
        assert_eq!(k.params().len(), 60);
    }

    #[test]
    fn glottis_runs_per_voice() {
        let k = ModuleKind::Glottis;
        assert_eq!(k.rate(&k.defaults()), Rate::Voice);
        assert_eq!(k.params().len(), 13);
    }

    #[test]
    fn partials_run_per_voice() {
        let k = ModuleKind::Partials;
        assert_eq!(k.rate(&k.defaults()), Rate::Voice);
        assert_eq!(k.params().len(), 57);
    }

    #[test]
    fn modal_runs_per_voice() {
        let k = ModuleKind::Modal;
        assert_eq!(k.rate(&k.defaults()), Rate::Voice);
        assert_eq!(k.params().len(), 57);
    }

    #[test]
    fn pad_runs_per_voice() {
        let k = ModuleKind::Pad;
        assert_eq!(k.rate(&k.defaults()), Rate::Voice);
        assert_eq!(k.params().len(), 62);
    }

    #[test]
    fn string_runs_per_voice() {
        let k = ModuleKind::String;
        assert_eq!(k.rate(&k.defaults()), Rate::Voice);
        assert_eq!(k.params().len(), 10);
    }

    #[test]
    fn attack_runs_per_voice() {
        let k = ModuleKind::Attack;
        assert_eq!(k.rate(&k.defaults()), Rate::Voice);
        assert_eq!(k.params().len(), 9);
    }

    #[test]
    fn grain_runs_per_voice() {
        let k = ModuleKind::Grain;
        assert_eq!(k.rate(&k.defaults()), Rate::Voice);
        assert_eq!(k.params().len(), 13);
    }

    /// Lane LAG: a lag's role follows its `scope` like the LFO's and the MSEG's.
    #[test]
    fn lag_rate_follows_scope() {
        let k = ModuleKind::Lag;
        let mut v = k.defaults();
        assert_eq!(k.rate(&v), Rate::Voice);
        assert_eq!(k.params().len(), 7);
        v[LagParam::Scope.index()] = LagScope::Global.index() as f32;
        assert_eq!(k.rate(&v), Rate::Global);
        assert_eq!(k.rate(&[]), Rate::Voice);
    }

    /// Lane V3F: the vocal tract is a per-voice effect with 24 parameters, `mix` last (rule 4), and its defaults are
    /// a voiced vowel with no noise (rule 3).
    #[test]
    fn tract_runs_per_voice_with_mix_last_and_no_noise_by_default() {
        let k = ModuleKind::Tract;
        let d = k.defaults();
        assert_eq!(k.rate(&d), Rate::Voice);
        assert_eq!(k.params().len(), 24);
        assert_eq!(k.params().last().map(|p| p.key), Some("mix"));
        assert_eq!(d[TractParam::Mix.index()], 100.0);
        assert_eq!(d[TractParam::Voice.index()], 100.0);
        assert_eq!(d[TractParam::Breath.index()], 0.0);
        assert_eq!(d[TractParam::Consonant.index()], 0.0);
        assert_eq!(
            d[TractParam::Cons2Level.index()].to_bits(),
            TRACT_LEVEL_OFF_DB.to_bits()
        );
        // The shared vowel keys keep `vocal`'s ranges and defaults, so route depths carry over between the two kinds.
        for key in ["f1", "f2", "f3", "shift", "mix"] {
            let (a, b) = (k.param(key).unwrap(), ModuleKind::Vocal.param(key).unwrap());
            assert_eq!(a.kind, b.kind, "{key}");
            assert_eq!(a.default, b.default, "{key}");
            assert_eq!(a.unit, b.unit, "{key}");
        }
    }

    /// Lane MRF: a generator, per voice.
    #[test]
    fn harmonics_run_per_voice() {
        let k = ModuleKind::Harmonics;
        assert_eq!(k.rate(&k.defaults()), Rate::Voice);
        assert_eq!(k.params().len(), 55);
    }

    #[test]
    fn param_keys_are_found_across_kinds() {
        assert_eq!(module_param_key("cutoff"), Some("cutoff"));
        assert_eq!(module_param_key("cutof"), None);
        // Builtin keys are not module keys.
        assert_eq!(module_param_key("polyphony"), None);
    }
}
