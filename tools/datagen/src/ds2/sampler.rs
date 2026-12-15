//! **Owner: lane DS2** (S2b, freeze F3m). The `ds2` v1 sampler: one sample as a pure function of `(ds2 version,
//! stream key, run seed, index, strata weights)`, drawn on template 1 for layout 2 (docs/phase-s2b.md; docs/r3.md,
//! "The `ds2` sampler").
//!
//! Nothing here renders. A [`Draw`] holds the patch (template 1, differing from it only in layout-2 entries,
//! `osc1.fine` and the `master.level` headroom gauge), the phrase, the sample rate and the render seed; `pipeline`
//! canonicalises, renders and labels it.
//!
//! **Streams of numbers.** As in `ds1`, every concern draws from its own keyed stream `derive(sample_seed,
//! fnv1a64(key))`, so adding a concern never moves another's values. The sample seed is
//! `derive(derive(derive(fnv1a64("ds2/1"), fnv1a64(stream)), run seed), index)`: `ds2/1` is not `ds1/1`, so a `ds2`
//! stream never repeats a `ds1` seed whatever its name, and `ds2` draws only streams under `s2/`.
//!
//! # The strata (amendment A2)
//!
//! A sample's stratum is its **mixture source** and its **register**, drawn first by weights that are a recorded
//! input ([`Weights`]: `--sources 60,25,15 --bass 40` by default): the manifest records them and each sample's stratum
//! is in the shard, so a T1 re-weighting arm or a second render night at other weights needs no version bump.
//!
//! | Source | Default | What |
//! | --- | --- | --- |
//! | `v2` | 60 % | priors v2 on template 1 (`enth_challenge::random::v2`): generator v1's draw (rule `old-draws`), carried onto template 1, then the seven kinds, their parameters, the 28 modulation cells and the 4 audio cells, by the table's rates and priors; `musical` 100 / 50 / 0 at 60 / 25 / 15 % |
//! | `preset` | 25 % | one of the 15 anchors (`ds1`'s 11 and the four S2a create templates, projected onto layout 2), perturbed on a **random subset** of its non-default entries, `k` uniform over 1 to their count (rule `anchors`, amendment A3) |
//! | `uniform` | 15 % | every layout-2 entry uniform over its safe range (`ds1`'s for layout 1's, the table's [`Range`] for the appended ones), each of the ten switches 50 %, each route and audio cell 12 % (velocity's 25 %) |
//!
//! | Register | Default | Keys |
//! | --- | --- | --- |
//! | bass | 40 % | the first key in MIDI 24–48 (report 04's basses sit on F1–F2, 29–41) |
//! | above | 60 % | the first key in MIDI 49–84 |
//!
//! **The phrase** is `ds1`'s in every other respect: 90 % one note, 5 % an octave pair, 5 % a legato pair, velocity
//! 30–127, the hold log-uniform from 0.08 to 4 s, a window of 3–4 s; the four sample rates; `osc1.fine` as the note
//! noise.
//!
//! # The rules
//!
//! The fifteen `RULES` of the priors v2 table, each pinned by a test in this module, and two of `ds2`'s own:
//!
//! - **`mseg1.length` is capped at 2,000 ms** ([`MSEG_LENGTH_CAP_MS`]), in every source: the table's range runs to
//!   4 s, but the model hears 2 s and layout 2 labels the MSEG under that window, so a longer shape loses the loss
//!   on its last reached point and on `points` (lane LAY measured 16 % of the uniform source's shapes). A grid
//!   length above the cap falls back to the free draw (the table's own rule for a grid value outside the range).
//! - **Headroom** counts every enabled source's level (rule `headroom`), from template 1's `master.level`.
#![allow(
    clippy::disallowed_methods,
    reason = "tooling: the sampler's arithmetic goes through enth_dsp::util::math (libm)"
)]

use enth_challenge::code::{ChallengeCode, EngineVersion};
use enth_challenge::model::{PhraseId, PhraseNote, PhraseView};
use enth_challenge::phrases::{HELD, LEGATO_PAIR, OCTAVE_PAIR};
use enth_challenge::random;
use enth_challenge::random::v2::{
    self, AUDIO_CELLS, CELLS, DEPTHS, DIVISIONS, FAMILIES, Family, Gate, Grid, KINDS,
    MSEG_EXTRA_PERCENT, PARAMS, Param, Prior, Range, SLOW_DIVISIONS, TEMPOS, VOWEL_JITTER_ST,
    VOWELS,
};
use enth_challenge::spec::{Category, RandomSpec};
use enth_dsp::util::math;
use enth_dsp::util::rng::{Rng, derive, fnv1a64};
use enth_params::ParamSpec;
use enth_patch::{ModSource, ModuleId, Op, ParamAddr, Patch, Route, RouteAddr, apply};
use enth_solver::propose::decode::{OutputLayout, PM_DEPTH};

use super::anchors::{self, Anchor};
use crate::ds1::sampler::{GenInfo, MUSICAL, RATES, SEED_BITS};
use crate::exclude::Exclusions;

/// The sampler's version, in every seed, shard header and manifest. A change to any draw is `ds2` version 2; a
/// change to the strata weights is not (they are a recorded input).
pub const DS2_VERSION: u16 = 1;

/// The training stream.
pub const STREAM_TRAIN: &str = "s2/train";
/// The validation stream (dev loss; never trained on).
pub const STREAM_DEV: &str = "s2/dev";
/// The S2b evaluation sets' streams (lane EVD): drawn only to make the targets (`ds2 show`), never for training,
/// dev loss or a bank. `exclude-s2b.txt` lists `s2/eval/*`.
pub const STREAM_EVAL_DEV: &str = "s2/eval/dev";
/// See [`STREAM_EVAL_DEV`].
pub const STREAM_EVAL_TEST: &str = "s2/eval/test";
/// Every `ds2` stream key starts with this; `ds1`'s are `r3/...`.
pub const STREAM_PREFIX: &str = "s2/";

/// The attempts the `v2` source makes to get the phrase kind it wants from generator v1 (as `ds1`).
pub const PHRASE_TRIES: u64 = 64;

/// `ds2`'s cap on `mseg1.length` (ms): the model's window (see the module docs).
pub const MSEG_LENGTH_CAP_MS: f32 = 2_000.0;

/// The slowest rate of a one-shot LFO (Hz, rule `lfo-phase`): one cycle ends 1.67 s in, inside the model's 2 s window,
/// so the one-shot is heard (at 0.5 Hz the cycle fills the window and a one-shot renders as a free LFO).
pub const ONE_SHOT_MIN_HZ: f32 = 0.6;

/// The uniform source's chance for each route cell and audio cell (`ds1`'s 12 %).
pub const UNIFORM_CELL_PERCENT: u64 = 12;

/// The tempo the anchors' synced speeds are converted at: the engine's default, which an unsynced render never
/// reads (`enth_engine::DEFAULT_TEMPO_BPM`).
pub const ANCHOR_BPM: f64 = 140.0;

/// Where a sample's patch comes from (the shard's `source`; the codes are `ds1`'s by position).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// The priors v2 table.
    V2 = 0,
    /// A perturbed anchor.
    Preset = 1,
    /// Uniform over the safe ranges.
    Uniform = 2,
}

impl Source {
    /// All three, in code order.
    pub const ALL: [Source; 3] = [Source::V2, Source::Preset, Source::Uniform];

    /// A stable name for the manifest.
    pub fn name(self) -> &'static str {
        match self {
            Source::V2 => "v2",
            Source::Preset => "preset",
            Source::Uniform => "uniform",
        }
    }
}

/// The register of the first note.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Register {
    /// MIDI 24–48.
    Bass = 0,
    /// MIDI 49–84.
    Above = 1,
}

impl Register {
    /// A stable name.
    pub fn name(self) -> &'static str {
        match self {
            Register::Bass => "bass",
            Register::Above => "above",
        }
    }
}

/// A stratum's id in the shard: `2 · source + register`.
pub fn stratum_id(source: Source, register: Register) -> u8 {
    2 * source as u8 + register as u8
}

/// A stratum's name: `v2/bass`, `preset/above`, ...
pub fn stratum_name(source: Source, register: Register) -> String {
    format!("{}/{}", source.name(), register.name())
}

/// The strata weights: a recorded sampler input (amendment A2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weights {
    /// The mixture's weights for `v2`, `preset` and `uniform` (any positive integers; the defaults are percent).
    pub sources: [u32; 3],
    /// The bass register's share, in percent.
    pub bass: u32,
}

impl Default for Weights {
    fn default() -> Weights {
        Weights {
            sources: [60, 25, 15],
            bass: 40,
        }
    }
}

impl Weights {
    /// Weights from `--sources A,B,C` and `--bass P` (either may be absent: the default).
    ///
    /// # Errors
    /// Not three non-negative integers with a positive sum, or a bass share above 100.
    pub fn parse(sources: Option<&str>, bass: Option<&str>) -> Result<Weights, String> {
        let mut w = Weights::default();
        if let Some(s) = sources {
            let v: Vec<u32> = s
                .split(',')
                .map(|x| x.trim().parse::<u32>())
                .collect::<Result<_, _>>()
                .map_err(|_| format!("--sources: '{s}' is not three whole numbers"))?;
            let [a, b, c] = v[..] else {
                return Err(format!("--sources: '{s}' is not three whole numbers"));
            };
            if a + b + c == 0 {
                return Err("--sources: the weights sum to 0".to_owned());
            }
            w.sources = [a, b, c];
        }
        if let Some(b) = bass {
            w.bass = b
                .parse()
                .ok()
                .filter(|p| *p <= 100)
                .ok_or_else(|| format!("--bass: '{b}' is not a percentage"))?;
        }
        Ok(w)
    }

    /// A stratum's share of the draws, in percent.
    pub fn share(&self, source: Source, register: Register) -> f64 {
        let total: u32 = self.sources.iter().sum();
        let s = f64::from(self.sources[source as usize]) / f64::from(total);
        let r = match register {
            Register::Bass => f64::from(self.bass),
            Register::Above => f64::from(100 - self.bass),
        } / 100.0;
        100.0 * s * r
    }

    /// What the run key and the shard sidecars carry.
    pub fn key(&self) -> String {
        format!(
            "sources={},{},{};bass={}",
            self.sources[0], self.sources[1], self.sources[2], self.bass
        )
    }
}

/// How a draw could fail (counted by code like a skip).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrawError {
    /// Generator v1 refused the spec.
    Generate(String),
    /// None of the attempts gave the phrase kind the sample wanted.
    PhraseMatch,
    /// An op failed on template 1 (a catalogue this sampler was not built for).
    Ops(String),
}

impl DrawError {
    /// A stable snake-case code.
    pub fn code(&self) -> &'static str {
        match self {
            DrawError::Generate(_) => "v1_generate",
            DrawError::PhraseMatch => "v1_phrase_match",
            DrawError::Ops(_) => "draw_ops",
        }
    }
}

impl std::fmt::Display for DrawError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DrawError::Generate(m) | DrawError::Ops(m) => f.write_str(m),
            DrawError::PhraseMatch => f.write_str("no attempt gave the phrase kind wanted"),
        }
    }
}

fn ops_error(e: impl std::fmt::Display) -> DrawError {
    DrawError::Ops(e.to_string())
}

/// What kind of phrase a sample plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Held,
    Octave,
    Legato,
}

impl Kind {
    fn of(id: PhraseId) -> Option<Kind> {
        match id {
            HELD => Some(Kind::Held),
            OCTAVE_PAIR => Some(Kind::Octave),
            LEGATO_PAIR => Some(Kind::Legato),
            _ => None,
        }
    }
}

/// One sample, drawn: everything but the render.
#[derive(Clone, Debug)]
pub struct Draw {
    /// The index within the stream.
    pub index: u64,
    /// The sample's seed.
    pub seed: u64,
    /// Where the patch comes from.
    pub source: Source,
    /// The first note's register.
    pub register: Register,
    /// The anchor's index in [`Sampler::anchors`] (a `preset` sample).
    pub anchor: Option<usize>,
    /// How many of the anchor's non-default entries the perturbation drew, and how many it had (a `preset` sample).
    pub perturbed: Option<(usize, usize)>,
    /// The generator-v1 draw behind the old entries (a `v2` sample).
    pub generator: Option<GenInfo>,
    /// The patch on template 1. **Not yet canonicalised.**
    pub patch: Patch,
    /// The notes (the first at 0 ms).
    pub notes: Vec<PhraseNote>,
    /// The render's length (ms).
    pub length_ms: u32,
    /// The render's sample rate (Hz).
    pub rate: u32,
    /// The engine's render seed.
    pub render_seed: u64,
}

impl Draw {
    /// The phrase as a view.
    pub fn phrase(&self) -> PhraseView<'_> {
        PhraseView {
            notes: &self.notes,
            length_ms: self.length_ms,
        }
    }

    /// The stratum's id (`2 · source + register`).
    pub fn stratum(&self) -> u8 {
        stratum_id(self.source, self.register)
    }
}

/// A sample's seed: a pure function of the version, the stream key, the run seed and the index.
pub fn sample_seed(stream: &str, run_seed: u64, index: u64) -> u64 {
    let version = fnv1a64(format!("ds2/{DS2_VERSION}").as_bytes());
    derive(
        derive(derive(version, fnv1a64(stream.as_bytes())), run_seed),
        index,
    )
}

pub(crate) fn rng(seed: u64, key: &str) -> Rng {
    Rng::new(derive(seed, fnv1a64(key.as_bytes())))
}

/// A weighted choice (integer weights, exact on every platform).
pub(crate) fn pick<T: Copy>(r: &mut Rng, items: &[(T, u32)]) -> T {
    let total: u64 = items.iter().map(|(_, w)| u64::from(*w)).sum();
    let mut x = r.below(total.max(1));
    for (v, w) in items {
        if x < u64::from(*w) {
            return *v;
        }
        x -= u64::from(*w);
    }
    items[items.len() - 1].0
}

fn log_uniform(r: &mut Rng, lo: f64, hi: f64) -> f64 {
    lo * math::pow(hi / lo, r.unit_f64())
}

/// Round to 3 significant digits through `f64` and `libm`, as generator v1's reachable values (`random::sig3`).
pub fn sig3(x: f32) -> f32 {
    if x == 0.0 || !x.is_finite() {
        return 0.0;
    }
    let x = f64::from(x);
    let mag = math::log10(x.abs()).floor();
    let q = math::pow(10.0, mag - 2.0);
    let r = ((x / q).round() * q) as f32;
    if r == 0.0 { 0.0 } else { r }
}

/// The least value of 3 significant digits at or above `x > 0` (so a raised `formant1.f2` stays reachable).
fn sig3_up(x: f32) -> f32 {
    let r = sig3(x);
    if r >= x {
        return r;
    }
    let mag = math::log10(f64::from(x)).floor();
    let q = math::pow(10.0, mag - 2.0);
    ((f64::from(x) / q).ceil() * q) as f32
}

/// A route depth in 5 % steps, within ±100, never 0 (generator v1's `depth_step`).
pub fn depth_step(depth: f32) -> f32 {
    let q = ((f64::from(depth) / 5.0).round() * 5.0).clamp(-100.0, 100.0) as f32;
    if q == 0.0 {
        if depth < 0.0 { -5.0 } else { 5.0 }
    } else {
        q
    }
}

fn addr(s: &str) -> Result<ParamAddr, DrawError> {
    s.parse().map_err(|e| DrawError::Ops(format!("{s}: {e:?}")))
}

fn module(s: &str) -> Result<ModuleId, DrawError> {
    ModuleId::new(s).map_err(|e| DrawError::Ops(format!("{s}: {e:?}")))
}

pub(crate) fn set(p: &mut Patch, a: &ParamAddr, value: f32) -> Result<(), DrawError> {
    apply(
        p,
        Op::SetParam {
            addr: a.clone(),
            value,
        },
    )
    .map(drop)
    .map_err(ops_error)
}

fn set_at(p: &mut Patch, a: &str, value: f32) -> Result<(), DrawError> {
    set(p, &addr(a)?, value)
}

pub(crate) fn enable(p: &mut Patch, id: &ModuleId, on: bool) -> Result<(), DrawError> {
    apply(
        p,
        Op::SetEnabled {
            id: id.clone(),
            enabled: on,
        },
    )
    .map(drop)
    .map_err(ops_error)
}

fn is_on(p: &Patch, id: &str) -> bool {
    ModuleId::new(id)
        .ok()
        .and_then(|m| p.find(&m).map(|(_, x)| x.enabled))
        .unwrap_or(false)
}

fn value(p: &Patch, a: &str) -> Option<f32> {
    p.value(&a.parse().ok()?)
}

/// Add, move or remove the route `src -> dst`.
pub(crate) fn set_route(
    p: &mut Patch,
    src: &ModSource,
    dst: &ParamAddr,
    depth: Option<f32>,
) -> Result<(), DrawError> {
    let existing = p.routes.iter().any(|r| &r.src == src && &r.dst == dst);
    let route = RouteAddr {
        src: src.clone(),
        dst: dst.clone(),
    };
    let op = match (existing, depth) {
        (false, None) => return Ok(()),
        (true, None) => Op::RemoveRoute { route },
        (true, Some(depth)) => Op::SetDepth { route, depth },
        (false, Some(depth)) => Op::InsertRoute {
            index: p.routes.len(),
            route: Route {
                src: src.clone(),
                dst: dst.clone(),
                depth,
            },
        },
    };
    apply(p, op).map(drop).map_err(ops_error)
}

fn src_of(s: &str) -> Result<ModSource, DrawError> {
    s.parse()
        .map_err(|e| DrawError::Ops(format!("source {s}: {e:?}")))
}

fn has_route(p: &Patch, src: &str, dst: &str) -> bool {
    p.routes
        .iter()
        .any(|r| r.src.to_string() == src && r.dst.to_string() == dst)
}

fn routed(p: &Patch, src: &str) -> bool {
    p.routes.iter().any(|r| r.src.to_string() == src)
}

/// What the rules read beyond the patch: the phrase's highest key, `musical`, and whether this is the uniform source.
#[derive(Clone, Copy, Debug)]
struct Ctx {
    seed: u64,
    top_key: u8,
    musical: u8,
    uniform: bool,
}

impl Ctx {
    /// Whether the row at `key` draws from its prior (`musical` %, from `<key>/musical`).
    fn prior(&self, key: &str) -> bool {
        !self.uniform
            && rng(self.seed, &format!("{key}/musical")).below(100) < u64::from(self.musical)
    }
}

/// The sampler: layout 2, the 15 anchors, the strata weights (a sample is a pure function of its key and these).
#[derive(Clone, Debug)]
pub struct Sampler {
    layout: OutputLayout,
    anchors: Vec<Anchor>,
    weights: Weights,
}

impl Sampler {
    /// The sampler for layout 2 at `weights`. When `exclusions` is given, asserts that no anchor is on a list.
    ///
    /// # Errors
    /// An anchor that does not load or project, or one a list names.
    pub fn new(exclusions: Option<&Exclusions>, weights: Weights) -> Result<Sampler, String> {
        let layout = OutputLayout::v2();
        let anchors = anchors::load(&layout)?;
        if let Some(ex) = exclusions {
            for a in &anchors {
                if let Some(hit) = ex.preset(a.stem, &a.name, &a.sha256) {
                    return Err(format!("anchor {}: {hit}", a.stem));
                }
            }
        }
        Ok(Sampler {
            layout,
            anchors,
            weights,
        })
    }

    /// Layout 2.
    pub fn layout(&self) -> &OutputLayout {
        &self.layout
    }

    /// The anchors, projected.
    pub fn anchors(&self) -> &[Anchor] {
        &self.anchors
    }

    /// The strata weights.
    pub fn weights(&self) -> Weights {
        self.weights
    }

    /// The sample of `(stream, run_seed, index)`.
    ///
    /// # Errors
    /// [`DrawError`].
    pub fn draw(&self, stream: &str, run_seed: u64, index: u64) -> Result<Draw, DrawError> {
        let seed = sample_seed(stream, run_seed, index);
        let w = &self.weights;
        let source = pick(
            &mut rng(seed, "source"),
            &[
                (Source::V2, w.sources[0]),
                (Source::Preset, w.sources[1]),
                (Source::Uniform, w.sources[2]),
            ],
        );
        let register = if rng(seed, "register").below(100) < u64::from(w.bass) {
            Register::Bass
        } else {
            Register::Above
        };
        let kind = pick(
            &mut rng(seed, "phrase/kind"),
            &[(Kind::Held, 90), (Kind::Octave, 5), (Kind::Legato, 5)],
        );
        let (notes, length_ms) = phrase(seed, kind, register);
        let rate = pick(&mut rng(seed, "rate"), &RATES);
        let render_seed = derive(seed, fnv1a64(b"render"));
        let top_key = notes.iter().map(|n| n.key).max().unwrap_or(60);
        let mut perturbed = None;
        let (mut patch, anchor, generator) = match source {
            Source::V2 => {
                let (p, g) = self.v2(seed, kind, top_key)?;
                (p, None, Some(g))
            }
            Source::Preset => {
                let (p, i, k) = self.preset(seed, top_key)?;
                perturbed = Some(k);
                (p, Some(i), None)
            }
            Source::Uniform => (self.uniform(seed, notes[0].key, top_key)?, None, None),
        };
        round_entries(&mut patch, &self.layout)?;
        set_at(&mut patch, "osc1.fine", note_noise(seed))?;
        headroom(&mut patch, self.layout.template())?;
        Ok(Draw {
            index,
            seed,
            source,
            register,
            anchor,
            perturbed,
            generator,
            patch,
            notes,
            length_ms,
            rate,
            render_seed,
        })
    }

    // -----------------------------------------------------------------------------------------------------------
    // The v2 source
    // -----------------------------------------------------------------------------------------------------------

    /// Generator v1's patch (rule `old-draws`) from the first of its attempts whose phrase has the kind wanted.
    fn v1(seed: u64, want: Kind, musical: u8) -> Result<(Patch, GenInfo), DrawError> {
        let base = derive(seed, fnv1a64(b"v2/spec"));
        for attempt in 0..PHRASE_TRIES {
            let spec = RandomSpec {
                generator: random::GENERATOR_V1,
                seed: derive(base, attempt) & ((1u64 << SEED_BITS) - 1),
                difficulty: 100,
                amounts: [Some(100); Category::COUNT],
                musical,
                template: random::TEMPLATE_STARTER,
            };
            let g = random::target(&spec).map_err(|e| DrawError::Generate(e.to_string()))?;
            if Kind::of(g.phrase) == Some(want) {
                let patch = g.patch.clone();
                let info = GenInfo {
                    code: ChallengeCode::long(spec, EngineVersion::CURRENT, g.fingerprint.prefix())
                        .ok()
                        .map(|c| c.encode()),
                    fingerprint: g.fingerprint.to_hex(),
                    spec,
                    generated: g,
                };
                return Ok((patch, info));
            }
        }
        Err(DrawError::PhraseMatch)
    }

    fn v2(&self, seed: u64, kind: Kind, top_key: u8) -> Result<(Patch, GenInfo), DrawError> {
        let musical = pick(&mut rng(seed, "v2/musical"), &MUSICAL);
        let (old, info) = Self::v1(seed, kind, musical)?;
        let mut p = self.layout.carry(&old).map_err(ops_error)?;
        let ctx = Ctx {
            seed,
            top_key,
            musical,
            uniform: false,
        };
        // The six switches, each from its own stream at its kind's rate.
        for k in KINDS.iter().filter(|k| k.switch) {
            if rng(seed, &format!("{}.enabled", k.id)).below(100) < u64::from(k.percent) {
                enable(&mut p, &module(k.id)?, true)?;
            }
        }
        draw_audio_cells(&mut p, &ctx)?;
        draw_cells(&mut p, &ctx)?;
        // Which LFOs generator v1 routed (their rate and shape are v1's); a new cell may route the others.
        let v1_routed = [routed(&old, "lfo1"), routed(&old, "lfo2")];
        first_route(&mut p, &ctx, v1_routed)?;
        draw_rows(&mut p, &ctx, v1_routed)?;
        draw_mseg(&mut p, &ctx)?;
        apply_rules(&mut p, &ctx)?;
        Ok((p, info))
    }

    // -----------------------------------------------------------------------------------------------------------
    // The preset source (rule `anchors`, amendment A3)
    // -----------------------------------------------------------------------------------------------------------

    fn preset(&self, seed: u64, top_key: u8) -> Result<(Patch, usize, (usize, usize)), DrawError> {
        let mut r = rng(seed, "preset");
        let i = r.below(self.anchors.len() as u64) as usize;
        let sigma = 0.05 + 0.15 * r.unit_f64();
        let a = &self.anchors[i];
        let mut p = a.projected.clone();
        let entries = anchors::non_default(&self.layout, &p);
        let n = entries.len();
        if n == 0 {
            return Ok((p, i, (0, 0)));
        }
        let k = 1 + r.below(n as u64) as usize;
        // A random k-subset: a partial Fisher-Yates shuffle of the entries.
        let mut order: Vec<usize> = (0..n).collect();
        for j in 0..k {
            let swap = j + r.below((n - j) as u64) as usize;
            order.swap(j, swap);
        }
        let mut chosen: Vec<usize> = order[..k].to_vec();
        chosen.sort_unstable();
        for j in chosen {
            anchors::perturb(&self.layout, &mut p, &entries[j], sigma, &mut r)?;
        }
        let ctx = Ctx {
            seed,
            top_key,
            musical: 100,
            uniform: false,
        };
        operator_on(&mut p)?;
        normalise_mseg(&mut p, self.layout.template())?;
        apply_rules(&mut p, &ctx)?;
        Ok((p, i, (k, n)))
    }

    // -----------------------------------------------------------------------------------------------------------
    // The uniform source
    // -----------------------------------------------------------------------------------------------------------

    fn uniform(&self, seed: u64, first_key: u8, top_key: u8) -> Result<Patch, DrawError> {
        let mut r = rng(seed, "uniform");
        let l = &self.layout;
        let mut p = l.template().clone();
        let ctx = Ctx {
            seed,
            top_key,
            musical: 0,
            uniform: true,
        };
        for e in l.enables() {
            if r.below(2) == 0 {
                enable(&mut p, &e.id, true)?;
            }
        }
        // Layout 1's entries, as `ds1`'s uniform source draws them.
        for e in &l.categorical()[..prefix_count(l, true)] {
            let a = e.addr.to_string();
            // The two random LFO shapes follow the render seed: a nuisance, never drawn (as generator v1).
            let items = if key_of(&a) == "shape" {
                5
            } else {
                e.len() as u64
            };
            set(&mut p, &e.addr, r.below(items) as f32)?;
        }
        for e in &l.continuous()[..prefix_count(l, false)] {
            let (lo, hi) = safe_range(&e.addr.to_string(), e.spec, &p, first_key);
            let (nlo, nhi) = (e.spec.to_norm(lo), e.spec.to_norm(hi));
            let n = nlo + (nhi - nlo) * r.unit_f32();
            set(&mut p, &e.addr, round(e.spec, e.spec.from_norm(n)))?;
        }
        for c in l.routes().iter().filter(|c| c.presence < l.prefix()) {
            let percent = if c.src == ModSource::Velocity {
                25
            } else {
                UNIFORM_CELL_PERCENT
            };
            if r.below(100) < percent {
                let mag = 5.0 * (1 + r.below(20)) as f32;
                let depth = if r.below(2) == 0 { mag } else { -mag };
                set_route(&mut p, &c.src, &c.dst, Some(depth))?;
            }
        }
        draw_audio_cells(&mut p, &ctx)?;
        draw_cells(&mut p, &ctx)?;
        draw_rows(&mut p, &ctx, [true, true])?;
        draw_mseg(&mut p, &ctx)?;
        apply_rules(&mut p, &ctx)?;
        Ok(p)
    }
}

/// How many of the layout's categorical (or continuous) entries belong to layout 1.
fn prefix_count(l: &OutputLayout, categorical: bool) -> usize {
    let list = if categorical {
        l.categorical()
    } else {
        l.continuous()
    };
    list.iter().take_while(|e| e.offset < l.prefix()).count()
}

/// A drawn value made reachable: a whole-number range to the integer, a value list exact, a span to 3 significant
/// digits (rule `rounding`), always inside the spec.
fn round(spec: &ParamSpec, v: f32) -> f32 {
    if spec.is_discrete() {
        spec.clamp(v)
    } else {
        spec.clamp(sig3(spec.clamp(v)))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The audio and modulation cells
// ---------------------------------------------------------------------------------------------------------------

/// The four audio cells, when `wt1` is on: the table's chance in `v2`, 12 % in `uniform`. A PM route's depth is 100;
/// an AM route's is drawn positive in 5 % steps. A route from `osc2` switches `osc2` on (rule `operator`).
fn draw_audio_cells(p: &mut Patch, ctx: &Ctx) -> Result<(), DrawError> {
    if !is_on(p, "wt1") {
        return Ok(());
    }
    for c in &AUDIO_CELLS {
        let key = format!("audio/{}=>{}", c.src, c.dst);
        let mut r = rng(ctx.seed, &key);
        let percent = if ctx.uniform {
            UNIFORM_CELL_PERCENT
        } else {
            u64::from(c.percent)
        };
        if r.below(100) >= percent {
            continue;
        }
        let depth = match c.depth {
            None => PM_DEPTH,
            Some((lo, hi)) => {
                let steps = ((hi - lo) / 5.0) as u64 + 1;
                lo + 5.0 * r.below(steps) as f32
            }
        };
        set_route(p, &src_of(c.src)?, &addr(c.dst)?, Some(depth))?;
    }
    operator_on(p)
}

/// Rule `operator`: an audio route from `osc2` switches `osc2` on.
fn operator_on(p: &mut Patch) -> Result<(), DrawError> {
    if p.routes.iter().any(|r| {
        r.src.to_string() == "osc2" && r.dst.module_id().is_some_and(|m| m.as_str() == "wt1")
    }) && !is_on(p, "osc2")
    {
        enable(p, &module("osc2")?, true)?;
    }
    Ok(())
}

/// Whether a modulation route into `dst` would be heard: its module on, a PM route into `wt1` for `wt1.pm_index`,
/// a pulse wave for `osc1.pw`.
fn dst_heard(p: &Patch, dst: &str) -> bool {
    let module = dst.split('.').next().unwrap_or("");
    if !is_on(p, module) {
        return false;
    }
    match dst {
        "wt1.pm_index" => p.routes.iter().any(|r| r.dst.to_string() == "wt1.pm"),
        "osc1.pw" => value(p, "osc1.wave") == Some(3.0),
        _ => true,
    }
}

/// A route depth: the table's prior for the destination (a magnitude uniform in `lo..hi`, negative with its
/// share) or, outside the prior, 5–100 % of either sign; in 5 % steps, never 0.
fn cell_depth(ctx: &Ctx, key: &str, dst: &str) -> f32 {
    let mut r = rng(ctx.seed, &format!("{key}/depth"));
    let prior = DEPTHS.iter().find(|d| d.dst == dst);
    match prior {
        Some(d) if ctx.prior(key) => {
            let mag = d.lo + (d.hi - d.lo) * r.unit_f32();
            let neg = r.below(100) < u64::from(d.negative);
            depth_step(if neg { -mag } else { mag })
        }
        _ => {
            let mag = 5.0 * (1 + r.below(20)) as f32;
            if r.below(2) == 0 { mag } else { -mag }
        }
    }
}

/// The 28 appended modulation cells. `env2` and the LFOs: each cell with its chance when its destination is heard
/// (12 % in `uniform`). `mseg1`: routed with its kind's rate; the first destination by the cells' weights among
/// those heard, each other with [`MSEG_EXTRA_PERCENT`] (in `uniform`, each cell 12 %).
fn draw_cells(p: &mut Patch, ctx: &Ctx) -> Result<(), DrawError> {
    for c in CELLS.iter().filter(|c| c.src != "mseg1") {
        let key = format!("cell/{}->{}", c.src, c.dst);
        let percent = if ctx.uniform {
            UNIFORM_CELL_PERCENT
        } else {
            u64::from(c.percent)
        };
        if dst_heard(p, c.dst) && rng(ctx.seed, &key).below(100) < percent {
            let d = cell_depth(ctx, &key, c.dst);
            set_route(p, &src_of(c.src)?, &addr(c.dst)?, Some(d))?;
        }
    }
    let mseg: Vec<_> = CELLS.iter().filter(|c| c.src == "mseg1").collect();
    if ctx.uniform {
        for c in mseg {
            let key = format!("cell/{}->{}", c.src, c.dst);
            if rng(ctx.seed, &key).below(100) < UNIFORM_CELL_PERCENT {
                let d = cell_depth(ctx, &key, c.dst);
                set_route(p, &src_of(c.src)?, &addr(c.dst)?, Some(d))?;
            }
        }
        return Ok(());
    }
    let rate = KINDS
        .iter()
        .find(|k| k.id == "mseg1")
        .map_or(0, |k| k.percent);
    let mut r = rng(ctx.seed, "mseg1.routed");
    if r.below(100) >= u64::from(rate) {
        return Ok(());
    }
    let open: Vec<(usize, u32)> = mseg
        .iter()
        .enumerate()
        .filter(|(_, c)| dst_heard(p, c.dst))
        .map(|(i, c)| (i, u32::from(c.percent)))
        .collect();
    if open.is_empty() {
        return Ok(());
    }
    let first = pick(&mut rng(ctx.seed, "mseg1/first"), &open);
    for (i, _) in &open {
        let c = mseg[*i];
        let key = format!("cell/{}->{}", c.src, c.dst);
        if *i == first || rng(ctx.seed, &key).below(100) < u64::from(MSEG_EXTRA_PERCENT) {
            let d = cell_depth(ctx, &key, c.dst);
            set_route(p, &src_of(c.src)?, &addr(c.dst)?, Some(d))?;
        }
    }
    Ok(())
}

/// Generator v1's LFO shape prior (`priors::v1::SHAPE_PRIOR`; pinned against its source by a test).
pub const V1_SHAPE_PRIOR: [(f32, u32); 5] = [(0.0, 55), (1.0, 20), (4.0, 10), (2.0, 8), (3.0, 7)];
/// Generator v1's LFO rate prior for a destination it does not name (`priors::v1::lfo_rate_prior`'s last arm), Hz.
pub const V1_RATE_PRIOR: (f64, f64) = (0.5, 5.0);
/// Generator v1's uniform LFO rates (`priors::v1::lfo_rates`), Hz.
pub const V1_RATE_RANGE: (f32, f32) = (0.25, 20.0);
/// Generator v1's second oscillator's level prior (`30 + 60 u`, `priors::v1`'s `osc2.level`).
pub const V1_OSC2_LEVEL: (f32, f32) = (30.0, 90.0);

/// Rule `first-route`: an LFO that only a new cell routes draws its shape by generator v1's prior (uniform over its
/// five shapes outside the prior); its rate is its row's (`draw_rows`).
fn first_route(p: &mut Patch, ctx: &Ctx, v1_routed: [bool; 2]) -> Result<(), DrawError> {
    for (i, id) in ["lfo1", "lfo2"].iter().enumerate() {
        if v1_routed[i] || !routed(p, id) {
            continue;
        }
        let key = format!("{id}.shape/first-route");
        let mut r = rng(ctx.seed, &key);
        let shape = if ctx.prior(&key) {
            pick(&mut r, &V1_SHAPE_PRIOR)
        } else {
            r.below(5) as f32
        };
        set_at(p, &format!("{id}.shape"), shape)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// The table's rows
// ---------------------------------------------------------------------------------------------------------------

/// The parameter key of an address (`lfo1.rate` is `rate`).
pub(crate) fn key_of(addr: &str) -> &str {
    addr.rsplit('.').next().unwrap_or(addr)
}

/// Whether `row`'s gate is open on `p`.
fn gate_open(p: &Patch, row: &Param) -> bool {
    let module = row.addr.split('.').next().unwrap_or("");
    match row.gate {
        Gate::On => is_on(p, module),
        Gate::Item { addr, items } => {
            is_on(p, module) && value(p, addr).is_some_and(|v| items.contains(&v))
        }
        Gate::AtLeast { addr, min } => {
            is_on(p, module) && value(p, addr).is_some_and(|v| v >= f32::from(min))
        }
        Gate::AudioInto(dst) => p.routes.iter().any(|r| r.dst.to_string() == dst),
        Gate::Routed => routed(p, module),
        Gate::Operator { src, dst } => has_route(p, src, dst),
    }
}

/// A value of `range`, uniformly (in the parameter's normalised scale for a span).
fn uniform_value(range: Range, spec: &ParamSpec, r: &mut Rng) -> f32 {
    match range {
        Range::Span(lo, hi) => {
            let (a, b) = (spec.to_norm(lo), spec.to_norm(hi));
            spec.from_norm(a + (b - a) * r.unit_f32()).clamp(lo, hi)
        }
        Range::Whole(lo, hi) => f32::from(lo) + r.below((hi - lo + 1) as u64) as f32,
        Range::Values(values) => values[r.below(values.len() as u64) as usize],
    }
}

fn in_range(range: Range, v: f32) -> bool {
    match range {
        Range::Span(lo, hi) => (lo..=hi).contains(&v),
        Range::Whole(lo, hi) => (f32::from(lo)..=f32::from(hi)).contains(&v),
        Range::Values(values) => values.contains(&v),
    }
}

/// A grid speed: a tempo and a division by their weights, as Hz or ms.
fn grid_value(grid: Grid, r: &mut Rng) -> f32 {
    let bpm = pick(r, &TEMPOS);
    match grid {
        Grid::Hz => v2::grid_hz(bpm, pick(r, &DIVISIONS)) as f32,
        Grid::SlowHz => v2::grid_hz(bpm, pick(r, &SLOW_DIVISIONS)) as f32,
        Grid::Ms => v2::grid_ms(bpm, pick(r, &DIVISIONS)) as f32,
    }
}

/// A value of `prior` for `row` (the musical draw). `v1` answers [`Prior::V1`]: generator v1's own value or prior.
fn prior_value(
    prior: &Prior,
    row: &Param,
    p: &Patch,
    r: &mut Rng,
    seed: u64,
    v1: &dyn Fn(&mut Rng) -> f32,
) -> f32 {
    match *prior {
        Prior::Linear(lo, hi) => lo + (hi - lo) * r.unit_f32(),
        Prior::Log(lo, hi) => log_uniform(r, f64::from(lo), f64::from(hi)) as f32,
        Prior::Pick(items) => pick(r, items),
        Prior::Mostly {
            value,
            percent,
            otherwise,
        } => {
            if r.below(100) < u64::from(percent) {
                value
            } else {
                prior_value(otherwise, row, p, r, seed, v1)
            }
        }
        Prior::Signed {
            negative,
            magnitude,
        } => {
            let neg = r.below(100) < u64::from(negative);
            let m = prior_value(magnitude, row, p, r, seed, v1);
            if neg { -m } else { m }
        }
        Prior::Grid {
            grid,
            percent,
            otherwise,
        } => {
            if r.below(100) < u64::from(percent) {
                let g = grid_value(grid, r);
                let capped = row.addr != "mseg1.length" || g <= MSEG_LENGTH_CAP_MS;
                if in_range(row.range, g) && capped {
                    return g;
                }
            }
            prior_value(otherwise, row, p, r, seed, v1)
        }
        Prior::By {
            addr,
            cases,
            otherwise,
        } => {
            let now = value(p, addr);
            let chosen = cases
                .iter()
                .find(|(item, _)| Some(*item) == now)
                .map_or(otherwise, |(_, pr)| pr);
            prior_value(chosen, row, p, r, seed, v1)
        }
        Prior::Vowel(i) => {
            // The vowel is shared by f1 and f2 (one stream), the jitter is each formant's own.
            let v = rng(seed, "formant1/vowel").below(VOWELS.len() as u64) as usize;
            let st = (2.0 * r.unit_f64() - 1.0) * f64::from(VOWEL_JITTER_ST);
            (f64::from(VOWELS[v].1[i.min(1)]) * math::pow(2.0, st / 12.0)) as f32
        }
        // The MSEG's shape is drawn whole (`draw_mseg`); a row with this prior is never drawn alone.
        Prior::Shape => value(p, row.addr).unwrap_or(0.0),
        Prior::V1 => v1(r),
    }
}

/// Every non-shape row of the table, in its order, under its gate: the prior (`musical` %) or uniform over the
/// row's range, then the key-dependent cap and rounding. The old rows: an LFO's rate (when it is routed) is half
/// the time on the tempo grid, else generator v1's draw; an FM operator's `osc2` wave, interval above `wt1.semi`
/// and level (rules `operator` and `whole-semis`).
fn draw_rows(p: &mut Patch, ctx: &Ctx, v1_routed: [bool; 2]) -> Result<(), DrawError> {
    for row in &PARAMS {
        if matches!(row.prior, Prior::Shape)
            || row.addr == "mseg1.mode"
            || row.addr == "mseg1.length"
        {
            continue; // the MSEG is drawn whole by `draw_mseg`
        }
        if !gate_open(p, row) {
            continue;
        }
        // In the uniform source the old LFO rates are layout 1's own uniform draws already.
        if ctx.uniform && row.old && key_of(row.addr) == "rate" {
            continue;
        }
        let a = addr(row.addr)?;
        let spec = p
            .spec(&a)
            .ok_or_else(|| DrawError::Ops(format!("no {}", row.addr)))?;
        let mut r = rng(ctx.seed, row.addr);
        let current = p.value(&a).unwrap_or(0.0);
        let lfo = ["lfo1", "lfo2"]
            .iter()
            .position(|l| row.addr.starts_with(l));
        let v1 = |r: &mut Rng| -> f32 {
            match row.addr {
                "lfo1.rate" | "lfo2.rate" if lfo.is_some_and(|i| v1_routed[i]) => current,
                "lfo1.rate" | "lfo2.rate" => {
                    log_uniform(r, V1_RATE_PRIOR.0, V1_RATE_PRIOR.1) as f32
                }
                "osc2.level" => {
                    V1_OSC2_LEVEL.0 + (V1_OSC2_LEVEL.1 - V1_OSC2_LEVEL.0) * r.unit_f32()
                }
                _ => current,
            }
        };
        let mut v = if ctx.prior(row.addr) {
            prior_value(&row.prior, row, p, &mut r, ctx.seed, &v1)
        } else if row.old && key_of(row.addr) == "rate" {
            // Outside the prior, an LFO's rate is generator v1's uniform draw (its range is the row's).
            uniform_value(row.range, spec, &mut r)
        } else {
            match (row.addr, row.range) {
                // Rule lfo-phase: a sine, triangle or square takes 0 or 90 degrees, in the uniform source too.
                (a, Range::Values(_)) if key_of(a) == "phase" => {
                    let shape = value(p, &a.replace("phase", "shape")).unwrap_or(0.0);
                    if shape == 2.0 || shape == 3.0 {
                        90.0 * r.below(4) as f32
                    } else {
                        90.0 * r.below(2) as f32
                    }
                }
                _ => uniform_value(row.range, spec, &mut r),
            }
        };
        if row.addr == "osc2.semi" {
            // Rule whole-semis: an operator's semi is wt1.semi plus the drawn interval, within 24 of 0.
            v = (value(p, "wt1.semi").unwrap_or(0.0) + v).clamp(-24.0, 24.0);
        }
        if let Some(cap) = row.cap
            && pitch(p, ctx) > i32::from(cap.above)
        {
            v = v.min(cap.max);
        }
        v = match row.range {
            Range::Whole(lo, hi) => v.round().clamp(f32::from(lo), f32::from(hi)),
            Range::Values(_) => v,
            Range::Span(lo, hi) => sig3(v.clamp(lo, hi)).clamp(lo, hi),
        };
        set(p, &a, spec.clamp(v))?;
    }
    Ok(())
}

/// The sounding pitch the key caps read: the phrase's highest key plus `wt1.semi`.
fn pitch(p: &Patch, ctx: &Ctx) -> i32 {
    i32::from(ctx.top_key) + value(p, "wt1.semi").unwrap_or(0.0).round() as i32
}

/// The MSEG, when a route leaves it (rule `mseg-shape`): its mode, its length (the tempo grid half the time, at
/// most [`MSEG_LENGTH_CAP_MS`]) and a shape from the table's families (the `random` family outside the prior and in
/// the uniform source), times rising from 0 to 100 %, levels spanning 0–100 %, whole percent; the points beyond
/// `points` keep the template's values.
fn draw_mseg(p: &mut Patch, ctx: &Ctx) -> Result<(), DrawError> {
    if !routed(p, "mseg1") {
        return Ok(());
    }
    let row = |a: &str| {
        PARAMS
            .iter()
            .find(|r| r.addr == a)
            .expect("the table's row")
    };
    let prior = ctx.prior("mseg1");
    let mut r = rng(ctx.seed, "mseg1.mode");
    let mode_row = row("mseg1.mode");
    let mode = if prior {
        prior_value(&mode_row.prior, mode_row, p, &mut r, ctx.seed, &|_| 0.0)
    } else {
        uniform_value(
            mode_row.range,
            p.spec(&addr("mseg1.mode")?).expect("mode"),
            &mut r,
        )
    };
    set_at(p, "mseg1.mode", mode)?;
    let len_row = row("mseg1.length");
    let spec = p.spec(&addr("mseg1.length")?).expect("length");
    let mut r = rng(ctx.seed, "mseg1.length");
    let length = if prior {
        prior_value(&len_row.prior, len_row, p, &mut r, ctx.seed, &|_| 1_000.0)
    } else {
        let Range::Span(lo, _) = len_row.range else {
            unreachable!("mseg1.length is a span")
        };
        uniform_value(Range::Span(lo, MSEG_LENGTH_CAP_MS), spec, &mut r)
    };
    set_at(p, "mseg1.length", sig3(length.min(MSEG_LENGTH_CAP_MS)))?;
    let family = if prior {
        pick(&mut rng(ctx.seed, "mseg1/family"), &FAMILIES)
    } else {
        Family::Random
    };
    let base = derive(ctx.seed, fnv1a64(b"mseg1/shape"));
    let u = |i: usize| (derive(base, i as u64) >> 40) as f32 / 16_777_216.0;
    let points = v2::mseg_shape(family, &u);
    set_at(p, "mseg1.points", points.len() as f32)?;
    for (i, pt) in points.iter().enumerate() {
        let n = i + 1;
        if n > 1 {
            set_at(p, &format!("mseg1.time{n}"), pt.time)?;
        }
        set_at(p, &format!("mseg1.level{n}"), pt.level)?;
        if n < 8 {
            set_at(p, &format!("mseg1.curve{n}"), pt.curve)?;
        }
    }
    Ok(())
}

/// Rule `mseg-shape` on a perturbed anchor: times strictly rising in whole percent from 0, levels and curves
/// whole percent, the last live point's curve 0, the points beyond `points` at the template's values, the length
/// within the cap.
fn normalise_mseg(p: &mut Patch, template: &Patch) -> Result<(), DrawError> {
    let points = value(p, "mseg1.points").unwrap_or(2.0).round() as usize;
    let mut last = 0.0f32;
    for n in 1..=points.min(8) {
        let t = if n == 1 {
            0.0
        } else {
            let most = 100.0 - (points - n) as f32;
            value(p, &format!("mseg1.time{n}"))
                .unwrap_or(100.0)
                .round()
                .clamp(last + 1.0, most)
        };
        if n > 1 {
            set_at(p, &format!("mseg1.time{n}"), t)?;
        }
        last = t;
        let level = value(p, &format!("mseg1.level{n}")).unwrap_or(0.0).round();
        set_at(p, &format!("mseg1.level{n}"), level)?;
        if n < 8 {
            let c = if n == points {
                0.0
            } else {
                value(p, &format!("mseg1.curve{n}")).unwrap_or(0.0).round()
            };
            set_at(p, &format!("mseg1.curve{n}"), c)?;
        }
    }
    // Points beyond `points` keep the template's values.
    for n in points.min(8) + 1..=8 {
        for key in ["time", "level", "curve"] {
            let a = format!("mseg1.{key}{n}");
            if let Some(t) = value(template, &a)
                && value(p, &a) != Some(t)
            {
                set_at(p, &a, t)?;
            }
        }
    }
    if let Some(len) = value(p, "mseg1.length")
        && len > MSEG_LENGTH_CAP_MS
    {
        set_at(p, "mseg1.length", MSEG_LENGTH_CAP_MS)?;
    }
    Ok(())
}

/// The rules a drawn patch obeys whatever its source: `ott-balance`, `formant-order`, `warp-amount`, `lfo-phase`
/// (quarter turns, a one-shot at [`ONE_SHOT_MIN_HZ`] or faster), `am-balance`, `key-caps`, and the routes' 5 % steps
/// (`rounding`).
fn apply_rules(p: &mut Patch, ctx: &Ctx) -> Result<(), DrawError> {
    // ott-balance: the amount the stream names is 100.
    if is_on(p, "ott1") {
        let up = value(p, "ott1.upward").unwrap_or(100.0);
        let down = value(p, "ott1.downward").unwrap_or(100.0);
        if up < 100.0 && down < 100.0 {
            let side = if rng(ctx.seed, "ott1/side").below(2) == 0 {
                "ott1.upward"
            } else {
                "ott1.downward"
            };
            set_at(p, side, 100.0)?;
        }
    }
    // formant-order: f2 at least 1.2 f1.
    if let (Some(f1), Some(f2)) = (value(p, "formant1.f1"), value(p, "formant1.f2"))
        && f2 < 1.2 * f1
    {
        set_at(p, "formant1.f2", sig3_up(1.2 * f1))?;
    }
    // warp-amount: at least 10 % from the identity; positive for sync and quantize.
    if let (Some(warp), Some(amount)) = (value(p, "wt1.warp"), value(p, "wt1.warp_amount"))
        && warp > 0.0
    {
        let mut a = if amount.abs() < 10.0 {
            if amount < 0.0 { -10.0 } else { 10.0 }
        } else {
            amount
        };
        if warp == 4.0 || warp == 5.0 {
            a = a.abs();
        }
        if a != amount {
            set_at(p, "wt1.warp_amount", a)?;
        }
    }
    for id in ["lfo1", "lfo2"] {
        // lfo-phase: quarter turns; a symmetric shape at 0 or 90 (a half turn is a negated depth).
        if let (Some(shape), Some(phase)) = (
            value(p, &format!("{id}.shape")),
            value(p, &format!("{id}.phase")),
        ) {
            let mut q = (phase / 90.0).round() * 90.0 % 360.0;
            if !(shape == 2.0 || shape == 3.0) && q >= 180.0 && routed(p, id) {
                // The same sound, said once: lose the half turn and negate the LFO's depths.
                q -= 180.0;
                let mine: Vec<(ModSource, ParamAddr, f32)> = p
                    .routes
                    .iter()
                    .filter(|r| r.src.to_string() == id)
                    .map(|r| (r.src.clone(), r.dst.clone(), -r.depth))
                    .collect();
                for (s, d, depth) in mine {
                    set_route(p, &s, &d, Some(depth))?;
                }
            }
            if q != phase {
                set_at(p, &format!("{id}.phase"), q)?;
            }
        }
        // A one-shot cycle that ends inside the 2 s clip (the F3m judge's M5): at 0.5 Hz one cycle fills the window,
        // so the one-shot is not heard.
        if value(p, &format!("{id}.one_shot")) == Some(1.0)
            && let Some(rate) = value(p, &format!("{id}.rate"))
            && rate < ONE_SHOT_MIN_HZ
        {
            set_at(p, &format!("{id}.rate"), ONE_SHOT_MIN_HZ)?;
        }
    }
    // am-balance (the F3m judge's M4): wt1's output is level * (am/100 + the AM inputs' depths/100 * input), so the
    // larger of am and the largest AM depth is 100 and wt1.level takes the scale (in ring mode the depth is 100).
    am_balance(p)?;
    // key-caps, in every source.
    if pitch(p, ctx) > 72 {
        for (a, max) in [("wt1.pm_index", 2.5), ("wt1.feedback", 50.0)] {
            if value(p, a).is_some_and(|v| v > max) {
                set_at(p, a, max)?;
            }
        }
    }
    // rounding: every route depth in 5 % steps, never 0 (a PM route's is 100).
    let depths: Vec<(ModSource, ParamAddr, f32)> = p
        .routes
        .iter()
        .filter(|r| depth_step(r.depth) != r.depth)
        .map(|r| (r.src.clone(), r.dst.clone(), depth_step(r.depth)))
        .collect();
    for (s, d, depth) in depths {
        set_route(p, &s, &d, Some(depth))?;
    }
    Ok(())
}

/// Rule `am-balance`: with an AM route into `wt1.am`, the larger of `wt1.am` and the largest AM depth is set to 100
/// and the others divided by the same factor, which `wt1.level` and every route depth into it are multiplied by,
/// unless `wt1.level` plus every |depth| into it passes 100 (layout 2's canonicalise holds the same rule, so a patch
/// from any source is balanced before it is rendered).
fn am_balance(p: &mut Patch) -> Result<(), DrawError> {
    let am_addr = addr("wt1.am")?;
    let level_addr = addr("wt1.level")?;
    let inputs: Vec<(ModSource, f32)> = p
        .routes
        .iter()
        .filter(|r| r.dst == am_addr)
        .map(|r| (r.src.clone(), r.depth))
        .collect();
    if inputs.is_empty() {
        return Ok(());
    }
    let am = p.value(&am_addr).unwrap_or(100.0);
    let top = inputs.iter().map(|(_, d)| d.abs()).fold(am, f32::max);
    let Some(level) = p.value(&level_addr) else {
        return Ok(());
    };
    if top <= 0.0 || top >= 100.0 {
        return Ok(());
    }
    // Where the level's routes could push it past 100 % it clamps, and scaled it would not: no balance (as layout
    // 2's canonicalise).
    let reach: f32 = p
        .routes
        .iter()
        .filter(|r| r.dst == level_addr)
        .map(|r| r.depth.abs())
        .sum();
    if level + reach > 100.0 {
        return Ok(());
    }
    let k = top / 100.0;
    let scaled = |x: f32| {
        if x.abs() == top {
            100.0f32.copysign(x)
        } else {
            x / k
        }
    };
    set(p, &am_addr, scaled(am))?;
    for (src, depth) in inputs {
        set_route(p, &src, &am_addr, Some(scaled(depth)))?;
    }
    set(p, &level_addr, level * k)?;
    let into_level: Vec<(ModSource, f32)> = p
        .routes
        .iter()
        .filter(|r| r.dst == level_addr)
        .map(|r| (r.src.clone(), r.depth * k))
        .collect();
    for (src, depth) in into_level {
        set_route(p, &src, &level_addr, Some(depth))?;
    }
    Ok(())
}

/// Rule `rounding` on every continuous layout entry, whatever the source: 3 significant digits, a whole-number row
/// (`wt1.semi`, `comb1.semi`) to the integer (generator v1's values and the table's draws are already there; an
/// anchor's own values are brought there, which moves none by a just-noticeable step).
pub(crate) fn round_entries(p: &mut Patch, layout: &OutputLayout) -> Result<(), DrawError> {
    for e in layout.continuous() {
        let Some(x) = p.value(&e.addr) else { continue };
        let whole = PARAMS
            .iter()
            .any(|r| r.addr == e.addr.to_string() && matches!(r.range, Range::Whole(..)));
        let y = if whole { x.round() } else { round(e.spec, x) };
        if y != x {
            set(p, &e.addr, e.spec.clamp(y))?;
        }
    }
    Ok(())
}

/// Rule `headroom`: when the enabled sources' levels (`wt1.level` among them) sum above 100 %, `master.level` is
/// template 1's lowered by their sum in 0.5 dB steps, at most 12 dB (generator v1's rule, `random::headroom`).
fn headroom(p: &mut Patch, template: &Patch) -> Result<(), DrawError> {
    let sum: f64 = p
        .generators
        .iter()
        .filter(|m| m.enabled)
        .filter_map(|m| m.get("level"))
        .map(|l| f64::from(l) / 100.0)
        .sum();
    let a = addr("master.level")?;
    let base = template.value(&a).unwrap_or(0.0);
    let spec = p.spec(&a).expect("master.level");
    let target = if sum <= 1.0 {
        base
    } else {
        let db = ((20.0 * math::log10(sum) * 2.0).ceil() / 2.0).min(12.0);
        spec.clamp(base.min(-db as f32))
    };
    if p.value(&a) != Some(target) {
        set(p, &a, target)?;
    }
    Ok(())
}

/// The plain range the uniform source covers for one of layout 1's continuous entries (`ds1`'s safe ranges).
pub fn safe_range(addr: &str, spec: &ParamSpec, p: &Patch, first_key: u8) -> (f32, f32) {
    let value = |a: &str| a.parse::<ParamAddr>().ok().and_then(|a| p.value(&a));
    match addr {
        "osc1.semi" | "osc2.semi" => (-24.0, 24.0),
        "osc2.level" | "noise1.level" => (5.0, 100.0),
        "filter1.resonance" => (0.0, 80.0),
        "filter1.drive" => (0.0, 12.0),
        "env1.attack" | "env1.decay" | "env1.release" | "env2.attack" | "env2.decay"
        | "env2.release" => (0.0, 1_500.0),
        "lfo1.rate" | "lfo2.rate" => V1_RATE_RANGE,
        "voice.glide" => (5.0, 1_000.0),
        "reverb1.wet" => (-60.0, 0.0),
        "reverb1.decay" => (100.0, 8_000.0),
        "filter1.cutoff" => {
            let semi = value("osc1.semi").unwrap_or(0.0);
            let f0 = (440.0
                * math::pow(2.0, (f64::from(first_key) - 69.0 + f64::from(semi)) / 12.0))
                as f32;
            match value("filter1.mode").map_or(0, |m| m as u8) {
                0 => (f0.max(20.0), 20_000.0),
                1 => ((0.5 * f0).max(20.0), 12_000.0),
                2 => (20.0, (8.0 * f0).clamp(40.0, 20_000.0)),
                _ => ((0.5 * f0).max(20.0), 16_000.0),
            }
        }
        _ => (spec.min(), spec.max()),
    }
}

/// `osc1.fine`: a quarter in tune, the rest uniform over ±50 ct in tenths of a cent (as `ds1`).
fn note_noise(seed: u64) -> f32 {
    let mut r = rng(seed, "noise");
    if r.below(4) == 0 {
        return 0.0;
    }
    (r.below(1001) as f32 - 500.0) / 10.0
}

/// A phrase of `kind` in `register`: the notes (the first at 0 ms) and the render's length in ms. `ds1`'s phrase,
/// with the first key in the register's range.
fn phrase(seed: u64, kind: Kind, register: Register) -> (Vec<PhraseNote>, u32) {
    let mut r = rng(seed, "phrase");
    let length_ms = 3_000 + 250 * r.below(5) as u32;
    let hold = |r: &mut Rng, lo: f64, hi: f64| (1000.0 * log_uniform(r, lo, hi)).round() as u32;
    let velocity = |r: &mut Rng| 30 + r.below(98) as u8;
    let note = |key: u8, velocity: u8, start_ms: u32, hold_ms: u32| PhraseNote {
        key,
        velocity,
        start_ms,
        hold_ms,
    };
    let key_in = |r: &mut Rng, lo: u8, hi: u8| lo + r.below(u64::from(hi - lo) + 1) as u8;
    let bass = register == Register::Bass;
    match kind {
        Kind::Held => {
            let key = if bass {
                key_in(&mut r, 24, 48)
            } else {
                key_in(&mut r, 49, 84)
            };
            let v = velocity(&mut r);
            let h = hold(&mut r, 0.08, 4.0);
            (vec![note(key, v, 0, h)], length_ms)
        }
        Kind::Octave => {
            let key = if bass {
                key_in(&mut r, 24, 48)
            } else {
                key_in(&mut r, 49, 72)
            };
            let va = velocity(&mut r);
            let ha = hold(&mut r, 0.08, 1.5);
            let gap = hold(&mut r, 0.05, 0.5);
            let vb = if va > 78 {
                va - 15 - r.below(u64::from(va) - 45) as u8
            } else {
                va + 15 + r.below(113 - u64::from(va)) as u8
            };
            let hb = hold(&mut r, 0.08, 1.5);
            (
                vec![note(key, va, 0, ha), note(key + 12, vb, ha + gap, hb)],
                length_ms,
            )
        }
        Kind::Legato => {
            let key = if bass {
                key_in(&mut r, 33, 48)
            } else {
                key_in(&mut r, 49, 75)
            };
            let interval: i16 = pick(
                &mut r,
                &[
                    (2, 2),
                    (3, 2),
                    (4, 2),
                    (5, 2),
                    (7, 3),
                    (9, 1),
                    (-2, 2),
                    (-3, 2),
                    (-4, 2),
                    (-5, 2),
                    (-7, 3),
                    (-9, 1),
                ],
            );
            let v = velocity(&mut r);
            let ha = hold(&mut r, 0.2, 1.5);
            let overlap = 0.4 + 0.5 * r.unit_f64();
            let start_b = (f64::from(ha) * overlap).floor() as u32;
            let hb = hold(&mut r, 0.08, 1.5);
            let key_b = (i16::from(key) + interval) as u8;
            (
                vec![note(key, v, 0, ha), note(key_b, v, start_b, hb)],
                length_ms,
            )
        }
    }
}

#[cfg(test)]
mod tests;
