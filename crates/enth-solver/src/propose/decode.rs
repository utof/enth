//! **Owner: lane F3C** (the model contract, freeze point F3s); lane ONX builds inference on it. Pre-declared by lane
//! S0s (R3).
//!
//! The model's **output layout** and the mapping between its vectors and patches (docs/r3.md, "The model contract
//! (F3s)"). Patches store plain values in real units; the normalised 0–1 domain of each [`ParamSpec`] exists only
//! at this boundary (AGENTS.md).
//!
//! # Layout 1 (`propose-layout/1`)
//!
//! What the model predicts is **generator v1's draw set on template 0** (`enth_challenge::priors::v1`'s table over
//! the frozen starter superset), the label space of `ds1`, which reuses v1's draws: the parameters v1 can draw, the
//! four modules v1 can switch on (structure), and the routes v1 can add, as a fixed source × destination grid (no
//! slot symmetry). Every hypothesis is one row of [`OutputLayout::width`] `f32`s, in five segments:
//!
//! | Segment | Entries | Each is | Decoded as |
//! | --- | --- | --- | --- |
//! | continuous | the `Float` parameters | the [`ParamSpec`] normalised value, 0–1 | clamped to 0–1, then [`ParamSpec::from_norm`] |
//! | categorical | one group of logits per `Enum` parameter, one logit per item | a logit | the arg-max item (ties: the lower index) |
//! | structure | one per module the template has switched off | a logit | on when above 0 |
//! | route presence | one per grid cell, source-major | a logit | a route when above 0 and its depth is not 0 |
//! | route depth | one per grid cell, the same order | `(depth / 100 + 1) / 2`, 0–1 | `depth = (2n − 1) · 100` % of the destination's range |
//!
//! **The order is built from the template and the catalogue** ([`OutputLayout::build`]): the built-in `voice`
//! first, then the template's modules in file order (generators, voice effects, effects, modulators), each in its
//! kind's spec order; route sources are the template's modules in that order, then the built-in sources (velocity,
//! key, mod wheel, macros). The layout's sets are the lists below; adding a parameter elsewhere in the catalogue
//! moves nothing.
//!
//! # The layout hash (the "catalogue hash")
//!
//! [`OutputLayout::canonical_text`] writes one line per entry with **exactly what decoding reads**: the address,
//! the kind, range, scale, unit and items of its spec, the template's value, the offsets; plus the destination
//! spec of every route cell. Its SHA-256 ([`OutputLayout::sha256`]) is what a model file's header carries and what
//! [`pack`](super::pack) checks against this build. So a catalogue edit to a field a layout entry reads, a renamed
//! key, or a changed template value changes the hash and refuses old models; a new parameter, module kind or enum
//! item elsewhere does not. `layout-v1.txt` pins the text (`the_v1_layout_is_pinned`).
//!
//! # Decoding and labels
//!
//! Both read a [`Hearing`]: the key the model is told (the intake's, never a `--perf` override), its pitch offset,
//! and the phrase the patch is heard through, built at run time (the F3s judge's M1–M3, S8).
//!
//! - **Labels** ([`OutputLayout::encode`], for `tools/datagen`, lane DG) canonicalise under **the sample's phrase**
//!   ([`Hearing::sample`]): a route the phrase cannot reveal is removed, then every layout parameter it cannot reveal
//!   goes back to the template's value. Then **the semis are re-keyed to the told key**: `osc1.semi` and `osc2.semi`
//!   move by (the phrase's first key − the told key), so two sounds the model cannot tell apart (a semi of +12 at C3,
//!   a semi of 0 at C4) get one label; a re-key that leaves ±48 semitones, or meets a heard keytrack (which follows
//!   the played key, not the semis), is refused ([`LayoutError::Rekey`]). The loss mask has no loss on what the
//!   phrase does not reveal and, when the first note-off falls at or after the model's 2 s window
//!   ([`WINDOW_S`]), none on the envelopes' releases, which the model cannot see.
//! - **Decoding** ([`OutputLayout::decode`], lane MS) writes a hypothesis onto the template (structure, categoricals,
//!   values, routes), canonicalises it under **the job's performance** ([`Hearing::job`]: the key the job plays, its
//!   hold and its scored window, so a long attack the job reveals is kept), re-keys the semis from the told key to
//!   the job's key (they differ only under a `--perf` override), and sets `osc1.fine` from the pitch offset:
//!   `100 · context[1]` cents, within ±50 (layout 1's **context entry**), so a proposal starts in tune.
//!
//! So a label is exactly what decoding gives back when the job's performance is the sample's phrase (structure,
//! categoricals and routes exact; values within the `f32` rounding of the normalised domain; tested under the held
//! phrase, a 2.8 s pad and a 0.3 s note). Symmetric slots (the two LFOs with their route rows) are left to the loss
//! (lane TR: the minimum over the two permutations). Under one note, 14 of the 102 values never reach a decoded
//! patch (`voice.mode`, `voice.glide`, `filter1.keytrack`, `env1.velocity` and the velocity row of the route grid):
//! they stay in the layout for phrases that reveal them.
//!
//! **Render what you label.** Canonicalising resets what the phrase cannot reveal, which is not always silent (a
//! keytrack under one note is a cutoff move; a velocity amount under one velocity scales a depth): `ds1` renders the
//! patch [`OutputLayout::canonicalise`] leaves under the sample's phrase (generator v1 already draws only what the
//! phrase reveals; projected presets need it).
//!
//! # Layout 2 (`propose-layout/2`, lane LAY, S2b freeze F2b)
//!
//! **Layout 1's 102 entries, then the priors v2 table's label space on template 1**
//! (`enth_challenge::random::v2`, docs/phase-s2b.md): [`OutputLayout::build`]`(2, 2, 1)`. Layout 1's lists are built
//! on template 1, where every old module has template 0's values, so its entry lines are layout 1's byte for byte
//! (`layout_2_starts_with_layout_1s_entries`). Then come, each in the template's order:
//!
//! | Segment | Row | Entries | Decoded as |
//! | --- | --- | --- | --- |
//! | continuous | 102–160 | the 59 new `Float` parameters | as layout 1 |
//! | categorical | 161–211 | 11 groups, 51 logits: five `Enum`s, the LFOs' `one_shot`, and three **choices** (`wt1.unison` 1–8, `mseg1.points` 2–8, each LFO's `phase` in quarter turns) | the arg-max item's listed value ([`ParamEntry::choices`]) |
//! | structure | 212–217 | `wt1`, `comb1`, `formant1`, `dist1`, `ott1`, `chorus1` | as layout 1 |
//! | route presence, depth | 218–245, 246–273 | 28 cells, source-major, not a full grid: `env2`, `lfo1`, `lfo2` and `mseg1` into six new destinations, `mseg1` into layout 1's four | as layout 1 |
//! | audio presence, depth | 274–277, 278–281 | `osc1` and `osc2` into `wt1.pm` and `wt1.am` ([`AudioCell`]) | a route when the logit is above 0; a PM route's depth is always [`PM_DEPTH`] |
//! | reserved | 282–345 | four groups of 16 logits: smoothed bins and interval classes for `wt1.semi` and `comb1.semi` ([`BinGroup`]) | not read by [`OutputLayout::decode`]; [`OutputLayout::decode_as`] reads them |
//!
//! **The label rules layout 2 adds** (all in the canonical text, so in the hash):
//!
//! - **The told key** also moves `wt1.semi` and `comb1.semi` (the comb's keytrack is a gauge at 100 %, so its
//!   pitch follows the played key).
//! - **An LFO's `phase` and `one_shot`** are kept and trained whenever the LFO drives something heard (the mask
//!   calls a start phase a nuisance). **A half turn folds:** a sine, triangle or square at 180° or more loses 180°
//!   and every depth of that LFO is negated, the same sound, so one sound keeps one label.
//! - **The MSEG is labelled under what the model hears:** its entries are judged under the first [`WINDOW_S`] of
//!   the sample's phrase (decoding judges them under the job's whole performance). The point the window ends before
//!   leaving is heard only as a slope, so its time and level, and `points`, carry no loss.
//! - **A cell that cannot hold a route has no loss:** an appended cell's presence is trained only when both its
//!   modules are on and, for a control cell onto `wt1.pm_index`, a PM route is present ([`OutputLayout::gates`]).
//!   Layout 1's sixteen cells keep their rule (always trained), and so the pad stays a constant.
//! - **Gauges are refused, not relabelled:** a PM route's depth other than 100, and any gauge of the table
//!   (`v2::GAUGES`) away from the template's value where the mask calls it a gauge, are `off_layout`: `wt1.pm`
//!   trades against `pm_index`, and `ott1.output` is heard by a compressor after it.
//! - **The reserved groups** are written by `encode` from the scalar's own value and carry the scalar's loss
//!   mask; a recipe decides which encoding it trains and which one decoding reads ([`Reading`]).
//!
//! **The pad** ([`OutputLayout::pad`], [`Pad`]): a layout-1 label becomes the layout-2 label of the same patch on
//! template 1 by appending a constant and copying four masks (each LFO's `phase` and `one_shot` follow its
//! `shape`). **The interchangeable slots** ([`OutputLayout::swaps`]): the two LFOs, with 34 index pairs.
//! **The manifest block** ([`OutputLayout::manifest_json`], pinned as `layout-v2.json`) carries all of it for
//! `tools/datagen` and `ml/`.
//!
//! [`LATEST_LAYOUT`] is 2 since lane CRE (S2b): a model file may name layout 2, and the reader takes the newest
//! generator and template from it (`pack::LATEST_MODEL_GENERATOR`, `pack::LATEST_MODEL_TEMPLATE`).

use core::fmt;

use enth_challenge::model::{Phrase, PhraseError, PhraseNote, PhraseView};
use enth_challenge::random::{self, Dead, Mask, Visibility, observable_view, v2};
use enth_params::{Kind, ParamSpec};
use enth_patch::addr::Target;
use enth_patch::{
    Builtin, ModSource, ModuleId, ModuleKind, Op, ParamAddr, Patch, Route, RouteAddr, apply,
};
use sha2::{Digest, Sha256};

use super::features::{Cue, WINDOW_S};
use crate::create::TargetPerf;

/// Layout 1: generator v1's draw set on template 0 (see the [module docs](self)).
pub const LAYOUT_V1: u16 = 1;

/// Layout 2: layout 1's entries, then the priors v2 table's on template 1 (see the [module docs](self)).
pub const LAYOUT_V2: u16 = 2;

/// The newest layout **a model file may name** in this build ([`pack`](super::pack) refuses a newer one as too new):
/// [`LAYOUT_V2`] since lane CRE (S2b), whose generator and template are the newest a model file may name
/// ([`LAYOUT_V2_GENERATOR`], [`LAYOUT_V2_TEMPLATE`]).
pub const LATEST_LAYOUT: u16 = LAYOUT_V2;

/// Layout 1's stable name, the first line of its canonical text.
pub const LAYOUT_V1_NAME: &str = "propose-layout/1";

/// The generator whose draw set layout 1 is.
pub const LAYOUT_V1_GENERATOR: u16 = 1;

/// The generator template layout 1 decodes onto (the frozen starter superset).
pub const LAYOUT_V1_TEMPLATE: u8 = 0;

/// Layout 1's width: the prefix of every later layout (docs/phase-s2b.md, rule 1).
pub const LAYOUT_V1_WIDTH: usize = 102;

/// Layout 2's stable name, the first line of its canonical text.
pub const LAYOUT_V2_NAME: &str = "propose-layout/2";

/// The draw table whose label space layout 2 is (`enth_challenge::random::v2`, "generator 2").
pub const LAYOUT_V2_GENERATOR: u16 = v2::GENERATOR;

/// The template layout 2 decodes onto (template 1).
pub const LAYOUT_V2_TEMPLATE: u8 = v2::TEMPLATE;

/// The parameters of layout 1: every address generator v1's table draws (`priors::v1`'s `Param` slots). Their
/// order here is not significant: [`OutputLayout::build`] orders them by the template and the catalogue.
const PARAMS_V1: [&str; 40] = [
    "voice.mode",
    "voice.glide",
    "osc1.wave",
    "osc1.semi",
    "osc1.pw",
    "osc1.position",
    "osc2.wave",
    "osc2.semi",
    "osc2.fine",
    "osc2.level",
    "osc2.pw",
    "osc2.position",
    "noise1.color",
    "noise1.level",
    "filter1.mode",
    "filter1.cutoff",
    "filter1.resonance",
    "filter1.drive",
    "filter1.keytrack",
    "env1.attack",
    "env1.decay",
    "env1.sustain",
    "env1.release",
    "env1.velocity",
    "env2.attack",
    "env2.decay",
    "env2.sustain",
    "env2.release",
    "lfo1.rate",
    "lfo1.shape",
    "lfo2.rate",
    "lfo2.shape",
    "reverb1.wet",
    "reverb1.decay",
    "reverb1.room",
    "reverb1.high_cut",
    "comp1.threshold",
    "comp1.ratio",
    "comp1.attack",
    "comp1.release",
];

/// The modules generator v1 may switch on (`Enable` slots): the structure heads.
const ENABLES_V1: [&str; 4] = ["osc2", "noise1", "reverb1", "comp1"];

/// The route sources generator v1 draws (`Route` slots).
const ROUTE_SOURCES_V1: [&str; 4] = ["velocity", "env2", "lfo1", "lfo2"];

/// Every destination a v1 route can reach (velocity and env 2 reach the cutoff; the LFOs one of these four).
const ROUTE_DESTINATIONS_V1: [&str; 4] = ["filter1.cutoff", "osc1.fine", "osc1.level", "osc1.pw"];

/// The values relative to the told key: labels add (the phrase's first key − the told key), decoding subtracts it.
const REKEYED_V1: [&str; 2] = ["osc1.semi", "osc2.semi"];

/// Layout 2's additions to the told-key rule: `wt1.semi` is a pitch as the oscillators' are, and `comb1.semi` follows
/// the played key because `comb1.keytrack` is a gauge at 100 %.
const REKEYED_V2: [&str; 2] = ["wt1.semi", "comb1.semi"];

/// The slots that may swap without changing the sound (amendment A4): same kind, same template values, the same
/// route cells, and neither is anyone's destination.
const SWAPS_V2: [(&str, &str); 1] = [("lfo1", "lfo2")];

/// The same-kind pairs that are **not** interchangeable, each with its reason (amendment A4). The layout's manifest
/// block carries them beside the swaps.
pub const NOT_SWAPPED_V2: [(&str, &str); 5] = [
    (
        "osc1, osc2",
        "osc1 is always on and is the level gauge, the context entry (osc1.fine) and the only oscillator a control route reaches; osc2 is a structure switch with its own fine and level entries",
    ),
    (
        "env1, env2",
        "env1 is the amplitude envelope (voice.amp_env) with a velocity entry and no route cells; env2 is a route source",
    ),
    (
        "osc1 => wt1, osc2 => wt1 (the audio cells' sources)",
        "the cells are alike, but the two oscillators are not (the row above), so exchanging them is another patch",
    ),
    (
        "mseg1's points 1 to 8",
        "the sampler draws strictly rising times from 0 to 100 % (rule mseg-shape), so a shape has one order; `points` says how many are live",
    ),
    (
        "formant1.f1, formant1.f2",
        "two ranges (100-1000 Hz, 400-4000 Hz) and the sampler keeps f2 at least 1.2 times f1 (rule formant-order)",
    ),
];

/// The LFO shapes for which a half turn of the start phase is the negated output (sine, triangle, square: item
/// indices of `lfo.shape`), so canonicalising folds a phase of 180° or more onto 0–180° and negates the LFO's depths.
const HALF_TURN_SHAPES: [f32; 3] = [0.0, 1.0, 4.0];

/// The entries with a reserved interval-class group (amendment A6), in row order: layout 1's two oscillator semis,
/// where lane MHP's T1 measured the classes' win, and the two semis layout 2 appends. Equal smoothed bins lost in
/// T1 (docs/s2b-heads.md, "T1 results"), so layout 2 reserves classes only (the F3m judge's M2).
const CLASSED_V2: [&str; 4] = ["osc1.semi", "osc2.semi", "wt1.semi", "comb1.semi"];

/// The 15 exact offsets of a semi's interval classes (semitones), ascending; the 16th class is "other". They are
/// the 15 commonest exact values of v0-b's re-keyed semi labels (lane MHP, 2026-11-30), which hold every spike of
/// the priors v2 rows for `wt1.semi`, `comb1.semi` and an operator's `osc2.semi`.
pub const SEMI_CLASS_OFFSETS: [f32; 15] = [
    -24.0, -19.0, -12.0, -7.0, -5.0, -1.0, 0.0, 1.0, 5.0, 7.0, 11.0, 12.0, 19.0, 24.0, 31.0,
];

/// How close a value must be to an interval class's offset to be that class (semitones).
pub const CLASS_TOLERANCE: f32 = 1e-3;

/// How close a value must be to a choice's listed value to be that item (plain units).
const CHOICE_TOLERANCE: f32 = 1e-3;

/// The depth (percent) of a phase-modulation audio route: a gauge, because `wt.pm_index` is the amount.
pub const PM_DEPTH: f32 = 100.0;

/// The parameter that follows the played key, not the semis: a re-key that meets it heard is refused.
const KEYTRACK_V1: &str = "filter1.keytrack";

/// Layout 1's context entry: decoded from `context[1]`, never predicted (the F3s judge's S7).
const CONTEXT_FINE_V1: &str = "osc1.fine";

/// The context entry's range (cents): `100 · context[1]` is within it whenever the key is the nearest note.
pub const FINE_LIMIT_CENTS: f32 = 50.0;

/// One parameter of the layout: a continuous value or a categorical group.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamEntry {
    /// The parameter.
    pub addr: ParamAddr,
    /// Its spec in this build's catalogue (what normalises it).
    pub spec: &'static ParamSpec,
    /// The template's value (plain units): what an entry the phrase does not reveal is reset to.
    pub template: f32,
    /// Its index in a hypothesis row (a categorical group's first logit).
    pub offset: usize,
    /// A categorical group's plain value per logit, in row order; empty for a continuous entry. An `Enum`'s are its
    /// item indices and a `Toggle`'s 0 and 1; layout 2 also labels a whole-number parameter (`wt1.unison`,
    /// `mseg1.points`) and a start phase in quarter turns (`lfo1.phase`) as a choice of the values listed here.
    pub choices: Vec<f32>,
}

impl ParamEntry {
    /// The number of `f32`s it takes: 1 for a continuous value, one logit per item of a categorical group.
    #[must_use]
    pub fn len(&self) -> usize {
        self.choices.len().max(1)
    }

    /// The name of a categorical group's item `i`, as the manifest's entry names spell it: an `Enum`'s key, `off`
    /// or `on`, or the listed value as a whole number.
    #[must_use]
    pub fn item_name(&self, i: usize) -> String {
        match self.spec.kind {
            Kind::Enum(items) => items
                .get(i)
                .map_or_else(|| i.to_string(), |x| x.key.to_owned()),
            Kind::Toggle => if i == 0 { "off" } else { "on" }.to_owned(),
            _ => self
                .choices
                .get(i)
                .map_or_else(|| i.to_string(), |v| format!("{v:.0}")),
        }
    }

    /// The item whose listed value is `value` (within a thousandth), if any.
    #[must_use]
    pub fn item_of(&self, value: f32) -> Option<usize> {
        self.choices
            .iter()
            .position(|c| (c - value).abs() <= CHOICE_TOLERANCE)
    }

    /// Always `false`: every entry takes at least one value (for clippy's `len_without_is_empty`).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }
}

/// One structure head: a module the template has switched off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnableEntry {
    /// The module.
    pub id: ModuleId,
    /// Its index in a hypothesis row.
    pub offset: usize,
}

/// One cell of the route grid.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteCell {
    /// The source.
    pub src: ModSource,
    /// The destination.
    pub dst: ParamAddr,
    /// The destination's spec (a depth is a percentage of its normalised range).
    pub dst_spec: &'static ParamSpec,
    /// The presence logit's index in a hypothesis row.
    pub presence: usize,
    /// The normalised depth's index in a hypothesis row.
    pub depth: usize,
}

/// One audio-route cell of layout 2: a generator's output into an audio input of `wt1` (`pm` or `am`).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioCell {
    /// The cell: its ends and its two indices, as a control route's.
    pub cell: RouteCell,
    /// `Some(depth)` when the depth is a gauge (a PM route's, [`PM_DEPTH`]): decoding writes it, a label refuses
    /// another, and the depth entry never carries a loss. `None`: the depth is read and labelled as a control route's.
    pub fixed_depth: Option<f32>,
}

/// How a reserved group encodes its scalar twin (amendment A6). Layout 2 reserves interval classes only: lane MHP's
/// T1 arms measured equal smoothed bins losing badly and the classes winning (docs/s2b-heads.md, "T1 results").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinKind {
    /// Interval classes: one hard class per exact value, and a last class "other".
    Classes,
}

/// A reserved group of logits beside a scalar entry (amendment A6): a second encoding of the same value, written
/// by [`OutputLayout::encode`] from it. A recipe trains the scalar, the group or both under a mask of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct BinGroup {
    /// The scalar entry it encodes (a continuous entry of the layout).
    pub twin: ParamEntry,
    /// How.
    pub kind: BinKind,
    /// The first logit's index in a hypothesis row.
    pub offset: usize,
    /// The classes' exact values (the class "other" comes after them), in the twin's plain unit, ascending.
    pub values: Vec<f32>,
}

impl BinGroup {
    /// The logits it takes: one per exact value and one for "other".
    #[must_use]
    pub fn len(&self) -> usize {
        match self.kind {
            BinKind::Classes => self.values.len() + 1,
        }
    }

    /// Always `false` (for clippy's `len_without_is_empty`).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The label of the plain value `v`: one-hot on its class, or on "other".
    #[must_use]
    pub fn label(&self, v: f32) -> Vec<f32> {
        match self.kind {
            BinKind::Classes => {
                let mut out = vec![0.0; self.len()];
                let class = self
                    .values
                    .iter()
                    .position(|c| (c - v).abs() <= CLASS_TOLERANCE)
                    .unwrap_or(self.values.len());
                out[class] = 1.0;
                out
            }
        }
    }

    /// The plain value the group's `logits` say, if they say one: the arg-max class's exact value (ties: the lower
    /// class), or `None` when that class is "other" (the scalar is then the reading).
    #[must_use]
    pub fn read(&self, logits: &[f32]) -> Option<f32> {
        if logits.len() != self.len() {
            return None;
        }
        match self.kind {
            BinKind::Classes => {
                let mut best = 0;
                for (i, v) in logits.iter().enumerate() {
                    if *v > logits[best] {
                        best = i;
                    }
                }
                self.values.get(best).copied()
            }
        }
    }
}

/// Which encoding of the classed entries [`OutputLayout::decode_as`] reads: a model card says which one its recipe
/// trained (docs/phase-s2b.md, "The reserved bins").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// The scalar entries (what [`OutputLayout::decode`] reads).
    Scalar,
    /// The interval class, and the scalar when the class is "other".
    Classes,
}

/// Two slots that may swap without changing the sound (amendment A4), with every pair of row indices that swaps
/// with them. A loss takes the minimum over the two labellings; a joint decode counts them as one choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swap {
    /// `lfo1<->lfo2`.
    pub name: String,
    /// The index pairs, ascending by the first: values, whole categorical groups item for item, route presences and
    /// depths.
    pub pairs: Vec<(usize, usize)>,
}

/// Two items of a modulator's shape that are each other's negation (the F3m judge's S1): `saw_up` at depth +d is
/// `saw_down` at −d, bit for bit. Layout 1 labels both, and its labels are frozen (the pad), so canonicalising cannot
/// fold the pair; the layout lists it instead, as it lists the swap, and a loss takes the minimum over the label and
/// its negation when the label's shape is one of the two (a joint decode counts them as one choice).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Negation {
    /// `lfo1 saw_up<->saw_down`.
    pub name: String,
    /// The row indices of the two items' logits (the negation exchanges them).
    pub items: (usize, usize),
    /// The depth rows of every cell of the modulator: the negation maps a normalised depth `n` to `1 − n`.
    pub depths: Vec<usize>,
}

/// The shapes whose negation is listed (items of `lfo.shape`): a rising and a falling saw.
const NEGATED_SHAPES: (&str, &str) = ("saw_up", "saw_down");

/// A run of the pad's mask that is copied from one entry of the narrower label's mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskCopy {
    /// The first row index it fills.
    pub start: usize,
    /// One past the last.
    pub end: usize,
    /// The index in the layout-1 mask it copies.
    pub source: usize,
}

/// How a layout-1 label becomes a layout-2 label (docs/phase-s2b.md, "Relabelling is a pad"): a `ds1` sample is a
/// template-0 patch, so under layout 2 its appended entries are a constant, bar the masks listed in `copies`.
/// [`Pad::apply`] is the rule; the loader in `ml/` applies the same table as it reads a layout-1 shard.
///
/// **What the pad cannot know** (`unlabelled`): the interval classes of a prefix entry (`osc1.semi`, `osc2.semi`)
/// follow a value that differs per `ds1` sample, and rule 6 forbids Python from computing them. The pad gives them
/// no loss and the template's class as a placeholder, so they train on the `ds2` half only (the F3m judge's M2);
/// everywhere else the pad is exactly `encode` ([`Pad::agrees`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Pad {
    /// The width of the label it extends ([`LAYOUT_V1_WIDTH`]).
    pub from: usize,
    /// The appended values, for row indices `from..width`.
    pub values: Vec<f32>,
    /// The appended loss mask, before the copies.
    pub mask: Vec<u8>,
    /// The masks that follow an entry of the narrower label.
    pub copies: Vec<MaskCopy>,
    /// The row ranges (start, end) the pad cannot know: mask 0, values a placeholder.
    pub unlabelled: Vec<(usize, usize)>,
}

impl Pad {
    /// The layout-2 label of a sample whose layout-1 label is `label`; `None` when `label` is not `from` wide.
    #[must_use]
    pub fn apply(&self, label: &Labels) -> Option<Labels> {
        if label.values.len() != self.from || label.mask.len() != self.from {
            return None;
        }
        let mut values = label.values.clone();
        values.extend_from_slice(&self.values);
        let mut mask = label.mask.clone();
        mask.extend_from_slice(&self.mask);
        for c in &self.copies {
            mask[c.start..c.end].fill(label.mask[c.source]);
        }
        Some(Labels { values, mask })
    }

    /// Whether `padded` (from [`apply`](Self::apply)) is `encoded` (the same patch's layout-2 label) wherever the
    /// pad can know it, and carries no loss where it cannot ([`Pad::unlabelled`]).
    #[must_use]
    pub fn agrees(&self, padded: &Labels, encoded: &Labels) -> bool {
        let width = padded.values.len();
        if encoded.values.len() != width
            || padded.mask.len() != width
            || encoded.mask.len() != width
        {
            return false;
        }
        let blind = |i: usize| self.unlabelled.iter().any(|(a, b)| (*a..*b).contains(&i));
        (0..width).all(|i| {
            if blind(i) {
                padded.mask[i] == 0
            } else {
                padded.values[i].to_bits() == encoded.values[i].to_bits()
                    && padded.mask[i] == encoded.mask[i]
            }
        })
    }
}

/// How an entry's loss and reset are decided.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Read {
    /// By the mask of the whole phrase (every entry of layout 1).
    Mask,
    /// By whether its modulator is live: an LFO's `phase` and `one_shot`. The mask calls a start phase a nuisance,
    /// which it is for the samples and not for a wobble (lane MSK's note for this lane).
    Live(ModuleId),
    /// By the mask of the phrase cut to the model's window: the MSEG's entries (a point the window ends before
    /// reaching is not heard).
    Shape,
}

/// An LFO whose half turn folds (see [`HALF_TURN_SHAPES`]).
#[derive(Clone, Debug, PartialEq)]
struct Fold {
    id: ModuleId,
    shape: ParamAddr,
    phase: ParamAddr,
    polarity: ParamAddr,
    /// The template's polarity (bipolar): the fold holds only there.
    bipolar: f32,
}

/// An MSEG whose inversion folds (the F3m judge's M3): a unipolar shape `u` at depth −d around a base `b` is the
/// mirrored shape `1 − u` (levels 100 − L; the curve formula reflects exactly) at +d around `b − d`, the same sound.
/// It also holds what the mode's fold reads (the F3m judge's S2).
#[derive(Clone, Debug, PartialEq)]
struct Mirror {
    id: ModuleId,
    polarity: ParamAddr,
    /// The template's polarity (unipolar): the fold holds only there.
    unipolar: f32,
    points: ParamAddr,
    /// `level1` to `level8`.
    levels: Vec<ParamAddr>,
    mode: ParamAddr,
    /// The template's mode (`loop`), the mode that folds onto it past the window (`one_shot`), and the mode that
    /// folds onto that when it never holds (`sustain_loop`).
    modes: (f32, f32, f32),
    length: ParamAddr,
    sync: ParamAddr,
    phase: ParamAddr,
    /// `time2`: where the sustain loop holds (both loop points are gauges at point 2).
    time2: ParamAddr,
    /// `voice.mode`: which note-ons restart a voice's shape and hold its gate.
    voice_mode: ParamAddr,
}

/// A wavetable whose AM scale folds (the F3m judge's M4): its output is `level · (am/100 + Σ depth/100 · input)`, so
/// `(level, am, depths)` and `(k · level, am / k, depths / k)` are the same sound; the label keeps the one whose
/// larger of `am` and the largest |depth| is 100.
#[derive(Clone, Debug, PartialEq)]
struct Balance {
    am: ParamAddr,
    level: ParamAddr,
}

/// The MSEG's mode the window cannot tell from `loop` past its restart (`one_shot`, an item index of `mseg.mode`).
const MSEG_ONE_SHOT: f32 = 1.0;

/// The MSEG's mode that is a `one_shot` when it never holds (`sustain_loop`, an item index of `mseg.mode`).
const MSEG_SUSTAIN_LOOP: f32 = 2.0;

/// `voice.mode`'s `poly` and `legato` (item indices): which note-ons restart an MSEG and hold its gate.
const VOICE_POLY: f32 = 0.0;
const VOICE_LEGATO: f32 = 2.0;

/// A layout built against this build's catalogue and template (see the [module docs](self)).
#[derive(Clone, Debug, PartialEq)]
pub struct OutputLayout {
    id: u16,
    generator: u16,
    template_id: u8,
    template: Patch,
    continuous: Vec<ParamEntry>,
    categorical: Vec<ParamEntry>,
    enables: Vec<EnableEntry>,
    routes: Vec<RouteCell>,
    /// The continuous entries re-keyed to the told key (layout order).
    rekeyed: Vec<ParamEntry>,
    /// The keytrack a re-key may not meet heard.
    keytrack: ParamAddr,
    /// The context entry (`osc1.fine`): its spec and the template's value.
    fine: (ParamAddr, &'static ParamSpec, f32),
    /// The envelopes' releases (layout order): no loss when the model's window holds no note-off.
    releases: Vec<ParamEntry>,
    /// The width of the layout-1 prefix (the whole width for layout 1), and how many of each list it holds.
    prefix: usize,
    old: [usize; 4],
    /// Layout 2's audio cells.
    audio: Vec<AudioCell>,
    /// Layout 2's reserved groups.
    bins: Vec<BinGroup>,
    /// The interchangeable slots.
    swaps: Vec<Swap>,
    /// The listed negations (layout 2).
    negations: Vec<Negation>,
    /// How each continuous and categorical entry is read (parallel to the two lists).
    read_continuous: Vec<Read>,
    read_categorical: Vec<Read>,
    /// The LFOs whose half turn folds.
    folds: Vec<Fold>,
    /// The MSEGs whose inversion and mode fold.
    mirrors: Vec<Mirror>,
    /// The wavetables whose AM scale folds.
    balances: Vec<Balance>,
    /// The MSEGs: per module, its `points` group's index in `categorical` and, per labelled point, (the curve's
    /// address, the time's and the level's row indices where they are entries).
    shapes: Vec<Shape>,
    /// The label rules' gauges: (address, the template's value).
    gauges: Vec<(ParamAddr, f32)>,
    /// The pad from layout 1 (layout 2 only).
    pad: Option<Pad>,
    width: usize,
    text: String,
    sha256: [u8; 32],
}

/// One MSEG's label rules.
#[derive(Clone, Debug, PartialEq)]
struct Shape {
    id: ModuleId,
    /// The `points` group's index in the categorical list.
    points: Option<usize>,
    /// Per point: its curve's address, and the row indices of its time and level entries.
    slopes: Vec<(ParamAddr, Option<usize>, Option<usize>)>,
}

/// How a hypothesis is decoded or a label is read (see the [module docs](self)): the key the model is told, its
/// pitch offset, and the phrase the patch is heard through, built at run time.
#[derive(Clone, Debug, PartialEq)]
pub struct Hearing {
    told_key: u8,
    pitch_offset: Option<f64>,
    notes: Vec<PhraseNote>,
    length_ms: u32,
    on_s: f64,
}

/// Why a [`Hearing`] cannot be built.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HearingError {
    /// The phrase is not valid (no notes, a key above 127, a velocity of 0 or above 127, a note outside it).
    Phrase(PhraseError),
    /// The told key is above 127.
    Key(u8),
    /// A note-on, hold or length that is negative or not finite, or a note-on at or after the end.
    Times,
}

impl HearingError {
    /// A stable snake-case code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            HearingError::Phrase(_) => "hearing_phrase",
            HearingError::Key(_) => "hearing_key",
            HearingError::Times => "hearing_times",
        }
    }
}

impl fmt::Display for HearingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HearingError::Phrase(e) => write!(f, "the phrase is not valid: {e:?}"),
            HearingError::Key(k) => write!(f, "the told key {k} is above 127"),
            HearingError::Times => f.write_str(
                "a note-on, hold or length is negative or not finite, or the note starts after the end",
            ),
        }
    }
}

impl std::error::Error for HearingError {}

fn ms(seconds: f64) -> u32 {
    libm::round(seconds * 1000.0).clamp(0.0, f64::from(u32::MAX)) as u32
}

impl Hearing {
    /// A `ds1` sample (lane DG): the patch was rendered through `notes` over `length_ms` (ms from the phrase's
    /// start, which is the clip's onset), and the model is told `cue` (the intake's, on the degraded clip). The
    /// onset in the clip is `cue.on_s`.
    ///
    /// # Errors
    /// [`HearingError`] for an invalid phrase, a cue key above 127 or a bad note-on.
    pub fn sample(
        cue: &Cue,
        notes: &[PhraseNote],
        length_ms: u32,
    ) -> Result<Hearing, HearingError> {
        let view = PhraseView { notes, length_ms };
        view.validate().map_err(HearingError::Phrase)?;
        Hearing::new(cue, notes.to_vec(), length_ms, cue.on_s)
    }

    /// A create job (lane MS): the model was told `cue` (the intake's), and the job renders `perf` (the intake's,
    /// or a `--perf` override): one note on `perf.key` at `perf.velocity`, held `perf.hold_s` from `perf.on_s`, in
    /// a render of `perf.duration_s` (the scored window). Times round to whole milliseconds.
    ///
    /// # Errors
    /// [`HearingError`] for a key above 127, a negative or non-finite time, or a note-on at or after the end.
    pub fn job(cue: &Cue, perf: &TargetPerf) -> Result<Hearing, HearingError> {
        let times_ok = perf.on_s.is_finite()
            && perf.on_s >= 0.0
            && perf.hold_s.is_finite()
            && perf.hold_s >= 0.0
            && perf.duration_s.is_finite()
            && perf.duration_s > perf.on_s;
        if !times_ok {
            return Err(HearingError::Times);
        }
        let velocity = if perf.velocity.is_finite() {
            libm::roundf(perf.velocity * 127.0).clamp(1.0, 127.0) as u8
        } else {
            100
        };
        let notes = vec![PhraseNote {
            key: perf.key,
            velocity,
            start_ms: 0,
            hold_ms: ms(perf.hold_s),
        }];
        let length_ms = ms(perf.duration_s - perf.on_s).max(1);
        PhraseView {
            notes: &notes,
            length_ms,
        }
        .validate()
        .map_err(HearingError::Phrase)?;
        Hearing::new(cue, notes, length_ms, perf.on_s)
    }

    /// A table phrase heard as itself: the told key is its first key (no re-key), no pitch offset, the onset at
    /// the clip's start. For tests and tools.
    #[must_use]
    pub fn of_phrase(phrase: &Phrase) -> Hearing {
        Hearing {
            told_key: phrase.notes.first().map_or(48, |n| n.key),
            pitch_offset: None,
            notes: phrase.notes.to_vec(),
            length_ms: phrase.length_ms,
            on_s: 0.0,
        }
    }

    fn new(
        cue: &Cue,
        notes: Vec<PhraseNote>,
        length_ms: u32,
        on_s: f64,
    ) -> Result<Hearing, HearingError> {
        if cue.key > 127 {
            return Err(HearingError::Key(cue.key));
        }
        if !(on_s.is_finite() && on_s >= 0.0) {
            return Err(HearingError::Times);
        }
        Ok(Hearing {
            told_key: cue.key,
            pitch_offset: cue.pitch_offset(),
            notes,
            length_ms,
            on_s,
        })
    }

    /// The key the model is told (`context[0] + 60`).
    #[must_use]
    pub fn told_key(&self) -> u8 {
        self.told_key
    }

    /// `context[1]` (semitones), when the clip is pitched.
    #[must_use]
    pub fn pitch_offset(&self) -> Option<f64> {
        self.pitch_offset
    }

    /// The phrase the patch is heard through.
    #[must_use]
    pub fn phrase(&self) -> PhraseView<'_> {
        PhraseView {
            notes: &self.notes,
            length_ms: self.length_ms,
        }
    }

    /// The phrase's first key − the told key (semitones): what labels add to the semis and decoding subtracts.
    #[must_use]
    pub fn shift(&self) -> i32 {
        i32::from(self.notes.first().map_or(self.told_key, |n| n.key)) - i32::from(self.told_key)
    }

    /// The first note-off in clip time (s): the onset plus the earliest note-off of the phrase.
    #[must_use]
    pub fn first_note_off_s(&self) -> f64 {
        let off = self
            .notes
            .iter()
            .map(|n| n.start_ms.saturating_add(n.hold_ms))
            .min()
            .unwrap_or(0);
        self.on_s + f64::from(off) / 1000.0
    }

    /// Whether the model's window ([`WINDOW_S`]) holds a note-off, so a release can be seen in it.
    #[must_use]
    pub fn release_in_window(&self) -> bool {
        self.first_note_off_s() < WINDOW_S
    }
}

/// Why a layout cannot be built, or a patch is not on it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayoutError {
    /// Layout 0 (no writer makes it), or a layout this build does not know: newer than [`LATEST_LAYOUT`].
    Layout {
        /// The layout asked for.
        layout: u16,
    },
    /// A layout asked for with a generator or template that is not its own.
    Pairing {
        /// The layout.
        layout: u16,
        /// The generator asked for.
        generator: u16,
        /// The template asked for.
        template: u8,
    },
    /// The catalogue or the template no longer has an address the layout lists (a renamed key, a removed module):
    /// this build cannot decode the layout, so its models are refused.
    Missing {
        /// The address.
        addr: String,
    },
    /// The patch is not on the layout: its modules differ from the template's, a parameter outside the layout
    /// differs from the template's value, or a route is off the grid (`ds1` projects its patches first).
    OffLayout {
        /// What differs.
        what: String,
    },
    /// Re-keying the label to the told key fails: a semi leaves ±48 semitones, or a heard keytrack would follow
    /// the played key, not the semis (the sample is skipped and counted).
    Rekey {
        /// Why.
        what: String,
    },
}

impl LayoutError {
    /// A stable snake-case code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            LayoutError::Layout { .. } => "unknown_layout",
            LayoutError::Pairing { .. } => "layout_pairing",
            LayoutError::Missing { .. } => "layout_missing",
            LayoutError::OffLayout { .. } => "off_layout",
            LayoutError::Rekey { .. } => "rekey",
        }
    }
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LayoutError::Layout { layout } => write!(
                f,
                "output layout {layout} is not one this build knows (1..={LATEST_LAYOUT})"
            ),
            LayoutError::Pairing {
                layout,
                generator,
                template,
            } => write!(
                f,
                "output layout {layout} is not defined for generator {generator}, template {template}"
            ),
            LayoutError::Missing { addr } => write!(
                f,
                "this build's catalogue or template has no {addr}, which the layout lists"
            ),
            LayoutError::OffLayout { what } => write!(f, "the patch is not on the layout: {what}"),
            LayoutError::Rekey { what } => {
                write!(f, "the label cannot be re-keyed to the told key: {what}")
            }
        }
    }
}

impl std::error::Error for LayoutError {}

/// Why a hypothesis row does not decode.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodeError {
    /// The row is not [`OutputLayout::width`] long.
    Width {
        /// The layout's width.
        expected: usize,
        /// The row's length.
        got: usize,
    },
    /// A value is NaN or infinite: the hypothesis is dropped, never guessed.
    NonFinite {
        /// Its index in the row.
        index: usize,
    },
    /// Re-keying from the told key to the job's key moves a semi past ±48 semitones (only under a `--perf`
    /// override far from the intake's key): the hypothesis is dropped.
    Rekey {
        /// The parameter.
        addr: String,
        /// The semitones it moves by (the told key − the job's key).
        by: i32,
    },
    /// An op on the template failed (a layout this build built cannot produce this; reported, not hidden).
    Op(String),
}

impl DecodeError {
    /// A stable snake-case code.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            DecodeError::Width { .. } => "hypothesis_width",
            DecodeError::NonFinite { .. } => "hypothesis_non_finite",
            DecodeError::Rekey { .. } => "hypothesis_rekey",
            DecodeError::Op(_) => "hypothesis_op",
        }
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::Width { expected, got } => {
                write!(
                    f,
                    "a hypothesis has {got} values; the layout has {expected}"
                )
            }
            DecodeError::NonFinite { index } => {
                write!(f, "hypothesis value {index} is not finite")
            }
            DecodeError::Rekey { addr, by } => write!(
                f,
                "re-keyed to the job's key ({by:+} semitones), {addr} leaves -48..48"
            ),
            DecodeError::Op(why) => write!(f, "decoding a hypothesis failed: {why}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// A training label: one row in the layout, and which of its values carry a loss.
#[derive(Clone, Debug, PartialEq)]
pub struct Labels {
    /// The target row: normalised values, one-hot categorical groups, 0 or 1 for structure and route presence.
    pub values: Vec<f32>,
    /// 1 where the value carries a loss: a parameter the phrase reveals (an envelope's release only when the model's
    /// window holds a note-off), every structure head and route presence, a route depth where the route is present;
    /// else 0.
    pub mask: Vec<u8>,
}

fn missing(addr: &str) -> LayoutError {
    LayoutError::Missing {
        addr: addr.to_owned(),
    }
}

fn op_error(e: impl fmt::Display) -> DecodeError {
    DecodeError::Op(e.to_string())
}

/// The rank of a route source: the template's modules in file order, then the built-in sources.
fn source_rank(template: &Patch, src: &ModSource) -> Option<usize> {
    let modules = template.modules().count();
    match src {
        ModSource::Module(id) => template.modules().position(|(_, m)| &m.id == id),
        ModSource::Velocity => Some(modules),
        ModSource::Key => Some(modules + 1),
        ModSource::ModWheel => Some(modules + 2),
        ModSource::Macro(i) => Some(modules + 3 + i.one_based()),
        // Lane MPE's sources are in no model layout (layouts 1 and 2 stay as they are).
        ModSource::Pressure | ModSource::Timbre => None,
    }
}

/// Every parameter address of `template` in layout order: `voice`, then the modules in file order, each in spec
/// order (`master` last).
fn template_order(template: &Patch) -> Vec<ParamAddr> {
    let mut out = Vec::new();
    for spec in Builtin::Voice.params() {
        if let Ok(a) = ParamAddr::new(Target::Voice, spec.key) {
            out.push(a);
        }
    }
    for (_, m) in template.modules() {
        for spec in m.kind.params() {
            if let Ok(a) = ParamAddr::module(m.id.clone(), spec.key) {
                out.push(a);
            }
        }
    }
    for spec in Builtin::Master.params() {
        if let Ok(a) = ParamAddr::new(Target::Master, spec.key) {
            out.push(a);
        }
    }
    out
}

fn spec_line(spec: &ParamSpec) -> String {
    let kind = match spec.kind {
        Kind::Float { min, max, scale } => format!("float {min:?}..{max:?} {scale:?}"),
        Kind::Int { min, max } => format!("int {min}..{max}"),
        Kind::Enum(items) => format!(
            "enum [{}]",
            items.iter().map(|i| i.key).collect::<Vec<_>>().join(",")
        ),
        Kind::Toggle => "toggle".to_owned(),
    };
    let norm = [0.0f32, 0.25, 0.5, 0.75, 1.0].map(|n| spec.from_norm(n));
    format!("{kind} unit={:?} norm={norm:?}", spec.unit)
}

/// The template's own entry: an `Enum`'s or a `Toggle`'s choices are its items.
fn kind_choices(spec: &ParamSpec) -> Vec<f32> {
    match spec.kind {
        Kind::Enum(items) => (0..items.len()).map(|i| i as f32).collect(),
        Kind::Toggle => vec![0.0, 1.0],
        _ => Vec::new(),
    }
}

fn floats(values: &[f32]) -> String {
    format!("{values:?}")
}

impl OutputLayout {
    /// The layout this build decodes for models of `layout`, `generator` and `template`, built from the catalogue
    /// and the template (see the [module docs](self)): `build(1, 1, 0)` is layout 1, `build(2, 2, 1)` layout 2.
    ///
    /// # Errors
    /// [`LayoutError::Layout`] for a layout this build does not know, [`LayoutError::Pairing`] when the generator
    /// or template is not the layout's, [`LayoutError::Missing`] when the catalogue or template lost an address.
    pub fn build(layout: u16, generator: u16, template: u8) -> Result<OutputLayout, LayoutError> {
        let pairing = || LayoutError::Pairing {
            layout,
            generator,
            template,
        };
        let (start, appended) = match layout {
            LAYOUT_V1 => {
                if generator != LAYOUT_V1_GENERATOR || template != LAYOUT_V1_TEMPLATE {
                    return Err(pairing());
                }
                let start = random::start(template).map_err(|_| missing("the template"))?;
                (start, false)
            }
            LAYOUT_V2 => {
                if generator != LAYOUT_V2_GENERATOR || template != LAYOUT_V2_TEMPLATE {
                    return Err(pairing());
                }
                (v2::template(), true)
            }
            _ => return Err(LayoutError::Layout { layout }),
        };
        let mut l = OutputLayout::from_lists(
            layout,
            generator,
            template,
            start,
            &PARAMS_V1,
            &ENABLES_V1,
            &ROUTE_SOURCES_V1,
            &ROUTE_DESTINATIONS_V1,
        )?;
        if appended {
            l.append_v2()?;
        }
        l.seal()?;
        Ok(l)
    }

    /// Layout 1 as this build decodes it.
    ///
    /// # Panics
    /// If this build's catalogue cannot build layout 1 (`the_v1_layout_is_pinned` fails first).
    #[must_use]
    pub fn v1() -> OutputLayout {
        OutputLayout::build(LAYOUT_V1, LAYOUT_V1_GENERATOR, LAYOUT_V1_TEMPLATE)
            .expect("this build's catalogue builds layout 1 (tested)")
    }

    /// Layout 2 as this build decodes it.
    ///
    /// # Panics
    /// If this build's catalogue cannot build layout 2 (`the_v2_layout_is_pinned` fails first).
    #[must_use]
    pub fn v2() -> OutputLayout {
        OutputLayout::build(LAYOUT_V2, LAYOUT_V2_GENERATOR, LAYOUT_V2_TEMPLATE)
            .expect("this build's catalogue builds layout 2 (tested)")
    }

    /// Layout 1's lists on `template`, without the text ([`seal`](Self::seal) writes it).
    #[allow(
        clippy::too_many_arguments,
        reason = "one argument per list of the layout's definition"
    )]
    fn from_lists(
        id: u16,
        generator: u16,
        template_id: u8,
        template: Patch,
        params: &[&str],
        enables: &[&str],
        sources: &[&str],
        destinations: &[&str],
    ) -> Result<OutputLayout, LayoutError> {
        let wanted = params
            .iter()
            .map(|a| a.parse::<ParamAddr>().map_err(|_| missing(a)))
            .collect::<Result<Vec<_>, _>>()?;
        let order = template_order(&template);
        if let Some(a) = wanted.iter().find(|a| !order.contains(a)) {
            return Err(missing(&a.to_string()));
        }
        let ordered: Vec<ParamAddr> = order.into_iter().filter(|a| wanted.contains(a)).collect();
        let mut offset = 0;
        let mut continuous = Vec::new();
        for addr in &ordered {
            let spec = template
                .spec(addr)
                .ok_or_else(|| missing(&addr.to_string()))?;
            if matches!(spec.kind, Kind::Float { .. } | Kind::Int { .. }) {
                let value = template
                    .value(addr)
                    .ok_or_else(|| missing(&addr.to_string()))?;
                continuous.push(ParamEntry {
                    addr: addr.clone(),
                    spec,
                    template: value,
                    offset,
                    choices: Vec::new(),
                });
                offset += 1;
            }
        }
        let mut categorical = Vec::new();
        for addr in &ordered {
            let spec = template
                .spec(addr)
                .ok_or_else(|| missing(&addr.to_string()))?;
            if matches!(spec.kind, Kind::Enum(_) | Kind::Toggle) {
                let value = template
                    .value(addr)
                    .ok_or_else(|| missing(&addr.to_string()))?;
                let entry = ParamEntry {
                    addr: addr.clone(),
                    spec,
                    template: value,
                    offset,
                    choices: kind_choices(spec),
                };
                offset += entry.len();
                categorical.push(entry);
            }
        }
        let enable_ids = enables
            .iter()
            .map(|id| ModuleId::new(id).map_err(|_| missing(id)))
            .collect::<Result<Vec<_>, _>>()?;
        let mut enable_entries = Vec::new();
        for (_, m) in template.modules() {
            if enable_ids.contains(&m.id) {
                if m.enabled {
                    return Err(LayoutError::Missing {
                        addr: format!("{} switched off in the template", m.id.as_str()),
                    });
                }
                enable_entries.push(EnableEntry {
                    id: m.id.clone(),
                    offset,
                });
                offset += 1;
            }
        }
        if enable_entries.len() != enable_ids.len() {
            return Err(missing("a structure module"));
        }
        let mut srcs = sources
            .iter()
            .map(|s| {
                let src = s.parse::<ModSource>().map_err(|_| missing(s))?;
                let rank = source_rank(&template, &src).ok_or_else(|| missing(s))?;
                Ok((rank, src))
            })
            .collect::<Result<Vec<_>, LayoutError>>()?;
        srcs.sort_by_key(|(rank, _)| *rank);
        let dst_order = template_order(&template);
        let mut dsts = destinations
            .iter()
            .map(|d| {
                let addr = d.parse::<ParamAddr>().map_err(|_| missing(d))?;
                let rank = dst_order
                    .iter()
                    .position(|a| a == &addr)
                    .ok_or_else(|| missing(d))?;
                let spec = template.spec(&addr).ok_or_else(|| missing(d))?;
                Ok((rank, addr, spec))
            })
            .collect::<Result<Vec<_>, LayoutError>>()?;
        dsts.sort_by_key(|(rank, _, _)| *rank);
        let cells = srcs.len() * dsts.len();
        let mut routes = Vec::with_capacity(cells);
        for (_, src) in &srcs {
            for (_, dst, spec) in &dsts {
                let k = routes.len();
                routes.push(RouteCell {
                    src: src.clone(),
                    dst: dst.clone(),
                    dst_spec: spec,
                    presence: offset + k,
                    depth: offset + cells + k,
                });
            }
        }
        let width = offset + 2 * cells;
        let entry = |addr: &str| {
            continuous
                .iter()
                .find(|e| e.addr.to_string() == addr)
                .cloned()
                .ok_or_else(|| missing(addr))
        };
        let rekeyed = REKEYED_V1
            .iter()
            .map(|a| entry(a))
            .collect::<Result<Vec<_>, _>>()?;
        let keytrack = entry(KEYTRACK_V1)?.addr;
        let fine_addr = CONTEXT_FINE_V1
            .parse::<ParamAddr>()
            .map_err(|_| missing(CONTEXT_FINE_V1))?;
        let fine_spec = template
            .spec(&fine_addr)
            .ok_or_else(|| missing(CONTEXT_FINE_V1))?;
        let fine_template = template
            .value(&fine_addr)
            .ok_or_else(|| missing(CONTEXT_FINE_V1))?;
        let releases: Vec<ParamEntry> = continuous
            .iter()
            .filter(|e| {
                e.addr.param() == "release"
                    && e.addr.module_id().is_some_and(|id| {
                        template
                            .find(id)
                            .is_some_and(|(_, m)| m.kind == ModuleKind::Adsr)
                    })
            })
            .cloned()
            .collect();
        Ok(OutputLayout {
            id,
            generator,
            template_id,
            template,
            old: [
                continuous.len(),
                categorical.len(),
                enable_entries.len(),
                routes.len(),
            ],
            read_continuous: vec![Read::Mask; continuous.len()],
            read_categorical: vec![Read::Mask; categorical.len()],
            continuous,
            categorical,
            enables: enable_entries,
            routes,
            rekeyed,
            keytrack,
            fine: (fine_addr, fine_spec, fine_template),
            releases,
            prefix: width,
            audio: Vec::new(),
            bins: Vec::new(),
            swaps: Vec::new(),
            negations: Vec::new(),
            folds: Vec::new(),
            mirrors: Vec::new(),
            balances: Vec::new(),
            shapes: Vec::new(),
            gauges: Vec::new(),
            pad: None,
            width,
            text: String::new(),
            sha256: [0; 32],
        })
    }

    /// Layout 2's appended entries, after the prefix [`from_lists`](Self::from_lists) built on template 1: the
    /// priors v2 table's new parameters (continuous, then choices), its six switches, its 28 control cells and 4
    /// audio cells, then the reserved groups. Each list is in the template's order, as layout 1's are.
    fn append_v2(&mut self) -> Result<(), LayoutError> {
        let template = self.template.clone();
        let order = template_order(&template);
        let rank = |a: &ParamAddr| order.iter().position(|x| x == a);
        let kind_of = |a: &ParamAddr| {
            a.module_id()
                .and_then(|id| template.find(id))
                .map(|(_, m)| m.kind)
        };
        let mut rows = Vec::new();
        for row in v2::PARAMS.iter().filter(|r| !r.old) {
            let addr = row
                .addr
                .parse::<ParamAddr>()
                .map_err(|_| missing(row.addr))?;
            let at = rank(&addr).ok_or_else(|| missing(row.addr))?;
            let spec = template.spec(&addr).ok_or_else(|| missing(row.addr))?;
            let value = template.value(&addr).ok_or_else(|| missing(row.addr))?;
            let choices = match (spec.kind, row.range) {
                (Kind::Enum(_) | Kind::Toggle, _) => kind_choices(spec),
                (Kind::Int { .. }, v2::Range::Whole(lo, hi)) => (lo..=hi).map(f32::from).collect(),
                (Kind::Float { .. }, v2::Range::Values(values)) => values.to_vec(),
                (Kind::Float { .. }, _) => Vec::new(),
                (Kind::Int { .. }, _) => {
                    return Err(LayoutError::Missing {
                        addr: format!("a whole range for {addr}"),
                    });
                }
            };
            let entry = ParamEntry {
                addr,
                spec,
                template: value,
                offset: 0,
                choices,
            };
            if !entry.choices.is_empty() && entry.item_of(value).is_none() {
                return Err(LayoutError::Missing {
                    addr: format!("the template's {} among its choices", entry.addr),
                });
            }
            rows.push((at, entry));
        }
        rows.sort_by_key(|(at, _)| *at);
        let mut offset = self.width;
        for (_, e) in rows.iter().filter(|(_, e)| e.choices.is_empty()) {
            let mut e = e.clone();
            e.offset = offset;
            offset += 1;
            self.read_continuous
                .push(if kind_of(&e.addr) == Some(ModuleKind::Mseg) {
                    Read::Shape
                } else {
                    Read::Mask
                });
            self.continuous.push(e);
        }
        for (_, e) in rows.iter().filter(|(_, e)| !e.choices.is_empty()) {
            let mut e = e.clone();
            e.offset = offset;
            offset += e.len();
            let read = match (kind_of(&e.addr), e.addr.module_id()) {
                (Some(ModuleKind::Mseg), _) => Read::Shape,
                (Some(ModuleKind::Lfo), Some(id)) => Read::Live(id.clone()),
                _ => Read::Mask,
            };
            self.read_categorical.push(read);
            self.categorical.push(e);
        }
        // The structure switches.
        let switches: Vec<&str> = v2::KINDS
            .iter()
            .filter(|k| k.switch)
            .map(|k| k.id)
            .collect();
        let before = self.enables.len();
        for (_, m) in template.modules() {
            if switches.contains(&m.id.as_str()) {
                if m.enabled {
                    return Err(LayoutError::Missing {
                        addr: format!("{} switched off in the template", m.id.as_str()),
                    });
                }
                self.enables.push(EnableEntry {
                    id: m.id.clone(),
                    offset,
                });
                offset += 1;
            }
        }
        if self.enables.len() - before != switches.len() {
            return Err(missing("a structure module"));
        }
        // The cells: source-major in the template's order, as layout 1's grid, but not a full grid.
        let cell = |src: &str, dst: &str| -> Result<(usize, usize, RouteCell), LayoutError> {
            let name = format!("{src}->{dst}");
            let s = src.parse::<ModSource>().map_err(|_| missing(&name))?;
            let d = dst.parse::<ParamAddr>().map_err(|_| missing(&name))?;
            let s_rank = source_rank(&template, &s).ok_or_else(|| missing(&name))?;
            let d_rank = rank(&d).ok_or_else(|| missing(&name))?;
            let dst_spec = template.spec(&d).ok_or_else(|| missing(&name))?;
            Ok((
                s_rank,
                d_rank,
                RouteCell {
                    src: s,
                    dst: d,
                    dst_spec,
                    presence: 0,
                    depth: 0,
                },
            ))
        };
        let mut cells = v2::CELLS
            .iter()
            .map(|c| cell(c.src, c.dst))
            .collect::<Result<Vec<_>, _>>()?;
        cells.sort_by_key(|(s, d, _)| (*s, *d));
        let n = cells.len();
        for (k, (_, _, mut c)) in cells.into_iter().enumerate() {
            c.presence = offset + k;
            c.depth = offset + n + k;
            self.routes.push(c);
        }
        offset += 2 * n;
        let mut audio = v2::AUDIO_CELLS
            .iter()
            .map(|c| {
                cell(c.src, c.dst)
                    .map(|(s, d, cell)| (s, d, cell, c.depth.is_none().then_some(PM_DEPTH)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        audio.sort_by_key(|(s, d, _, _)| (*s, *d));
        let n = audio.len();
        for (k, (_, _, mut c, fixed_depth)) in audio.into_iter().enumerate() {
            c.presence = offset + k;
            c.depth = offset + n + k;
            self.audio.push(AudioCell {
                cell: c,
                fixed_depth,
            });
        }
        offset += 2 * n;
        // The reserved groups.
        let entry = |list: &[ParamEntry], addr: &str| {
            list.iter()
                .find(|e| e.addr.to_string() == addr)
                .cloned()
                .ok_or_else(|| missing(addr))
        };
        for addr in CLASSED_V2 {
            let group = BinGroup {
                twin: entry(&self.continuous, addr)?,
                kind: BinKind::Classes,
                offset,
                values: SEMI_CLASS_OFFSETS.to_vec(),
            };
            offset += group.len();
            self.bins.push(group);
        }
        for addr in REKEYED_V2 {
            self.rekeyed.push(entry(&self.continuous, addr)?);
        }
        // The LFOs' half-turn fold, the MSEGs' points and the gauges.
        for (e, read) in self.categorical.iter().zip(&self.read_categorical) {
            let Read::Live(id) = read else { continue };
            if e.addr.param() != "phase" {
                continue;
            }
            let of = |key: &str| {
                ParamAddr::module(id.clone(), key).map_err(|_| missing(&format!("{id}.{key}")))
            };
            let polarity = of("polarity")?;
            let bipolar = template
                .value(&polarity)
                .ok_or_else(|| missing(&polarity.to_string()))?;
            self.folds.push(Fold {
                id: id.clone(),
                shape: of("shape")?,
                phase: e.addr.clone(),
                polarity,
                bipolar,
            });
        }
        for (_, m) in template
            .modules()
            .filter(|(_, m)| m.kind == ModuleKind::Mseg)
        {
            let at = |key: &str| {
                self.continuous
                    .iter()
                    .find(|e| e.addr.module_id() == Some(&m.id) && e.addr.param() == key)
                    .map(|e| e.offset)
            };
            let mut slopes = Vec::new();
            for point in 1..=enth_patch::catalogue::MSEG_POINTS {
                let (time, level) = (at(&format!("time{point}")), at(&format!("level{point}")));
                if time.is_none() && level.is_none() {
                    continue;
                }
                let curve = ParamAddr::module(m.id.clone(), &format!("curve{point}"))
                    .map_err(|_| missing("an MSEG curve"))?;
                slopes.push((curve, time, level));
            }
            let points = self
                .categorical
                .iter()
                .position(|e| e.addr.module_id() == Some(&m.id) && e.addr.param() == "points");
            if !slopes.is_empty() {
                self.shapes.push(Shape {
                    id: m.id.clone(),
                    points,
                    slopes,
                });
            }
        }
        // The MSEGs that route (their inversion and their mode fold) and the wavetables an audio route can amplitude-
        // modulate (their AM scale folds).
        for (_, m) in template.modules() {
            let src = ModSource::Module(m.id.clone());
            let of = |key: &str| {
                ParamAddr::module(m.id.clone(), key)
                    .map_err(|_| missing(&format!("{}.{key}", m.id)))
            };
            if m.kind == ModuleKind::Mseg && self.routes.iter().any(|c| c.src == src) {
                let polarity = of("polarity")?;
                let mode = of("mode")?;
                let unipolar = template
                    .value(&polarity)
                    .ok_or_else(|| missing(&polarity.to_string()))?;
                let loop_mode = template
                    .value(&mode)
                    .ok_or_else(|| missing(&mode.to_string()))?;
                self.mirrors.push(Mirror {
                    id: m.id.clone(),
                    polarity,
                    unipolar,
                    points: of("points")?,
                    levels: (1..=enth_patch::catalogue::MSEG_POINTS)
                        .map(|n| of(&format!("level{n}")))
                        .collect::<Result<_, _>>()?,
                    mode,
                    modes: (loop_mode, MSEG_ONE_SHOT, MSEG_SUSTAIN_LOOP),
                    length: of("length")?,
                    sync: of("sync")?,
                    phase: of("phase")?,
                    time2: of("time2")?,
                    voice_mode: "voice.mode".parse().map_err(|_| missing("voice.mode"))?,
                });
            }
            let am = ParamAddr::module(m.id.clone(), "am").ok();
            if m.kind == ModuleKind::Wt
                && self.audio.iter().any(|a| Some(&a.cell.dst) == am.as_ref())
            {
                let level = of("level")?;
                if !self.continuous.iter().any(|e| e.addr == level) {
                    return Err(missing(&format!("{level} as an entry")));
                }
                self.balances.push(Balance {
                    am: of("am")?,
                    level,
                });
            }
        }
        for g in &v2::GAUGES {
            let addr = g.addr.parse::<ParamAddr>().map_err(|_| missing(g.addr))?;
            let value = template.value(&addr).ok_or_else(|| missing(g.addr))?;
            self.gauges.push((addr, value));
        }
        self.width = offset;
        Ok(())
    }

    /// The swaps, the text, its hash, and the pad.
    fn seal(&mut self) -> Result<(), LayoutError> {
        self.swaps = SWAPS_V2
            .iter()
            .map(|(a, b)| self.swap_of(a, b))
            .collect::<Result<Vec<_>, _>>()?;
        if self.prefix < self.width {
            self.negations = self.negations_of();
        }
        self.text = self.write_text();
        self.sha256 = Sha256::digest(self.text.as_bytes()).into();
        if self.prefix < self.width {
            self.pad = Some(self.make_pad()?);
        }
        Ok(())
    }

    /// The negation pairs (see [`Negation`]): each LFO's `saw_up` and `saw_down`, with the depth rows of its cells.
    fn negations_of(&self) -> Vec<Negation> {
        let mut out = Vec::new();
        for e in &self.categorical {
            let Some(id) = e.addr.module_id() else {
                continue;
            };
            let is_lfo = self
                .template
                .find(id)
                .is_some_and(|(_, m)| m.kind == ModuleKind::Lfo);
            if !is_lfo || e.addr.param() != "shape" {
                continue;
            }
            let item = |key: &str| (0..e.len()).find(|i| e.item_name(*i) == key);
            let (Some(up), Some(down)) = (item(NEGATED_SHAPES.0), item(NEGATED_SHAPES.1)) else {
                continue;
            };
            let src = ModSource::Module(id.clone());
            let mut depths: Vec<usize> = self
                .routes
                .iter()
                .filter(|c| c.src == src)
                .map(|c| c.depth)
                .collect();
            depths.sort_unstable();
            out.push(Negation {
                name: format!("{id} {}<->{}", NEGATED_SHAPES.0, NEGATED_SHAPES.1),
                items: (e.offset + up, e.offset + down),
                depths,
            });
        }
        out
    }

    /// The listed negations (layout 2; none in layout 1): see [`Negation`].
    #[must_use]
    pub fn negations(&self) -> &[Negation] {
        &self.negations
    }

    /// Every pair of row indices that exchanges modules `a` and `b`: their values, their categorical groups item for
    /// item, and their route cells' presences and depths.
    fn swap_of(&self, a: &str, b: &str) -> Result<Swap, LayoutError> {
        let name = format!("{a}<->{b}");
        let (ia, ib) = (
            ModuleId::new(a).map_err(|_| missing(a))?,
            ModuleId::new(b).map_err(|_| missing(b))?,
        );
        let uneven = || LayoutError::Missing {
            addr: format!("the same entries for {a} and {b}"),
        };
        let mut pairs = Vec::new();
        let mut of_b = 0;
        for list in [&self.continuous, &self.categorical] {
            of_b += list
                .iter()
                .filter(|e| e.addr.module_id() == Some(&ib))
                .count();
            for e in list.iter().filter(|e| e.addr.module_id() == Some(&ia)) {
                let twin = list
                    .iter()
                    .find(|t| t.addr.module_id() == Some(&ib) && t.addr.param() == e.addr.param())
                    .filter(|t| t.choices == e.choices && t.template == e.template)
                    .ok_or_else(uneven)?;
                pairs.extend((0..e.len()).map(|i| (e.offset + i, twin.offset + i)));
                of_b -= 1;
            }
        }
        let (sa, sb) = (ModSource::Module(ia.clone()), ModSource::Module(ib.clone()));
        let mut cells_b = self.routes.iter().filter(|c| c.src == sb).count();
        for c in self.routes.iter().filter(|c| c.src == sa) {
            let twin = self
                .routes
                .iter()
                .find(|t| t.src == sb && t.dst == c.dst)
                .ok_or_else(uneven)?;
            pairs.push((c.presence, twin.presence));
            pairs.push((c.depth, twin.depth));
            cells_b -= 1;
        }
        // Neither may be a destination, an audio source, or a structure switch: those would not swap with the lists
        // above.
        let touched = |id: &ModuleId| {
            self.routes
                .iter()
                .chain(self.audio.iter().map(|a| &a.cell))
                .any(|c| c.dst.module_id() == Some(id))
                || self
                    .audio
                    .iter()
                    .any(|c| c.cell.src == ModSource::Module(id.clone()))
                || self.enables.iter().any(|e| &e.id == id)
        };
        if of_b != 0 || cells_b != 0 || touched(&ia) || touched(&ib) {
            return Err(uneven());
        }
        pairs.sort_unstable();
        Ok(Swap { name, pairs })
    }

    fn write_sections(&self, t: &mut String, from: [usize; 4], to: [usize; 4]) {
        use core::fmt::Write as _;
        let _ = writeln!(
            t,
            "continuous {}: clamped to 0..1, then from_norm",
            to[0] - from[0]
        );
        for e in &self.continuous[from[0]..to[0]] {
            let _ = writeln!(
                t,
                "{} {} {} template={:?}",
                e.offset,
                e.addr,
                spec_line(e.spec),
                e.template
            );
        }
        let _ = writeln!(
            t,
            "categorical {}: the arg-max logit, ties to the lower item",
            to[1] - from[1]
        );
        for e in &self.categorical[from[1]..to[1]] {
            // A choice that is not the spec's own item list says which plain value each logit is.
            let choice = if e.choices == kind_choices(e.spec) {
                String::new()
            } else {
                format!(" choice {}", floats(&e.choices))
            };
            let _ = writeln!(
                t,
                "{}..{} {} {}{choice} template={:?}",
                e.offset,
                e.offset + e.len(),
                e.addr,
                spec_line(e.spec),
                e.template
            );
        }
        let _ = writeln!(
            t,
            "structure {}: on when the logit is above 0",
            to[2] - from[2]
        );
        for e in &self.enables[from[2]..to[2]] {
            let kind = self.template.find(&e.id).map_or("?", |(_, m)| m.kind.key());
            let _ = writeln!(t, "{} {} {kind} template=off", e.offset, e.id.as_str());
        }
        let _ = writeln!(
            t,
            "routes {}: present when the logit is above 0 and the depth is not 0; depth = (2n - 1) * 100 % of the destination's range",
            to[3] - from[3]
        );
        for c in &self.routes[from[3]..to[3]] {
            let _ = writeln!(
                t,
                "{} {} {}->{} depth % of {}",
                c.presence,
                c.depth,
                c.src,
                c.dst,
                spec_line(c.dst_spec)
            );
        }
    }

    fn write_text(&self) -> String {
        use core::fmt::Write as _;
        let mut t = String::new();
        let two = self.prefix < self.width;
        let _ = writeln!(t, "{}", if two { LAYOUT_V2_NAME } else { LAYOUT_V1_NAME });
        let _ = writeln!(
            t,
            "generator {} template {} width {}",
            self.generator, self.template_id, self.width
        );
        let _ = writeln!(
            t,
            "row: a non-finite value drops the hypothesis; a subnormal value reads as 0"
        );
        let all = [
            self.continuous.len(),
            self.categorical.len(),
            self.enables.len(),
            self.routes.len(),
        ];
        if two {
            let _ = writeln!(
                t,
                "prefix {}: the entries of {LAYOUT_V1_NAME}, line for line, on template {}",
                self.prefix, self.template_id
            );
        }
        self.write_sections(&mut t, [0; 4], self.old);
        if two {
            let _ = writeln!(
                t,
                "appended {}: the same segments again, then the audio routes and the reserved groups",
                self.width - self.prefix
            );
            self.write_sections(&mut t, self.old, all);
            let _ = writeln!(
                t,
                "audio routes {}: a generator into an audio input; present when the logit is above 0 and the depth is not 0; a fixed depth is written, never read",
                self.audio.len()
            );
            for a in &self.audio {
                let c = &a.cell;
                let depth = a.fixed_depth.map_or_else(
                    || "depth % as a route's".to_owned(),
                    |d| format!("depth fixed {d:?}"),
                );
                let _ = writeln!(t, "{} {} {}=>{} {depth}", c.presence, c.depth, c.src, c.dst);
            }
            let _ = writeln!(
                t,
                "reserved {}: second encodings of a scalar entry, written by labels from the same value with the scalar's loss; decoding reads the scalar unless told to read a group; the pad gives a group of a prefix entry no loss",
                self.bins.iter().map(BinGroup::len).sum::<usize>()
            );
            for g in &self.bins {
                let at = format!("{}..{} {}", g.offset, g.offset + g.len(), g.twin.addr);
                let _ = match g.kind {
                    BinKind::Classes => writeln!(
                        t,
                        "{at} classes of {} exact {} within {CLASS_TOLERANCE:?}, then other; read as the arg-max class, ties to the lower, other reads the scalar",
                        g.twin.offset,
                        floats(&g.values)
                    ),
                };
            }
        }
        let names = |es: &[ParamEntry]| {
            es.iter()
                .map(|e| e.addr.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let (fine, fine_spec, fine_template) = &self.fine;
        let _ = writeln!(
            t,
            "context {fine} = 100 * context[1] clamped to {:?}..{FINE_LIMIT_CENTS:?} when pitched, else the template's: {} template={fine_template:?}",
            -FINE_LIMIT_CENTS,
            spec_line(fine_spec)
        );
        let _ = writeln!(
            t,
            "told {} relative to the told key: labels add the first key - the told key, decoding subtracts the job's key - the told key; refused past the range or with {} heard",
            names(&self.rekeyed),
            self.keytrack
        );
        let _ = writeln!(
            t,
            "window {WINDOW_S:?} s: no loss on {} when the first note-off is at or after it",
            names(&self.releases)
        );
        if two {
            let shaped: Vec<&ParamEntry> = self
                .continuous
                .iter()
                .zip(&self.read_continuous)
                .chain(self.categorical.iter().zip(&self.read_categorical))
                .filter(|(_, r)| **r == Read::Shape)
                .map(|(e, _)| e)
                .collect();
            let live: Vec<&ParamEntry> = self
                .categorical
                .iter()
                .zip(&self.read_categorical)
                .filter(|(_, r)| matches!(r, Read::Live(_)))
                .map(|(e, _)| e)
                .collect();
            let list = |es: &[&ParamEntry]| {
                es.iter()
                    .map(|e| e.addr.to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let ids = |it: &mut dyn Iterator<Item = &ModuleId>| {
                it.map(ModuleId::as_str).collect::<Vec<_>>().join(" ")
            };
            let _ = writeln!(
                t,
                "shape {}: labels read {} under the first {WINDOW_S:?} s of the phrase, decoding under the whole performance; a point the phrase ends before leaving is heard only as a slope: no loss on its time and level, nor on points",
                ids(&mut self.shapes.iter().map(|s| &s.id)),
                list(&shaped)
            );
            let _ = writeln!(
                t,
                "live {}: read when the modulator drives something heard",
                list(&live)
            );
            let _ = writeln!(
                t,
                "fold {}: with shape item in {} and the template's polarity, a phase of 180 or more loses 180 and every depth of the modulator is negated",
                ids(&mut self.folds.iter().map(|f| &f.id)),
                floats(&HALF_TURN_SHAPES)
            );
            for m in &self.mirrors {
                let _ = writeln!(
                    t,
                    "mirror {}: with {}={:?}, when its first route in cell order has a negative depth and every destination's base is a continuous entry other than {} that stays within 0..1 normalised when moved by that route's depth, each live level becomes 100 - level, every depth of the modulator is negated and each destination's base moves by the old depth",
                    m.id, m.polarity, m.unipolar, self.fine.0
                );
                let _ = writeln!(
                    t,
                    "mode {}: with {}=0.0, {}=0.0 and neither {} nor {} routed, {}={:?} becomes {:?} when {} is 2, or when {} is not routed and no shape start (a note-on with {}=0.0; every note-on with 1.0; a note-on while no key is held with 2.0) plus {} % of {} falls before the next start and the window while its gate is held (its own note with {}=0.0, any key otherwise); then {}={:?} becomes {:?} when the first note's start plus {} is at or after the window",
                    m.id,
                    m.sync,
                    m.phase,
                    m.length,
                    m.mode,
                    m.mode,
                    m.modes.2,
                    m.modes.1,
                    m.points,
                    m.time2,
                    m.voice_mode,
                    m.time2,
                    m.length,
                    m.voice_mode,
                    m.mode,
                    m.modes.1,
                    m.modes.0,
                    m.length
                );
            }
            for b in &self.balances {
                let _ = writeln!(
                    t,
                    "balance {}: with an audio route into it, and {} plus every |depth| into it at most 100, the larger of {} and the largest |depth| into it becomes 100: both are divided by it / 100, and {} and every depth into it are multiplied by it / 100",
                    b.am, b.level, b.am, b.level
                );
            }
            let _ = writeln!(
                t,
                "cells: an appended cell's presence has a loss only when both its modules are on and, for a control cell, its destination is not waiting for an audio input; an absent cell's depth and a fixed depth have none"
            );
            let _ = writeln!(
                t,
                "gauges {}: refused away from the template's value where the mask calls it a gauge",
                self.gauges
                    .iter()
                    .map(|(a, v)| format!("{a}={v:?}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
        if two {
            for s in &self.swaps {
                let _ = writeln!(
                    t,
                    "swap {}: {}",
                    s.name,
                    s.pairs
                        .iter()
                        .map(|(a, b)| format!("{a}<->{b}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
            }
            for n in &self.negations {
                let _ = writeln!(
                    t,
                    "negate {}: the same sound with {}<->{} exchanged and every depth n of {} read as 1 - n; labels keep both, a loss takes the minimum when the shape is one of them",
                    n.name,
                    n.items.0,
                    n.items.1,
                    n.depths
                        .iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join(" ")
                );
            }
        }
        let _ = writeln!(
            t,
            "canonical labels under the sample's phrase, decoding under the job's performance"
        );
        t
    }

    /// The layout's id ([`LAYOUT_V1`] or [`LAYOUT_V2`]).
    #[must_use]
    pub fn id(&self) -> u16 {
        self.id
    }

    /// Its stable name, the first line of its canonical text.
    #[must_use]
    pub fn name(&self) -> &'static str {
        if self.prefix < self.width {
            LAYOUT_V2_NAME
        } else {
            LAYOUT_V1_NAME
        }
    }

    /// The generator whose draw set it is.
    #[must_use]
    pub fn generator(&self) -> u16 {
        self.generator
    }

    /// The template it decodes onto (its id).
    #[must_use]
    pub fn template_id(&self) -> u8 {
        self.template_id
    }

    /// The template patch it decodes onto.
    #[must_use]
    pub fn template(&self) -> &Patch {
        &self.template
    }

    /// The continuous entries: layout 1's in row order, then layout 2's appended ones in row order.
    #[must_use]
    pub fn continuous(&self) -> &[ParamEntry] {
        &self.continuous
    }

    /// The categorical groups: layout 1's in row order, then layout 2's appended ones in row order.
    #[must_use]
    pub fn categorical(&self) -> &[ParamEntry] {
        &self.categorical
    }

    /// The structure heads: layout 1's, then layout 2's appended ones.
    #[must_use]
    pub fn enables(&self) -> &[EnableEntry] {
        &self.enables
    }

    /// The control-route cells: layout 1's grid, source-major, then layout 2's appended cells, source-major.
    #[must_use]
    pub fn routes(&self) -> &[RouteCell] {
        &self.routes
    }

    /// Layout 2's audio-route cells (none in layout 1).
    #[must_use]
    pub fn audio(&self) -> &[AudioCell] {
        &self.audio
    }

    /// Layout 2's reserved groups (none in layout 1), in row order.
    #[must_use]
    pub fn bins(&self) -> &[BinGroup] {
        &self.bins
    }

    /// The interchangeable slots with their index pairs (amendment A4). Everything else has one canonical order.
    #[must_use]
    pub fn swaps(&self) -> &[Swap] {
        &self.swaps
    }

    /// The width of the layout-1 prefix: [`LAYOUT_V1_WIDTH`] for layout 2, the whole width for layout 1.
    #[must_use]
    pub fn prefix(&self) -> usize {
        self.prefix
    }

    /// How a label of the prefix's layout becomes this layout's (layout 2 only).
    #[must_use]
    pub fn pad(&self) -> Option<&Pad> {
        self.pad.as_ref()
    }

    /// The `f32`s in one hypothesis row.
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// The canonical text (see the [module docs](self)).
    #[must_use]
    pub fn canonical_text(&self) -> &str {
        &self.text
    }

    /// SHA-256 of [`canonical_text`](Self::canonical_text): the hash a model file's header carries.
    #[must_use]
    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    /// The segments of the row, in row order, as half-open ranges: `continuous`, `categorical`, `structure`,
    /// `presence` and `depth` (a control route's or an audio route's), and for the reserved groups `bins` and
    /// `classes`. They tile `0..width`.
    #[must_use]
    pub fn segments(&self) -> Vec<(&'static str, usize, usize)> {
        let mut kinds: Vec<&'static str> = vec![""; self.width];
        for e in &self.continuous {
            kinds[e.offset] = "continuous";
        }
        for e in &self.categorical {
            kinds[e.offset..e.offset + e.len()].fill("categorical");
        }
        for e in &self.enables {
            kinds[e.offset] = "structure";
        }
        for c in self.routes.iter().chain(self.audio.iter().map(|a| &a.cell)) {
            kinds[c.presence] = "presence";
            kinds[c.depth] = "depth";
        }
        for g in &self.bins {
            kinds[g.offset..g.offset + g.len()].fill(match g.kind {
                BinKind::Classes => "classes",
            });
        }
        let mut out: Vec<(&'static str, usize, usize)> = Vec::new();
        for (i, k) in kinds.iter().enumerate() {
            // The prefix's last segment and the first appended one never merge, nor do two reserved groups.
            let starts_group = i == self.prefix || self.bins.iter().any(|g| g.offset == i);
            match out.last_mut() {
                Some(last) if last.0 == *k && !starts_group => last.2 = i + 1,
                _ => out.push((k, i, i + 1)),
            }
        }
        out
    }

    /// One name per row index, as a shard manifest lists them (`layout.entries`): `osc1.semi`,
    /// `osc1.wave=saw`, `osc2.enabled`, `route lfo1->filter1.cutoff present` and `depth`, and for layout 2
    /// `lfo1.phase=90`, `audio osc2=>wt1.pm present`, `wt1.semi bins=-12` and `wt1.semi classes=other`.
    #[must_use]
    pub fn entry_names(&self) -> Vec<String> {
        let mut names = vec![String::new(); self.width];
        for e in &self.continuous {
            names[e.offset] = e.addr.to_string();
        }
        for e in &self.categorical {
            for i in 0..e.len() {
                names[e.offset + i] = format!("{}={}", e.addr, e.item_name(i));
            }
        }
        for e in &self.enables {
            names[e.offset] = format!("{}.enabled", e.id);
        }
        for c in &self.routes {
            names[c.presence] = format!("route {}->{} present", c.src, c.dst);
            names[c.depth] = format!("route {}->{} depth", c.src, c.dst);
        }
        for a in &self.audio {
            let c = &a.cell;
            names[c.presence] = format!("audio {}=>{} present", c.src, c.dst);
            names[c.depth] = format!("audio {}=>{} depth", c.src, c.dst);
        }
        for g in &self.bins {
            let kind = match g.kind {
                BinKind::Classes => "classes",
            };
            for i in 0..g.len() {
                let item = g
                    .values
                    .get(i)
                    .map_or_else(|| "other".to_owned(), |v| format!("{v:.0}"));
                names[g.offset + i] = format!("{} {kind}={item}", g.twin.addr);
            }
        }
        names
    }

    /// The structural gate of each appended cell's presence, as row indices: the loss of `(cell)` is on only when
    /// every entry of `all` is on (structure switches) and, if `any` is not empty, one of `any` is (the audio
    /// routes into `wt1.pm`, for a cell onto `wt1.pm_index`). A joint decode multiplies a cell's probability in only
    /// under its gate. Cells of the prefix have none.
    #[must_use]
    pub fn gates(&self) -> Vec<(usize, Vec<usize>, Vec<usize>)> {
        let switch = |id: Option<&ModuleId>| {
            id.and_then(|id| self.enables.iter().find(|e| &e.id == id))
                .map(|e| e.offset)
        };
        let source = |s: &ModSource| match s {
            ModSource::Module(id) => switch(Some(id)),
            _ => None,
        };
        let mut out = Vec::new();
        let appended = self.routes[self.old[3]..]
            .iter()
            .chain(self.audio.iter().map(|a| &a.cell));
        for c in appended {
            let all: Vec<usize> = [source(&c.src), switch(c.dst.module_id())]
                .into_iter()
                .flatten()
                .collect();
            // A destination that an audio input feeds (`wt1.pm_index` under `wt1.pm`).
            let any: Vec<usize> = if c.dst.param() == "pm_index" {
                self.audio
                    .iter()
                    .filter(|a| {
                        a.cell.dst.module_id() == c.dst.module_id() && a.cell.dst.param() == "pm"
                    })
                    .map(|a| a.cell.presence)
                    .collect()
            } else {
                Vec::new()
            };
            out.push((c.presence, all, any));
        }
        out
    }

    /// The layout as a shard manifest's `layout` block (JSON text; lane DS2 embeds it, `ml/`'s `Layout.from_block`
    /// reads it): id, name, generator, template, width, SHA-256, the entry names, the segments, the categorical
    /// groups, the interchangeable slots and the pairs that are not, the reserved groups with their edges, smoothing
    /// and scalar twins, the cells' gates, and the pad from layout 1. Deterministic; `layout-v2.json` pins layout 2's.
    #[must_use]
    pub fn manifest_json(&self) -> String {
        use core::fmt::Write as _;
        let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
        let ints = |v: &[usize]| {
            format!(
                "[{}]",
                v.iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let nums = |v: &[f32]| {
            format!(
                "[{}]",
                v.iter()
                    .map(|x| format!("{x:?}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let hex = self.sha256.iter().fold(String::new(), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        });
        let mut t = String::from("{\n");
        let _ = writeln!(t, "  \"id\": {},", self.id);
        let _ = writeln!(t, "  \"name\": {},", quote(self.name()));
        let _ = writeln!(t, "  \"generator\": {},", self.generator);
        let _ = writeln!(t, "  \"template\": {},", self.template_id);
        let _ = writeln!(t, "  \"width\": {},", self.width);
        let _ = writeln!(t, "  \"sha256\": {},", quote(&hex));
        let _ = writeln!(t, "  \"prefix\": {},", self.prefix);
        let _ = writeln!(
            t,
            "  \"entries\": [\n{}\n  ],",
            self.entry_names()
                .iter()
                .map(|n| format!("    {}", quote(n)))
                .collect::<Vec<_>>()
                .join(",\n")
        );
        let _ = writeln!(
            t,
            "  \"segments\": [\n{}\n  ],",
            self.segments()
                .iter()
                .map(|(k, a, b)| format!(
                    "    {{\"kind\": {}, \"start\": {a}, \"end\": {b}}}",
                    quote(k)
                ))
                .collect::<Vec<_>>()
                .join(",\n")
        );
        let _ = writeln!(
            t,
            "  \"groups\": [\n{}\n  ],",
            self.categorical
                .iter()
                .map(|e| format!(
                    "    {{\"name\": {}, \"start\": {}, \"end\": {}, \"values\": {}}}",
                    quote(&e.addr.to_string()),
                    e.offset,
                    e.offset + e.len(),
                    nums(&e.choices)
                ))
                .collect::<Vec<_>>()
                .join(",\n")
        );
        let _ = writeln!(
            t,
            "  \"swaps\": [\n{}\n  ],",
            self.swaps
                .iter()
                .map(|s| format!(
                    "    {{\"name\": {}, \"pairs\": [{}]}}",
                    quote(&s.name),
                    s.pairs
                        .iter()
                        .map(|(a, b)| format!("[{a}, {b}]"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
                .collect::<Vec<_>>()
                .join(",\n")
        );
        if self.prefix < self.width {
            let _ = writeln!(
                t,
                "  \"not_swapped\": [\n{}\n  ],",
                NOT_SWAPPED_V2
                    .iter()
                    .map(|(pair, why)| format!(
                        "    {{\"pair\": {}, \"why\": {}}}",
                        quote(pair),
                        quote(why)
                    ))
                    .collect::<Vec<_>>()
                    .join(",\n")
            );
            let _ = writeln!(
                t,
                "  \"reserved\": [\n{}\n  ],",
                self.bins
                    .iter()
                    .map(|g| {
                        let head = format!(
                            "\"twin\": {}, \"twin_index\": {}, \"start\": {}, \"end\": {}, \"unit\": {}",
                            quote(&g.twin.addr.to_string()),
                            g.twin.offset,
                            g.offset,
                            g.offset + g.len(),
                            quote(&format!("{:?}", g.twin.spec.unit))
                        );
                        match g.kind {
                            BinKind::Classes => format!(
                                "    {{\"kind\": \"classes\", {head}, \"exact\": {}, \"tolerance\": {CLASS_TOLERANCE:?}, \"other\": {}, \"label\": \"one-hot on the exact value, else on other\", \"read\": \"the arg-max class's value; other reads the scalar twin\"}}",
                                nums(&g.values),
                                g.offset + g.values.len()
                            ),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(",\n")
            );
            let _ = writeln!(
                t,
                "  \"gates\": [\n{}\n  ],",
                self.gates()
                    .iter()
                    .map(|(cell, all, any)| format!(
                        "    {{\"presence\": {cell}, \"all\": {}, \"any\": {}}}",
                        ints(all),
                        ints(any)
                    ))
                    .collect::<Vec<_>>()
                    .join(",\n")
            );
            let _ = writeln!(
                t,
                "  \"negations\": [\n{}\n  ],",
                self.negations
                    .iter()
                    .map(|n| format!(
                        "    {{\"name\": {}, \"items\": [{}, {}], \"depths\": {}, \"rule\": \"the same sound with the two items exchanged and every listed depth n read as 1 - n; a loss takes the minimum over the label and this when the label's item is one of the two\"}}",
                        quote(&n.name),
                        n.items.0,
                        n.items.1,
                        ints(&n.depths)
                    ))
                    .collect::<Vec<_>>()
                    .join(",\n")
            );
            let fixed: Vec<usize> = self
                .audio
                .iter()
                .filter(|a| a.fixed_depth.is_some())
                .map(|a| a.cell.depth)
                .collect();
            let _ = writeln!(t, "  \"fixed_depths\": {},", ints(&fixed));
        }
        if let Some(pad) = &self.pad {
            let mask: Vec<usize> = pad.mask.iter().map(|m| usize::from(*m)).collect();
            let _ = writeln!(
                t,
                "  \"pad\": {{\n    \"from_layout\": {LAYOUT_V1},\n    \"from_width\": {},\n    \"values\": {},\n    \"mask\": {},\n    \"mask_copies\": [{}],\n    \"unlabelled\": [{}]\n  }},",
                pad.from,
                nums(&pad.values),
                ints(&mask),
                pad.copies
                    .iter()
                    .map(|c| format!(
                        "{{\"start\": {}, \"end\": {}, \"source\": {}}}",
                        c.start, c.end, c.source
                    ))
                    .collect::<Vec<_>>()
                    .join(", "),
                pad.unlabelled
                    .iter()
                    .map(|(a, b)| format!("{{\"start\": {a}, \"end\": {b}}}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        let _ = writeln!(t, "  \"window_s\": {WINDOW_S:?}");
        t.push_str("}\n");
        t
    }

    /// The pad from the prefix's layout: the appended part of the template's own label (every new module off, no
    /// route, the LFOs unrouted), and the masks that follow a live LFO, copied from its `shape` group.
    fn make_pad(&self) -> Result<Pad, LayoutError> {
        let hearing = Hearing {
            told_key: 48,
            pitch_offset: None,
            notes: vec![PhraseNote {
                key: 48,
                velocity: 100,
                start_ms: 0,
                hold_ms: 1500,
            }],
            length_ms: 3000,
            on_s: 0.0,
        };
        let labels = self.encode(&self.template, &hearing)?;
        let mut copies = Vec::new();
        for (e, read) in self.categorical.iter().zip(&self.read_categorical) {
            let Read::Live(id) = read else { continue };
            let shape = self.categorical[..self.old[1]]
                .iter()
                .find(|s| s.addr.module_id() == Some(id) && s.addr.param() == "shape")
                .ok_or_else(|| missing(&format!("{id}.shape in the prefix")))?;
            copies.push(MaskCopy {
                start: e.offset,
                end: e.offset + e.len(),
                source: shape.offset,
            });
        }
        // A class group of a prefix entry follows a value the pad does not have: no loss (see [`Pad`]).
        let unlabelled: Vec<(usize, usize)> = self
            .bins
            .iter()
            .filter(|g| g.twin.offset < self.prefix)
            .map(|g| (g.offset, g.offset + g.len()))
            .collect();
        let mut mask = labels.mask[self.prefix..].to_vec();
        for (a, b) in &unlabelled {
            mask[a - self.prefix..b - self.prefix].fill(0);
        }
        Ok(Pad {
            from: self.prefix,
            values: labels.values[self.prefix..].to_vec(),
            mask,
            copies,
            unlabelled,
        })
    }

    /// `patch`, which holds a subset of the template's modules (a template-0 patch for layout 2), carried onto this
    /// layout's template: every module it has keeps its values and its switch, the voice, master and routes are
    /// copied, and the template's other modules stay as the template has them.
    ///
    /// # Errors
    /// [`LayoutError::OffLayout`] when `patch` has a module the template lacks (or of another kind), or the result
    /// is not a valid patch.
    pub fn carry(&self, patch: &Patch) -> Result<Patch, LayoutError> {
        let off = |what: String| LayoutError::OffLayout { what };
        let mut p = self.template.clone();
        for (_, m) in patch.modules() {
            let (pos, _) = p
                .find(&m.id)
                .filter(|(_, t)| t.kind == m.kind && t.values.len() == m.values.len())
                .ok_or_else(|| {
                    off(format!(
                        "the template has no {} of that kind",
                        m.id.as_str()
                    ))
                })?;
            let slot = &mut p.section_mut(pos.section)[pos.index];
            slot.values.clone_from(&m.values);
            slot.enabled = m.enabled;
        }
        p.voice = patch.voice.clone();
        p.master = patch.master;
        p.routes.clone_from(&patch.routes);
        enth_patch::validate::validate(&p).map_err(|e| off(format!("{e:?}")))?;
        Ok(p)
    }

    /// One hypothesis row as a patch on the template, decoded under `hearing` ([`Hearing::job`]: the job's
    /// performance and the intake's cue; see the [module docs](self)): structure, categoricals, values and routes;
    /// canonicalised under the job's phrase; the semis re-keyed from the told key to the job's key; `osc1.fine` from
    /// the pitch offset. The reserved groups are not read ([`decode_as`](Self::decode_as) reads them).
    ///
    /// A subnormal value reads as 0, so the result is the same with FTZ or DAZ on.
    ///
    /// # Errors
    /// [`DecodeError::Width`], [`DecodeError::NonFinite`] and [`DecodeError::Rekey`] (the hypothesis is dropped),
    /// [`DecodeError::Op`].
    pub fn decode(&self, row: &[f32], hearing: &Hearing) -> Result<Patch, DecodeError> {
        self.decode_as(row, hearing, Reading::Scalar)
    }

    /// [`decode`](Self::decode), reading each binned entry from the encoding `reading` names: the scalar, the
    /// smoothed bins' mean, or the interval class (the scalar when the class is "other"). Layout 1 has no reserved
    /// group, so every reading is the scalar's.
    ///
    /// # Errors
    /// As [`decode`](Self::decode).
    pub fn decode_as(
        &self,
        row: &[f32],
        hearing: &Hearing,
        reading: Reading,
    ) -> Result<Patch, DecodeError> {
        if row.len() != self.width {
            return Err(DecodeError::Width {
                expected: self.width,
                got: row.len(),
            });
        }
        if let Some(index) = row.iter().position(|v| !v.is_finite()) {
            return Err(DecodeError::NonFinite { index });
        }
        // A subnormal reads as 0 (a bit test, not a float operation), so no comparison below depends on DAZ.
        let mut row: Vec<f32> = row
            .iter()
            .map(|v| if v.is_subnormal() { 0.0 } else { *v })
            .collect();
        for g in &self.bins {
            let wanted = match g.kind {
                BinKind::Classes => reading == Reading::Classes,
            };
            if !wanted {
                continue;
            }
            if let Some(v) = g.read(&row[g.offset..g.offset + g.len()]) {
                row[g.twin.offset] = g.twin.spec.to_norm(g.twin.spec.clamp(v));
            }
        }
        let mut p = self.template.clone();
        for e in &self.enables {
            if row[e.offset] > 0.0 {
                let op = Op::SetEnabled {
                    id: e.id.clone(),
                    enabled: true,
                };
                apply(&mut p, op).map_err(op_error)?;
            }
        }
        for e in &self.categorical {
            let logits = &row[e.offset..e.offset + e.len()];
            let mut best = 0;
            for (i, v) in logits.iter().enumerate() {
                if *v > logits[best] {
                    best = i;
                }
            }
            let op = Op::SetParam {
                addr: e.addr.clone(),
                value: e.choices[best],
            };
            apply(&mut p, op).map_err(op_error)?;
        }
        for e in &self.continuous {
            let op = Op::SetParam {
                addr: e.addr.clone(),
                value: e.spec.from_norm(row[e.offset].clamp(0.0, 1.0)),
            };
            apply(&mut p, op).map_err(op_error)?;
        }
        let cells = self
            .routes
            .iter()
            .map(|c| (c, None))
            .chain(self.audio.iter().map(|a| (&a.cell, a.fixed_depth)));
        for (c, fixed) in cells {
            let depth = fixed.unwrap_or_else(|| (2.0 * row[c.depth].clamp(0.0, 1.0) - 1.0) * 100.0);
            if row[c.presence] > 0.0 && depth != 0.0 {
                let op = Op::InsertRoute {
                    index: p.routes.len(),
                    route: Route {
                        src: c.src.clone(),
                        dst: c.dst.clone(),
                        depth,
                    },
                };
                apply(&mut p, op).map_err(op_error)?;
            }
        }
        let phrase = hearing.phrase();
        // The job's whole performance: a shape's point the job reaches is kept.
        self.settle(&mut p, phrase, phrase.length_ms)
            .map_err(op_error)?;
        let shift = hearing.shift();
        if shift != 0 {
            let mask = observable_view(&p, phrase);
            for e in self.rekeyed.iter().filter(|e| mask.is_observable(&e.addr)) {
                let value = p.value(&e.addr).unwrap_or(e.template) - shift as f32;
                if !(e.spec.min()..=e.spec.max()).contains(&value) {
                    return Err(DecodeError::Rekey {
                        addr: e.addr.to_string(),
                        by: -shift,
                    });
                }
                let op = Op::SetParam {
                    addr: e.addr.clone(),
                    value,
                };
                apply(&mut p, op).map_err(op_error)?;
            }
        }
        let (fine, _, fine_template) = &self.fine;
        let cents = hearing.pitch_offset().map_or(*fine_template, |o| {
            ((100.0 * o) as f32).clamp(-FINE_LIMIT_CENTS, FINE_LIMIT_CENTS)
        });
        if p.value(fine) != Some(cents) {
            let op = Op::SetParam {
                addr: fine.clone(),
                value: cents,
            };
            apply(&mut p, op).map_err(op_error)?;
        }
        Ok(p)
    }

    /// Reset what `phrase` cannot reveal: every route whose depth the phrase does not reveal is removed, then every
    /// layout parameter it does not reveal (in a switched-off module, dead, a gauge) is set to the template's value.
    /// Labels do this under the sample's phrase ([`Hearing`]), and `ds1` and `ds2` render what it leaves under that
    /// phrase (render what you label).
    ///
    /// Layout 2 adds three label rules, and repeats until nothing moves: an MSEG's entries are judged under the
    /// first [`WINDOW_S`] of the phrase (the model hears no more; decoding judges them under the job's whole
    /// performance); an LFO's `phase` and `one_shot` are kept whenever the LFO drives something heard; and a sine,
    /// triangle or square LFO at a start phase of 180° or more is folded: the phase loses 180° and every depth of
    /// that LFO is negated, which is the same sound.
    ///
    /// # Errors
    /// An op that fails on `patch` (it is not on the template).
    pub fn canonicalise(
        &self,
        patch: &mut Patch,
        phrase: PhraseView<'_>,
    ) -> Result<(), enth_patch::OpError> {
        self.settle(patch, phrase, window_ms(phrase))
    }

    /// [`canonicalise`](Self::canonicalise) with the MSEGs judged under the first `shape_ms` of the phrase.
    fn settle(
        &self,
        patch: &mut Patch,
        phrase: PhraseView<'_>,
        shape_ms: u32,
    ) -> Result<(), enth_patch::OpError> {
        // Layout 1 is one pass, as it was frozen. Layout 2's rules can uncover one another (a reset that unroutes a
        // modulator), so it repeats; four passes are more than any chain of its rules needs.
        let passes = if self.prefix < self.width { 4 } else { 1 };
        for _ in 0..passes {
            if !self.settle_once(patch, phrase, shape_ms)? {
                break;
            }
        }
        Ok(())
    }

    /// The mask of the MSEGs' entries: the phrase cut to `shape_ms`, when that is shorter.
    fn shape_mask(&self, patch: &Patch, phrase: PhraseView<'_>, shape_ms: u32) -> Option<Mask> {
        (!self.shapes.is_empty() && shape_ms < phrase.length_ms).then(|| {
            observable_view(
                patch,
                PhraseView {
                    notes: phrase.notes,
                    length_ms: shape_ms,
                },
            )
        })
    }

    /// Whether an entry read as `read` is heard.
    fn heard(read: &Read, addr: &ParamAddr, mask: &Mask, shape: Option<&Mask>) -> bool {
        match read {
            Read::Mask => mask.is_observable(addr),
            Read::Live(id) => mask.module(id).is_some_and(Visibility::is_observable),
            Read::Shape => shape.unwrap_or(mask).is_observable(addr),
        }
    }

    fn settle_once(
        &self,
        patch: &mut Patch,
        phrase: PhraseView<'_>,
        shape_ms: u32,
    ) -> Result<bool, enth_patch::OpError> {
        let mut changed = false;
        let mask = observable_view(patch, phrase);
        let unheard: Vec<RouteAddr> = patch
            .routes
            .iter()
            .map(|r| RouteAddr {
                src: r.src.clone(),
                dst: r.dst.clone(),
            })
            .filter(|r| !mask.route(r).is_some_and(Visibility::is_observable))
            .collect();
        for route in unheard {
            apply(&mut *patch, Op::RemoveRoute { route })?;
            changed = true;
        }
        let mask = observable_view(patch, phrase);
        let shape = self.shape_mask(patch, phrase, shape_ms);
        let entries = self
            .continuous
            .iter()
            .zip(&self.read_continuous)
            .chain(self.categorical.iter().zip(&self.read_categorical));
        for (e, read) in entries {
            if !Self::heard(read, &e.addr, &mask, shape.as_ref())
                && patch.value(&e.addr) != Some(e.template)
            {
                apply(
                    &mut *patch,
                    Op::SetParam {
                        addr: e.addr.clone(),
                        value: e.template,
                    },
                )?;
                changed = true;
            }
        }
        for f in &self.folds {
            let live = mask.module(&f.id).is_some_and(Visibility::is_observable);
            let symmetric = patch
                .value(&f.shape)
                .is_some_and(|s| HALF_TURN_SHAPES.contains(&s));
            let phase = patch.value(&f.phase).unwrap_or(0.0);
            if !(live && symmetric && patch.value(&f.polarity) == Some(f.bipolar) && phase >= 180.0)
            {
                continue;
            }
            apply(
                &mut *patch,
                Op::SetParam {
                    addr: f.phase.clone(),
                    value: (phase - 180.0).clamp(0.0, 180.0),
                },
            )?;
            let src = ModSource::Module(f.id.clone());
            let mine: Vec<(RouteAddr, f32)> = patch
                .routes
                .iter()
                .filter(|r| r.src == src)
                .map(|r| {
                    (
                        RouteAddr {
                            src: r.src.clone(),
                            dst: r.dst.clone(),
                        },
                        -r.depth,
                    )
                })
                .collect();
            for (route, depth) in mine {
                apply(&mut *patch, Op::SetDepth { route, depth })?;
            }
            changed = true;
        }
        for m in &self.mirrors {
            changed |= self.mirror(patch, m)?;
            changed |= Self::mode_fold(patch, m, phrase, shape_ms)?;
        }
        for b in &self.balances {
            changed |= Self::balance(patch, b)?;
        }
        Ok(changed)
    }

    /// The MSEG's inversion fold (the F3m judge's M3): when the first of its routes in cell order has a negative
    /// depth, the shape is unipolar, and every destination's base is a continuous entry (not the context entry) that
    /// stays in range when moved by that route's depth, the live levels become 100 − L, every depth of the MSEG is
    /// negated, and each destination's base moves by the old depth. The modulation law (`n = base + depth · u`, then
    /// clamped) is unchanged in every segment, so it is the same sound and now has one label.
    fn mirror(&self, patch: &mut Patch, m: &Mirror) -> Result<bool, enth_patch::OpError> {
        let src = ModSource::Module(m.id.clone());
        if patch.value(&m.polarity) != Some(m.unipolar) {
            return Ok(false);
        }
        let mut mine: Vec<(usize, &Route)> = Vec::new();
        for r in patch.routes.iter().filter(|r| r.src == src) {
            let Some(at) = self
                .routes
                .iter()
                .position(|c| c.src == r.src && c.dst == r.dst)
            else {
                return Ok(false); // off the grid: `encode` refuses it, and there is no twin to fold onto
            };
            mine.push((at, r));
        }
        mine.sort_by_key(|(at, _)| *at);
        if !mine.first().is_some_and(|(_, r)| r.depth < 0.0) {
            return Ok(false);
        }
        let mut moves = Vec::new();
        for (_, r) in &mine {
            if r.dst == self.fine.0 {
                return Ok(false);
            }
            let Some(e) = self.continuous.iter().find(|e| e.addr == r.dst) else {
                return Ok(false);
            };
            let Some(base) = patch.value(&r.dst) else {
                return Ok(false);
            };
            let n = e.spec.to_norm(base) + r.depth / 100.0;
            if !(0.0..=1.0).contains(&n) {
                return Ok(false);
            }
            let route = RouteAddr {
                src: src.clone(),
                dst: r.dst.clone(),
            };
            moves.push((r.dst.clone(), e.spec.from_norm(n), route, -r.depth));
        }
        let points = patch
            .value(&m.points)
            .map_or(2, |p| p as usize)
            .clamp(2, m.levels.len());
        for a in &m.levels[..points] {
            let level = patch.value(a).unwrap_or(0.0);
            apply(
                &mut *patch,
                Op::SetParam {
                    addr: a.clone(),
                    value: 100.0 - level,
                },
            )?;
        }
        for (dst, base, route, depth) in moves {
            apply(
                &mut *patch,
                Op::SetParam {
                    addr: dst,
                    value: base,
                },
            )?;
            apply(&mut *patch, Op::SetDepth { route, depth })?;
        }
        Ok(true)
    }

    /// The MSEG's mode folds (the F3m judge's S2 and the re-check's N1), with the shape unsynced from phase 0 and
    /// neither its length nor its mode routed:
    ///
    /// - A `sustain_loop` holds point 2 (both loop points are gauges there) while its gate is held, and otherwise
    ///   plays as a `one_shot`. With 2 points, point 2 is the end, where a `one_shot` stays too; and when no shape
    ///   reaches point 2 inside the window while its gate is held ([`holds`](Self::holds), by `voice.mode`), it never
    ///   holds. Either way it is the same sound, and the label says `one_shot`.
    /// - A `one_shot` and a `loop` differ only once the shape has run its whole length; when that restart falls at or
    ///   after the window (the first note's start plus the length), the label says `loop` (the template's).
    ///
    /// The mode keeps its loss, so a sustain loop that holds is still told from both.
    fn mode_fold(
        patch: &mut Patch,
        m: &Mirror,
        phrase: PhraseView<'_>,
        shape_ms: u32,
    ) -> Result<bool, enth_patch::OpError> {
        let (loop_mode, one_shot, sustain) = m.modes;
        if patch.value(&m.sync) != Some(0.0)
            || patch.value(&m.phase) != Some(0.0)
            || patch
                .routes
                .iter()
                .any(|r| r.dst == m.length || r.dst == m.mode)
        {
            return Ok(false);
        }
        let (Some(length), Some(first)) = (patch.value(&m.length), phrase.notes.first()) else {
            return Ok(false);
        };
        let mut changed = false;
        if patch.value(&m.mode) == Some(sustain) {
            let points = patch.value(&m.points).map_or(2, |p| p as usize);
            let time2 = f64::from(patch.value(&m.time2).unwrap_or(0.0));
            let routed = patch.routes.iter().any(|r| r.dst == m.time2);
            let never_held = !routed
                && !Self::holds(
                    phrase,
                    patch.value(&m.voice_mode),
                    time2 / 100.0 * f64::from(length),
                    f64::from(shape_ms),
                );
            if points <= 2 || never_held {
                apply(
                    &mut *patch,
                    Op::SetParam {
                        addr: m.mode.clone(),
                        value: one_shot,
                    },
                )?;
                changed = true;
            }
        }
        if patch.value(&m.mode) == Some(one_shot)
            && f64::from(first.start_ms) + f64::from(length) >= f64::from(shape_ms)
        {
            apply(
                &mut *patch,
                Op::SetParam {
                    addr: m.mode.clone(),
                    value: loop_mode,
                },
            )?;
            changed = true;
        }
        Ok(changed)
    }

    /// Whether a shape that reaches its hold point `reach_ms` after it starts holds there within the window: some
    /// shape start `t` (a voice's note-on in `poly`; in `mono` every note-on, which restarts the shape; in `legato`
    /// a note-on while no key is held) has `t + reach_ms` before the next start of that shape and before the window
    /// ends, with its gate held then (its own note in `poly`, any key otherwise).
    fn holds(
        phrase: PhraseView<'_>,
        voice_mode: Option<f32>,
        reach_ms: f64,
        window_ms: f64,
    ) -> bool {
        let notes = phrase.notes;
        let on = |n: &PhraseNote| f64::from(n.start_ms);
        let off = |n: &PhraseNote| f64::from(n.start_ms.saturating_add(n.hold_ms));
        if voice_mode == Some(VOICE_POLY) {
            return notes
                .iter()
                .any(|n| on(n) + reach_ms < off(n).min(window_ms));
        }
        let legato = voice_mode == Some(VOICE_LEGATO);
        let starts: Vec<f64> = notes
            .iter()
            .enumerate()
            .filter(|(i, n)| {
                !legato || !notes[..*i].iter().any(|m| on(m) <= on(n) && on(n) < off(m))
            })
            .map(|(_, n)| on(n))
            .collect();
        starts.iter().enumerate().any(|(j, t)| {
            let at = t + reach_ms;
            let next = starts.get(j + 1).copied().unwrap_or(f64::INFINITY);
            at < next.min(window_ms) && notes.iter().any(|n| on(n) <= at && at < off(n))
        })
    }

    /// The wavetable's AM balance (the F3m judge's M4): with an audio route into `am`, the larger of `am` and the
    /// largest |depth| into it becomes exactly 100; `am` and those depths are divided by it / 100, and `level` and
    /// every control depth into `level` are multiplied (in ring mode, `am` 0, the largest depth becomes 100). Not
    /// when `level` plus every |depth| into it passes 100: the level could clamp, and scaled it would not.
    fn balance(patch: &mut Patch, b: &Balance) -> Result<bool, enth_patch::OpError> {
        let inputs: Vec<(RouteAddr, f32)> = patch
            .routes
            .iter()
            .filter(|r| r.dst == b.am)
            .map(|r| {
                (
                    RouteAddr {
                        src: r.src.clone(),
                        dst: r.dst.clone(),
                    },
                    r.depth,
                )
            })
            .collect();
        if inputs.is_empty() {
            return Ok(false);
        }
        let am = patch.value(&b.am).unwrap_or(100.0);
        let top = inputs.iter().map(|(_, d)| d.abs()).fold(am, f32::max);
        let Some(level) = patch.value(&b.level) else {
            return Ok(false);
        };
        if top <= 0.0 || top == 100.0 || top > 100.0 {
            return Ok(false);
        }
        // A level that its routes could push past the top of its range is clamped there, and a scaled level would
        // not be: the balance would change the sound, so it holds only where no clamp can happen (the re-check).
        let reach: f32 = patch
            .routes
            .iter()
            .filter(|r| r.dst == b.level)
            .map(|r| r.depth.abs())
            .sum();
        if level + reach > 100.0 {
            return Ok(false);
        }
        let k = top / 100.0;
        let scaled = |x: f32| {
            if x.abs() == top {
                100.0f32.copysign(x)
            } else {
                x / k
            }
        };
        let levels: Vec<(RouteAddr, f32)> = patch
            .routes
            .iter()
            .filter(|r| r.dst == b.level)
            .map(|r| {
                (
                    RouteAddr {
                        src: r.src.clone(),
                        dst: r.dst.clone(),
                    },
                    r.depth * k,
                )
            })
            .collect();
        apply(
            &mut *patch,
            Op::SetParam {
                addr: b.am.clone(),
                value: scaled(am),
            },
        )?;
        for (route, depth) in inputs {
            apply(
                &mut *patch,
                Op::SetDepth {
                    route,
                    depth: scaled(depth),
                },
            )?;
        }
        apply(
            &mut *patch,
            Op::SetParam {
                addr: b.level.clone(),
                value: level * k,
            },
        )?;
        for (route, depth) in levels {
            apply(&mut *patch, Op::SetDepth { route, depth })?;
        }
        Ok(true)
    }

    /// The training label of `patch` heard as `hearing` says ([`Hearing::sample`]): canonicalised under the sample's
    /// phrase (as [`canonicalise`](Self::canonicalise)), the semis re-keyed to the told key, then read into a row,
    /// with the loss mask (see [`Labels`]).
    ///
    /// # Errors
    /// [`LayoutError::OffLayout`] when the patch is not on the layout: other modules than the template's, a module
    /// the template has on switched off, or, among what the phrase reveals, a parameter outside the layout away
    /// from the template's value (`osc1.fine` may be anywhere within ±50 cents: decoding sets it from the pitch
    /// offset) or a route off the grid; in layout 2 also a heard choice away from its listed values (a start phase
    /// off the quarter turns, more than eight points), a PM route whose depth is not 100, and one of the table's
    /// gauges away from the template's value where the mask calls it a gauge. [`LayoutError::Rekey`] when a re-keyed
    /// semi leaves ±48 semitones or a heard keytrack is not 0. What the phrase cannot reveal (a gauge such as
    /// `master.level`, which generator v1's headroom rule lowers; a nuisance; a dead or switched-off parameter; an
    /// unheard route) is not checked: canonicalising drops it.
    pub fn encode(&self, patch: &Patch, hearing: &Hearing) -> Result<Labels, LayoutError> {
        self.check_modules(patch)?;
        let phrase = hearing.phrase();
        let shape_ms = window_ms(phrase);
        let mut p = patch.clone();
        self.settle(&mut p, phrase, shape_ms)
            .map_err(|e| LayoutError::OffLayout {
                what: e.to_string(),
            })?;
        let mask = observable_view(&p, phrase);
        let shape = self.shape_mask(&p, phrase, shape_ms);
        self.check_heard(&p, &mask, shape.as_ref())?;
        let shift = hearing.shift();
        if shift != 0 {
            let rekey = |what: String| LayoutError::Rekey { what };
            if mask.is_observable(&self.keytrack) && p.value(&self.keytrack) != Some(0.0) {
                return Err(rekey(format!(
                    "{} is heard and follows the played key, not the semis",
                    self.keytrack
                )));
            }
            for e in self.rekeyed.iter().filter(|e| mask.is_observable(&e.addr)) {
                let value = p.value(&e.addr).unwrap_or(e.template) + shift as f32;
                if !(e.spec.min()..=e.spec.max()).contains(&value) {
                    return Err(rekey(format!(
                        "{} would be {value} semitones, outside -48..48",
                        e.addr
                    )));
                }
                apply(
                    &mut p,
                    Op::SetParam {
                        addr: e.addr.clone(),
                        value,
                    },
                )
                .map_err(|e| rekey(e.to_string()))?;
            }
        }
        let mut values = vec![0.0f32; self.width];
        let mut loss = vec![0u8; self.width];
        for (e, read) in self.continuous.iter().zip(&self.read_continuous) {
            let v = p.value(&e.addr).unwrap_or(e.template);
            values[e.offset] = e.spec.to_norm(v);
            loss[e.offset] = u8::from(Self::heard(read, &e.addr, &mask, shape.as_ref()));
        }
        if !hearing.release_in_window() {
            for e in &self.releases {
                loss[e.offset] = 0;
            }
        }
        for (e, read) in self.categorical.iter().zip(&self.read_categorical) {
            let v = p.value(&e.addr).unwrap_or(e.template);
            // `check_heard` refused a heard value off the list; an unheard one is the template's, which is on it.
            let item = e.item_of(v).unwrap_or(0);
            values[e.offset + item] = 1.0;
            let heard = u8::from(Self::heard(read, &e.addr, &mask, shape.as_ref()));
            loss[e.offset..e.offset + e.len()].fill(heard);
        }
        for e in &self.enables {
            let on = p.find(&e.id).is_some_and(|(_, m)| m.enabled);
            values[e.offset] = if on { 1.0 } else { 0.0 };
            loss[e.offset] = 1;
        }
        let on =
            |id: Option<&ModuleId>| id.is_none_or(|id| p.find(id).is_some_and(|(_, m)| m.enabled));
        let cells = self
            .routes
            .iter()
            .enumerate()
            .map(|(i, c)| (c, None, i < self.old[3], false))
            .chain(
                self.audio
                    .iter()
                    .map(|a| (&a.cell, a.fixed_depth, false, true)),
            );
        for (c, fixed, old, audio) in cells {
            let route = p.routes.iter().find(|r| r.src == c.src && r.dst == c.dst);
            if let Some(r) = route {
                values[c.presence] = 1.0;
                values[c.depth] = f32::midpoint(r.depth / 100.0, 1.0);
                loss[c.presence] = 1;
                loss[c.depth] = u8::from(fixed.is_none());
            } else {
                values[c.depth] = 0.5;
                // Layout 1's cells always carry a loss. An appended cell does only where a route could be: both
                // its modules on, and a control cell's destination not waiting for an audio input (`wt1.pm_index`
                // with no PM route).
                let source = match &c.src {
                    ModSource::Module(id) => Some(id),
                    _ => None,
                };
                let open = old
                    || (on(source)
                        && on(c.dst.module_id())
                        && (audio
                            || mask.param(&c.dst) != Some(Visibility::Dead(Dead::NoAudioIn))));
                loss[c.presence] = u8::from(open);
            }
        }
        // A point the window ends before leaving is heard only as a slope: two (time, level) pairs on one line are
        // one sound, and so is any number of points after it.
        for s in &self.shapes {
            let m = shape.as_ref().unwrap_or(&mask);
            let live = mask.module(&s.id).is_some_and(Visibility::is_observable);
            let slope = s.slopes.iter().find(|(curve, _, level)| {
                m.param(curve) == Some(Visibility::Dead(Dead::BeyondPhrase))
                    && level.is_some_and(|i| loss[i] == 1)
            });
            if let (true, Some((_, time, level))) = (live, slope) {
                for i in [*time, *level].into_iter().flatten() {
                    loss[i] = 0;
                }
                if let Some(e) = s.points.map(|i| &self.categorical[i]) {
                    loss[e.offset..e.offset + e.len()].fill(0);
                }
            }
        }
        for g in &self.bins {
            let v = p.value(&g.twin.addr).unwrap_or(g.twin.template);
            values[g.offset..g.offset + g.len()].copy_from_slice(&g.label(v));
            let heard = loss[g.twin.offset];
            loss[g.offset..g.offset + g.len()].fill(heard);
        }
        Ok(Labels { values, mask: loss })
    }

    /// `patch` holds the template's modules: ids, kinds, sections, and on wherever the template is on (bar the
    /// structure heads).
    fn check_modules(&self, patch: &Patch) -> Result<(), LayoutError> {
        let off = |what: String| LayoutError::OffLayout { what };
        let mine: Vec<_> = patch.modules().map(|(p, m)| (p, &m.id, m.kind)).collect();
        let theirs: Vec<_> = self
            .template
            .modules()
            .map(|(p, m)| (p, &m.id, m.kind))
            .collect();
        if mine != theirs {
            return Err(off("its modules are not the template's".to_owned()));
        }
        for (_, m) in self.template.modules() {
            let switchable = self.enables.iter().any(|e| e.id == m.id);
            let on = patch.find(&m.id).is_some_and(|(_, p)| p.enabled);
            if m.enabled && !on && !switchable {
                return Err(off(format!("{} is switched off", m.id.as_str())));
            }
        }
        Ok(())
    }

    /// Among what `mask` says the phrase reveals, every parameter outside the layout is at the template's value, and
    /// every route is on the grid (a canonical patch keeps only routes the phrase reveals). Layout 2: a heard choice
    /// is one of its listed values, a fixed depth is the fixed one, and a gauge of the table is at its value.
    fn check_heard(
        &self,
        patch: &Patch,
        mask: &Mask,
        shape: Option<&Mask>,
    ) -> Result<(), LayoutError> {
        let off = |what: String| LayoutError::OffLayout { what };
        let layout_params: Vec<&ParamAddr> = self
            .continuous
            .iter()
            .chain(&self.categorical)
            .map(|e| &e.addr)
            .collect();
        let (fine, _, _) = &self.fine;
        for addr in template_order(&self.template) {
            if layout_params.contains(&&addr) || !mask.is_observable(&addr) {
                continue;
            }
            let value = patch.value(&addr);
            if &addr == fine {
                if value.is_none_or(|v| v.abs() > FINE_LIMIT_CENTS) {
                    return Err(off(format!(
                        "{addr} is beyond {FINE_LIMIT_CENTS} cents (decoding sets it from the pitch offset)"
                    )));
                }
            } else if value != self.template.value(&addr) {
                return Err(off(format!("{addr} is not the template's value")));
            }
        }
        let cell = |r: &Route| {
            self.routes
                .iter()
                .map(|c| (c, None))
                .chain(self.audio.iter().map(|a| (&a.cell, a.fixed_depth)))
                .find(|(c, _)| c.src == r.src && c.dst == r.dst)
        };
        for r in &patch.routes {
            match cell(r) {
                None => {
                    return Err(off(format!(
                        "the route {}->{} is off the grid",
                        r.src, r.dst
                    )));
                }
                Some((_, Some(fixed))) if r.depth != fixed => {
                    return Err(off(format!(
                        "the audio route {}=>{} has a depth of {}, not {fixed} (its amount is the index)",
                        r.src, r.dst, r.depth
                    )));
                }
                Some(_) => {}
            }
        }
        for (e, read) in self.categorical.iter().zip(&self.read_categorical) {
            let v = patch.value(&e.addr).unwrap_or(e.template);
            if Self::heard(read, &e.addr, mask, shape) && e.item_of(v).is_none() {
                return Err(off(format!(
                    "{} is {v}, not one of {}",
                    e.addr,
                    floats(&e.choices)
                )));
            }
        }
        for (addr, value) in &self.gauges {
            if mask.param(addr) == Some(Visibility::Gauge) && patch.value(addr) != Some(*value) {
                return Err(off(format!(
                    "{addr} is a gauge of the label rules and is not {value}"
                )));
            }
        }
        Ok(())
    }
}

/// The part of `phrase` the model hears, in ms: its length, at most [`WINDOW_S`]. (The onset sits a few ms into
/// the window; that is inside the margin the mask gives an MSEG's reach.)
fn window_ms(phrase: PhraseView<'_>) -> u32 {
    phrase.length_ms.min(ms(WINDOW_S))
}

#[cfg(test)]
mod tests {
    use super::*;
    use enth_challenge::phrases::{self, HELD, OCTAVE_PAIR, PhraseFacts};
    use enth_challenge::spec::{Category, RandomSpec};

    /// The held phrase heard as itself (no re-key, no pitch offset).
    fn held() -> Hearing {
        Hearing::of_phrase(phrases::phrase(HELD).unwrap())
    }

    fn cue(key: u8) -> Cue {
        Cue {
            key,
            f0_hz: None,
            on_s: 0.0,
            hold_s: 1.5,
            bandwidth_hz: None,
        }
    }

    fn note(key: u8, hold_ms: u32) -> PhraseNote {
        PhraseNote {
            key,
            velocity: 100,
            start_ms: 0,
            hold_ms,
        }
    }

    /// A job playing what `notes` (one note) and `length_ms` describe, told `cue`.
    fn job_like(cue: &Cue, notes: &[PhraseNote], length_ms: u32) -> Hearing {
        let n = notes[0];
        let perf = TargetPerf {
            key: n.key,
            velocity: f32::from(n.velocity) / 127.0,
            on_s: cue.on_s,
            hold_s: f64::from(n.hold_ms) / 1000.0,
            duration_s: cue.on_s + f64::from(length_ms) / 1000.0,
            f0_hz: None,
        };
        Hearing::job(cue, &perf).unwrap()
    }

    fn set(p: &mut Patch, addr: &str, value: f32) {
        apply(
            p,
            Op::SetParam {
                addr: addr.parse().unwrap(),
                value,
            },
        )
        .unwrap();
    }

    fn entry<'a>(l: &'a OutputLayout, addr: &str) -> &'a ParamEntry {
        l.continuous()
            .iter()
            .chain(l.categorical())
            .find(|e| e.addr.to_string() == addr)
            .unwrap()
    }

    fn v1_target(seed: u64) -> Patch {
        let spec = RandomSpec {
            generator: 1,
            seed,
            difficulty: 100,
            amounts: [None; Category::COUNT],
            musical: [100, 50, 0][seed as usize % 3],
            template: 0,
        };
        random::target(&spec).unwrap().patch
    }

    /// The pinned SHA-256 of layout 1's canonical text (`layout-v1.txt`), as docs/r3.md quotes it.
    const LAYOUT_V1_SHA256: &str =
        "2463ccea7ea768f368a80a7634369b93b00891f148560ad84989a15c8e3224a8";

    fn hex(b: &[u8]) -> String {
        use core::fmt::Write as _;
        b.iter().fold(String::new(), |mut s, x| {
            let _ = write!(s, "{x:02x}");
            s
        })
    }

    #[test]
    fn the_v1_layout_is_pinned() {
        let l = OutputLayout::v1();
        let want = include_str!("layout-v1.txt");
        assert!(
            l.canonical_text() == want,
            "layout 1 changed: a catalogue field it reads moved, so every model of layout 1 is refused. Freeze the \
             old values or ship layout 2. Now:\n<<<\n{}>>>",
            l.canonical_text()
        );
        assert_eq!(hex(&l.sha256()), LAYOUT_V1_SHA256);
        assert_eq!(l.width(), 102);
        assert_eq!(
            (
                l.continuous().len(),
                l.categorical().len(),
                l.enables().len(),
                l.routes().len()
            ),
            (33, 7, 4, 16)
        );
    }

    #[test]
    fn the_layout_is_built_only_for_its_generator_and_template() {
        assert_eq!(
            OutputLayout::build(3, 1, 0).unwrap_err().code(),
            "unknown_layout"
        );
        assert_eq!(
            OutputLayout::build(2, 1, 0).unwrap_err().code(),
            "layout_pairing"
        );
        assert_eq!(
            OutputLayout::build(2, 2, 0).unwrap_err().code(),
            "layout_pairing"
        );
        assert!(OutputLayout::build(2, 2, 1).is_ok());
        assert_eq!(
            OutputLayout::build(0, 1, 0).unwrap_err().code(),
            "unknown_layout"
        );
        assert_eq!(
            OutputLayout::build(1, 2, 0).unwrap_err().code(),
            "layout_pairing"
        );
        assert_eq!(
            OutputLayout::build(1, 1, 1).unwrap_err().code(),
            "layout_pairing"
        );
    }

    #[test]
    fn a_renamed_address_is_missing_not_guessed() {
        let start = random::start(0).unwrap();
        let mut params = PARAMS_V1.to_vec();
        params[0] = "voice.moode";
        let e = OutputLayout::from_lists(
            1,
            1,
            0,
            start,
            &params,
            &ENABLES_V1,
            &ROUTE_SOURCES_V1,
            &ROUTE_DESTINATIONS_V1,
        )
        .unwrap_err();
        assert_eq!(e.code(), "layout_missing");
    }

    #[test]
    fn the_rows_segments_tile_the_width() {
        let l = OutputLayout::v1();
        let mut seen = vec![0u32; l.width()];
        for e in l.continuous().iter().chain(l.categorical()) {
            for s in &mut seen[e.offset..e.offset + e.len()] {
                *s += 1;
            }
        }
        for e in l.enables() {
            seen[e.offset] += 1;
        }
        for c in l.routes() {
            seen[c.presence] += 1;
            seen[c.depth] += 1;
        }
        assert!(seen.iter().all(|n| *n == 1), "{seen:?}");
    }

    /// Structure, categoricals and routes are the same; continuous values within the `f32` rounding of the
    /// normalised domain (plain -> normalised -> plain is not an exact round trip).
    fn assert_same_on_layout(l: &OutputLayout, decoded: &Patch, canon: &Patch, what: &str) {
        assert_eq!(decoded.routes.len(), canon.routes.len(), "{what}");
        for (a, b) in decoded.routes.iter().zip(&canon.routes) {
            assert_eq!((&a.src, &a.dst), (&b.src, &b.dst), "{what}");
            assert!(
                (a.depth - b.depth).abs() < 1e-3,
                "{what}: {} vs {}",
                a.depth,
                b.depth
            );
        }
        for e in l.enables() {
            assert_eq!(
                decoded.find(&e.id).unwrap().1.enabled,
                canon.find(&e.id).unwrap().1.enabled,
                "{what}"
            );
        }
        for e in l.categorical() {
            assert_eq!(
                decoded.value(&e.addr),
                canon.value(&e.addr),
                "{what}: {}",
                e.addr
            );
        }
        for e in l.continuous() {
            let (x, y) = (
                decoded.value(&e.addr).unwrap(),
                canon.value(&e.addr).unwrap(),
            );
            let (nx, ny) = (e.spec.to_norm(x), e.spec.to_norm(y));
            assert!((nx - ny).abs() <= 2e-7, "{what}: {}: {x} vs {y}", e.addr);
        }
    }

    #[test]
    fn the_template_row_decodes_to_the_template() {
        let l = OutputLayout::v1();
        let labels = l.encode(l.template(), &held()).unwrap();
        let p = l.decode(&labels.values, &held()).unwrap();
        assert_same_on_layout(&l, &p, l.template(), "the template");
        assert_eq!(p.routes, []);
        assert_eq!(p.modules().count(), l.template().modules().count());
    }

    #[test]
    fn generator_targets_round_trip_through_their_labels() {
        let l = OutputLayout::v1();
        let h = held();
        let mut routed = 0;
        let mut switched = 0;
        for seed in 0..60u64 {
            let target = v1_target(9_100_000 + seed);
            let labels = l.encode(&target, &h).unwrap();
            let decoded = l.decode(&labels.values, &h).unwrap();
            let mut canon = target.clone();
            l.canonicalise(&mut canon, h.phrase()).unwrap();
            routed += usize::from(!canon.routes.is_empty());
            switched += l
                .enables()
                .iter()
                .filter(|e| canon.find(&e.id).unwrap().1.enabled)
                .count();
            assert_same_on_layout(&l, &decoded, &canon, &format!("seed {seed}"));
            assert!(labels.mask.contains(&0) && labels.mask.contains(&1));
        }
        assert!(
            routed > 10 && switched > 20,
            "{routed} routed, {switched} switched on"
        );
    }

    #[test]
    fn decoding_reads_logits_and_clamps() {
        let l = OutputLayout::v1();
        let h = held();
        let mut row = l.encode(l.template(), &h).unwrap().values;
        // osc 2 on, filter 1 high-pass by its logit, cutoff past the top clamps to the range's top.
        let osc2 = l
            .enables()
            .iter()
            .find(|e| e.id.as_str() == "osc2")
            .unwrap();
        row[osc2.offset] = 3.5;
        let mode = l
            .categorical()
            .iter()
            .find(|e| e.addr.to_string() == "filter1.mode")
            .unwrap();
        row[mode.offset..mode.offset + 4].copy_from_slice(&[0.1, -2.0, 7.0, 7.0]);
        let cutoff = l
            .continuous()
            .iter()
            .find(|e| e.addr.to_string() == "filter1.cutoff")
            .unwrap();
        row[cutoff.offset] = 1.7;
        let p = l.decode(&row, &h).unwrap();
        assert!(p.find(&ModuleId::new("osc2").unwrap()).unwrap().1.enabled);
        assert_eq!(
            p.value(&mode.addr),
            Some(2.0),
            "a tie goes to the lower index"
        );
        assert_eq!(p.value(&cutoff.addr), Some(20_000.0));
        row[cutoff.offset] = f32::NAN;
        assert_eq!(
            l.decode(&row, &h).unwrap_err(),
            DecodeError::NonFinite {
                index: cutoff.offset
            }
        );
        assert_eq!(
            l.decode(&row[1..], &h).unwrap_err().code(),
            "hypothesis_width"
        );
    }

    #[test]
    fn a_patch_off_the_layout_is_refused() {
        let l = OutputLayout::v1();
        let mut p = l.template().clone();
        set(&mut p, "osc1.fine", 60.0);
        assert_eq!(l.encode(&p, &held()).unwrap_err().code(), "off_layout");
        // Within +-50 cents osc1.fine is layout 1's context entry: accepted, and never a label.
        set(&mut p, "osc1.fine", -50.0);
        assert_eq!(
            l.encode(&p, &held()).unwrap(),
            l.encode(l.template(), &held()).unwrap()
        );
        let mut p = l.template().clone();
        apply(
            &mut p,
            Op::InsertRoute {
                index: 0,
                route: Route {
                    src: "lfo1".parse().unwrap(),
                    dst: "filter1.resonance".parse().unwrap(),
                    depth: 20.0,
                },
            },
        )
        .unwrap();
        assert_eq!(l.encode(&p, &held()).unwrap_err().code(), "off_layout");
    }

    /// M1: the same sound, told the same key, gets one label. The template with `osc1.semi` +12 played at C3 and
    /// with 0 played at C4, both read as C4 by the intake (the judge's probe pair: one model input, two labels before
    /// the fix).
    #[test]
    fn labels_are_relative_to_the_told_key() {
        let l = OutputLayout::v1();
        let told = cue(60);
        let mut up = l.template().clone();
        set(&mut up, "osc1.semi", 12.0);
        let a = l
            .encode(
                &up,
                &Hearing::sample(&told, &[note(48, 1500)], 3000).unwrap(),
            )
            .unwrap();
        let b = l
            .encode(
                l.template(),
                &Hearing::sample(&told, &[note(60, 1500)], 3000).unwrap(),
            )
            .unwrap();
        assert_eq!(a, b);
        let semi = entry(&l, "osc1.semi");
        assert_eq!(semi.spec.from_norm(a.values[semi.offset]), 0.0);
        // osc 2 moves with osc 1, when it is heard.
        let mut two = up.clone();
        apply(
            &mut two,
            Op::SetEnabled {
                id: ModuleId::new("osc2").unwrap(),
                enabled: true,
            },
        )
        .unwrap();
        set(&mut two, "osc2.semi", 7.0);
        let c = l
            .encode(
                &two,
                &Hearing::sample(&told, &[note(48, 1500)], 3000).unwrap(),
            )
            .unwrap();
        let semi2 = entry(&l, "osc2.semi");
        assert!((semi2.spec.from_norm(c.values[semi2.offset]) + 5.0).abs() < 1e-4);
        assert_eq!(c.mask[semi2.offset], 1);
    }

    #[test]
    fn a_rekey_past_the_range_or_onto_a_heard_keytrack_is_refused() {
        let l = OutputLayout::v1();
        let mut p = l.template().clone();
        set(&mut p, "osc1.semi", 40.0);
        let h = Hearing::sample(&cue(36), &[note(48, 1500)], 3000).unwrap();
        assert_eq!(h.shift(), 12);
        assert_eq!(l.encode(&p, &h).unwrap_err().code(), "rekey");
        // Under the octave pair a keytrack is heard: re-keying would move the cutoff's tracking, so it is refused;
        // told the played key, nothing moves.
        let pair = phrases::phrase(OCTAVE_PAIR).unwrap();
        let mut k = l.template().clone();
        set(&mut k, "filter1.keytrack", 50.0);
        let off = Hearing::sample(&cue(50), pair.notes, pair.length_ms).unwrap();
        assert_eq!(l.encode(&k, &off).unwrap_err().code(), "rekey");
        let on = Hearing::sample(&cue(48), pair.notes, pair.length_ms).unwrap();
        assert!(l.encode(&k, &on).is_ok());
        // Under one note the keytrack is dead (reset to 0 by canonicalising), so a re-key is fine.
        let one = Hearing::sample(&cue(50), &[note(48, 1500)], 3000).unwrap();
        assert!(l.encode(&k, &one).is_ok());
    }

    /// M2: no loss on the envelopes' releases when the first note-off falls at or after the model's 2 s window.
    #[test]
    fn releases_the_window_cannot_see_carry_no_loss() {
        let l = OutputLayout::v1();
        let mut p = l.template().clone();
        set(&mut p, "env1.release", 900.0);
        let rel = entry(&l, "env1.release");
        let c = Cue {
            on_s: 0.006,
            ..cue(48)
        };
        let early = Hearing::sample(&c, &[note(48, 1990)], 4000).unwrap();
        assert!(early.release_in_window());
        assert_eq!(l.encode(&p, &early).unwrap().mask[rel.offset], 1);
        let late = Hearing::sample(&c, &[note(48, 1995)], 4000).unwrap();
        assert!(!late.release_in_window(), "{}", late.first_note_off_s());
        let labels = l.encode(&p, &late).unwrap();
        assert_eq!(labels.mask[rel.offset], 0);
        assert_eq!(labels.mask[entry(&l, "env1.attack").offset], 1);
        // The comp's release is not an envelope's: it keeps its loss whenever it is heard.
        assert!(
            l.releases
                .iter()
                .all(|e| e.addr.to_string().starts_with("env"))
        );
        assert_eq!(l.releases.len(), 2);
    }

    /// M3: a label is what decoding gives back when the job plays the sample's phrase: under the held phrase, a pad
    /// held 2.8 s (a 2 s attack is kept, not reset as under the held phrase) and a 0.3 s note (a 2 s release heard
    /// over its tail is kept).
    #[test]
    fn labels_round_trip_under_the_jobs_performance() {
        let l = OutputLayout::v1();
        let mut pad = l.template().clone();
        set(&mut pad, "env1.attack", 2000.0);
        let mut short = l.template().clone();
        set(&mut short, "env1.release", 2000.0);
        let c = cue(48);
        let cases: [(&str, Patch, Vec<PhraseNote>, u32); 3] = [
            ("held", v1_target(9_150_001), vec![note(48, 1500)], 3000),
            ("pad", pad, vec![note(48, 2800)], 4000),
            ("short", short, vec![note(48, 300)], 3000),
        ];
        for (name, patch, notes, length) in &cases {
            let sample = Hearing::sample(&c, notes, *length).unwrap();
            let job = job_like(&c, notes, *length);
            assert_eq!(job.phrase(), sample.phrase(), "{name}");
            let labels = l.encode(patch, &sample).unwrap();
            let decoded = l.decode(&labels.values, &job).unwrap();
            let mut canon = patch.clone();
            l.canonicalise(&mut canon, sample.phrase()).unwrap();
            assert_same_on_layout(&l, &decoded, &canon, name);
        }
        let attack = entry(&l, "env1.attack");
        let back = l
            .decode(
                &l.encode(
                    &cases[1].1,
                    &Hearing::sample(&c, &cases[1].2, 4000).unwrap(),
                )
                .unwrap()
                .values,
                &job_like(&c, &cases[1].2, 4000),
            )
            .unwrap();
        assert!((back.value(&attack.addr).unwrap() - 2000.0).abs() < 0.5);
        // The same row decoded under the held phrase loses the attack (the judge's measurement: 2,000 ms -> 5 ms).
        let row = l
            .encode(
                &cases[1].1,
                &Hearing::sample(&c, &cases[1].2, 4000).unwrap(),
            )
            .unwrap()
            .values;
        assert_eq!(
            l.decode(&row, &held()).unwrap().value(&attack.addr),
            Some(5.0)
        );
        // Generator targets round-trip under holds from 80 ms to 3.9 s.
        for seed in 0..20u64 {
            let t = v1_target(9_160_000 + seed);
            let h = Hearing::sample(&c, &[note(48, 80 + 200 * seed as u32)], 4000).unwrap();
            let labels = l.encode(&t, &h).unwrap();
            let decoded = l
                .decode(&labels.values, &job_like(&c, &h.notes, 4000))
                .unwrap();
            let mut canon = t.clone();
            l.canonicalise(&mut canon, h.phrase()).unwrap();
            assert_same_on_layout(&l, &decoded, &canon, &format!("seed {seed}"));
        }
    }

    /// Decoding re-keys onto the job's key (a `--perf` override) and sets `osc1.fine` from the pitch offset (S7).
    #[test]
    fn decoding_rekeys_to_the_jobs_key_and_tunes_osc1() {
        let l = OutputLayout::v1();
        let semi = entry(&l, "osc1.semi");
        let fine: ParamAddr = "osc1.fine".parse().unwrap();
        let mut row = l.encode(l.template(), &held()).unwrap().values;
        row[semi.offset] = semi.spec.to_norm(5.0);
        // Told C3 (+20 cents sharp), the job plays C3: semi 5, fine +20.
        let told = Cue {
            f0_hz: Some(130.812_78 * libm::pow(2.0, 0.2 / 12.0)),
            ..cue(48)
        };
        let perf = |key: u8| TargetPerf {
            key,
            velocity: 100.0 / 127.0,
            on_s: 0.005,
            hold_s: 1.0,
            duration_s: 3.0,
            f0_hz: told.f0_hz,
        };
        let p = l
            .decode(&row, &Hearing::job(&told, &perf(48)).unwrap())
            .unwrap();
        let five = p.value(&semi.addr).unwrap();
        assert!((five - 5.0).abs() < 1e-4, "{five}");
        assert!(
            (p.value(&fine).unwrap() - 20.0).abs() < 0.01,
            "{:?}",
            p.value(&fine)
        );
        // The job overridden to C4: the patch must still sound at the told key + 5, so the semi drops by 12.
        let p = l
            .decode(&row, &Hearing::job(&told, &perf(60)).unwrap())
            .unwrap();
        assert_eq!(p.value(&semi.addr), Some(five - 12.0));
        // Past the range: the hypothesis is dropped, never clamped to the wrong pitch.
        row[semi.offset] = semi.spec.to_norm(-40.0);
        assert_eq!(
            l.decode(&row, &Hearing::job(&told, &perf(60)).unwrap())
                .unwrap_err()
                .code(),
            "hypothesis_rekey"
        );
        // Unpitched: osc1.fine stays the template's; an offset past 50 cents is clamped.
        let flat = Cue {
            f0_hz: None,
            ..told
        };
        let p = l
            .decode(
                &l.encode(l.template(), &held()).unwrap().values,
                &Hearing::job(&flat, &perf(48)).unwrap(),
            )
            .unwrap();
        assert_eq!(p.value(&fine), Some(0.0));
        let wide = Cue {
            f0_hz: Some(130.812_78 * libm::pow(2.0, 0.7 / 12.0)),
            ..told
        };
        let p = l
            .decode(
                &l.encode(l.template(), &held()).unwrap().values,
                &Hearing::job(&wide, &perf(48)).unwrap(),
            )
            .unwrap();
        assert_eq!(p.value(&fine), Some(50.0));
    }

    #[test]
    fn hearings_refuse_what_no_job_or_sample_makes() {
        assert_eq!(
            Hearing::sample(&cue(48), &[], 3000).unwrap_err().code(),
            "hearing_phrase"
        );
        assert_eq!(
            Hearing::sample(&cue(200), &[note(48, 100)], 3000)
                .unwrap_err()
                .code(),
            "hearing_key"
        );
        let bad = Cue {
            on_s: f64::NAN,
            ..cue(48)
        };
        assert_eq!(
            Hearing::sample(&bad, &[note(48, 100)], 3000)
                .unwrap_err()
                .code(),
            "hearing_times"
        );
        let perf = TargetPerf {
            key: 48,
            velocity: 0.8,
            on_s: 3.0,
            hold_s: 1.0,
            duration_s: 3.0,
            f0_hz: None,
        };
        assert_eq!(
            Hearing::job(&cue(48), &perf).unwrap_err().code(),
            "hearing_times"
        );
        // A note held past the end is held throughout: valid, with no tail.
        let held_through = TargetPerf {
            on_s: 0.005,
            hold_s: 9.0,
            ..perf
        };
        let h = Hearing::job(&cue(48), &held_through).unwrap();
        assert_eq!(h.phrase().tail_ms(), 0);
        assert!(!h.release_in_window());
    }

    // ------------------------------------------------------------------------------------------------------------
    // Layout 2 (lane LAY, S2b, freeze F2b)
    // ------------------------------------------------------------------------------------------------------------

    use enth_dsp::util::rng::{Rng, derive};

    /// The pinned SHA-256 of layout 2's canonical text (`layout-v2.txt`), as docs/r3.md quotes it.
    const LAYOUT_V2_SHA256: &str =
        "fd05885e608e4736d84472c5381ac9b3d93c4061f96ec524611e25fa469e1e35";

    #[test]
    fn the_v2_layout_is_pinned() {
        let l = OutputLayout::v2();
        let want = include_str!("layout-v2.txt");
        assert!(
            l.canonical_text() == want,
            "layout 2 changed: a catalogue field, a template value or a label rule it reads moved. After F3m that is \
             layout 3, never an edit of the pin. Now:\n<<<TEXT\n{}TEXT>>>",
            l.canonical_text()
        );
        assert_eq!(hex(&l.sha256()), LAYOUT_V2_SHA256);
        assert_eq!((l.id(), l.generator(), l.template_id()), (2, 2, 1));
        assert_eq!((l.width(), l.prefix()), (346, 102));
        assert_eq!(
            (
                l.continuous().len(),
                l.categorical().len(),
                l.enables().len(),
                l.routes().len(),
                l.audio().len(),
                l.bins().len()
            ),
            (33 + 59, 7 + 11, 4 + 6, 16 + 28, 4, 4)
        );
        // 180 appended entries (lane PRI's count) and 64 reserved.
        let logits: usize = l.categorical()[7..].iter().map(ParamEntry::len).sum();
        assert_eq!(59 + logits + 6 + 28 + 28 + 4 + 4, 180);
        assert_eq!(logits, 51);
        assert_eq!(l.bins().iter().map(BinGroup::len).sum::<usize>(), 64);
        let json = include_str!("layout-v2.json");
        assert!(
            l.manifest_json() == json,
            "layout 2's manifest block changed. Now:\n<<<JSON\n{}JSON>>>",
            l.manifest_json()
        );
    }

    /// The budget (docs/r3.md, "Budgets"): v0-b has 3,795,074 parameters and a column costs 1,032, so layout 2 with
    /// its reserved groups stays under 2^22.
    #[test]
    fn layout_2_fits_the_parameter_budget() {
        let l = OutputLayout::v2();
        let model = 3_795_074 + 1_032 * (l.width() as u64 - 102);
        assert_eq!(model, 4_046_882);
        assert!(model < crate::propose::pack::MAX_PARAMETERS);
        assert_eq!((crate::propose::pack::MAX_PARAMETERS - model) / 1_032, 142);
    }

    fn entry_lines(text: &str) -> Vec<&str> {
        text.lines()
            .filter(|l| l.as_bytes().first().is_some_and(u8::is_ascii_digit))
            .collect()
    }

    /// F2b: the first 102 entries of `layout-v2.txt` are `layout-v1.txt`'s, line for line.
    #[test]
    fn layout_2_starts_with_layout_1s_entries() {
        let (one, two) = (include_str!("layout-v1.txt"), include_str!("layout-v2.txt"));
        let (a, b) = (entry_lines(one), entry_lines(two));
        assert_eq!(a.len(), 60, "33 values, 7 groups, 4 switches and 16 cells");
        assert_eq!(a[..], b[..a.len()]);
        // Section headers and all: layout 1's lines 4 to 67 are one block of layout 2's text.
        let block: Vec<&str> = one.lines().skip(3).take(64).collect();
        assert!(block[0].starts_with("continuous 33") && block[63].starts_with("85 101 "));
        assert!(two.contains(&(block.join("\n") + "\n")));
        // And as data: the same entries at the same offsets, and nothing appended below 102.
        let (l1, l2) = (OutputLayout::v1(), OutputLayout::v2());
        assert_eq!(l1.width(), LAYOUT_V1_WIDTH);
        assert_eq!(l2.continuous()[..33], *l1.continuous());
        assert_eq!(l2.categorical()[..7], *l1.categorical());
        assert_eq!(l2.enables()[..4], *l1.enables());
        assert_eq!(l2.routes()[..16], *l1.routes());
        assert!(l2.continuous()[33..].iter().all(|e| e.offset >= 102));
        assert!(l2.categorical()[7..].iter().all(|e| e.offset >= 102));
        assert_eq!(l2.swaps()[0].pairs[..16], l1.swaps()[0].pairs[..]);
        // Layout 1 is as it was: its hash, and its one swap as docs/r3.md lists it.
        assert_eq!(hex(&l1.sha256()), LAYOUT_V1_SHA256);
        let mut want = vec![(31, 32)];
        want.extend((0..7).map(|i| (52 + i, 59 + i)));
        want.extend((0..4).flat_map(|i| [(74 + i, 78 + i), (90 + i, 94 + i)]));
        want.sort_unstable();
        assert_eq!(l1.swaps()[0].pairs, want);
    }

    #[test]
    fn layout_2s_segments_tile_the_width() {
        let l = OutputLayout::v2();
        let mut seen = vec![0u32; l.width()];
        for e in l.continuous().iter().chain(l.categorical()) {
            for s in &mut seen[e.offset..e.offset + e.len()] {
                *s += 1;
            }
        }
        for e in l.enables() {
            seen[e.offset] += 1;
        }
        for c in l.routes().iter().chain(l.audio().iter().map(|a| &a.cell)) {
            seen[c.presence] += 1;
            seen[c.depth] += 1;
        }
        for g in l.bins() {
            for s in &mut seen[g.offset..g.offset + g.len()] {
                *s += 1;
            }
        }
        assert!(seen.iter().all(|n| *n == 1), "{seen:?}");
        let segments = l.segments();
        let want = [
            ("continuous", 0, 33),
            ("categorical", 33, 66),
            ("structure", 66, 70),
            ("presence", 70, 86),
            ("depth", 86, 102),
            ("continuous", 102, 161),
            ("categorical", 161, 212),
            ("structure", 212, 218),
            ("presence", 218, 246),
            ("depth", 246, 274),
            ("presence", 274, 278),
            ("depth", 278, 282),
            ("classes", 282, 298),
            ("classes", 298, 314),
            ("classes", 314, 330),
            ("classes", 330, 346),
        ];
        assert_eq!(segments, want);
        let names = l.entry_names();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), l.width(), "every entry has its own name");
        assert_eq!(names[..102], OutputLayout::v1().entry_names()[..]);
        for (name, at) in [
            ("wt1.semi", 104),
            ("lfo1.phase=90", 191),
            ("wt1.unison=8", 179),
            ("mseg1.points=2", 205),
            ("dist1.enabled", 215),
            ("audio osc2=>wt1.pm present", 276),
            ("osc1.semi classes=-24", 282),
            ("osc2.semi classes=other", 313),
            ("wt1.semi classes=0", 320),
            ("comb1.semi classes=other", 345),
        ] {
            assert_eq!(names[at], name);
        }
    }

    /// A4: the two LFOs are the one interchangeable pair, with these indices; each same-kind pair left out has its
    /// reason.
    #[test]
    fn the_interchangeable_slots_are_listed() {
        let l = OutputLayout::v2();
        assert_eq!(l.swaps().len(), 1);
        let s = &l.swaps()[0];
        assert_eq!(s.name, "lfo1<->lfo2");
        let mut want: Vec<(usize, usize)> = vec![(31, 32)];
        want.extend((0..7).map(|i| (52 + i, 59 + i)));
        want.extend((0..4).flat_map(|i| [(74 + i, 78 + i), (90 + i, 94 + i)]));
        // Appended: phase (4) and one_shot (2) groups, six cells each with presence and depth.
        want.extend((0..6).map(|i| (190 + i, 196 + i)));
        want.extend((0..6).flat_map(|i| [(224 + i, 230 + i), (252 + i, 258 + i)]));
        want.sort_unstable();
        assert_eq!(s.pairs, want);
        assert_eq!(s.pairs.len(), 16 + 18);
        let names = l.entry_names();
        for (a, b) in &s.pairs {
            assert_eq!(names[*a].replace("lfo1", "lfo2"), names[*b]);
        }
        // The two modules are the same in the template, value for value.
        let t = l.template();
        let (m1, m2) = (
            t.find(&ModuleId::new("lfo1").unwrap()).unwrap().1,
            t.find(&ModuleId::new("lfo2").unwrap()).unwrap().1,
        );
        assert_eq!(
            (m1.kind, &m1.values, m1.enabled),
            (m2.kind, &m2.values, m2.enabled)
        );
        assert!(
            NOT_SWAPPED_V2
                .iter()
                .all(|(pair, why)| !pair.is_empty() && why.len() > 40)
        );
        // A swap of anything else is refused when the lists are built: the oscillators are not alike.
        assert_eq!(
            l.swap_of("osc1", "osc2").unwrap_err().code(),
            "layout_missing"
        );
        assert_eq!(
            l.swap_of("env1", "env2").unwrap_err().code(),
            "layout_missing"
        );
    }

    fn enable(p: &mut Patch, id: &str) {
        apply(
            p,
            Op::SetEnabled {
                id: ModuleId::new(id).unwrap(),
                enabled: true,
            },
        )
        .unwrap();
    }

    fn route(p: &mut Patch, src: &str, dst: &str, depth: f32) {
        apply(
            p,
            Op::InsertRoute {
                index: p.routes.len(),
                route: Route {
                    src: src.parse().unwrap(),
                    dst: dst.parse().unwrap(),
                    depth,
                },
            },
        )
        .unwrap();
    }

    /// `p` with `lfo1` and `lfo2` exchanged: their values and their routes.
    fn lfos_swapped(p: &Patch) -> Patch {
        let mut q = p.clone();
        let (a, b) = (
            ModuleId::new("lfo1").unwrap(),
            ModuleId::new("lfo2").unwrap(),
        );
        let (va, vb) = (
            p.find(&a).unwrap().1.values.clone(),
            p.find(&b).unwrap().1.values.clone(),
        );
        for m in &mut q.modulators {
            if m.id == a {
                m.values.clone_from(&vb);
            } else if m.id == b {
                m.values.clone_from(&va);
            }
        }
        for r in &mut q.routes {
            if r.src == ModSource::Module(a.clone()) {
                r.src = ModSource::Module(b.clone());
            } else if r.src == ModSource::Module(b.clone()) {
                r.src = ModSource::Module(a.clone());
            }
        }
        q
    }

    /// One `ds2`-style draw: a generator-v1 target carried onto template 1 (rule old-draws), each switch at the
    /// uniform source's 50 %, every appended parameter uniform over its row's range, an MSEG shape from the table's
    /// families, the appended cells and the audio cells at a fifth each, under a one-note phrase with the sampler's
    /// holds and windows. Start phases use all four quarter turns for every shape, so the fold is exercised.
    struct Drawn {
        patch: Patch,
        notes: Vec<PhraseNote>,
        length_ms: u32,
        cue: Cue,
    }

    fn ds2_style(l: &OutputLayout, seed: u64) -> Drawn {
        let mut r = Rng::new(derive(0xD52_57E1, seed));
        let mut p = l.carry(&v1_target(9_300_000 + seed)).unwrap();
        for k in v2::KINDS.iter().filter(|k| k.switch) {
            if r.unit_f32() < 0.5 {
                enable(&mut p, k.id);
            }
        }
        for row in v2::PARAMS.iter().filter(|row| !row.old) {
            let addr: ParamAddr = row.addr.parse().unwrap();
            if addr.module_id().is_some_and(|m| m.as_str() == "mseg1")
                && row.addr != "mseg1.mode"
                && row.addr != "mseg1.length"
            {
                continue;
            }
            let spec = p.spec(&addr).unwrap();
            let value = match row.range {
                v2::Range::Span(lo, hi) => {
                    let n = r.range_f32(spec.to_norm(lo), spec.to_norm(hi));
                    spec.from_norm(n).clamp(lo, hi)
                }
                v2::Range::Whole(lo, hi) => f32::from(lo) + r.below((hi - lo + 1) as u64) as f32,
                v2::Range::Values(values) => values[r.below(values.len() as u64) as usize],
            };
            set(&mut p, row.addr, value);
        }
        // The MSEG's shape, as rule mseg-shape draws it.
        let us: Vec<f32> = (0..31).map(|_| r.unit_f32()).collect();
        let family = v2::FAMILIES[r.below(6) as usize].0;
        let points = v2::mseg_shape(family, &|i| us[i]);
        set(&mut p, "mseg1.points", points.len() as f32);
        for (i, pt) in points.iter().enumerate() {
            let n = i + 1;
            if n > 1 {
                set(&mut p, &format!("mseg1.time{n}"), pt.time);
            }
            set(&mut p, &format!("mseg1.level{n}"), pt.level);
            if n < 8 {
                set(&mut p, &format!("mseg1.curve{n}"), pt.curve);
            }
        }
        let depth = |r: &mut Rng| {
            let d = 5.0 * (1 + r.below(20)) as f32;
            if r.unit_f32() < 0.5 { -d } else { d }
        };
        for c in &v2::CELLS {
            if r.unit_f32() < 0.2 {
                let d = depth(&mut r);
                route(&mut p, c.src, c.dst, d);
            }
        }
        for c in &v2::AUDIO_CELLS {
            if r.unit_f32() < 0.2 {
                let d = c.depth.map_or(PM_DEPTH, |(lo, hi)| {
                    lo + 5.0 * r.below(((hi - lo) / 5.0) as u64 + 1) as f32
                });
                route(&mut p, c.src, c.dst, d);
                if c.src == "osc2" && r.unit_f32() < 0.8 {
                    enable(&mut p, "osc2");
                }
            }
        }
        enth_patch::validate::validate(&p).unwrap();
        let key = 24 + r.below(61) as u8;
        let hold = (80.0 * libm::powf(50.0, r.unit_f32())) as u32;
        let length_ms = 3000 + 250 * r.below(5) as u32;
        let told = match r.below(10) {
            0 => key + 12,
            1 => key.saturating_sub(12),
            _ => key,
        };
        Drawn {
            patch: p,
            notes: vec![PhraseNote {
                key,
                velocity: 30 + r.below(98) as u8,
                start_ms: 0,
                hold_ms: hold.min(length_ms - 1),
            }],
            length_ms,
            cue: Cue {
                on_s: 0.006,
                ..cue(told)
            },
        }
    }

    /// As [`assert_same_on_layout`], for layout 2: routes compared as a set (decoding inserts them in row order),
    /// the audio routes among them.
    fn assert_same_on_layout_2(l: &OutputLayout, decoded: &Patch, canon: &Patch, what: &str) {
        let sorted = |p: &Patch| {
            let mut v: Vec<(String, f32)> = p
                .routes
                .iter()
                .map(|r| (format!("{}->{}", r.src, r.dst), r.depth))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        let (a, b) = (sorted(decoded), sorted(canon));
        assert_eq!(a.len(), b.len(), "{what}: {a:?} vs {b:?}");
        for ((ra, da), (rb, db)) in a.iter().zip(&b) {
            assert_eq!(ra, rb, "{what}");
            assert!((da - db).abs() < 1e-3, "{what}: {ra}: {da} vs {db}");
        }
        for e in l.enables() {
            assert_eq!(
                decoded.find(&e.id).unwrap().1.enabled,
                canon.find(&e.id).unwrap().1.enabled,
                "{what}: {}",
                e.id
            );
        }
        for e in l.categorical() {
            assert_eq!(
                decoded.value(&e.addr),
                canon.value(&e.addr),
                "{what}: {}",
                e.addr
            );
        }
        for e in l.continuous() {
            let (x, y) = (
                decoded.value(&e.addr).unwrap(),
                canon.value(&e.addr).unwrap(),
            );
            let (nx, ny) = (e.spec.to_norm(x), e.spec.to_norm(y));
            assert!((nx - ny).abs() <= 2e-7, "{what}: {}: {x} vs {y}", e.addr);
        }
    }

    /// The acceptance row: `decode(encode(p))` gives `p` back under the sample's phrase for 1,000 `ds2`-style
    /// patches, with both readings of the reserved groups, and each class group agrees with its scalar.
    #[test]
    fn a_thousand_ds2_style_patches_round_trip() {
        let l = OutputLayout::v2();
        let (mut done, mut rekeys, mut seed) = (0, 0, 0u64);
        let mut on = vec![0u32; l.enables().len()];
        let (mut routed, mut audio, mut folded, mut slopes, mut masked) = (0, 0, 0, 0, 0u64);
        let mut classed = [0u32; 2];
        while done < 1000 {
            seed += 1;
            assert!(seed < 1400, "too many draws refused: {rekeys} re-keys");
            let d = ds2_style(&l, seed);
            let sample = Hearing::sample(&d.cue, &d.notes, d.length_ms).unwrap();
            let job = job_like(&d.cue, &d.notes, d.length_ms);
            assert_eq!(job.phrase(), sample.phrase());
            let labels = match l.encode(&d.patch, &sample) {
                Ok(labels) => labels,
                Err(e) => {
                    assert_eq!(e.code(), "rekey", "seed {seed}: {e}");
                    rekeys += 1;
                    continue;
                }
            };
            let what = format!("seed {seed}");
            let mut canon = d.patch.clone();
            l.canonicalise(&mut canon, sample.phrase()).unwrap();
            // Canonicalising is idempotent, and the label of the canonical patch is the label.
            let mut again = canon.clone();
            l.canonicalise(&mut again, sample.phrase()).unwrap();
            assert_eq!(again, canon, "{what}");
            assert_eq!(l.encode(&canon, &sample).unwrap(), labels, "{what}");
            // A model's row holds logits where the label holds a one-hot: the log of a group's label is the row whose
            // arg-max is the label's class.
            let mut row = labels.values.clone();
            for g in l.bins() {
                for v in &mut row[g.offset..g.offset + g.len()] {
                    *v = libm::logf(v.max(1e-30));
                }
            }
            for reading in [Reading::Scalar, Reading::Classes] {
                let decoded = l.decode_as(&row, &job, reading).unwrap();
                assert_same_on_layout_2(&l, &decoded, &canon, &format!("{what} {reading:?}"));
            }
            // Each class group says what its (re-keyed) scalar says, under the scalar's mask.
            for g in l.bins() {
                let v = g.twin.spec.from_norm(labels.values[g.twin.offset]);
                let group = &labels.values[g.offset..g.offset + g.len()];
                assert!((group.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{what}");
                assert!(
                    labels.mask[g.offset..g.offset + g.len()]
                        .iter()
                        .all(|m| *m == labels.mask[g.twin.offset]),
                    "{what}"
                );
                let class = group.iter().position(|x| *x == 1.0).unwrap();
                let exact = g.values.iter().position(|c| (c - v).abs() < 1e-3);
                assert_eq!(class, exact.unwrap_or(15), "{what}: {} {v}", g.twin.addr);
                classed[usize::from(exact.is_some())] += u32::from(labels.mask[g.offset] == 1);
            }
            assert!(labels.mask.contains(&0) && labels.mask.contains(&1));
            for (n, e) in on.iter_mut().zip(l.enables()) {
                *n += u32::from(canon.find(&e.id).unwrap().1.enabled);
            }
            routed += canon.routes.len();
            audio += canon
                .routes
                .iter()
                .filter(|r| {
                    l.audio()
                        .iter()
                        .any(|a| a.cell.src == r.src && a.cell.dst == r.dst)
                })
                .count();
            folded += usize::from(l.folds.iter().any(|f| {
                d.patch.value(&f.phase).is_some_and(|v| v >= 180.0)
                    && canon.value(&f.phase).is_some_and(|v| v < 180.0)
                    && canon
                        .routes
                        .iter()
                        .any(|r| r.src == ModSource::Module(f.id.clone()))
                    && canon
                        .value(&f.shape)
                        .is_some_and(|v| HALF_TURN_SHAPES.contains(&v))
            }));
            let points = entry(&l, "mseg1.points");
            let live = canon.routes.iter().any(|r| r.src.to_string() == "mseg1");
            slopes += usize::from(live && labels.mask[points.offset] == 0);
            masked += labels.mask[102..]
                .iter()
                .map(|m| u64::from(*m))
                .sum::<u64>();
            done += 1;
        }
        // The draws reach every part of the appended space.
        assert!(on.iter().all(|n| *n > 300), "{on:?}");
        assert!(
            routed > 2000 && audio > 100,
            "{routed} routes, {audio} audio"
        );
        assert!(slopes > 20, "{slopes} shapes the window cuts");
        assert!(masked > 20_000, "{masked}");
        assert!(folded > 50, "{folded} half turns folded");
        assert!(
            classed[1] > 1000 && classed[0] > 100,
            "trained groups on a class / on other: {classed:?}"
        );
    }

    /// The acceptance row: a non-finite row is dropped, wherever the value sits (a reserved group included).
    #[test]
    fn a_non_finite_layout_2_row_is_dropped() {
        let l = OutputLayout::v2();
        let h = held();
        let row = l.encode(l.template(), &h).unwrap().values;
        assert!(l.decode(&row, &h).is_ok());
        for at in [0, 101, 102, 160, 200, 217, 245, 273, 281, 282, 345] {
            for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                let mut r = row.clone();
                r[at] = bad;
                assert_eq!(
                    l.decode(&r, &h).unwrap_err(),
                    DecodeError::NonFinite { index: at }
                );
                assert_eq!(
                    l.decode_as(&r, &h, Reading::Classes).unwrap_err().code(),
                    "hypothesis_non_finite"
                );
            }
        }
        assert_eq!(
            l.decode(&row[..102], &h).unwrap_err().code(),
            "hypothesis_width"
        );
        // A subnormal reads as 0.
        let mut r = row.clone();
        r[212] = f32::MIN_POSITIVE / 2.0;
        assert!(
            !l.decode(&r, &h)
                .unwrap()
                .find(&ModuleId::new("wt1").unwrap())
                .unwrap()
                .1
                .enabled
        );
    }

    /// The template's own row: every new module off, no route, and the row decodes to template 1.
    #[test]
    fn the_layout_2_template_row_decodes_to_template_1() {
        let l = OutputLayout::v2();
        let labels = l.encode(l.template(), &held()).unwrap();
        let p = l.decode(&labels.values, &held()).unwrap();
        assert_same_on_layout_2(&l, &p, l.template(), "template 1");
        assert_eq!(p.routes, []);
        assert_eq!(
            (&p.voice, &p.master),
            (&l.template().voice, &l.template().master)
        );
        // Every presence on with a full depth is still a valid patch (the audio routes included).
        let mut row = labels.values.clone();
        for e in l.enables() {
            row[e.offset] = 1.0;
        }
        for c in l.routes().iter().chain(l.audio().iter().map(|a| &a.cell)) {
            row[c.presence] = 1.0;
            row[c.depth] = 0.9;
        }
        let full = l.decode(&row, &held()).unwrap();
        enth_patch::validate::validate(&full).unwrap();
        let pm = full
            .routes
            .iter()
            .filter(|r| r.dst.to_string() == "wt1.pm")
            .collect::<Vec<_>>();
        assert_eq!(pm.len(), 2);
        assert!(
            pm.iter().all(|r| (r.depth - PM_DEPTH).abs() < 1e-6),
            "a PM depth is written, never read"
        );
        assert!(
            full.routes
                .iter()
                .filter(|r| r.dst.to_string() == "wt1.am")
                .all(|r| (r.depth - 80.0).abs() < 1e-3)
        );
    }

    /// A4 as a property: exchanging the two LFOs of a patch permutes its label by the listed pairs and nothing
    /// else, values and mask alike.
    #[test]
    fn swapping_the_lfos_permutes_the_label_by_the_listed_pairs() {
        let l = OutputLayout::v2();
        let mut perm: Vec<usize> = (0..l.width()).collect();
        for (a, b) in &l.swaps()[0].pairs {
            perm.swap(*a, *b);
        }
        let mut moved = 0;
        for seed in 1..=150u64 {
            let d = ds2_style(&l, seed);
            let h = Hearing::sample(&d.cue, &d.notes, d.length_ms).unwrap();
            let Ok(a) = l.encode(&d.patch, &h) else {
                continue;
            };
            let b = l.encode(&lfos_swapped(&d.patch), &h).unwrap();
            let values: Vec<f32> = perm.iter().map(|i| a.values[*i]).collect();
            let mask: Vec<u8> = perm.iter().map(|i| a.mask[*i]).collect();
            assert_eq!(b.values, values, "seed {seed}");
            assert_eq!(b.mask, mask, "seed {seed}");
            moved += usize::from(b != a);
        }
        assert!(moved > 60, "{moved}");
    }

    /// A6 after the F3m judge's M2: four interval-class groups, one per semi, each with its scalar twin; the class
    /// against the scalar; and the pad's mask 0 on the two whose twin is a layout-1 entry.
    #[test]
    fn the_reserved_groups_are_listed_and_agree_with_their_scalars() {
        let l = OutputLayout::v2();
        let got: Vec<(String, usize, usize, usize)> = l
            .bins()
            .iter()
            .map(|g| (g.twin.addr.to_string(), g.twin.offset, g.offset, g.len()))
            .collect();
        let want = [
            ("osc1.semi", 1, 282, 16),
            ("osc2.semi", 4, 298, 16),
            ("wt1.semi", 104, 314, 16),
            ("comb1.semi", 112, 330, 16),
        ];
        assert_eq!(got.len(), want.len());
        for (g, w) in got.iter().zip(want) {
            assert_eq!((g.0.as_str(), g.1, g.2, g.3), w);
        }
        assert!(
            l.bins()
                .iter()
                .all(|g| g.kind == BinKind::Classes && g.values == SEMI_CLASS_OFFSETS)
        );
        // Every spike of the semi priors is a class of its own: the two appended semis' and an operator's interval
        // above `wt1.semi` (whose own spikes are classes; the sum is a class unless clamped).
        let classes = &l.bins()[2];
        for row in v2::PARAMS
            .iter()
            .filter(|r| ["wt1.semi", "comb1.semi"].contains(&r.addr))
        {
            let v2::Prior::Pick(items) = row.prior else {
                panic!("{} is not a pick", row.addr)
            };
            for (v, _) in items {
                assert!(classes.values.contains(v), "{}: {v}", row.addr);
            }
        }
        // The pad knows no class of a layout-1 semi: no loss there, so those two train on the ds2 half only.
        let pad = l.pad().unwrap();
        assert_eq!(pad.unlabelled, [(282, 298), (298, 314)]);
        assert!(pad.mask[282 - 102..314 - 102].iter().all(|m| *m == 0));
        // Classes: exact values only, and "other" reads as no value.
        assert_eq!(classes.label(12.0)[11], 1.0);
        assert_eq!(classes.label(12.4)[15], 1.0);
        assert_eq!(classes.label(-24.0)[0], 1.0);
        let mut logits = vec![0.0; 16];
        logits[13] = 2.0;
        assert_eq!(classes.read(&logits), Some(24.0));
        logits[15] = 3.0;
        assert_eq!(classes.read(&logits), None);
        // Decoding by reading: the scalar says 11.6, the class says 12; "other" reads the scalar.
        let h = held();
        let mut p = l.template().clone();
        enable(&mut p, "wt1");
        set(&mut p, "wt1.semi", 11.6);
        set(&mut p, "osc1.semi", -6.6);
        let labels = l.encode(&p, &h).unwrap();
        assert_eq!(labels.values[282 + 15], 1.0, "osc1.semi -6.6 is other");
        assert_eq!(labels.values[314 + 15], 1.0, "wt1.semi 11.6 is other");
        assert!(labels.mask[282..298].iter().all(|m| *m == 1));
        let mut row = labels.values.clone();
        let (semi, osc): (ParamAddr, ParamAddr) =
            ("wt1.semi".parse().unwrap(), "osc1.semi".parse().unwrap());
        row[314..330].fill(0.0);
        row[314 + 11] = 4.0;
        row[282..298].fill(0.0);
        row[282 + 3] = 4.0;
        let value = |row: &[f32], reading, a: &ParamAddr| {
            l.decode_as(row, &h, reading).unwrap().value(a).unwrap()
        };
        assert!((value(&row, Reading::Scalar, &semi) - 11.6).abs() < 1e-4);
        assert_eq!(value(&row, Reading::Classes, &semi), 12.0);
        assert!((value(&row, Reading::Scalar, &osc) + 6.6).abs() < 1e-4);
        assert!((value(&row, Reading::Classes, &osc) + 7.0).abs() < 1e-4);
        row[314 + 15] = 9.0;
        assert!(
            (value(&row, Reading::Classes, &semi) - 11.6).abs() < 1e-4,
            "other reads the scalar"
        );
    }

    /// The open check on `lfo.phase`: a four-way choice, kept while the LFO is live (the mask calls it a nuisance),
    /// and folded by half a turn for the three symmetric shapes.
    #[test]
    fn an_lfos_phase_is_a_choice_and_a_half_turn_folds() {
        let l = OutputLayout::v2();
        let h = held();
        let phase = entry(&l, "lfo1.phase");
        let shot = entry(&l, "lfo1.one_shot");
        assert_eq!(phase.choices, [0.0, 90.0, 180.0, 270.0]);
        let cell = |l: &OutputLayout, src: &str, dst: &str| {
            l.routes()
                .iter()
                .find(|c| c.src.to_string() == src && c.dst.to_string() == dst)
                .unwrap()
                .clone()
        };
        let cutoff = cell(&l, "lfo1", "filter1.cutoff");
        let position = cell(&l, "lfo1", "wt1.position");
        let depth_of =
            |labels: &Labels, c: &RouteCell| (2.0 * labels.values[c.depth] - 1.0) * 100.0;
        // Unrouted: the phase is reset and carries no loss.
        let mut p = l.template().clone();
        set(&mut p, "lfo1.phase", 90.0);
        set(&mut p, "lfo1.one_shot", 1.0);
        let labels = l.encode(&p, &h).unwrap();
        assert_eq!(labels.values[phase.offset], 1.0);
        assert_eq!(labels.mask[phase.offset..phase.offset + 4], [0; 4]);
        assert_eq!(labels.mask[shot.offset..shot.offset + 2], [0; 2]);
        // Routed: kept and trained. A sine at 90 degrees is its own label.
        enable(&mut p, "wt1");
        route(&mut p, "lfo1", "filter1.cutoff", 30.0);
        route(&mut p, "lfo1", "wt1.position", -20.0);
        let labels = l.encode(&p, &h).unwrap();
        assert_eq!(labels.values[phase.offset + 1], 1.0);
        assert_eq!(labels.mask[phase.offset..phase.offset + 4], [1; 4]);
        assert_eq!(labels.values[shot.offset + 1], 1.0);
        assert_eq!(labels.mask[shot.offset..shot.offset + 2], [1; 2]);
        assert!((depth_of(&labels, &cutoff) - 30.0).abs() < 1e-3);
        // At 270 degrees it is the 90-degree sine with every depth negated: one sound, one label.
        set(&mut p, "lfo1.phase", 270.0);
        let folded = l.encode(&p, &h).unwrap();
        assert_eq!(folded.values[phase.offset + 1], 1.0);
        assert!((depth_of(&folded, &cutoff) + 30.0).abs() < 1e-3);
        assert!((depth_of(&folded, &position) - 20.0).abs() < 1e-3);
        let mut twin = p.clone();
        set(&mut twin, "lfo1.phase", 90.0);
        for r in &mut twin.routes {
            r.depth = -r.depth;
        }
        assert_eq!(l.encode(&twin, &h).unwrap(), folded);
        // The other LFO's depths do not move, and a saw keeps all four phases.
        set(&mut p, "lfo1.shape", 2.0);
        let saw = l.encode(&p, &h).unwrap();
        assert_eq!(saw.values[phase.offset + 3], 1.0);
        assert!((depth_of(&saw, &cutoff) - 30.0).abs() < 1e-3);
        // Off the quarter turns it has no label.
        set(&mut p, "lfo1.phase", 45.0);
        assert_eq!(l.encode(&p, &h).unwrap_err().code(), "off_layout");
        // Decoding folds too, so a hypothesis at 180 degrees is the canonical patch.
        let mut row = labels.values.clone();
        row[phase.offset..phase.offset + 4].copy_from_slice(&[0.0, 0.0, 5.0, 0.0]);
        let d = l.decode(&row, &h).unwrap();
        assert_eq!(d.value(&phase.addr), Some(0.0));
        let c = d
            .routes
            .iter()
            .find(|r| r.dst.to_string() == "filter1.cutoff")
            .unwrap();
        assert!((c.depth + 30.0).abs() < 1e-3);
    }

    /// The open check on a route cell that ends on a module that is off: no loss. And the audio cells: a PM depth is a
    /// gauge at 100, an AM depth is labelled.
    #[test]
    fn a_cell_that_cannot_hold_a_route_has_no_loss() {
        let l = OutputLayout::v2();
        let h = held();
        let presence = |src: &str, dst: &str| {
            l.routes()
                .iter()
                .chain(l.audio().iter().map(|a| &a.cell))
                .find(|c| c.src.to_string() == src && c.dst.to_string() == dst)
                .unwrap()
                .clone()
        };
        let base = l.encode(l.template(), &h).unwrap();
        // Everything off: only the MSEG's cells onto layout 1's destinations carry a loss (as the LFOs' do there).
        let open: Vec<usize> = (218..246)
            .chain(274..278)
            .filter(|i| base.mask[*i] == 1)
            .collect();
        assert_eq!(
            open,
            [236, 237, 238, 242],
            "mseg1 -> osc1.fine, level, pw and filter1.cutoff"
        );
        assert!(
            base.mask[70..86].iter().all(|m| *m == 1),
            "layout 1's cells always do"
        );
        assert!(
            base.mask[246..274]
                .iter()
                .chain(&base.mask[278..282])
                .all(|m| *m == 0)
        );
        // wt1 on: its cells open, but not the ones onto pm_index (no PM route) nor the audio cells from osc2 (off).
        let mut p = l.template().clone();
        enable(&mut p, "wt1");
        let a = l.encode(&p, &h).unwrap();
        assert_eq!(a.mask[presence("env2", "wt1.position").presence], 1);
        assert_eq!(a.mask[presence("lfo1", "wt1.level").presence], 1);
        assert_eq!(a.mask[presence("env2", "wt1.pm_index").presence], 0);
        assert_eq!(a.mask[presence("env2", "dist1.drive").presence], 0);
        assert_eq!(a.mask[presence("osc1", "wt1.pm").presence], 1);
        assert_eq!(a.mask[presence("osc2", "wt1.pm").presence], 0);
        // A PM route from osc2: osc2 must be on to send anything; then pm_index's cells open.
        route(&mut p, "osc2", "wt1.pm", 100.0);
        let dropped = l.encode(&p, &h).unwrap();
        assert_eq!(dropped.values[presence("osc2", "wt1.pm").presence], 0.0);
        enable(&mut p, "osc2");
        set(&mut p, "osc2.level", 0.0);
        let fm = l.encode(&p, &h).unwrap();
        let pm = presence("osc2", "wt1.pm");
        assert_eq!((fm.values[pm.presence], fm.mask[pm.presence]), (1.0, 1));
        assert_eq!(
            (fm.values[pm.depth], fm.mask[pm.depth]),
            (1.0, 0),
            "the depth is a gauge"
        );
        assert_eq!(fm.mask[presence("env2", "wt1.pm_index").presence], 1);
        assert_eq!(fm.mask[entry(&l, "wt1.pm_index").offset], 1);
        // The silent operator is heard: its wave and semi keep their loss, and its level is labelled 0.
        assert_eq!(fm.mask[entry(&l, "osc2.wave").offset], 1);
        assert_eq!(fm.mask[entry(&l, "osc2.semi").offset], 1);
        assert_eq!(fm.values[entry(&l, "osc2.level").offset], 0.0);
        // Another PM depth trades against pm_index, and so does wt1.pm: both are refused, not labelled wrongly.
        let mut half = p.clone();
        half.routes.last_mut().unwrap().depth = 50.0;
        assert_eq!(l.encode(&half, &h).unwrap_err().code(), "off_layout");
        let mut trim = p.clone();
        set(&mut trim, "wt1.pm", 50.0);
        assert_eq!(l.encode(&trim, &h).unwrap_err().code(), "off_layout");
        // An AM route's depth is labelled.
        route(&mut p, "osc1", "wt1.am", 60.0);
        let am = l.encode(&p, &h).unwrap();
        let c = presence("osc1", "wt1.am");
        assert_eq!((am.values[c.presence], am.mask[c.depth]), (1.0, 1));
        assert!((am.values[c.depth] - 0.8).abs() < 1e-6);
        assert_eq!(am.mask[entry(&l, "wt1.am").offset], 1);
        assert_eq!(
            a.mask[entry(&l, "wt1.am").offset],
            0,
            "without an AM route it is a second level"
        );
    }

    /// The gauges of the label rules are refused away from the template where they are heard as gauges: after an
    /// OTT a compressor hears `ott1.output`, and `ott1.mid_gain` moves the two labelled band gains.
    #[test]
    fn a_gauge_of_the_table_away_from_the_template_is_off_the_layout() {
        let l = OutputLayout::v2();
        let h = held();
        let mut p = l.template().clone();
        enable(&mut p, "ott1");
        assert!(l.encode(&p, &h).is_ok());
        for (addr, value) in [
            ("ott1.output", 6.0),
            ("ott1.mid_gain", -3.0),
            ("ott1.input", 3.0),
        ] {
            let mut q = p.clone();
            set(&mut q, addr, value);
            assert_eq!(l.encode(&q, &h).unwrap_err().code(), "off_layout", "{addr}");
        }
        // In a module that is off it is nothing, and layout 1's gauge (the master level) stays free.
        let mut q = l.template().clone();
        set(&mut q, "ott1.output", 6.0);
        set(&mut q, "master.level", -6.0);
        assert_eq!(
            l.encode(&q, &h).unwrap(),
            l.encode(l.template(), &h).unwrap()
        );
        assert_eq!(l.gauges.len(), v2::GAUGES.len());
    }

    /// The told key: `wt1.semi` and `comb1.semi` move with the oscillators' semis, and the reserved groups with them.
    #[test]
    fn layout_2_rekeys_the_wt_and_the_comb() {
        let l = OutputLayout::v2();
        let mut p = l.template().clone();
        enable(&mut p, "wt1");
        enable(&mut p, "comb1");
        set(&mut p, "wt1.semi", 12.0);
        set(&mut p, "comb1.semi", 7.0);
        let told = cue(60);
        let h = Hearing::sample(&told, &[note(48, 1500)], 3000).unwrap();
        let labels = l.encode(&p, &h).unwrap();
        let read = |addr: &str| {
            let e = entry(&l, addr);
            e.spec.from_norm(labels.values[e.offset])
        };
        assert!((read("osc1.semi") + 12.0).abs() < 1e-4);
        assert!(read("wt1.semi").abs() < 1e-4);
        assert!((read("comb1.semi") + 5.0).abs() < 1e-4);
        assert_eq!(labels.values[314 + 6], 1.0, "wt1.semi's class is 0");
        assert_eq!(labels.values[330 + 4], 1.0, "comb1.semi's class is -5");
        assert_eq!(labels.values[282 + 2], 1.0, "osc1.semi's class is -12");
        let back = l
            .decode(&labels.values, &job_like(&told, &[note(48, 1500)], 3000))
            .unwrap();
        assert!((back.value(&"wt1.semi".parse().unwrap()).unwrap() - 12.0).abs() < 1e-4);
        assert!((back.value(&"comb1.semi".parse().unwrap()).unwrap() - 7.0).abs() < 1e-4);
        // Off, they are not re-keyed (and the template's value is the label).
        let off = l.encode(l.template(), &h).unwrap();
        assert_eq!(off.values[entry(&l, "wt1.semi").offset], 0.5);
    }

    /// Lane MSK's two notes: the MSEG's points are judged under what the model hears (2 s of a longer phrase), and
    /// the point the window ends before leaving is heard only as a slope.
    #[test]
    fn an_mseg_is_labelled_under_the_models_window() {
        let l = OutputLayout::v2();
        let mut p = l.template().clone();
        route(&mut p, "mseg1", "filter1.cutoff", 40.0);
        set(&mut p, "mseg1.mode", 1.0);
        set(&mut p, "mseg1.length", 3600.0);
        set(&mut p, "mseg1.points", 5.0);
        for (n, time, level) in [
            (2, 25.0, 100.0),
            (3, 50.0, 20.0),
            (4, 75.0, 80.0),
            (5, 100.0, 0.0),
        ] {
            set(&mut p, &format!("mseg1.time{n}"), time);
            set(&mut p, &format!("mseg1.level{n}"), level);
        }
        let c = cue(48);
        let notes = [note(48, 3400)];
        // A 3.5 s phrase reaches 97 %; the model's 2 s reach 56 %: point 4 (75 %) is the slope, point 5 is unheard.
        let h = Hearing::sample(&c, &notes, 3500).unwrap();
        let labels = l.encode(&p, &h).unwrap();
        let at = |addr: &str| entry(&l, addr).offset;
        assert_eq!(labels.mask[at("mseg1.level3")], 1);
        assert_eq!(labels.mask[at("mseg1.time3")], 1);
        assert_eq!(
            (
                labels.mask[at("mseg1.time4")],
                labels.mask[at("mseg1.level4")]
            ),
            (0, 0)
        );
        assert_eq!(
            labels.values[at("mseg1.level4")],
            0.8,
            "the slope's point keeps its value"
        );
        assert_eq!(labels.mask[at("mseg1.level5")], 0);
        assert_eq!(
            labels.values[at("mseg1.level5")],
            0.0,
            "reset to the template's"
        );
        assert_eq!(labels.mask[at("mseg1.points")], 0);
        assert_eq!(labels.mask[at("mseg1.length")], 1);
        // A shape the window holds whole has every loss.
        set(&mut p, "mseg1.length", 1800.0);
        let whole = l.encode(&p, &h).unwrap();
        for addr in [
            "mseg1.time4",
            "mseg1.level4",
            "mseg1.level5",
            "mseg1.points",
        ] {
            assert_eq!(whole.mask[at(addr)], 1, "{addr}");
        }
        // Decoding judges under the job's performance: the label's row gives the canonical patch back.
        set(&mut p, "mseg1.length", 3600.0);
        let decoded = l
            .decode(&labels.values, &job_like(&c, &notes, 3500))
            .unwrap();
        let mut canon = p.clone();
        l.canonicalise(&mut canon, h.phrase()).unwrap();
        assert_same_on_layout_2(&l, &decoded, &canon, "the long shape");
        // More than eight points, heard, is off the layout.
        set(&mut p, "mseg1.length", 500.0);
        set(&mut p, "mseg1.points", 9.0);
        assert_eq!(l.encode(&p, &h).unwrap_err().code(), "off_layout");
    }

    fn pair_phrases() -> Vec<(Vec<PhraseNote>, u32)> {
        let pair = phrases::phrase(OCTAVE_PAIR).unwrap();
        let legato = phrases::phrase(phrases::LEGATO_PAIR).unwrap();
        vec![
            (vec![note(48, 1500)], 3000),
            (vec![note(36, 80)], 3250),
            (vec![note(60, 2800)], 4000),
            (vec![note(72, 3900)], 4000),
            (pair.notes.to_vec(), pair.length_ms),
            (legato.notes.to_vec(), legato.length_ms),
        ]
    }

    /// F2b, inside this crate: on generator-v1 targets (the `v1` source of `ds1`) under one note, an octave pair and
    /// a legato pair, told the played key or an octave off, `encode` under layout 2 is `encode` under layout 1 on
    /// entries 0 to 101 and the pad on the rest, the four copied masks included. `tools/datagen` runs the same
    /// check on `ds1`'s own draws (`ds1::lay_pad`).
    #[test]
    fn the_pad_is_encode_on_layout_1_patches() {
        let (l1, l2) = (OutputLayout::v1(), OutputLayout::v2());
        let pad = l2.pad().unwrap();
        assert!(l1.pad().is_none());
        assert_eq!(
            (pad.from, pad.values.len(), pad.mask.len()),
            (102, 244, 244)
        );
        // The four copied masks: each LFO's phase and one_shot follow its shape's.
        let copies: Vec<(usize, usize, usize)> = pad
            .copies
            .iter()
            .map(|c| (c.start, c.end, c.source))
            .collect();
        assert_eq!(
            copies,
            [
                (190, 194, 52),
                (194, 196, 52),
                (196, 200, 59),
                (200, 202, 59)
            ]
        );
        // The constant: only the six switches (off) and the MSEG's four cells onto old destinations (absent) carry
        // a loss.
        let ones: Vec<usize> = (0..244)
            .filter(|i| pad.mask[*i] == 1)
            .map(|i| i + 102)
            .collect();
        assert_eq!(ones, [212, 213, 214, 215, 216, 217, 236, 237, 238, 242]);
        let (mut n, mut live, mut rekeyed) = (0, 0, 0);
        for seed in 0..400u64 {
            let target = v1_target(9_400_000 + seed);
            let (notes, length) = &pair_phrases()[seed as usize % 6];
            let told = match seed % 5 {
                0 => notes[0].key + 12,
                1 => notes[0].key - 12,
                _ => notes[0].key,
            };
            let c = Cue {
                on_s: 0.007,
                ..cue(told)
            };
            let h = Hearing::sample(&c, notes, *length).unwrap();
            let carried = l2.carry(&target).unwrap();
            match (l1.encode(&target, &h), l2.encode(&carried, &h)) {
                (Ok(a), Ok(b)) => {
                    assert_eq!(b.values[..102], a.values[..], "seed {seed}");
                    assert_eq!(b.mask[..102], a.mask[..], "seed {seed}");
                    assert!(pad.agrees(&pad.apply(&a).unwrap(), &b), "seed {seed}");
                    live += usize::from(b.mask[190] == 1 || b.mask[196] == 1);
                    rekeyed += usize::from(h.shift() != 0);
                    n += 1;
                }
                (Err(a), Err(b)) => assert_eq!(a, b, "seed {seed}"),
                (a, b) => panic!("seed {seed}: {a:?} against {b:?}"),
            }
            // What is rendered is the same patch: canonicalising commutes with the carry.
            let mut canon1 = target.clone();
            l1.canonicalise(&mut canon1, h.phrase()).unwrap();
            let mut canon2 = carried.clone();
            l2.canonicalise(&mut canon2, h.phrase()).unwrap();
            assert_eq!(l2.carry(&canon1).unwrap(), canon2, "seed {seed}");
        }
        assert!(
            n > 300 && live > 100 && rekeyed > 50,
            "{n} {live} {rekeyed}"
        );
        assert!(
            pad.apply(&l2.encode(l2.template(), &held()).unwrap())
                .is_none()
        );
    }

    /// The gates the manifest lists are what the loss mask does on `ds2`-style patches: an appended cell's presence
    /// has a loss exactly when its gate is open in the label itself.
    #[test]
    fn the_listed_gates_are_the_cells_masks() {
        let l = OutputLayout::v2();
        let gates = l.gates();
        assert_eq!(gates.len(), 32);
        let (mut open, mut shut) = (0, 0);
        for seed in 1..=300u64 {
            let d = ds2_style(&l, seed);
            let h = Hearing::sample(&d.cue, &d.notes, d.length_ms).unwrap();
            let Ok(labels) = l.encode(&d.patch, &h) else {
                continue;
            };
            for (cell, all, any) in &gates {
                let on = |i: &usize| labels.values[*i] == 1.0;
                let gate = all.iter().all(on) && (any.is_empty() || any.iter().any(on));
                assert_eq!(labels.mask[*cell] == 1, gate, "seed {seed}, cell {cell}");
                open += usize::from(gate);
                shut += usize::from(!gate);
            }
        }
        assert!(open > 1500 && shut > 1500, "{open} open, {shut} shut");
    }

    /// The pad as a file for `ml/` (lane MLW's check "a padded `ds1` batch equals what `encode` under layout 2
    /// gives"): twelve generator-v1 samples, each with its layout-1 label and mask and the layout-2 ones the pad
    /// gives, which are `encode`'s bar the pad's `unlabelled` columns (no loss there). The loader applies
    /// `layout-v2.json`'s pad to the first pair and must get the second.
    #[test]
    fn the_pad_samples_file_is_pinned() {
        use core::fmt::Write as _;
        let (l1, l2) = (OutputLayout::v1(), OutputLayout::v2());
        let list = |v: &[f32]| {
            v.iter()
                .map(|x| format!("{x:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let bits = |m: &[u8]| m.iter().map(u8::to_string).collect::<Vec<_>>().join(", ");
        let mut t = String::from("{\n");
        let _ = writeln!(t, "  \"layout_1_sha256\": \"{}\",", hex(&l1.sha256()));
        let _ = writeln!(t, "  \"layout_2_sha256\": \"{}\",", hex(&l2.sha256()));
        t.push_str("  \"samples\": [\n");
        let mut rows = Vec::new();
        for seed in 0..12u64 {
            let target = v1_target(9_500_000 + seed);
            let (notes, length) = &pair_phrases()[seed as usize % 6];
            let told = notes[0].key + [0, 12, 0][seed as usize % 3];
            let c = Cue {
                on_s: 0.007,
                ..cue(told)
            };
            let h = Hearing::sample(&c, notes, *length).unwrap();
            let a = l1.encode(&target, &h).unwrap();
            let encoded = l2.encode(&l2.carry(&target).unwrap(), &h).unwrap();
            // What the loader must give: `encode`'s label, bar the classes of a layout-1 semi (no loss, a placeholder).
            let b = l2.pad().unwrap().apply(&a).unwrap();
            assert!(l2.pad().unwrap().agrees(&b, &encoded));
            rows.push(format!(
                "    {{\"seed\": {}, \"label_1\": [{}], \"mask_1\": [{}], \"label_2\": [{}], \"mask_2\": [{}]}}",
                9_500_000 + seed,
                list(&a.values),
                bits(&a.mask),
                list(&b.values),
                bits(&b.mask)
            ));
        }
        t.push_str(&rows.join(",\n"));
        t.push_str("\n  ]\n}\n");
        let want = include_str!("../../tests/fixtures/layout-v2-pad-samples.json");
        assert!(
            t == want,
            "the pad samples changed (a label rule moved). Now:\n<<<PAD\n{t}PAD>>>"
        );
    }
}
