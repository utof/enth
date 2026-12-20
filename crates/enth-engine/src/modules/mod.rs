//! One file per module kind, and the enum dispatch by role.
//!
//! [`ModuleImpl::new`] is an exhaustive `match` on [`ModuleKind`], so a catalogue kind without an implementation is a
//! compile error, not a failing test (architecture.md, rule 4). Each kind's file is owned by the lane that wrote
//! its DSP. Every kind started as a clearly marked stub (pass-through, silent or outputting 0) with its dispatch arms
//! written, and its lane replaced the stub:
//!
//! | Kind | File | Role | Status | Lane |
//! | --- | --- | --- | --- | --- |
//! | `osc` | `osc.rs` | voice processor (generator) | built (P1) | D1 |
//! | `noise` | `noise.rs` | voice processor (generator) | built (P1) | D1 |
//! | `svf` | `svf.rs` | voice processor (per-voice effect) | built (P1) | D2 |
//! | `adsr` | `adsr.rs` | voice modulator | built (P1) | D2 |
//! | `lfo` | `lfo.rs` | voice or global modulator (`scope`) | built (P1; tempo sync in S2a, lane TMP) | D2 |
//! | `reverb` | `reverb.rs` | global processor | built (P1) | FX1 |
//! | `comp` | `comp.rs` | global processor | built (P1) | FX2 |
//!
//! S2a's kinds (docs/phase-s2.md) got the same treatment from lane S0d (freeze F0m): a stub file each, with every
//! dispatch arm below already written, so a module lane edited only its own file. They were hidden from the Add menu,
//! `enth modules` and the generator until lane INT-S2a cleared the flag (2026-11-29, engine 0.4.0).
//!
//! | Kind | File | Role | Status | Lane |
//! | --- | --- | --- | --- | --- |
//! | `dist` | `dist.rs` | voice processor (per-voice effect) | built (S2a) | DST |
//! | `wt` | `wt.rs` | voice processor (generator) | built (S2a), unison included | WT, then UNI |
//! | `ott` | `ott.rs` | global processor | built (S2a) | OTT |
//! | `comb` | `comb.rs` | voice processor (per-voice effect) | built (S2a) | FLT |
//! | `formant` | `formant.rs` | voice processor (per-voice effect) | built (S2a) | FLT |
//! | `mseg` | `mseg.rs` | voice or global modulator (`scope`) | built (S2a) | MSEG |
//! | `chorus` | `chorus.rs` | global processor | built (S2a) | MOD |
//! | `phaser` | `phaser.rs` | global processor | built (S2a) | MOD |
//! | `eq` | `eq.rs` | global processor | built (S2a) | EQ |
//! | `delay` | `delay.rs` | global processor | built (S2a) | DLY |
//! | `ladder` | `ladder.rs` | voice processor (per-voice effect) | built (S2a) | FLT |
//!
//! Kinds after S2a, behind `ModuleSpec::hidden` (accepted by key, listed nowhere until a listing lane lists them):
//!
//! | Kind | File | Role | Status | Lane |
//! | --- | --- | --- | --- | --- |
//! | `vocal` | `vocal.rs` | voice processor (per-voice effect) | built (2026-12-14), hidden | VOX |
//! | `width` | `width.rs` | global processor | built (2026-12-14), hidden | WID |
//! | `reverb_send` | `reverb_send.rs` | global processor | built (2026-12-14), hidden | WID |
//! | `delay_send` | `delay_send.rs` | global processor | built (2026-12-14), hidden | WID |
//! | `spectrum` | `spectrum.rs` | voice processor (generator) | built (2026-12-14), hidden | SPC |
//! | `safety` | `safety.rs` | global processor, run after `master.level` | built (2026-12-14), hidden | SAF |
//! | `glottis` | `glottis.rs` | voice processor (generator) | built (2026-12-15), hidden | GLO |
//! | `partials` | `partials.rs` | voice processor (generator) | built (2026-12-15), hidden | SNP |
//! | `modal` | `modal.rs` | voice processor (per-voice effect) | built (2026-12-15), hidden | RES |
//! | `string` | `string.rs` | voice processor (per-voice effect) | built (2026-12-15), hidden | STR |
//! | `attack` | `attack.rs` | voice processor (generator), plays an asset | built (2026-12-15), hidden | TEX |
//! | `grain` | `grain.rs` | voice processor (generator, stereo), plays an asset | built (2026-12-15), hidden | TEX |
//! | `lag` | `lag.rs` | voice or global modulator (`scope`) | built (2026-12-15), hidden | LAG |
//! | `tract` | `tract.rs` | voice processor (per-voice effect) | built (2026-12-20), hidden | V3F |
//! | `harmonics` | `harmonics.rs` | voice processor (generator) | built (2026-12-20), hidden | MRF |
//!
//! A lane that reworks a kind replaces the body of its own file and keeps the constructor, `Type::new(values: &[f32], cfg:
//! &PrepareCfg) -> Type`, and the role trait implementation(s) (see [`crate::module`] for the rules). Nothing else in
//! the engine changes when a module lands.

pub mod adsr;
// Lane TEX (2026-12-15).
pub mod attack;
pub mod chorus;
pub mod comb;
pub mod comp;
pub mod delay;
pub mod dist;
pub mod eq;
pub mod formant;
pub mod grain;
// Lane GLO (2026-12-15).
pub mod glottis;
pub mod ladder;
// Lane MRF (2026-12-20).
pub mod harmonics;
// Lane LAG (2026-12-15).
pub mod lag;
pub mod lfo;
pub mod modal;
pub mod mseg;
pub mod noise;
// Lane STR (2026-12-15).
pub mod osc;
pub mod ott;
pub mod partials;
pub mod phaser;
pub mod reverb;
pub mod safety;
pub mod spectrum;
pub mod string;
pub mod svf;
// Lane V3F (2026-12-20).
pub mod tract;
pub mod vocal;
pub mod wt;
// Lane WID (2026-12-14).
pub mod delay_send;
pub mod reverb_send;
pub mod width;
// Lane PAD (2026-12-15).
pub mod pad;

#[cfg(test)]
pub(crate) mod pair_test;

use enth_patch::{ModuleKind, Rate};

pub use adsr::Adsr;
pub use chorus::Chorus;
pub use comb::Comb;
pub use comp::Comp;
pub use delay::Delay;
pub use dist::Dist;
pub use eq::Eq;
pub use formant::Formant;
pub use glottis::Glottis;
pub use harmonics::Harmonics;
pub use ladder::Ladder;
pub use lag::Lag;
pub use lfo::Lfo;
pub use modal::Modal;
pub use mseg::Mseg;
pub use noise::Noise;
pub use osc::Osc;
pub use ott::Ott;
pub use pad::Pad;
pub use partials::Partials;
pub use phaser::Phaser;
pub use reverb::Reverb;
pub use safety::Safety;
pub use spectrum::Spectrum;
pub use string::StringLoop;
// Lane TEX (2026-12-15).
pub use attack::Attack;
pub use grain::Grain;
pub use svf::Svf;
pub use tract::Tract;
pub use vocal::Vocal;
// Lane WID (2026-12-14).
pub use delay_send::DelaySend;
pub use reverb_send::ReverbSend;
pub use width::Width;
pub use wt::Wt;

use crate::module::{
    GlobalCx, GlobalModCx, GlobalModulator, GlobalProcessor, GlobalStart, PrepareCfg, Role,
    VoiceCx, VoiceIdx, VoiceModCx, VoiceModulator, VoiceProcessor, VoiceStart,
};

/// A prepared module, by role. Built by [`ModuleImpl::new`]; the plan compiler sorts the variants into its
/// per-role lists, so the segment loop dispatches without ever meeting a module in the wrong role.
#[allow(
    clippy::large_enum_variant,
    reason = "one value per module, stored in the plan's Vecs; boxing would add an indirection to every dispatch"
)]
#[derive(Clone)]
pub enum ModuleImpl {
    /// Generators and per-voice effects.
    VoiceProcessor(VoiceProcessorImpl),
    /// Envelopes and voice LFOs.
    VoiceModulator(VoiceModulatorImpl),
    /// Global LFOs.
    GlobalModulator(GlobalModulatorImpl),
    /// Global effects.
    GlobalProcessor(GlobalProcessorImpl),
}

/// The voice processors.
#[allow(
    clippy::large_enum_variant,
    reason = "one value per module, stored in the plan's Vecs; boxing would add an indirection to every dispatch"
)]
#[derive(Clone)]
pub enum VoiceProcessorImpl {
    /// `osc`.
    Osc(Osc),
    /// `noise`.
    Noise(Noise),
    /// `svf`.
    Svf(Svf),
    /// `dist` (S2a, reserved).
    Dist(Dist),
    /// `wt` (S2a, reserved).
    Wt(Wt),
    /// `comb` (S2a, reserved).
    Comb(Comb),
    /// `formant` (S2a, reserved).
    Formant(Formant),
    /// `ladder` (S2a, reserved).
    Ladder(Ladder),
    /// `vocal` (lane VOX, hidden).
    Vocal(Vocal),
    /// `spectrum` (lane SPC, hidden).
    Spectrum(Spectrum),
    /// `glottis` (lane GLO, hidden).
    Glottis(Glottis),
    /// `partials` (lane SNP, hidden).
    Partials(Partials),
    /// `modal` (lane RES, hidden).
    Modal(Modal),
    /// `pad` (lane PAD, hidden).
    Pad(Pad),
    /// `string` (lane STR, hidden).
    String(StringLoop),
    /// `attack` (lane TEX, hidden; plays an asset).
    Attack(Attack),
    /// `grain` (lane TEX, hidden; plays an asset; stereo).
    Grain(Grain),
    /// `tract` (lane V3F, hidden).
    Tract(Tract),
    /// `harmonics` (lane MRF, hidden).
    Harmonics(Harmonics),
}

/// The voice modulators.
#[allow(
    clippy::large_enum_variant,
    reason = "one value per module, stored in the plan's Vecs; boxing would add an indirection to every dispatch"
)]
#[derive(Clone)]
pub enum VoiceModulatorImpl {
    /// `adsr`.
    Adsr(Adsr),
    /// `lfo` with `scope = voice`.
    Lfo(Lfo),
    /// `mseg` with `scope = voice`.
    Mseg(Mseg),
    /// `lag` with `scope = voice` (lane LAG, hidden).
    Lag(Lag),
}

/// The global modulators.
#[allow(
    clippy::large_enum_variant,
    reason = "one value per module, stored in the plan's Vecs; boxing would add an indirection to every dispatch"
)]
#[derive(Clone)]
pub enum GlobalModulatorImpl {
    /// `lfo` with `scope = global`.
    Lfo(Lfo),
    /// `mseg` with `scope = global`.
    Mseg(Mseg),
    /// `lag` with `scope = global` (lane LAG, hidden).
    Lag(Lag),
}

/// The global processors.
#[allow(
    clippy::large_enum_variant,
    reason = "one value per module, stored in the plan's Vecs; boxing would add an indirection to every dispatch"
)]
#[derive(Clone)]
pub enum GlobalProcessorImpl {
    /// `reverb`.
    Reverb(Reverb),
    /// `comp`.
    Comp(Comp),
    /// `ott` (S2a, reserved).
    Ott(Ott),
    /// `chorus` (S2a, reserved).
    Chorus(Chorus),
    /// `phaser` (S2a, reserved).
    Phaser(Phaser),
    /// `eq` (S2a, reserved).
    Eq(Eq),
    /// `delay` (S2a, reserved).
    Delay(Delay),
    /// `width` (lane WID, hidden).
    Width(Width),
    /// `reverb_send` (lane WID, hidden).
    ReverbSend(ReverbSend),
    /// `delay_send` (lane WID, hidden).
    DelaySend(DelaySend),
    /// `safety` (lane SAF, hidden): the plan runs it after `master.level`.
    Safety(Safety),
}

impl ModuleImpl {
    /// Prepare a module of `kind` from its patch `values` (one per parameter, in spec order, valid for their specs)
    /// and `cfg`. This is the constructor and the only place that may allocate. The role follows the kind, except
    /// that an `lfo` is a voice or a global modulator by its structural `scope` parameter.
    ///
    /// The `match` is exhaustive on purpose: a new `ModuleKind` does not compile until it has an implementation.
    #[must_use]
    pub fn new(kind: ModuleKind, values: &[f32], cfg: &PrepareCfg) -> ModuleImpl {
        match kind {
            ModuleKind::Osc => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Osc(Osc::new(values, cfg)))
            }
            ModuleKind::Noise => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Noise(Noise::new(values, cfg)))
            }
            ModuleKind::Svf => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Svf(Svf::new(values, cfg)))
            }
            ModuleKind::Adsr => {
                ModuleImpl::VoiceModulator(VoiceModulatorImpl::Adsr(Adsr::new(values, cfg)))
            }
            ModuleKind::Lfo => match kind.rate(values) {
                Rate::Voice => {
                    ModuleImpl::VoiceModulator(VoiceModulatorImpl::Lfo(Lfo::new(values, cfg)))
                }
                Rate::Global => {
                    ModuleImpl::GlobalModulator(GlobalModulatorImpl::Lfo(Lfo::new(values, cfg)))
                }
            },
            ModuleKind::Reverb => {
                ModuleImpl::GlobalProcessor(GlobalProcessorImpl::Reverb(Reverb::new(values, cfg)))
            }
            ModuleKind::Comp => {
                ModuleImpl::GlobalProcessor(GlobalProcessorImpl::Comp(Comp::new(values, cfg)))
            }
            ModuleKind::Dist => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Dist(Dist::new(values, cfg)))
            }
            ModuleKind::Wt => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Wt(Wt::new(values, cfg)))
            }
            ModuleKind::Comb => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Comb(Comb::new(values, cfg)))
            }
            ModuleKind::Formant => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Formant(Formant::new(values, cfg)))
            }
            ModuleKind::Ladder => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Ladder(Ladder::new(values, cfg)))
            }
            ModuleKind::Vocal => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Vocal(Vocal::new(values, cfg)))
            }
            ModuleKind::Spectrum => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Spectrum(Spectrum::new(values, cfg)))
            }
            ModuleKind::Glottis => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Glottis(Glottis::new(values, cfg)))
            }
            ModuleKind::Partials => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Partials(Partials::new(values, cfg)))
            }
            ModuleKind::Modal => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Modal(Modal::new(values, cfg)))
            }
            ModuleKind::Pad => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Pad(Pad::new(values, cfg)))
            }
            ModuleKind::Attack => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Attack(Attack::new(values, cfg)))
            }
            ModuleKind::Grain => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Grain(Grain::new(values, cfg)))
            }
            ModuleKind::Harmonics => ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Harmonics(
                Harmonics::new(values, cfg),
            )),
            ModuleKind::String => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::String(StringLoop::new(values, cfg)))
            }
            ModuleKind::Tract => {
                ModuleImpl::VoiceProcessor(VoiceProcessorImpl::Tract(Tract::new(values, cfg)))
            }
            ModuleKind::Mseg => match kind.rate(values) {
                Rate::Voice => {
                    ModuleImpl::VoiceModulator(VoiceModulatorImpl::Mseg(Mseg::new(values, cfg)))
                }
                Rate::Global => {
                    ModuleImpl::GlobalModulator(GlobalModulatorImpl::Mseg(Mseg::new(values, cfg)))
                }
            },
            ModuleKind::Ott => {
                ModuleImpl::GlobalProcessor(GlobalProcessorImpl::Ott(Ott::new(values, cfg)))
            }
            ModuleKind::Chorus => {
                ModuleImpl::GlobalProcessor(GlobalProcessorImpl::Chorus(Chorus::new(values, cfg)))
            }
            ModuleKind::Phaser => {
                ModuleImpl::GlobalProcessor(GlobalProcessorImpl::Phaser(Phaser::new(values, cfg)))
            }
            ModuleKind::Eq => {
                ModuleImpl::GlobalProcessor(GlobalProcessorImpl::Eq(Eq::new(values, cfg)))
            }
            ModuleKind::Delay => {
                ModuleImpl::GlobalProcessor(GlobalProcessorImpl::Delay(Delay::new(values, cfg)))
            }
            ModuleKind::Width => {
                ModuleImpl::GlobalProcessor(GlobalProcessorImpl::Width(Width::new(values, cfg)))
            }
            ModuleKind::ReverbSend => ModuleImpl::GlobalProcessor(GlobalProcessorImpl::ReverbSend(
                ReverbSend::new(values, cfg),
            )),
            ModuleKind::DelaySend => ModuleImpl::GlobalProcessor(GlobalProcessorImpl::DelaySend(
                DelaySend::new(values, cfg),
            )),
            ModuleKind::Safety => {
                ModuleImpl::GlobalProcessor(GlobalProcessorImpl::Safety(Safety::new(values, cfg)))
            }
            ModuleKind::Lag => match kind.rate(values) {
                Rate::Voice => {
                    ModuleImpl::VoiceModulator(VoiceModulatorImpl::Lag(Lag::new(values, cfg)))
                }
                Rate::Global => {
                    ModuleImpl::GlobalModulator(GlobalModulatorImpl::Lag(Lag::new(values, cfg)))
                }
            },
        }
    }

    /// The catalogue kind this implements.
    #[must_use]
    pub fn kind(&self) -> ModuleKind {
        match self {
            ModuleImpl::VoiceProcessor(m) => m.kind(),
            ModuleImpl::VoiceModulator(m) => m.kind(),
            ModuleImpl::GlobalModulator(m) => m.kind(),
            ModuleImpl::GlobalProcessor(m) => m.kind(),
        }
    }

    /// The role.
    #[must_use]
    pub fn role(&self) -> Role {
        match self {
            ModuleImpl::VoiceProcessor(_) => Role::VoiceProcessor,
            ModuleImpl::VoiceModulator(_) => Role::VoiceModulator,
            ModuleImpl::GlobalModulator(_) => Role::GlobalModulator,
            ModuleImpl::GlobalProcessor(_) => Role::GlobalProcessor,
        }
    }

    /// Copy `other`'s state if it is the same role and kind (for the plan swap, lane S2b); `false` otherwise.
    /// No allocation.
    pub fn copy_state_from(&mut self, other: &ModuleImpl) -> bool {
        match (self, other) {
            (ModuleImpl::VoiceProcessor(a), ModuleImpl::VoiceProcessor(b)) => a.copy_state(b),
            (ModuleImpl::VoiceModulator(a), ModuleImpl::VoiceModulator(b)) => a.copy_state(b),
            (ModuleImpl::GlobalModulator(a), ModuleImpl::GlobalModulator(b)) => a.copy_state(b),
            (ModuleImpl::GlobalProcessor(a), ModuleImpl::GlobalProcessor(b)) => a.copy_state(b),
            _ => false,
        }
    }

    /// Take `other`'s state, as an instant plan swap does (P1b lane E+): global processors move it
    /// ([`GlobalProcessor::take_state_from`]), the other roles copy. `other` must not run again. `false` (nothing
    /// taken) for another role or kind. No allocation.
    pub fn take_state_from(&mut self, other: &mut ModuleImpl) -> bool {
        match (self, other) {
            (ModuleImpl::GlobalProcessor(a), ModuleImpl::GlobalProcessor(b)) => a.take_state(b),
            (a, b) => a.copy_state_from(b),
        }
    }

    /// The number of subnormal values in the module's state.
    #[must_use]
    pub fn subnormals(&self) -> usize {
        match self {
            ModuleImpl::VoiceProcessor(m) => m.subnormals(),
            ModuleImpl::VoiceModulator(m) => m.subnormals(),
            ModuleImpl::GlobalModulator(m) => m.subnormals(),
            ModuleImpl::GlobalProcessor(m) => m.subnormals(),
        }
    }
}

impl VoiceProcessorImpl {
    /// Whether this generator makes a stereo signal per voice (lane UNI: a `wt` with `unison` ≥ 2; lane PAD: a `pad`).
    /// In a plan with the stereo voice path it is given a right channel (`VoiceCx::io_r`); every other module is mono.
    #[must_use]
    pub fn is_stereo(&self) -> bool {
        match self {
            VoiceProcessorImpl::Wt(wt) => wt.is_stereo(),
            VoiceProcessorImpl::Pad(pad) => pad.is_stereo(),
            // Lane TEX: a `grain` pans each grain.
            VoiceProcessorImpl::Grain(grain) => grain.is_stereo(),
            _ => false,
        }
    }

    /// A key of the noise this generator plays (lane PAD: a `pad`'s random phases and bin layout,
    /// [`Pad::texture`]); 0 for every other module. A change of it between two plans is a structural edit that the
    /// swap crossfades, as a change of [`copies`](Self::copies) is.
    #[must_use]
    pub fn texture(&self) -> u64 {
        match self {
            VoiceProcessorImpl::Pad(pad) => pad.texture(),
            // Lane TEX: the asset an `attack` or a `grain` plays.
            VoiceProcessorImpl::Attack(m) => m.texture(),
            VoiceProcessorImpl::Grain(m) => m.texture(),
            _ => 0,
        }
    }

    /// Give a kind that plays an asset ([`ModuleKind::takes_asset`]) the asset its module is bound to (lane TEX):
    /// the plan calls it when it compiles, off the audio thread. Every other module ignores it.
    pub fn attach(&mut self, asset: Option<&enth_patch::Asset>) {
        match self {
            VoiceProcessorImpl::Attack(m) => m.attach(asset),
            VoiceProcessorImpl::Grain(m) => m.attach(asset),
            _ => {}
        }
    }

    /// How many copies of its signal this generator renders per voice: a `wt`'s `unison`, 1 for every other module.
    /// A change of it between two plans is a structural edit that the swap crossfades.
    #[must_use]
    pub fn copies(&self) -> usize {
        match self {
            VoiceProcessorImpl::Wt(wt) => wt.copies(),
            _ => 1,
        }
    }

    /// The catalogue kind.
    #[must_use]
    pub fn kind(&self) -> ModuleKind {
        match self {
            VoiceProcessorImpl::Osc(_) => ModuleKind::Osc,
            VoiceProcessorImpl::Noise(_) => ModuleKind::Noise,
            VoiceProcessorImpl::Svf(_) => ModuleKind::Svf,
            VoiceProcessorImpl::Dist(_) => ModuleKind::Dist,
            VoiceProcessorImpl::Wt(_) => ModuleKind::Wt,
            VoiceProcessorImpl::Comb(_) => ModuleKind::Comb,
            VoiceProcessorImpl::Formant(_) => ModuleKind::Formant,
            VoiceProcessorImpl::Ladder(_) => ModuleKind::Ladder,
            VoiceProcessorImpl::Vocal(_) => ModuleKind::Vocal,
            VoiceProcessorImpl::Spectrum(_) => ModuleKind::Spectrum,
            VoiceProcessorImpl::Glottis(_) => ModuleKind::Glottis,
            VoiceProcessorImpl::Partials(_) => ModuleKind::Partials,
            VoiceProcessorImpl::Modal(_) => ModuleKind::Modal,
            VoiceProcessorImpl::Pad(_) => ModuleKind::Pad,
            VoiceProcessorImpl::String(_) => ModuleKind::String,
            VoiceProcessorImpl::Attack(_) => ModuleKind::Attack,
            VoiceProcessorImpl::Grain(_) => ModuleKind::Grain,
            VoiceProcessorImpl::Tract(_) => ModuleKind::Tract,
            VoiceProcessorImpl::Harmonics(_) => ModuleKind::Harmonics,
        }
    }

    /// Copy state from the same kind; `false` (and nothing copied) for another kind.
    pub fn copy_state(&mut self, other: &Self) -> bool {
        match (self, other) {
            (VoiceProcessorImpl::Osc(a), VoiceProcessorImpl::Osc(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Noise(a), VoiceProcessorImpl::Noise(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Svf(a), VoiceProcessorImpl::Svf(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Dist(a), VoiceProcessorImpl::Dist(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Wt(a), VoiceProcessorImpl::Wt(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Comb(a), VoiceProcessorImpl::Comb(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Formant(a), VoiceProcessorImpl::Formant(b)) => {
                a.copy_state_from(b);
            }
            (VoiceProcessorImpl::Ladder(a), VoiceProcessorImpl::Ladder(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Vocal(a), VoiceProcessorImpl::Vocal(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Spectrum(a), VoiceProcessorImpl::Spectrum(b)) => {
                a.copy_state_from(b);
            }
            (VoiceProcessorImpl::Glottis(a), VoiceProcessorImpl::Glottis(b)) => {
                a.copy_state_from(b);
            }
            (VoiceProcessorImpl::Partials(a), VoiceProcessorImpl::Partials(b)) => {
                a.copy_state_from(b);
            }
            (VoiceProcessorImpl::Modal(a), VoiceProcessorImpl::Modal(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Pad(a), VoiceProcessorImpl::Pad(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::String(a), VoiceProcessorImpl::String(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Attack(a), VoiceProcessorImpl::Attack(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Grain(a), VoiceProcessorImpl::Grain(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Tract(a), VoiceProcessorImpl::Tract(b)) => a.copy_state_from(b),
            (VoiceProcessorImpl::Harmonics(a), VoiceProcessorImpl::Harmonics(b)) => {
                a.copy_state_from(b);
            }
            _ => return false,
        }
        true
    }

    /// See [`VoiceProcessor::start_voice`].
    pub fn start_voice(&mut self, start: &VoiceStart<'_>) {
        match self {
            VoiceProcessorImpl::Osc(m) => m.start_voice(start),
            VoiceProcessorImpl::Noise(m) => m.start_voice(start),
            VoiceProcessorImpl::Svf(m) => m.start_voice(start),
            VoiceProcessorImpl::Dist(m) => m.start_voice(start),
            VoiceProcessorImpl::Wt(m) => m.start_voice(start),
            VoiceProcessorImpl::Comb(m) => m.start_voice(start),
            VoiceProcessorImpl::Formant(m) => m.start_voice(start),
            VoiceProcessorImpl::Ladder(m) => m.start_voice(start),
            VoiceProcessorImpl::Vocal(m) => m.start_voice(start),
            VoiceProcessorImpl::Spectrum(m) => m.start_voice(start),
            VoiceProcessorImpl::Glottis(m) => m.start_voice(start),
            VoiceProcessorImpl::Partials(m) => m.start_voice(start),
            VoiceProcessorImpl::Modal(m) => m.start_voice(start),
            VoiceProcessorImpl::Pad(m) => m.start_voice(start),
            VoiceProcessorImpl::String(m) => m.start_voice(start),
            VoiceProcessorImpl::Attack(m) => m.start_voice(start),
            VoiceProcessorImpl::Grain(m) => m.start_voice(start),
            VoiceProcessorImpl::Tract(m) => m.start_voice(start),
            VoiceProcessorImpl::Harmonics(m) => m.start_voice(start),
        }
    }

    /// See [`VoiceProcessor::process`].
    pub fn process(&mut self, cx: &mut VoiceCx<'_>) {
        match self {
            VoiceProcessorImpl::Osc(m) => m.process(cx),
            VoiceProcessorImpl::Noise(m) => m.process(cx),
            VoiceProcessorImpl::Svf(m) => m.process(cx),
            VoiceProcessorImpl::Dist(m) => m.process(cx),
            VoiceProcessorImpl::Wt(m) => m.process(cx),
            VoiceProcessorImpl::Comb(m) => m.process(cx),
            VoiceProcessorImpl::Formant(m) => m.process(cx),
            VoiceProcessorImpl::Ladder(m) => m.process(cx),
            VoiceProcessorImpl::Vocal(m) => m.process(cx),
            VoiceProcessorImpl::Spectrum(m) => m.process(cx),
            VoiceProcessorImpl::Glottis(m) => m.process(cx),
            VoiceProcessorImpl::Partials(m) => m.process(cx),
            VoiceProcessorImpl::Modal(m) => m.process(cx),
            VoiceProcessorImpl::Pad(m) => m.process(cx),
            VoiceProcessorImpl::String(m) => m.process(cx),
            VoiceProcessorImpl::Attack(m) => m.process(cx),
            VoiceProcessorImpl::Grain(m) => m.process(cx),
            VoiceProcessorImpl::Tract(m) => m.process(cx),
            VoiceProcessorImpl::Harmonics(m) => m.process(cx),
        }
    }

    /// See [`VoiceProcessor::process_pair`]: this module and its right-channel twin `right_twin` (the same kind: a
    /// stereo plan builds it from the same patch values; any other pairing runs the two as plain `process` calls).
    pub fn process_pair(
        &mut self,
        right_twin: &mut VoiceProcessorImpl,
        left: &mut VoiceCx<'_>,
        right: &mut VoiceCx<'_>,
    ) {
        match (self, right_twin) {
            (VoiceProcessorImpl::Dist(l), VoiceProcessorImpl::Dist(r)) => {
                VoiceProcessor::process_pair(l, r, left, right);
            }
            (VoiceProcessorImpl::Ladder(l), VoiceProcessorImpl::Ladder(r)) => {
                VoiceProcessor::process_pair(l, r, left, right);
            }
            (VoiceProcessorImpl::Formant(l), VoiceProcessorImpl::Formant(r)) => {
                VoiceProcessor::process_pair(l, r, left, right);
            }
            (l, r) => {
                l.process(left);
                r.process(right);
            }
        }
    }

    /// See [`VoiceProcessor::subnormals`].
    #[must_use]
    pub fn subnormals(&self) -> usize {
        match self {
            VoiceProcessorImpl::Osc(m) => m.subnormals(),
            VoiceProcessorImpl::Noise(m) => m.subnormals(),
            VoiceProcessorImpl::Svf(m) => m.subnormals(),
            VoiceProcessorImpl::Dist(m) => m.subnormals(),
            VoiceProcessorImpl::Wt(m) => m.subnormals(),
            VoiceProcessorImpl::Comb(m) => m.subnormals(),
            VoiceProcessorImpl::Formant(m) => m.subnormals(),
            VoiceProcessorImpl::Ladder(m) => m.subnormals(),
            VoiceProcessorImpl::Vocal(m) => m.subnormals(),
            VoiceProcessorImpl::Spectrum(m) => m.subnormals(),
            VoiceProcessorImpl::Glottis(m) => m.subnormals(),
            VoiceProcessorImpl::Partials(m) => m.subnormals(),
            VoiceProcessorImpl::Modal(m) => m.subnormals(),
            VoiceProcessorImpl::Pad(m) => m.subnormals(),
            VoiceProcessorImpl::String(m) => m.subnormals(),
            VoiceProcessorImpl::Attack(m) => m.subnormals(),
            VoiceProcessorImpl::Grain(m) => m.subnormals(),
            VoiceProcessorImpl::Tract(m) => m.subnormals(),
            VoiceProcessorImpl::Harmonics(m) => m.subnormals(),
        }
    }
}

impl VoiceModulatorImpl {
    /// The catalogue kind.
    #[must_use]
    pub fn kind(&self) -> ModuleKind {
        match self {
            VoiceModulatorImpl::Adsr(_) => ModuleKind::Adsr,
            VoiceModulatorImpl::Lfo(_) => ModuleKind::Lfo,
            VoiceModulatorImpl::Mseg(_) => ModuleKind::Mseg,
            VoiceModulatorImpl::Lag(_) => ModuleKind::Lag,
        }
    }

    /// Copy state from the same kind; `false` (and nothing copied) for another kind.
    pub fn copy_state(&mut self, other: &Self) -> bool {
        match (self, other) {
            (VoiceModulatorImpl::Adsr(a), VoiceModulatorImpl::Adsr(b)) => {
                VoiceModulator::copy_state_from(a, b);
            }
            (VoiceModulatorImpl::Lfo(a), VoiceModulatorImpl::Lfo(b)) => {
                VoiceModulator::copy_state_from(a, b);
            }
            (VoiceModulatorImpl::Mseg(a), VoiceModulatorImpl::Mseg(b)) => {
                VoiceModulator::copy_state_from(a, b);
            }
            (VoiceModulatorImpl::Lag(a), VoiceModulatorImpl::Lag(b)) => {
                VoiceModulator::copy_state_from(a, b);
            }
            _ => return false,
        }
        true
    }

    /// See [`VoiceModulator::start_voice`].
    pub fn start_voice(&mut self, start: &VoiceStart<'_>) {
        match self {
            VoiceModulatorImpl::Adsr(m) => VoiceModulator::start_voice(m, start),
            VoiceModulatorImpl::Lfo(m) => VoiceModulator::start_voice(m, start),
            VoiceModulatorImpl::Mseg(m) => VoiceModulator::start_voice(m, start),
            VoiceModulatorImpl::Lag(m) => VoiceModulator::start_voice(m, start),
        }
    }

    /// See [`VoiceModulator::tick`].
    pub fn tick(&mut self, cx: &mut VoiceModCx<'_>) {
        match self {
            VoiceModulatorImpl::Adsr(m) => VoiceModulator::tick(m, cx),
            VoiceModulatorImpl::Lfo(m) => VoiceModulator::tick(m, cx),
            VoiceModulatorImpl::Mseg(m) => VoiceModulator::tick(m, cx),
            VoiceModulatorImpl::Lag(m) => VoiceModulator::tick(m, cx),
        }
    }

    /// See [`VoiceModulator::voice_finished`].
    #[must_use]
    pub fn voice_finished(&self, v: VoiceIdx) -> bool {
        match self {
            VoiceModulatorImpl::Adsr(m) => m.voice_finished(v),
            VoiceModulatorImpl::Lfo(m) => m.voice_finished(v),
            VoiceModulatorImpl::Mseg(m) => m.voice_finished(v),
            VoiceModulatorImpl::Lag(m) => m.voice_finished(v),
        }
    }

    /// See [`VoiceModulator::subnormals`].
    #[must_use]
    pub fn subnormals(&self) -> usize {
        match self {
            VoiceModulatorImpl::Adsr(m) => VoiceModulator::subnormals(m),
            VoiceModulatorImpl::Lfo(m) => VoiceModulator::subnormals(m),
            VoiceModulatorImpl::Mseg(m) => VoiceModulator::subnormals(m),
            VoiceModulatorImpl::Lag(m) => VoiceModulator::subnormals(m),
        }
    }
}

impl GlobalModulatorImpl {
    /// The catalogue kind.
    #[must_use]
    pub fn kind(&self) -> ModuleKind {
        match self {
            GlobalModulatorImpl::Lfo(_) => ModuleKind::Lfo,
            GlobalModulatorImpl::Mseg(_) => ModuleKind::Mseg,
            GlobalModulatorImpl::Lag(_) => ModuleKind::Lag,
        }
    }

    /// Copy state from the same kind.
    pub fn copy_state(&mut self, other: &Self) -> bool {
        match (self, other) {
            (GlobalModulatorImpl::Lfo(a), GlobalModulatorImpl::Lfo(b)) => {
                GlobalModulator::copy_state_from(a, b);
            }
            (GlobalModulatorImpl::Mseg(a), GlobalModulatorImpl::Mseg(b)) => {
                GlobalModulator::copy_state_from(a, b);
            }
            (GlobalModulatorImpl::Lag(a), GlobalModulatorImpl::Lag(b)) => {
                GlobalModulator::copy_state_from(a, b);
            }
            _ => return false,
        }
        true
    }

    /// See [`GlobalModulator::reset`].
    pub fn reset(&mut self, start: &GlobalStart<'_>) {
        match self {
            GlobalModulatorImpl::Lfo(m) => GlobalModulator::reset(m, start),
            GlobalModulatorImpl::Mseg(m) => GlobalModulator::reset(m, start),
            GlobalModulatorImpl::Lag(m) => GlobalModulator::reset(m, start),
        }
    }

    /// See [`GlobalModulator::keys`].
    pub fn keys(&mut self, held: bool, phrase_start: bool) {
        match self {
            GlobalModulatorImpl::Lfo(m) => GlobalModulator::keys(m, held, phrase_start),
            GlobalModulatorImpl::Mseg(m) => GlobalModulator::keys(m, held, phrase_start),
            GlobalModulatorImpl::Lag(m) => GlobalModulator::keys(m, held, phrase_start),
        }
    }

    /// See [`GlobalModulator::tick`].
    pub fn tick(&mut self, cx: &mut GlobalModCx<'_>) -> f32 {
        match self {
            GlobalModulatorImpl::Lfo(m) => GlobalModulator::tick(m, cx),
            GlobalModulatorImpl::Mseg(m) => GlobalModulator::tick(m, cx),
            GlobalModulatorImpl::Lag(m) => GlobalModulator::tick(m, cx),
        }
    }

    /// See [`GlobalModulator::subnormals`].
    #[must_use]
    pub fn subnormals(&self) -> usize {
        match self {
            GlobalModulatorImpl::Lfo(m) => GlobalModulator::subnormals(m),
            GlobalModulatorImpl::Mseg(m) => GlobalModulator::subnormals(m),
            GlobalModulatorImpl::Lag(m) => GlobalModulator::subnormals(m),
        }
    }
}

impl GlobalProcessorImpl {
    /// The safety stage, if this is one (its reading and ceiling, for [`crate::Engine::safety`]).
    #[must_use]
    pub fn as_safety(&self) -> Option<&Safety> {
        match self {
            GlobalProcessorImpl::Safety(m) => Some(m),
            _ => None,
        }
    }

    /// The catalogue kind.
    #[must_use]
    pub fn kind(&self) -> ModuleKind {
        match self {
            GlobalProcessorImpl::Reverb(_) => ModuleKind::Reverb,
            GlobalProcessorImpl::Comp(_) => ModuleKind::Comp,
            GlobalProcessorImpl::Ott(_) => ModuleKind::Ott,
            GlobalProcessorImpl::Chorus(_) => ModuleKind::Chorus,
            GlobalProcessorImpl::Phaser(_) => ModuleKind::Phaser,
            GlobalProcessorImpl::Eq(_) => ModuleKind::Eq,
            GlobalProcessorImpl::Delay(_) => ModuleKind::Delay,
            GlobalProcessorImpl::Width(_) => ModuleKind::Width,
            GlobalProcessorImpl::ReverbSend(_) => ModuleKind::ReverbSend,
            GlobalProcessorImpl::DelaySend(_) => ModuleKind::DelaySend,
            GlobalProcessorImpl::Safety(_) => ModuleKind::Safety,
        }
    }

    /// Copy state from the same kind; `false` (and nothing copied) for another kind.
    pub fn copy_state(&mut self, other: &Self) -> bool {
        match (self, other) {
            (GlobalProcessorImpl::Reverb(a), GlobalProcessorImpl::Reverb(b)) => {
                a.copy_state_from(b);
            }
            (GlobalProcessorImpl::Comp(a), GlobalProcessorImpl::Comp(b)) => a.copy_state_from(b),
            (GlobalProcessorImpl::Ott(a), GlobalProcessorImpl::Ott(b)) => a.copy_state_from(b),
            (GlobalProcessorImpl::Chorus(a), GlobalProcessorImpl::Chorus(b)) => {
                a.copy_state_from(b);
            }
            (GlobalProcessorImpl::Phaser(a), GlobalProcessorImpl::Phaser(b)) => {
                a.copy_state_from(b);
            }
            (GlobalProcessorImpl::Eq(a), GlobalProcessorImpl::Eq(b)) => a.copy_state_from(b),
            (GlobalProcessorImpl::Delay(a), GlobalProcessorImpl::Delay(b)) => a.copy_state_from(b),
            (GlobalProcessorImpl::Width(a), GlobalProcessorImpl::Width(b)) => a.copy_state_from(b),
            (GlobalProcessorImpl::ReverbSend(a), GlobalProcessorImpl::ReverbSend(b)) => {
                a.copy_state_from(b);
            }
            (GlobalProcessorImpl::DelaySend(a), GlobalProcessorImpl::DelaySend(b)) => {
                a.copy_state_from(b);
            }
            (GlobalProcessorImpl::Safety(a), GlobalProcessorImpl::Safety(b)) => {
                a.copy_state_from(b);
            }
            _ => return false,
        }
        true
    }

    /// Take the state of the same kind from `other`, which is never run again (see
    /// [`GlobalProcessor::take_state_from`]); `false` (and nothing taken) for another kind.
    pub fn take_state(&mut self, other: &mut Self) -> bool {
        match (self, other) {
            (GlobalProcessorImpl::Reverb(a), GlobalProcessorImpl::Reverb(b)) => {
                a.take_state_from(b);
            }
            (GlobalProcessorImpl::Comp(a), GlobalProcessorImpl::Comp(b)) => a.take_state_from(b),
            (GlobalProcessorImpl::Ott(a), GlobalProcessorImpl::Ott(b)) => a.take_state_from(b),
            (GlobalProcessorImpl::Chorus(a), GlobalProcessorImpl::Chorus(b)) => {
                a.take_state_from(b);
            }
            (GlobalProcessorImpl::Phaser(a), GlobalProcessorImpl::Phaser(b)) => {
                a.take_state_from(b);
            }
            (GlobalProcessorImpl::Eq(a), GlobalProcessorImpl::Eq(b)) => a.take_state_from(b),
            (GlobalProcessorImpl::Delay(a), GlobalProcessorImpl::Delay(b)) => a.take_state_from(b),
            (GlobalProcessorImpl::Width(a), GlobalProcessorImpl::Width(b)) => a.take_state_from(b),
            (GlobalProcessorImpl::ReverbSend(a), GlobalProcessorImpl::ReverbSend(b)) => {
                a.take_state_from(b);
            }
            (GlobalProcessorImpl::DelaySend(a), GlobalProcessorImpl::DelaySend(b)) => {
                a.take_state_from(b);
            }
            (GlobalProcessorImpl::Safety(a), GlobalProcessorImpl::Safety(b)) => {
                a.take_state_from(b);
            }
            _ => return false,
        }
        true
    }

    /// See [`GlobalProcessor::reset`].
    pub fn reset(&mut self, start: &GlobalStart<'_>) {
        match self {
            GlobalProcessorImpl::Reverb(m) => m.reset(start),
            GlobalProcessorImpl::Comp(m) => m.reset(start),
            GlobalProcessorImpl::Ott(m) => m.reset(start),
            GlobalProcessorImpl::Chorus(m) => m.reset(start),
            GlobalProcessorImpl::Phaser(m) => m.reset(start),
            GlobalProcessorImpl::Eq(m) => m.reset(start),
            GlobalProcessorImpl::Delay(m) => m.reset(start),
            GlobalProcessorImpl::Width(m) => m.reset(start),
            GlobalProcessorImpl::ReverbSend(m) => m.reset(start),
            GlobalProcessorImpl::DelaySend(m) => m.reset(start),
            GlobalProcessorImpl::Safety(m) => m.reset(start),
        }
    }

    /// See [`GlobalProcessor::process`].
    pub fn process(&mut self, cx: &mut GlobalCx<'_>) {
        match self {
            GlobalProcessorImpl::Reverb(m) => m.process(cx),
            GlobalProcessorImpl::Comp(m) => m.process(cx),
            GlobalProcessorImpl::Ott(m) => m.process(cx),
            GlobalProcessorImpl::Chorus(m) => m.process(cx),
            GlobalProcessorImpl::Phaser(m) => m.process(cx),
            GlobalProcessorImpl::Eq(m) => m.process(cx),
            GlobalProcessorImpl::Delay(m) => m.process(cx),
            GlobalProcessorImpl::Width(m) => m.process(cx),
            GlobalProcessorImpl::ReverbSend(m) => m.process(cx),
            GlobalProcessorImpl::DelaySend(m) => m.process(cx),
            GlobalProcessorImpl::Safety(m) => m.process(cx),
        }
    }

    /// See [`GlobalProcessor::is_silent`].
    #[must_use]
    pub fn is_silent(&self) -> bool {
        match self {
            GlobalProcessorImpl::Reverb(m) => m.is_silent(),
            GlobalProcessorImpl::Comp(m) => m.is_silent(),
            GlobalProcessorImpl::Ott(m) => m.is_silent(),
            GlobalProcessorImpl::Chorus(m) => m.is_silent(),
            GlobalProcessorImpl::Phaser(m) => m.is_silent(),
            GlobalProcessorImpl::Eq(m) => m.is_silent(),
            GlobalProcessorImpl::Delay(m) => m.is_silent(),
            GlobalProcessorImpl::Width(m) => m.is_silent(),
            GlobalProcessorImpl::ReverbSend(m) => m.is_silent(),
            GlobalProcessorImpl::DelaySend(m) => m.is_silent(),
            GlobalProcessorImpl::Safety(m) => m.is_silent(),
        }
    }

    /// See [`GlobalProcessor::subnormals`].
    #[must_use]
    pub fn subnormals(&self) -> usize {
        match self {
            GlobalProcessorImpl::Reverb(m) => m.subnormals(),
            GlobalProcessorImpl::Comp(m) => m.subnormals(),
            GlobalProcessorImpl::Ott(m) => m.subnormals(),
            GlobalProcessorImpl::Chorus(m) => m.subnormals(),
            GlobalProcessorImpl::Phaser(m) => m.subnormals(),
            GlobalProcessorImpl::Eq(m) => m.subnormals(),
            GlobalProcessorImpl::Delay(m) => m.subnormals(),
            GlobalProcessorImpl::Width(m) => m.subnormals(),
            GlobalProcessorImpl::ReverbSend(m) => m.subnormals(),
            GlobalProcessorImpl::DelaySend(m) => m.subnormals(),
            GlobalProcessorImpl::Safety(m) => m.subnormals(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enth_patch::Section;
    use enth_patch::catalogue::{LagParam, LagScope, LfoParam, LfoScope, MsegParam, MsegScope};

    /// Every value of every structural parameter that changes the role: for P1a, only `lfo.scope`.
    fn variants(kind: ModuleKind) -> Vec<Vec<f32>> {
        let mut out = vec![kind.defaults()];
        if kind == ModuleKind::Lfo {
            let mut global = kind.defaults();
            global[LfoParam::Scope.index()] = LfoScope::Global.index() as f32;
            out.push(global);
        }
        if kind == ModuleKind::Mseg {
            let mut global = kind.defaults();
            global[MsegParam::Scope.index()] = MsegScope::Global.index() as f32;
            out.push(global);
        }
        if kind == ModuleKind::Lag {
            let mut global = kind.defaults();
            global[LagParam::Scope.index()] = LagScope::Global.index() as f32;
            out.push(global);
        }
        out
    }

    /// The registry test: every catalogue kind has an implementation (also a compile error, thanks to the exhaustive
    /// match), it reports the kind it was built for, its role agrees with the catalogue's section and rate, and
    /// every role variant is reachable from some kind ("and vice versa").
    #[test]
    fn every_kind_has_an_implementation_in_the_role_its_section_implies() {
        let cfg = PrepareCfg::new(48_000.0);
        let mut seen = std::collections::BTreeSet::new();
        for &kind in ModuleKind::ALL {
            for values in variants(kind) {
                let m = ModuleImpl::new(kind, &values, &cfg);
                assert_eq!(m.kind(), kind);
                let role = m.role();
                let expected = match (kind.section(), kind.rate(&values)) {
                    (Section::Generators | Section::VoiceFx, _) => Role::VoiceProcessor,
                    (Section::Fx, _) => Role::GlobalProcessor,
                    (Section::Modulators, Rate::Voice) => Role::VoiceModulator,
                    (Section::Modulators, Rate::Global) => Role::GlobalModulator,
                };
                assert_eq!(role, expected, "{kind}");
                assert_eq!(role.rate(), kind.rate(&values), "{kind}");
                seen.insert((role, kind));
                assert_eq!(m.subnormals(), 0, "{kind} starts clean");
            }
        }
        // Each (role, kind) pair below is one variant of a role enum: 3 + 2 + 1 + 2, plus S2a's reserved kinds
        // (5 + 2 + 5), lane VOX's hidden `vocal` and lane WID's three hidden global processors.
        let expected: std::collections::BTreeSet<_> = [
            (Role::VoiceProcessor, ModuleKind::Osc),
            (Role::VoiceProcessor, ModuleKind::Noise),
            (Role::VoiceProcessor, ModuleKind::Svf),
            (Role::VoiceModulator, ModuleKind::Adsr),
            (Role::VoiceModulator, ModuleKind::Lfo),
            (Role::GlobalModulator, ModuleKind::Lfo),
            (Role::GlobalProcessor, ModuleKind::Reverb),
            (Role::GlobalProcessor, ModuleKind::Comp),
            (Role::VoiceProcessor, ModuleKind::Dist),
            (Role::VoiceProcessor, ModuleKind::Wt),
            (Role::VoiceProcessor, ModuleKind::Comb),
            (Role::VoiceProcessor, ModuleKind::Formant),
            (Role::VoiceProcessor, ModuleKind::Ladder),
            (Role::VoiceProcessor, ModuleKind::Vocal),
            (Role::VoiceModulator, ModuleKind::Mseg),
            (Role::GlobalModulator, ModuleKind::Mseg),
            (Role::GlobalProcessor, ModuleKind::Ott),
            (Role::GlobalProcessor, ModuleKind::Chorus),
            (Role::GlobalProcessor, ModuleKind::Phaser),
            (Role::GlobalProcessor, ModuleKind::Eq),
            (Role::GlobalProcessor, ModuleKind::Delay),
            (Role::GlobalProcessor, ModuleKind::Width),
            (Role::GlobalProcessor, ModuleKind::ReverbSend),
            (Role::GlobalProcessor, ModuleKind::DelaySend),
            // Lane SPC's hidden kind.
            (Role::VoiceProcessor, ModuleKind::Spectrum),
            // Lane SAF (hidden).
            (Role::GlobalProcessor, ModuleKind::Safety),
            // Lane GLO's.
            (Role::VoiceProcessor, ModuleKind::Glottis),
            // Lane SNP's hidden kind.
            (Role::VoiceProcessor, ModuleKind::Partials),
            // Lane RES's hidden kind.
            (Role::VoiceProcessor, ModuleKind::Modal),
            // Lane PAD's hidden kind.
            (Role::VoiceProcessor, ModuleKind::Pad),
            // Lane STR's hidden kind.
            (Role::VoiceProcessor, ModuleKind::String),
            // Lane TEX's hidden kind.
            (Role::VoiceProcessor, ModuleKind::Attack),
            (Role::VoiceProcessor, ModuleKind::Grain),
            // Lane LAG's hidden kind, in both modulator roles.
            (Role::VoiceModulator, ModuleKind::Lag),
            (Role::GlobalModulator, ModuleKind::Lag),
            // Lane V3F's hidden kind.
            (Role::VoiceProcessor, ModuleKind::Tract),
            // Lane MRF's hidden kind.
            (Role::VoiceProcessor, ModuleKind::Harmonics),
        ]
        .into_iter()
        .collect();
        assert_eq!(seen, expected);
    }

    #[test]
    fn state_copies_only_between_the_same_kind() {
        let cfg = PrepareCfg::new(48_000.0);
        let mut osc = ModuleImpl::new(ModuleKind::Osc, &ModuleKind::Osc.defaults(), &cfg);
        let osc2 = ModuleImpl::new(ModuleKind::Osc, &ModuleKind::Osc.defaults(), &cfg);
        let svf = ModuleImpl::new(ModuleKind::Svf, &ModuleKind::Svf.defaults(), &cfg);
        let rev = ModuleImpl::new(ModuleKind::Reverb, &ModuleKind::Reverb.defaults(), &cfg);
        assert!(osc.copy_state_from(&osc2));
        assert!(!osc.copy_state_from(&svf));
        assert!(!osc.copy_state_from(&rev));
    }
}
