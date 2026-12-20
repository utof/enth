//! enth-dsp (see docs/architecture.md).
//!
//! Every module below is pre-declared by P1a lane S0 (freeze point F0) as an empty file naming the lane that fills
//! it, so no lane edits this file. To split a module into submodules, turn `x.rs` into `x/mod.rs`: `mod x;` still
//! resolves. S2a's lane S0d (freeze F0m) did the same for S2a's cores (`dist`, `wt`, `ott`, `comb`, `formant`,
//! `ladder`, `mseg`, `chorus`, `phaser`, `eq`, `delay`, `resample`) and added [`alias`], the spectral aliasing
//! harness the module lanes share.

pub mod alias;
pub mod biquad;
pub mod chorus;
pub mod comb;
pub mod compressor;
pub mod delay;
pub mod dist;
pub mod envelope;
pub mod eq;
pub mod formant;
// Lane GLO (2026-12-15): the `glottis` source's LF pulse tables and voice.
pub mod glottis;
pub mod ladder;
pub mod lfo;
// Lane RES (2026-12-15): the `modal` voice effect's bank of ringing modes.
pub mod modal;
pub mod mseg;
pub mod noise;
pub mod osc;
pub mod ott;
// Lane PAD (2026-12-15): PADsynth long tables and their voice (the hidden `pad` generator).
pub mod pad;
pub mod phaser;
pub mod resample;
pub mod reverb;
pub mod safety;
// Lane TEX (2026-12-15): an audio asset prepared to play at any pitch (the hidden `attack` and `grain` kinds).
pub mod sample;
// Lane WID (2026-12-14): the ducked, pre-delayed returns' pre-delay and ducker.
pub mod send;
pub mod smoothing;
pub mod spectral;
// Lane STR (2026-12-15): the `string` voice effect's extended Karplus-Strong loop.
pub mod string;
pub mod svf;
// Lane V3F (2026-12-20): the hidden `tract` voice effect (vowel, breath and consonant each through its own filter).
pub mod tract;
pub mod util;
pub mod vocal;
pub mod wavetable;
// Lane WID (2026-12-14): the bass-mono Width stage.
pub mod width;
pub mod wt;
