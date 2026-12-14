//! **Owner: lane BNK** (S2b, docs/phase-s2b.md's BNK row). `ENTHBANK` **format 2**: the S2a bank.
//!
//! Format 1 ([`super::Bank`]) holds generator-v1 specs on template 0, which a core crate regenerates. The S2a bank's
//! patches come from the `ds2` sampler, which is tooling (`tools/datagen`), so **an entry holds its patch**: as its
//! difference from template 1 ([`Template`], [`Delta`]): the enabled flags of template 1's modules, the plain values that
//! differ (f32 bits, exact), and the routes in summation order. It is rebuilt through ops, and the header pins the
//! SHA-256 of template 1's file, so a bank built on another template is refused ([`BankError::Template`]). A layout-2
//! row would be smaller but does not invert exactly (decoding goes through normalised values and the hearing's
//! re-key); this is exact and about as small (docs/r3.md, "The S2a bank").
//!
//! Each entry also holds:
//!
//! - **the note it was rendered at** (its draw's first key: `ds2`'s bass or upper register), at the header's velocity,
//!   hold and length, and its measured pitch offset, so a neighbour is transposed to a query's note
//!   ([`Bank::patch`], [`transpose`]: every pitched part together, so an operator's ratio is kept);
//! - **the embedding** of that render (format 1's `knn-logmel-rel/1`, the same bytes and distance);
//! - **a structure signature** ([`Signature`]): which of the ten switchable modules are on, and whether the patch has
//!   a PM or AM route into the wavetable and an LFO, `mseg1` or `env2` routed. The builder switches off a module that
//!   is not heard at the entry's note, so the signature is what is heard;
//! - its `ds2` key (the candidate's index in the header's stream and run seed) and stratum.
//!
//! [`Bank::stratified`] picks the neighbours so they cover several signatures: in distance order, at most
//! [`Stratify::per_signature`] per signature, then filled by distance. [`Bank::nearest`] is format 1's pick.

use core::fmt;
use std::collections::BTreeMap;

use enth_patch::{
    Builtin, MacroIndex, ModSource, ModuleId, ModuleKind, Op, ParamAddr, Patch, Route, RouteAddr,
    Target, apply_all,
};
use sha2::{Digest, Sha256};

use super::{
    BANK_MAGIC, BankError, DIMS, EMBEDDING_VERSION, Embedding, Neighbour, Q_STEPS, UNPITCHED, get,
    l1, put_u16, put_u32, put_u64,
};

/// The file format.
pub const FORMAT: u16 = 2;

/// The fixed header's bytes. The held-out runs follow it ([`HELD_OUT_LEN`] each), then the entries.
pub const HEADER_LEN: usize = 216;

/// Bytes per held-out run in the header: the stream key, the run seed (u64), the count (u32).
pub const HELD_OUT_LEN: usize = STREAM_BYTES + 12;

/// The fixed part of an entry: index 8, stratum 1, note 1, pitch offset 2, signature 4, enabled flags 4, value count 2,
/// route count 1, reserved 1, the embedding. Then 6 bytes per value and 7 per route.
pub const ENTRY_FIXED: usize = 24 + DIMS;

/// Bytes per value (slot u16, plain value f32) and per route (source u8, destination slot u16, depth f32).
const VALUE_LEN: usize = 6;
const ROUTE_LEN: usize = 7;

/// The bytes a stream key may take in the header (ASCII, NUL-padded).
pub const STREAM_BYTES: usize = 16;

/// The ten switchable modules of template 1, in layout 2's structure order (`OutputLayout::v2().enables()`): bits 0–9
/// of a [`Signature`].
pub const SWITCHES: [&str; 10] = [
    "osc2", "noise1", "comp1", "reverb1", "wt1", "comb1", "formant1", "dist1", "ott1", "chorus1",
];

// ---------------------------------------------------------------------------------------------------------------
// The signature
// ---------------------------------------------------------------------------------------------------------------

/// A patch's structure: bits 0–9 the [`SWITCHES`] that are on, then the route pattern ([`Signature::PM`] ...). Routes
/// count only with a non-zero depth, onto `voice`, `master` or an enabled module, from an enabled module.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Signature(pub u32);

impl Signature {
    /// The switch bits.
    pub const MODULES: u32 = (1 << SWITCHES.len()) - 1;
    /// An audio route into the wavetable's phase-modulation input (`wt1.pm`): FM.
    pub const PM: u32 = 1 << 10;
    /// An audio route into the wavetable's amplitude-modulation input (`wt1.am`).
    pub const AM: u32 = 1 << 11;
    /// An LFO routed.
    pub const LFO: u32 = 1 << 12;
    /// The MSEG routed.
    pub const MSEG: u32 = 1 << 13;
    /// An envelope other than the amplitude envelope routed.
    pub const ENV: u32 = 1 << 14;
    /// Every bit.
    pub const ALL: u32 = (1 << 15) - 1;
    /// The route bits.
    pub const ROUTES: u32 = Signature::ALL & !Signature::MODULES;

    /// The signature of `patch`.
    #[must_use]
    pub fn of(patch: &Patch) -> Signature {
        let on = |id: &ModuleId| patch.find(id).is_some_and(|(_, m)| m.enabled);
        let mut bits = 0u32;
        for (i, id) in SWITCHES.iter().enumerate() {
            if patch
                .modules()
                .any(|(_, m)| m.enabled && m.id.as_str() == *id)
            {
                bits |= 1 << i;
            }
        }
        for r in &patch.routes {
            if r.depth == 0.0 || !r.dst.module_id().is_none_or(on) {
                continue;
            }
            let ModSource::Module(src) = &r.src else {
                continue;
            };
            let Some((_, m)) = patch.find(src).filter(|(_, m)| m.enabled) else {
                continue;
            };
            let into_wt = r
                .dst
                .module_id()
                .and_then(|id| patch.find(id))
                .is_some_and(|(_, d)| d.kind == ModuleKind::Wt);
            bits |= match m.kind {
                ModuleKind::Lfo => Signature::LFO,
                ModuleKind::Mseg => Signature::MSEG,
                ModuleKind::Adsr if *src != patch.voice.amp_env => Signature::ENV,
                _ if into_wt && r.dst.param() == "pm" => Signature::PM,
                _ if into_wt && r.dst.param() == "am" => Signature::AM,
                _ => 0,
            };
        }
        Signature(bits)
    }

    /// The switches that are on, in [`SWITCHES`] order.
    pub fn modules(self) -> impl Iterator<Item = &'static str> {
        SWITCHES
            .iter()
            .enumerate()
            .filter(move |(i, _)| self.0 & (1 << i) != 0)
            .map(|(_, id)| *id)
    }

    /// The number of bits two signatures differ by.
    #[must_use]
    pub fn differs(self, other: Signature) -> u32 {
        (self.0 ^ other.0).count_ones()
    }
}

impl fmt::Display for Signature {
    /// `osc1+osc2+wt1 pm lfo`: `osc1` (always on), the switches, then the routes.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("osc1")?;
        for m in self.modules() {
            write!(f, "+{m}")?;
        }
        for (bit, name) in [
            (Signature::PM, "pm"),
            (Signature::AM, "am"),
            (Signature::LFO, "lfo"),
            (Signature::MSEG, "mseg"),
            (Signature::ENV, "env"),
        ] {
            if self.0 & bit != 0 {
                write!(f, " {name}")?;
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The template and the patch's difference from it
// ---------------------------------------------------------------------------------------------------------------

/// A route of a [`Delta`]: its source's code ([`Template::source_code`]), its destination's slot, its depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DeltaRoute {
    /// The source: a module's index in the template (0–127), `velocity` 0xF0, `key` 0xF1, `modwheel` 0xF2, a macro
    /// 0xE0 + its index.
    pub src: u8,
    /// The destination's value slot.
    pub dst: u16,
    /// The depth, percent.
    pub depth: f32,
}

/// A patch as its difference from the template: rebuilt by [`Template::rebuild`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delta {
    /// Bit `i`: the template's module `i` (in `Patch::modules` order) is enabled.
    pub enabled: u32,
    /// The plain values that differ from the template's, by slot, in slot order.
    pub values: Vec<(u16, f32)>,
    /// Every route, in summation order.
    pub routes: Vec<DeltaRoute>,
}

impl Delta {
    /// The entry bytes it takes.
    #[must_use]
    pub fn len_bytes(&self) -> usize {
        self.values.len() * VALUE_LEN + self.routes.len() * ROUTE_LEN
    }
}

/// Template 1 as a table: its modules in order, and one value slot per parameter (`voice`, `master`, then each module's
/// parameters in spec order).
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    patch: Patch,
    modules: Vec<ModuleId>,
    slots: Vec<ParamAddr>,
    sha256: [u8; 32],
}

const SRC_VELOCITY: u8 = 0xF0;
const SRC_KEY: u8 = 0xF1;
const SRC_MODWHEEL: u8 = 0xF2;
const SRC_MACRO: u8 = 0xE0;

impl Template {
    /// Template 1 (`enth_challenge::random::v2::template()`), the one format 2 is defined on.
    #[must_use]
    pub fn v2() -> Template {
        Template::new(enth_challenge::random::v2::template())
    }

    /// A table over any patch (tests).
    ///
    /// # Panics
    /// If the patch has more than 32 modules or 65,535 parameters.
    #[must_use]
    pub fn new(patch: Patch) -> Template {
        let modules: Vec<ModuleId> = patch.modules().map(|(_, m)| m.id.clone()).collect();
        assert!(modules.len() <= 32, "a template of at most 32 modules");
        let mut slots = Vec::new();
        for (target, b) in [
            (Target::Voice, Builtin::Voice),
            (Target::Master, Builtin::Master),
        ] {
            for p in b.params() {
                slots.push(ParamAddr::new(target.clone(), p.key).expect("a built-in key"));
            }
        }
        for (_, m) in patch.modules() {
            for p in m.kind.params() {
                slots.push(ParamAddr::module(m.id.clone(), p.key).expect("a catalogue key"));
            }
        }
        assert!(slots.len() < usize::from(u16::MAX));
        let sha256 = Sha256::digest(patch.to_json().as_bytes()).into();
        Template {
            patch,
            modules,
            slots,
            sha256,
        }
    }

    /// The template patch.
    #[must_use]
    pub fn patch(&self) -> &Patch {
        &self.patch
    }

    /// The SHA-256 of the template's compact JSON (`Patch::to_json`): what a bank's header pins.
    #[must_use]
    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    /// The number of value slots.
    #[must_use]
    pub fn slots(&self) -> usize {
        self.slots.len()
    }

    /// The number of modules.
    #[must_use]
    pub fn module_count(&self) -> usize {
        self.modules.len()
    }

    /// Every plain value of `p` in slot order; `None` when `p`'s modules are not the template's (ids and kinds, in
    /// order).
    fn flat(&self, p: &Patch) -> Option<Vec<f32>> {
        let mut out = Vec::with_capacity(self.slots.len());
        out.extend_from_slice(&p.voice.values);
        out.extend_from_slice(&p.master);
        let mut n = 0;
        for ((_, m), (_, t)) in p.modules().zip(self.patch.modules()) {
            if m.id != t.id || m.kind != t.kind {
                return None;
            }
            out.extend_from_slice(&m.values);
            n += 1;
        }
        (n == self.modules.len() && p.modules().count() == n && out.len() == self.slots.len())
            .then_some(out)
    }

    /// A route source's code (see [`DeltaRoute::src`]).
    #[must_use]
    pub fn source_code(&self, s: &ModSource) -> Option<u8> {
        match s {
            ModSource::Module(id) => self
                .modules
                .iter()
                .position(|m| m == id)
                .and_then(|i| u8::try_from(i).ok()),
            ModSource::Velocity => Some(SRC_VELOCITY),
            ModSource::Key => Some(SRC_KEY),
            ModSource::ModWheel => Some(SRC_MODWHEEL),
            ModSource::Macro(i) => u8::try_from(i.get()).ok().map(|i| SRC_MACRO + i),
            // Lane MPE's sources have no code in bank format 2 (the shipped bank and its template stay as they are):
            // a patch routing them is not a delta of the template.
            ModSource::Pressure | ModSource::Timbre => None,
        }
    }

    fn source(&self, code: u8) -> Option<ModSource> {
        match code {
            SRC_VELOCITY => Some(ModSource::Velocity),
            SRC_KEY => Some(ModSource::Key),
            SRC_MODWHEEL => Some(ModSource::ModWheel),
            c if (SRC_MACRO..SRC_MACRO + 8).contains(&c) => {
                MacroIndex::new(usize::from(c - SRC_MACRO)).map(ModSource::Macro)
            }
            c => self
                .modules
                .get(usize::from(c))
                .cloned()
                .map(ModSource::Module),
        }
    }

    /// `p` as its difference from the template.
    ///
    /// # Errors
    /// Why `p` is not the template with other values, flags and routes: other modules, another amplitude envelope,
    /// macros or slots; or the difference does not rebuild exactly (its metadata and labels are the template's on
    /// a rebuild, so they are not compared).
    pub fn delta(&self, p: &Patch) -> Result<Delta, String> {
        let flat = self
            .flat(p)
            .ok_or("its modules are not the template's (ids and kinds, in order)")?;
        let base = self
            .flat(&self.patch)
            .expect("the template is its own table");
        if p.voice.amp_env != self.patch.voice.amp_env
            || p.macros != self.patch.macros
            || p.slots != self.patch.slots
        {
            return Err(
                "another amplitude envelope, macros or slots than the template's".to_owned(),
            );
        }
        let enabled = p
            .modules()
            .enumerate()
            .filter(|(_, (_, m))| m.enabled)
            .fold(0u32, |acc, (i, _)| acc | 1 << i);
        let values = flat
            .iter()
            .zip(&base)
            .enumerate()
            .filter(|(_, (v, b))| v.to_bits() != b.to_bits())
            .map(|(i, (v, _))| (i as u16, *v))
            .collect();
        let routes = p
            .routes
            .iter()
            .map(|r| {
                Ok(DeltaRoute {
                    src: self
                        .source_code(&r.src)
                        .ok_or_else(|| format!("route source {} is not in the template", r.src))?,
                    dst: self
                        .slots
                        .iter()
                        .position(|a| *a == r.dst)
                        .map(|i| i as u16)
                        .ok_or_else(|| format!("route destination {} is not a slot", r.dst))?,
                    depth: r.depth,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let delta = Delta {
            enabled,
            values,
            routes,
        };
        let rebuilt = self.rebuild(&delta)?;
        let mut same = p.clone();
        same.engine.clone_from(&rebuilt.engine);
        same.meta.clone_from(&rebuilt.meta);
        for (m, t) in same
            .generators
            .iter_mut()
            .chain(&mut same.voice_fx)
            .chain(&mut same.fx)
            .chain(&mut same.modulators)
            .zip(rebuilt.modules().map(|(_, m)| m))
        {
            m.label.clone_from(&t.label);
        }
        if same != rebuilt {
            return Err("the difference does not rebuild the patch exactly".to_owned());
        }
        Ok(delta)
    }

    /// The patch a [`Delta`] stands for: the template with its routes removed, the flags and values set, then the
    /// routes inserted in order, all through ops.
    ///
    /// # Errors
    /// A slot, source or module index out of range, or an op the patch refuses.
    pub fn rebuild(&self, d: &Delta) -> Result<Patch, String> {
        let mut p = self.patch.clone();
        let mut ops: Vec<Op> = p
            .routes
            .iter()
            .map(|r| Op::RemoveRoute {
                route: RouteAddr {
                    src: r.src.clone(),
                    dst: r.dst.clone(),
                },
            })
            .collect();
        if self.modules.len() < 32 && d.enabled >> self.modules.len() != 0 {
            return Err(format!(
                "enabled flags {:#x} name more than {} modules",
                d.enabled,
                self.modules.len()
            ));
        }
        for (i, (_, m)) in p.modules().enumerate() {
            let want = d.enabled & (1 << i) != 0;
            if want != m.enabled {
                ops.push(Op::SetEnabled {
                    id: m.id.clone(),
                    enabled: want,
                });
            }
        }
        for &(slot, value) in &d.values {
            let addr = self
                .slots
                .get(usize::from(slot))
                .ok_or_else(|| format!("value slot {slot} out of range"))?;
            ops.push(Op::SetParam {
                addr: addr.clone(),
                value,
            });
        }
        for (index, r) in d.routes.iter().enumerate() {
            let src = self
                .source(r.src)
                .ok_or_else(|| format!("route source code {:#x} out of range", r.src))?;
            let dst = self
                .slots
                .get(usize::from(r.dst))
                .ok_or_else(|| format!("route destination slot {} out of range", r.dst))?
                .clone();
            ops.push(Op::InsertRoute {
                index,
                route: Route {
                    src,
                    dst,
                    depth: r.depth,
                },
            });
        }
        apply_all(&mut p, &ops).map_err(|e| e.to_string())?;
        Ok(p)
    }
}

/// Transpose `patch` by `semis`, keeping every interval: each enabled `osc`'s, `wt`'s and `comb`'s `semi` moves by the
/// same amount (through ops), so a phase-modulation operator keeps its ratio to its carrier and a keytracked comb
/// stays on the harmonics (lane HEU's finding: format 1's rule moves only the `osc`s). When one of them would leave
/// its range, the shift is an octave smaller, down to none. Returns the shift applied.
pub fn transpose(patch: &mut Patch, semis: i32) -> i32 {
    let parts: Vec<(ParamAddr, &'static enth_params::ParamSpec, f32)> = patch
        .modules()
        .filter(|(_, m)| {
            m.enabled && matches!(m.kind, ModuleKind::Osc | ModuleKind::Wt | ModuleKind::Comb)
        })
        .filter_map(|(_, m)| {
            let addr = ParamAddr::module(m.id.clone(), "semi").ok()?;
            Some((addr.clone(), patch.spec(&addr)?, patch.value(&addr)?))
        })
        .collect();
    let mut n = semis;
    while n != 0 {
        let ops: Option<Vec<Op>> = parts
            .iter()
            .map(|(addr, spec, v)| {
                let to = v + n as f32;
                (spec.clamp(to) == to).then(|| Op::SetParam {
                    addr: addr.clone(),
                    value: to,
                })
            })
            .collect();
        if let Some(ops) = ops
            && apply_all(patch, &ops).is_ok()
        {
            return n;
        }
        n = if n.abs() >= 12 {
            n - 12 * n.signum()
        } else {
            0
        };
    }
    0
}

// ---------------------------------------------------------------------------------------------------------------
// The bank
// ---------------------------------------------------------------------------------------------------------------

/// A `ds2` run a bank was kept away from (the builder's `--holdout`): no entry is within one step of the label, or
/// within the near-render distance of the render, of any sample `ds2` keeps among the run's first `count`
/// candidates (the probe's targets on `s2/dev`, and EVD's streams `s2/eval/*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldOut {
    /// The stream key (`s2/dev`).
    pub stream: String,
    /// The run seed.
    pub run_seed: u64,
    /// How many candidates, from index 0.
    pub count: u32,
}

/// How the bank's patches were drawn and rendered.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    /// The `ds2` sampler's version.
    pub ds2: u16,
    /// The template (1).
    pub template: u8,
    /// The output layout the label screen used (2).
    pub layout: u16,
    /// The embedding version ([`EMBEDDING_VERSION`]).
    pub embedding: u16,
    /// Every entry's velocity, 0–1.
    pub velocity: f32,
    /// How long its note was held, in seconds.
    pub hold_s: f32,
    /// The render's length, in seconds.
    pub duration_s: f32,
    /// The render's rate.
    pub sample_rate: u32,
    /// The render seed.
    pub render_seed: u64,
    /// The `ds2` stream key the entries were drawn from (at most [`STREAM_BYTES`] ASCII bytes).
    pub stream: String,
    /// The run seed.
    pub run_seed: u64,
    /// The strata weights: `v2`, `preset`, `uniform`, then the bass share in percent.
    pub weights: [u16; 4],
    /// The held-out runs, in the builder's order.
    pub holdout: Vec<HeldOut>,
    /// The SHA-256 of the template's JSON ([`Template::sha256`]).
    pub template_sha256: [u8; 32],
    /// The SHA-256 of the output layout's canonical text.
    pub layout_sha256: [u8; 32],
    /// The SHA-256 of what the builder screened against: GR3's three lists, `exclude-s2b.txt`, then the two target
    /// files (`content/gr3/synth.toml`, `content/s2b-eval/sets.toml`), each file's bytes in turn.
    pub exclusions_sha256: [u8; 32],
}

/// One bank patch.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The candidate's index in the header's stream and run seed (its `ds2` key).
    pub index: u64,
    /// Its `ds2` stratum (`2 · source + register`).
    pub stratum: u8,
    /// The note it was rendered at.
    pub note: u8,
    /// The measured pitch relative to `note`, in cents; [`UNPITCHED`] when none.
    pub pitch_cents: i16,
    /// Its structure.
    pub signature: Signature,
    /// The embedding of its render.
    pub embedding: Embedding,
    /// Its patch.
    pub delta: Delta,
}

/// How [`Bank::stratified`] spreads the neighbours over signatures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stratify {
    /// At most this many neighbours share a signature (under `mask`) before the rest are filled by distance.
    pub per_signature: usize,
    /// The signature bits that tell two strata apart.
    pub mask: u32,
}

impl Default for Stratify {
    /// Two per signature, every bit: lane BNK's probe (docs/r3.md, "The S2a bank") found every stratified pick level
    /// with distance alone before any search, and this one the most varied (at least 10 signatures among 16) that
    /// loses no pass.
    fn default() -> Stratify {
        Stratify {
            per_signature: 2,
            mask: Signature::ALL,
        }
    }
}

/// A format-2 bank.
#[derive(Clone, Debug, PartialEq)]
pub struct Bank {
    header: Header,
    entries: Vec<Entry>,
    template: Template,
    sha256: [u8; 32],
}

/// A cursor over a byte slice that reports a short read as the length the file needs.
struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], BankError> {
        if self.at + N > self.b.len() {
            return Err(BankError::Length {
                expected: self.at + N,
                got: self.b.len(),
            });
        }
        let v = get::<N>(self.b, self.at);
        self.at += N;
        Ok(v)
    }
    fn u8(&mut self) -> Result<u8, BankError> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, BankError> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> Result<u32, BankError> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> Result<u64, BankError> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> Result<f32, BankError> {
        Ok(f32::from_bits(self.u32()?))
    }
}

fn put_key(out: &mut Vec<u8>, key: &str) {
    let mut b = [0u8; STREAM_BYTES];
    let k = key.as_bytes();
    b[..k.len().min(STREAM_BYTES)].copy_from_slice(&k[..k.len().min(STREAM_BYTES)]);
    out.extend_from_slice(&b);
}

fn key_of(b: &[u8; STREAM_BYTES]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(STREAM_BYTES);
    String::from_utf8_lossy(&b[..end]).into_owned()
}

impl Bank {
    /// A bank from its header and entries (the builder's, and tests'), on template 1.
    #[must_use]
    pub fn new(header: Header, entries: Vec<Entry>) -> Bank {
        Bank::with_template(header, entries, Template::v2())
    }

    /// A bank on another template (tests).
    #[must_use]
    pub fn with_template(header: Header, entries: Vec<Entry>, template: Template) -> Bank {
        let mut bank = Bank {
            header,
            entries,
            template,
            sha256: [0; 32],
        };
        bank.sha256 = Sha256::digest(bank.to_bytes()).into();
        bank
    }

    /// The header.
    #[must_use]
    pub fn header(&self) -> &Header {
        &self.header
    }

    /// The entries, in bank order.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The template the entries' patches are differences from.
    #[must_use]
    pub fn template(&self) -> &Template {
        &self.template
    }

    /// The number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the bank has no entry.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The SHA-256 of the file's bytes.
    #[must_use]
    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    fn body(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for h in &self.header.holdout {
            put_key(&mut out, &h.stream);
            put_u64(&mut out, h.run_seed);
            put_u32(&mut out, h.count);
        }
        for e in &self.entries {
            put_u64(&mut out, e.index);
            out.push(e.stratum);
            out.push(e.note);
            out.extend_from_slice(&e.pitch_cents.to_le_bytes());
            put_u32(&mut out, e.signature.0);
            put_u32(&mut out, e.delta.enabled);
            put_u16(&mut out, e.delta.values.len() as u16);
            out.push(e.delta.routes.len() as u8);
            out.push(0);
            out.extend_from_slice(&e.embedding.codes);
            for &(slot, v) in &e.delta.values {
                put_u16(&mut out, slot);
                put_u32(&mut out, v.to_bits());
            }
            for r in &e.delta.routes {
                out.push(r.src);
                put_u16(&mut out, r.dst);
                put_u32(&mut out, r.depth.to_bits());
            }
        }
        out
    }

    /// The file's bytes: the header (little-endian, [`BANK_MAGIC`] first), the held-out runs, then the entries. The
    /// header's last field is the SHA-256 of what follows it.
    ///
    /// # Panics
    /// If an entry has more than 65,535 values or 255 routes (template 1 cannot), or a stream key is longer than
    /// [`STREAM_BYTES`].
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        assert!(
            self.entries
                .iter()
                .all(|e| u16::try_from(e.delta.values.len()).is_ok()
                    && u8::try_from(e.delta.routes.len()).is_ok())
        );
        assert!(
            self.header.stream.len() <= STREAM_BYTES
                && self
                    .header
                    .holdout
                    .iter()
                    .all(|h| h.stream.len() <= STREAM_BYTES)
                && u16::try_from(self.header.holdout.len()).is_ok()
        );
        let h = &self.header;
        let body = self.body();
        let mut out = Vec::with_capacity(HEADER_LEN + body.len());
        out.extend_from_slice(&BANK_MAGIC);
        put_u16(&mut out, FORMAT);
        put_u16(&mut out, h.ds2);
        out.push(h.template);
        out.push(self.template.module_count() as u8);
        put_u16(&mut out, h.embedding);
        put_u16(&mut out, DIMS as u16);
        put_u16(&mut out, h.layout);
        put_u32(&mut out, h.velocity.to_bits());
        put_u32(&mut out, h.hold_s.to_bits());
        put_u32(&mut out, h.duration_s.to_bits());
        put_u32(&mut out, h.sample_rate);
        put_u64(&mut out, h.render_seed);
        put_u32(&mut out, self.entries.len() as u32);
        put_u64(&mut out, h.run_seed);
        for w in h.weights {
            put_u16(&mut out, w);
        }
        put_u16(&mut out, self.template.slots() as u16);
        put_u16(&mut out, h.holdout.len() as u16);
        put_u32(&mut out, 0); // reserved
        put_key(&mut out, &h.stream);
        out.extend_from_slice(&h.template_sha256);
        out.extend_from_slice(&h.layout_sha256);
        out.extend_from_slice(&h.exclusions_sha256);
        out.extend_from_slice(&Sha256::digest(&body));
        debug_assert_eq!(out.len(), HEADER_LEN);
        out.extend_from_slice(&body);
        out
    }

    /// Read a format-2 bank on this build's template 1.
    ///
    /// # Errors
    /// See [`Bank::parse_on`].
    pub fn parse(bytes: &[u8]) -> Result<Bank, BankError> {
        Bank::parse_on(bytes, Template::v2())
    }

    /// Read a format-2 bank on `template`, checking its magic, format, embedding, the template's SHA-256 and size,
    /// the entries' SHA-256 and their bounds.
    ///
    /// # Errors
    /// [`BankError::NotABank`], [`BankError::TooNew`], [`BankError::WrongFormat`] (a format-1 file),
    /// [`BankError::Embedding`], [`BankError::Template`], [`BankError::Hash`], [`BankError::Length`] (cut short or
    /// trailing bytes), [`BankError::Patch`] (a slot, source or flag out of the template's range).
    pub fn parse_on(bytes: &[u8], template: Template) -> Result<Bank, BankError> {
        let format = super::format_of(bytes)?;
        if format != FORMAT {
            return Err(BankError::WrongFormat {
                format,
                expected: FORMAT,
            });
        }
        if bytes.len() < HEADER_LEN {
            return Err(BankError::NotABank);
        }
        let mut r = Reader { b: bytes, at: 10 };
        let ds2 = r.u16()?;
        let tpl = r.u8()?;
        let modules = r.u8()?;
        let (embedding, dims) = (r.u16()?, r.u16()?);
        if embedding != EMBEDDING_VERSION || usize::from(dims) != DIMS {
            return Err(BankError::Embedding {
                version: embedding,
                dims,
            });
        }
        let layout = r.u16()?;
        let velocity = r.f32()?;
        let hold_s = r.f32()?;
        let duration_s = r.f32()?;
        let sample_rate = r.u32()?;
        let render_seed = r.u64()?;
        let count = r.u32()? as usize;
        let run_seed = r.u64()?;
        let weights = [r.u16()?, r.u16()?, r.u16()?, r.u16()?];
        let slots = r.u16()?;
        let held = r.u16()?;
        let _reserved = r.u32()?;
        let stream = key_of(&r.take()?);
        let template_sha256: [u8; 32] = r.take()?;
        let layout_sha256: [u8; 32] = r.take()?;
        let exclusions_sha256: [u8; 32] = r.take()?;
        let body_sha256: [u8; 32] = r.take()?;
        debug_assert_eq!(r.at, HEADER_LEN);
        if template_sha256 != template.sha256()
            || usize::from(modules) != template.module_count()
            || usize::from(slots) != template.slots()
        {
            return Err(BankError::Template);
        }
        let digest: [u8; 32] = Sha256::digest(&bytes[HEADER_LEN..]).into();
        let mut holdout = Vec::with_capacity(usize::from(held));
        for _ in 0..held {
            holdout.push(HeldOut {
                stream: key_of(&r.take()?),
                run_seed: r.u64()?,
                count: r.u32()?,
            });
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let index = r.u64()?;
            let stratum = r.u8()?;
            let note = r.u8()?;
            let pitch_cents = i16::from_le_bytes(r.take()?);
            let signature = Signature(r.u32()?);
            let enabled = r.u32()?;
            let n_values = r.u16()?;
            let n_routes = r.u8()?;
            let _reserved = r.u8()?;
            let codes: [u8; DIMS] = r.take()?;
            let mut values = Vec::with_capacity(usize::from(n_values));
            for _ in 0..n_values {
                values.push((r.u16()?, r.f32()?));
            }
            let mut routes = Vec::with_capacity(usize::from(n_routes));
            for _ in 0..n_routes {
                routes.push(DeltaRoute {
                    src: r.u8()?,
                    dst: r.u16()?,
                    depth: r.f32()?,
                });
            }
            let bad = |why: String| BankError::Patch { index: i, why };
            if template.module_count() < 32 && enabled >> template.module_count() != 0 {
                return Err(bad(format!("enabled flags {enabled:#x}")));
            }
            if let Some((slot, _)) = values
                .iter()
                .find(|(s, _)| usize::from(*s) >= template.slots())
            {
                return Err(bad(format!("value slot {slot}")));
            }
            if let Some(rt) = routes.iter().find(|rt| {
                usize::from(rt.dst) >= template.slots() || template.source(rt.src).is_none()
            }) {
                return Err(bad(format!("route {:#x} -> slot {}", rt.src, rt.dst)));
            }
            entries.push(Entry {
                index,
                stratum,
                note,
                pitch_cents,
                signature,
                embedding: Embedding { codes },
                delta: Delta {
                    enabled,
                    values,
                    routes,
                },
            });
        }
        if r.at != bytes.len() {
            return Err(BankError::Length {
                expected: r.at,
                got: bytes.len(),
            });
        }
        if digest != body_sha256 {
            return Err(BankError::Hash);
        }
        Ok(Bank {
            header: Header {
                ds2,
                template: tpl,
                layout,
                embedding,
                velocity,
                hold_s,
                duration_s,
                sample_rate,
                render_seed,
                stream,
                run_seed,
                weights,
                holdout,
                template_sha256,
                layout_sha256,
                exclusions_sha256,
            },
            entries,
            template,
            sha256: Sha256::digest(bytes).into(),
        })
    }

    /// Every entry sharing enough bands with `query`, nearest first (ties to the lower index): `(sum, bands, index)`.
    fn ranked(&self, query: &Embedding) -> Vec<(u32, u32, usize)> {
        let mut scored: Vec<(u32, u32, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| l1(&query.codes, &e.embedding.codes).map(|(s, n)| (s, n, i)))
            .collect();
        scored.sort_by(|a, b| {
            (u64::from(a.0) * u64::from(b.1))
                .cmp(&(u64::from(b.0) * u64::from(a.1)))
                .then(a.2.cmp(&b.2))
        });
        scored
    }

    fn crowded(&self, taken: &[Neighbour], i: usize, min_spread: f64) -> bool {
        let e = &self.entries[i].embedding;
        taken.iter().any(|t| {
            self.entries[t.index]
                .embedding
                .distance(e)
                .is_some_and(|d| d < min_spread)
        })
    }

    /// The `k` nearest entries to `query` by distance alone, nearest first, skipping any entry closer than
    /// `min_spread` nepers to one already taken: format 1's rule ([`super::Bank::nearest`]).
    #[must_use]
    pub fn nearest(&self, query: &Embedding, k: usize, min_spread: f64) -> Vec<Neighbour> {
        self.stratified(
            query,
            k,
            min_spread,
            Stratify {
                per_signature: usize::MAX,
                mask: 0,
            },
        )
    }

    /// The `k` nearest entries to `query`, chosen to cover several signatures: in distance order (ties to the lower
    /// index), skipping any entry closer than `min_spread` to one already taken, and taking at most
    /// `s.per_signature` entries whose signatures agree under `s.mask`; when that leaves fewer than `k`, the entries
    /// it passed over fill the rest, in distance order. Returned nearest first. Deterministic: integer distances, a
    /// total order.
    #[must_use]
    pub fn stratified(
        &self,
        query: &Embedding,
        k: usize,
        min_spread: f64,
        s: Stratify,
    ) -> Vec<Neighbour> {
        if k == 0 || query.is_empty() {
            return Vec::new();
        }
        let cap = s.per_signature.max(1);
        let mut out: Vec<Neighbour> = Vec::with_capacity(k);
        let mut taken: BTreeMap<u32, usize> = BTreeMap::new();
        let mut passed: Vec<(u32, u32, usize)> = Vec::new();
        let neighbour = |sum: u32, n: u32, index: usize| Neighbour {
            index,
            distance: f64::from(sum) / (f64::from(n) * Q_STEPS),
        };
        for (sum, n, i) in self.ranked(query) {
            if out.len() == k {
                break;
            }
            if self.crowded(&out, i, min_spread) {
                continue;
            }
            let key = self.entries[i].signature.0 & s.mask;
            let c = taken.entry(key).or_default();
            if *c >= cap {
                passed.push((sum, n, i));
                continue;
            }
            *c += 1;
            out.push(neighbour(sum, n, i));
        }
        for (sum, n, i) in passed {
            if out.len() == k {
                break;
            }
            if !self.crowded(&out, i, min_spread) {
                out.push(neighbour(sum, n, i));
            }
        }
        out.sort_by(|a, b| {
            let (ea, eb) = (&self.entries[a.index], &self.entries[b.index]);
            let (sa, na) = l1(&query.codes, &ea.embedding.codes).unwrap_or((u32::MAX, 1));
            let (sb, nb) = l1(&query.codes, &eb.embedding.codes).unwrap_or((u32::MAX, 1));
            (u64::from(sa) * u64::from(nb))
                .cmp(&(u64::from(sb) * u64::from(na)))
                .then(a.index.cmp(&b.index))
        });
        out
    }

    /// Entry `index`'s patch as it was rendered (at [`Entry::note`]): the template with its difference applied.
    ///
    /// # Errors
    /// [`BankError::Patch`] when it does not rebuild in this build.
    ///
    /// # Panics
    /// If `index` is out of range.
    pub fn entry_patch(&self, index: usize) -> Result<Patch, BankError> {
        self.template
            .rebuild(&self.entries[index].delta)
            .map_err(|why| BankError::Patch { index, why })
    }

    /// Entry `index` as a start patch: [`Bank::entry_patch`], transposed by its measured pitch offset rounded to
    /// semitones ([`transpose`], intervals kept), so that played at a query's note it sounds at that note.
    ///
    /// # Errors
    /// As [`Bank::entry_patch`].
    ///
    /// # Panics
    /// If `index` is out of range.
    pub fn patch(&self, index: usize) -> Result<Patch, BankError> {
        let mut patch = self.entry_patch(index)?;
        let cents = self.entries[index].pitch_cents;
        if cents != UNPITCHED {
            let semis = libm::round(f64::from(cents) / 100.0) as i32;
            if semis != 0 {
                transpose(&mut patch, -semis);
            }
        }
        Ok(patch)
    }
}

#[cfg(test)]
mod tests;
