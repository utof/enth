//! **Owner: lane JNT** (S2b). The joint discrete decode: lane MHP's `decode_keep` (docs/s2b-heads.md, "The decode
//! lane JNT builds"), ported from the reference `ml/enth_ml/proto/joint.py`; docs/r3.md, "The joint decode (lane JNT,
//! S2b)".
//!
//! A model's K heads agree on discrete choices (v0-b's eight give 3.14 distinct decoded choices on dev). This decode
//! keeps **today's starts** (each head's own choice with its own row, in the confidence head's order), drops the
//! `replace` lowest-ranked **repeats** (a head whose decoded discrete content an earlier head already has), and appends
//! that many, plus `extra`, **new starts**: the most probable joint discrete choices that no head chose, in descending
//! probability, each on the row of the head most responsible for it. [`JointCfg::OFF`] (`replace` 0, `extra` 0) is
//! today's decode bit for bit; `replace` costs no render, `extra` one screening render each.
//!
//! # The probability model
//!
//! The variables ([`Table::of`]) are the layout's structure flags, its audio and control route cells, and its
//! categorical groups, in that order (**structure first**; an audio cell comes before the control cells its presence
//! gates). A variable is **live** under its gate (a module's switch, "some cell of this source", an appended cell's
//! [`OutputLayout::gates`]); a **dead** one ([`DEAD`]) holds no value. Head `h` gives a flag or a cell the
//! probability `q = sigmoid(logit)` of on and `1 − q` of off, and a group `softmax(logits)`; `π = softmax(confidence)`.
//!
//! ```text
//! P(c) = Σ_h π[h] · Π_{v live in c} p[h][v][c[v]]
//! ```
//!
//! A dead variable contributes the factor 1, so the canonical choices carry all of the probability. A **hidden**
//! variable (one the job's phrase hides for every patch: `voice.mode` under one note, the velocity row under one
//! velocity; [`Table::hidden`]) is closed for the whole decode: it is summed out.
//!
//! # The search ([`top_k`])
//!
//! Best-first branch and bound over the variables in order, never enumerating the space. A node is a prefix with its
//! weights `w[h] = π[h] · Π p[h][v][c[v]]`; its priority is `Σ_h w[h] · ub[h]`, `ub[h]` the product over the
//! undecided variables of the largest probability head `h` gives one of the variable's options (1 for a gated variable
//! whose gate is not yet certainly open). The bound is never below a completion and a complete choice's priority is
//! its probability, so complete choices leave the queue in descending probability; ties leave in ascending order of
//! the choice (lexicographic, dead first), then in the order they were made. A popped choice is kept unless its
//! **signature** was seen: two choices that decode to the same discrete patch, or differ only by a listed swap or a
//! listed negation, count as one, and the more probable is kept. The search stops at [`MAX_NODES`] popped nodes.
//!
//! # The arithmetic (the same bits on every platform)
//!
//! `sigmoid` and `softmax` are [`ops`]' `f32` kernels (no new kernel), widened to `f64`; `1 − q` is taken in `f64`; `w`
//! is multiplied in variable order and sums over heads ascend; no other transcendental. Rows are read with a subnormal
//! as 0, as [`OutputLayout::decode`] reads them.
//!
//! # The signature ([`Signer`])
//!
//! The production signature ([`decode_keep`]) is the discrete content of the patch [`OutputLayout::decode_as`] gives
//! under the job's hearing (enabled switches, the categorical values, the set of routes), read back into the table's
//! variables ([`Table::read`]) and made the smallest of its images under the listed swaps and negations
//! ([`Table::key`]). So whatever the phrase or the patch hides (a dead wave, a route canonicalising removes) merges
//! too. The reference's own signature, the choice itself under [`Table::key`], is what the cross-check vectors use.

use std::collections::{BTreeSet, BinaryHeap};

use enth_challenge::random::{Dead, Visibility, observable_view};
use enth_patch::{ModSource, ModuleId, Op, ParamAddr, Patch, Route, RouteAddr, apply};

use super::decode::{Hearing, OutputLayout, ParamEntry, Reading};
use super::ops;

/// A dead or hidden variable's value in a choice: it holds no value, and sorts first.
pub const DEAD: i16 = -1;

/// The most nodes a search pops before it stops with what it found (lane MHP measured 505 at most on v0-b's dev
/// outputs for 8 choices).
pub const MAX_NODES: usize = 20_000;

/// The logit magnitude [`Table::row_of`] writes into a start's discrete entries (only its sign is read).
pub const MARGIN: f32 = 8.0;

/// One value per variable, in [`Table`] order: 0 or 1 for a flag or a cell, an item index for a group, [`DEAD`].
pub type Choice = Vec<i16>;

/// The decode's two settings (docs/s2b-heads.md, the A/B's arms): [`JointCfg::OFF`] is today's decode bit for bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct JointCfg {
    /// How many of the lowest-ranked repeats are replaced by new choices (fewer when there are fewer). Costs no render.
    pub replace: usize,
    /// How many new choices are appended beyond them: the starts number K + `extra`. Costs one screening render each,
    /// so it belongs to the quality mode (rule 15).
    pub extra: usize,
}

impl JointCfg {
    /// Today's decode: the heads' own starts, nothing replaced or added.
    pub const OFF: JointCfg = JointCfg {
        replace: 0,
        extra: 0,
    };

    /// Whether this is today's decode.
    #[must_use]
    pub fn is_off(self) -> bool {
        self == JointCfg::OFF
    }

    /// A short id for logs and file names: `off`, or `keep-r2-e4`.
    #[must_use]
    pub fn id(self) -> String {
        if self.is_off() {
            "off".to_owned()
        } else {
            format!("keep-r{}-e{}", self.replace, self.extra)
        }
    }

    /// The setting [`id`](Self::id) names (`off`, `keep-r2-e4`), or a bare `R,E` pair.
    #[must_use]
    pub fn from_id(id: &str) -> Option<JointCfg> {
        if id == "off" {
            return Some(JointCfg::OFF);
        }
        let (r, e) = id
            .strip_prefix("keep-r")
            .and_then(|s| s.split_once("-e"))
            .or_else(|| id.split_once(','))?;
        Some(JointCfg {
            replace: r.trim().parse().ok()?,
            extra: e.trim().parse().ok()?,
        })
    }
}

/// A variable's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VarKind {
    /// A structure switch (one logit).
    Flag,
    /// A route cell's presence, control or audio (one logit).
    Cell,
    /// A categorical group (one logit per item).
    Group,
}

/// When a variable is live: every variable of `all` is on and, unless `any` is empty, one of `any` is (a dead one
/// counts as off). Both hold indices of earlier variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    /// The variables that must all be on.
    pub all: Vec<usize>,
    /// The variables of which one must be on (none: no such condition).
    pub any: Vec<usize>,
}

impl Gate {
    /// Whether the gate is open under the decided variables of `choice` (all of them, for a canonical choice).
    fn open(&self, choice: &[i16]) -> bool {
        self.all.iter().all(|&a| choice[a] == 1)
            && (self.any.is_empty() || self.any.iter().any(|&a| choice[a] == 1))
    }

    /// Whether the gate is certainly open given only the first `d` variables of `choice` (the bound's test).
    fn open_for_sure(&self, choice: &[i16], d: usize) -> bool {
        self.all.iter().all(|&a| a < d && choice[a] == 1)
            && (self.any.is_empty() || self.any.iter().any(|&a| a < d && choice[a] == 1))
    }

    fn is_empty(&self) -> bool {
        self.all.is_empty() && self.any.is_empty()
    }
}

/// What a variable is in a patch, to read a decoded patch back ([`Table::read`]).
#[derive(Clone, Debug, PartialEq)]
enum What {
    /// A module's switch.
    Switch(ModuleId),
    /// A route: a control route's cell (`false`) or an audio route's (`true`).
    Route(RouteAddr, bool),
    /// A categorical parameter.
    Param(ParamEntry),
    /// Nothing (a table built by hand, for tests).
    None,
}

/// One discrete variable of a layout.
#[derive(Clone, Debug, PartialEq)]
pub struct Var {
    /// Its name: `osc2.enabled`, `lfo1->filter1.cutoff`, `audio osc1=>wt1.pm`, `lfo1.shape`.
    pub name: String,
    /// Its kind.
    pub kind: VarKind,
    /// The row index of its (first) logit.
    pub start: usize,
    /// Its options: 2 for a flag or a cell, the items of a group.
    pub options: usize,
    /// When it is live.
    pub gate: Gate,
    what: What,
}

impl Var {
    /// A variable for a hand-built table (a test's): `options` is ignored for a flag or a cell.
    #[must_use]
    pub fn new(name: &str, kind: VarKind, start: usize, options: usize, gate: Gate) -> Var {
        Var {
            name: name.to_owned(),
            kind,
            start,
            options: if kind == VarKind::Group { options } else { 2 },
            gate,
            what: What::None,
        }
    }

    /// The row indices it reads.
    fn len(&self) -> usize {
        if self.kind == VarKind::Group {
            self.options
        } else {
            1
        }
    }
}

/// A listed negation on a group ([`Negation`](super::decode::Negation)): items `a` and `b` of variable `var` are
/// the same sound with the modulator's depths negated, so they exchange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Negated {
    /// The group's variable index.
    pub var: usize,
    /// The two items.
    pub items: (i16, i16),
}

/// A layout's discrete variables in search order, with its listed swaps and negations (see the
/// [module docs](self)).
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    vars: Vec<Var>,
    /// Each listed swap as a permutation of the variables (an involution): `image[i] = choice[perm[i]]`.
    swaps: Vec<Vec<usize>>,
    negations: Vec<Negated>,
    width: usize,
}

/// Why a hand-built [`Table`] is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableError(pub String);

impl Table {
    /// A table from its parts (tests and other layouts): every gate reads earlier variables, every swap is an
    /// involution over variables of the same kind and size, and every negation names two items of a group.
    ///
    /// # Errors
    /// [`TableError`] naming the first part that breaks a rule.
    pub fn new(
        vars: Vec<Var>,
        swaps: Vec<Vec<usize>>,
        negations: Vec<Negated>,
        width: usize,
    ) -> Result<Table, TableError> {
        let bad = |s: String| Err(TableError(s));
        for (i, v) in vars.iter().enumerate() {
            if v.gate.all.iter().chain(&v.gate.any).any(|&g| g >= i) {
                return bad(format!("{}: its gate reads a later variable", v.name));
            }
            if v.start + v.len() > width || v.options < 2 || v.options > 64 {
                return bad(format!(
                    "{}: outside the row or not 2 to 64 options",
                    v.name
                ));
            }
        }
        for s in &swaps {
            let ok = s.len() == vars.len()
                && s.iter().enumerate().all(|(i, &j)| {
                    j < vars.len()
                        && s[j] == i
                        && vars[i].kind == vars[j].kind
                        && vars[i].options == vars[j].options
                });
            if !ok {
                return bad("a swap is not an involution over like variables".to_owned());
            }
        }
        for n in &negations {
            let ok = vars.get(n.var).is_some_and(|v| {
                v.kind == VarKind::Group
                    && (0..v.options as i16).contains(&n.items.0)
                    && (0..v.options as i16).contains(&n.items.1)
                    && n.items.0 != n.items.1
            });
            if !ok {
                return bad(format!(
                    "negation on variable {}: not two items of a group",
                    n.var
                ));
            }
        }
        Ok(Table {
            vars,
            swaps,
            negations,
            width,
        })
    }

    /// The table of `layout` (see the [module docs](self)): its flags (`enables`), its audio cells, its control route
    /// cells and its categorical groups, in that order. A group is gated by its module's switch when it has one and
    /// by "some cell of this source" when its module is a control route's source (both when both); a cell by
    /// [`OutputLayout::gates`] (layout 1's cells by nothing). The swaps and negations are the layout's own. The
    /// reserved interval-class groups are not variables: they are values, which a start takes from its head's row.
    ///
    /// # Panics
    /// If the layout breaks the rules [`Table::new`] checks (a test pins layouts 1 and 2).
    #[must_use]
    pub fn of(layout: &OutputLayout) -> Table {
        let mut vars: Vec<Var> = Vec::new();
        for e in layout.enables() {
            vars.push(Var {
                name: format!("{}.enabled", e.id),
                kind: VarKind::Flag,
                start: e.offset,
                options: 2,
                gate: Gate::default(),
                what: What::Switch(e.id.clone()),
            });
        }
        let cell = |src: &ModSource, dst: &ParamAddr, audio: bool, presence: usize| Var {
            name: if audio {
                format!("audio {src}=>{dst}")
            } else {
                format!("{src}->{dst}")
            },
            kind: VarKind::Cell,
            start: presence,
            options: 2,
            gate: Gate::default(),
            what: What::Route(
                RouteAddr {
                    src: src.clone(),
                    dst: dst.clone(),
                },
                audio,
            ),
        };
        for a in layout.audio() {
            vars.push(cell(&a.cell.src, &a.cell.dst, true, a.cell.presence));
        }
        for c in layout.routes() {
            vars.push(cell(&c.src, &c.dst, false, c.presence));
        }
        let at = |vars: &[Var], row: usize| vars.iter().position(|v| v.start == row);
        for (presence, all, any) in layout.gates() {
            let i = at(&vars, presence).expect("a gated cell is a variable");
            let to_vars = |rows: &[usize]| -> Vec<usize> {
                rows.iter()
                    .map(|r| at(&vars, *r).expect("a gate is a variable"))
                    .collect()
            };
            let gate = Gate {
                all: to_vars(&all),
                any: to_vars(&any),
            };
            vars[i].gate = gate;
        }
        for e in layout.categorical() {
            let module = e.addr.module_id();
            let mut gate = Gate::default();
            if let Some(id) = module {
                if let Some(f) = vars.iter().position(|v| v.what == What::Switch(id.clone())) {
                    gate.all.push(f);
                }
                let src = ModSource::Module(id.clone());
                gate.any = vars
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| matches!(&v.what, What::Route(r, false) if r.src == src))
                    .map(|(i, _)| i)
                    .collect();
            }
            vars.push(Var {
                name: e.addr.to_string(),
                kind: VarKind::Group,
                start: e.offset,
                options: e.len(),
                gate,
                what: What::Param(e.clone()),
            });
        }
        let swaps = layout
            .swaps()
            .iter()
            .map(|s| {
                let mut perm: Vec<usize> = (0..vars.len()).collect();
                for &(a, b) in &s.pairs {
                    if let (Some(i), Some(j)) = (at(&vars, a), at(&vars, b)) {
                        perm[i] = j;
                        perm[j] = i;
                    }
                }
                perm
            })
            .collect();
        let negations = layout
            .negations()
            .iter()
            .map(|n| {
                let (a, b) = n.items;
                let var = vars
                    .iter()
                    .position(|v| {
                        v.kind == VarKind::Group && (v.start..v.start + v.options).contains(&a)
                    })
                    .expect("a negation's items are a group's");
                let start = vars[var].start;
                Negated {
                    var,
                    items: ((a - start) as i16, (b - start) as i16),
                }
            })
            .collect();
        Table::new(vars, swaps, negations, layout.width())
            .expect("a layout's own table is well formed")
    }

    /// The variables, in search order.
    #[must_use]
    pub fn vars(&self) -> &[Var] {
        &self.vars
    }

    /// The listed swaps as permutations of the variables.
    #[must_use]
    pub fn swaps(&self) -> &[Vec<usize>] {
        &self.swaps
    }

    /// The listed negations.
    #[must_use]
    pub fn negations(&self) -> &[Negated] {
        &self.negations
    }

    /// The row width it was built for.
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// The index of the variable named `name`.
    #[must_use]
    pub fn index(&self, name: &str) -> Option<usize> {
        self.vars.iter().position(|v| v.name == name)
    }

    /// Whether variable `i` is live under the earlier variables of `choice`.
    #[must_use]
    pub fn live(&self, i: usize, choice: &[i16]) -> bool {
        self.vars[i].gate.open(choice)
    }

    /// `raw` with every dead variable set to [`DEAD`] (the gates read in order, so a dead cell closes its row).
    #[must_use]
    pub fn canonical(&self, raw: &[i16]) -> Choice {
        let mut out: Choice = Vec::with_capacity(self.vars.len());
        for (i, &c) in raw.iter().enumerate().take(self.vars.len()) {
            let live = self.vars[i].gate.open(&out);
            out.push(if live { c } else { DEAD });
        }
        out
    }

    /// The image of `choice` under listed swap `s`.
    #[must_use]
    pub fn swapped(&self, choice: &[i16], s: usize) -> Choice {
        self.swaps[s].iter().map(|&j| choice[j]).collect()
    }

    /// The image of `choice` under listed negation `n`.
    #[must_use]
    pub fn negated(&self, choice: &[i16], n: usize) -> Choice {
        let g = self.negations[n];
        let mut out = choice.to_vec();
        let v = &mut out[g.var];
        if *v == g.items.0 {
            *v = g.items.1;
        } else if *v == g.items.1 {
            *v = g.items.0;
        }
        out
    }

    /// One key per class of choices the listed swaps and negations make one: the smallest choice of the class
    /// (lexicographic, dead first). With one swap and no negation (layout 1) it is the smaller of the choice and its
    /// swapped image, as the reference's.
    #[must_use]
    pub fn key(&self, choice: &[i16]) -> Choice {
        let mut class: Vec<Choice> = vec![choice.to_vec()];
        let mut i = 0;
        while i < class.len() {
            for s in 0..self.swaps.len() {
                let image = self.swapped(&class[i], s);
                if !class.contains(&image) {
                    class.push(image);
                }
            }
            for n in 0..self.negations.len() {
                let image = self.negated(&class[i], n);
                if !class.contains(&image) {
                    class.push(image);
                }
            }
            i += 1;
        }
        class.into_iter().min().unwrap_or_default()
    }

    /// What today's decode reads from one row: the arg-max of each group (ties: the lower item), a flag or a cell on
    /// above 0 (a subnormal reads as 0), the dead variables marked.
    #[must_use]
    pub fn head_choice(&self, row: &[f32]) -> Choice {
        let raw: Choice = self
            .vars
            .iter()
            .map(|v| {
                let z = &row[v.start..v.start + v.len()];
                if v.kind == VarKind::Group {
                    let mut best = 0;
                    for (i, x) in z.iter().enumerate() {
                        if flush(*x) > flush(z[best]) {
                            best = i;
                        }
                    }
                    best as i16
                } else {
                    i16::from(flush(z[0]) > 0.0)
                }
            })
            .collect();
        self.canonical(&raw)
    }

    /// The row a start decodes from: `row` with the discrete entries overwritten so that today's decode reads
    /// `choice` (+[`MARGIN`] for the chosen item or an on flag or cell, −[`MARGIN`] elsewhere). A dead group keeps the
    /// row's logits: decoding resets it whatever they say.
    #[must_use]
    pub fn row_of(&self, row: &[f32], choice: &[i16]) -> Vec<f32> {
        let mut out = row.to_vec();
        for (v, &c) in self.vars.iter().zip(choice) {
            if v.kind == VarKind::Group {
                if c != DEAD {
                    out[v.start..v.start + v.options].fill(-MARGIN);
                    out[v.start + c as usize] = MARGIN;
                }
            } else {
                out[v.start] = if c == 1 { MARGIN } else { -MARGIN };
            }
        }
        out
    }

    /// The choice a decoded patch shows: each switch, each route present (control or audio), each categorical value
    /// as its item (`-2` for a value that is no item), canonical. A hand-built variable reads [`DEAD`].
    #[must_use]
    pub fn read(&self, patch: &Patch) -> Choice {
        let raw: Choice = self
            .vars
            .iter()
            .map(|v| match &v.what {
                What::Switch(id) => i16::from(patch.find(id).is_some_and(|(_, m)| m.enabled)),
                What::Route(r, _) => i16::from(
                    patch
                        .routes
                        .iter()
                        .any(|x| x.src == r.src && x.dst == r.dst),
                ),
                What::Param(e) => patch
                    .value(&e.addr)
                    .and_then(|x| e.item_of(x))
                    .map_or(-2, |i| i as i16),
                What::None => DEAD,
            })
            .collect();
        self.canonical(&raw)
    }

    /// Which variables the job's hearing hides for every patch (closed for the whole decode, so they are summed
    /// out): those the mask calls dead, on the layout's template with every switch on and every cell present, for a
    /// reason that reads the phrase alone: one note (`voice.mode`), one velocity (the velocity row), one key, no
    /// controls. A probe that cannot be built hides nothing.
    #[must_use]
    pub fn hidden(&self, layout: &OutputLayout, hearing: &Hearing) -> Vec<bool> {
        let mut none = vec![false; self.vars.len()];
        let mut probe = layout.template().clone();
        for v in &self.vars {
            let op = match &v.what {
                What::Switch(id) => Op::SetEnabled {
                    id: id.clone(),
                    enabled: true,
                },
                _ => continue,
            };
            if apply(&mut probe, op).is_err() {
                return none;
            }
        }
        for v in &self.vars {
            let What::Route(r, _) = &v.what else {
                continue;
            };
            let route = Route {
                src: r.src.clone(),
                dst: r.dst.clone(),
                depth: 50.0,
            };
            let op = Op::InsertRoute {
                index: probe.routes.len(),
                route,
            };
            if apply(&mut probe, op).is_err() {
                return none;
            }
        }
        let mask = observable_view(&probe, hearing.phrase());
        let phrase_only = |v: Option<Visibility>| {
            matches!(
                v,
                Some(Visibility::Dead(
                    Dead::OneNote | Dead::OneVelocity | Dead::OneKey | Dead::NoControls
                ))
            )
        };
        for (i, v) in self.vars.iter().enumerate() {
            none[i] = match &v.what {
                What::Route(r, _) => phrase_only(mask.route(r)),
                What::Param(e) => phrase_only(mask.param(&e.addr)),
                What::Switch(_) | What::None => false,
            };
        }
        none
    }
}

/// A subnormal reads as 0 (a bit test), as [`OutputLayout::decode`] reads a row.
fn flush(v: f32) -> f32 {
    if v.is_subnormal() { 0.0 } else { v }
}

/// The probabilities of one sound (see the [module docs](self)): the heads' weights and, per variable, each head's
/// probability of each option.
#[derive(Clone, Debug, PartialEq)]
pub struct Mixture {
    heads: usize,
    pi: Vec<f64>,
    /// Per variable: `p[option · heads + h]`.
    p: Vec<Vec<f64>>,
    /// Per variable: each head's largest option probability.
    ub: Vec<Vec<f64>>,
}

impl Mixture {
    /// The mixture of the heads `rows` (each [`Table::width`] wide) weighted by `softmax(confidence)`, through
    /// [`ops`]' `f32` kernels widened to `f64` (see the [module docs](self)).
    ///
    /// # Panics
    /// If `rows` and `confidence` differ in length, there are no heads, or a row is narrower than the table.
    #[must_use]
    pub fn new(table: &Table, rows: &[&[f32]], confidence: &[f32]) -> Mixture {
        let heads = rows.len();
        assert!(heads > 0 && confidence.len() == heads);
        let conf: Vec<f32> = confidence.iter().map(|c| flush(*c)).collect();
        let mut pi32 = vec![0.0f32; heads];
        ops::softmax(&conf, heads, 1, &mut pi32);
        let pi: Vec<f64> = pi32.iter().map(|x| f64::from(*x)).collect();
        let mut p = Vec::with_capacity(table.vars.len());
        let mut ub = Vec::with_capacity(table.vars.len());
        for v in &table.vars {
            let n = v.options;
            let mut q = vec![0.0f64; n * heads];
            for (h, row) in rows.iter().enumerate() {
                assert!(row.len() >= table.width);
                if v.kind == VarKind::Group {
                    let z: Vec<f32> = row[v.start..v.start + n]
                        .iter()
                        .map(|x| flush(*x))
                        .collect();
                    let mut s = vec![0.0f32; n];
                    ops::softmax(&z, n, 1, &mut s);
                    for (o, x) in s.iter().enumerate() {
                        q[o * heads + h] = f64::from(*x);
                    }
                } else {
                    let on = f64::from(ops::sigmoid(flush(row[v.start])));
                    q[h] = 1.0 - on;
                    q[heads + h] = on;
                }
            }
            let best: Vec<f64> = (0..heads)
                .map(|h| {
                    let mut m = q[h];
                    for o in 1..n {
                        if q[o * heads + h] > m {
                            m = q[o * heads + h];
                        }
                    }
                    m
                })
                .collect();
            p.push(q);
            ub.push(best);
        }
        Mixture { heads, pi, p, ub }
    }

    /// The number of heads.
    #[must_use]
    pub fn heads(&self) -> usize {
        self.heads
    }

    /// `π`, the heads' weights.
    #[must_use]
    pub fn pi(&self) -> &[f64] {
        &self.pi
    }

    /// `w[h] = π[h] · Π p[h][v][c[v]]` over the live variables of `choice`, multiplied in variable order.
    #[must_use]
    pub fn weights(&self, choice: &[i16]) -> Vec<f64> {
        let mut w = self.pi.clone();
        for (i, &c) in choice.iter().enumerate() {
            if c != DEAD {
                self.times(&mut w, i, c);
            }
        }
        w
    }

    /// `P(choice)`: the weights summed over the heads in ascending order.
    #[must_use]
    pub fn probability(&self, choice: &[i16]) -> f64 {
        sum(&self.weights(choice))
    }

    fn times(&self, w: &mut [f64], var: usize, option: i16) {
        let base = option as usize * self.heads;
        for (h, x) in w.iter_mut().enumerate() {
            *x *= self.p[var][base + h];
        }
    }
}

/// Ascending.
fn sum(w: &[f64]) -> f64 {
    let mut s = 0.0;
    for x in w {
        s += x;
    }
    s
}

/// The head most responsible for a choice: the largest weight, ties to the lower head.
fn responsible(w: &[f64]) -> usize {
    let mut best = 0;
    for (h, x) in w.iter().enumerate() {
        if *x > w[best] {
            best = h;
        }
    }
    best
}

/// One choice a search found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// The choice (canonical; hidden variables dead).
    pub choice: Choice,
    /// Its probability.
    pub probability: f64,
    /// The head whose row it takes: the largest `w[h]` at it, ties to the lower head.
    pub head: usize,
    /// Its signature.
    pub signature: Choice,
}

/// What a search found and what it cost.
#[derive(Clone, Debug, PartialEq)]
pub struct Search {
    /// The choices, in descending probability.
    pub found: Vec<Found>,
    /// Nodes popped.
    pub expanded: usize,
    /// Whether the node cap ended the search before it found enough.
    pub capped: bool,
    /// Complete choices popped that the signer could not decode (skipped).
    pub undecodable: usize,
}

/// How a search tells choices apart.
pub trait Signer {
    /// The signature of `choice` on head `head`'s row, or `None` when it cannot be a start (it does not decode).
    fn sign(&mut self, choice: &[i16], head: usize) -> Option<Choice>;
}

/// The reference's signature: the choice itself under [`Table::key`] (the cross-check vectors use it).
#[derive(Clone, Copy, Debug)]
pub struct KeySigner<'a>(pub &'a Table);

impl Signer for KeySigner<'_> {
    fn sign(&mut self, choice: &[i16], _: usize) -> Option<Choice> {
        Some(self.0.key(choice))
    }
}

/// A queued node: higher priority first, then the smaller choice, then the older node.
#[derive(Debug)]
struct Node {
    priority: f64,
    choice: Choice,
    serial: u64,
    weights: Vec<f64>,
}

impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == core::cmp::Ordering::Equal
    }
}

impl Eq for Node {}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.priority
            .total_cmp(&other.priority)
            .then_with(|| other.choice.cmp(&self.choice))
            .then_with(|| other.serial.cmp(&self.serial))
    }
}

/// One sound's search space: the table, the mixture, the hidden variables and the node cap.
#[derive(Clone, Copy, Debug)]
pub struct Problem<'a> {
    /// The variables.
    pub table: &'a Table,
    /// The probabilities.
    pub mixture: &'a Mixture,
    /// One flag per variable: closed for the whole search ([`Table::hidden`]).
    pub hidden: &'a [bool],
    /// The most nodes popped ([`MAX_NODES`] in production).
    pub max_nodes: usize,
}

/// The `k` most probable joint choices whose signatures differ from each other and from `taken`, in descending
/// probability, each with its head (see the [module docs](self)).
///
/// # Panics
/// If `pb.hidden` is not one flag per variable, or the mixture is not the table's.
pub fn top_k(
    pb: &Problem<'_>,
    k: usize,
    taken: &BTreeSet<Choice>,
    signer: &mut dyn Signer,
) -> Search {
    let (table, m, hidden, max_nodes) = (pb.table, pb.mixture, pb.hidden, pb.max_nodes);
    let n = table.vars.len();
    let heads = m.heads;
    assert!(hidden.len() == n && m.p.len() == n);
    let gated: Vec<bool> = (0..n)
        .map(|i| hidden[i] || !table.vars[i].gate.is_empty())
        .collect();
    // tail[d][h]: the product over the ungated variables d.. of their bound, multiplied from the last.
    let mut tail = vec![vec![1.0f64; heads]; n + 1];
    for i in (0..n).rev() {
        tail[i] = tail[i + 1]
            .iter()
            .zip(&m.ub[i])
            .map(|(t, u)| t * if gated[i] { 1.0 } else { *u })
            .collect();
    }
    let gated_idx: Vec<usize> = (0..n).filter(|&i| gated[i] && !hidden[i]).collect();
    let bound = |d: usize, choice: &[i16], w: &[f64]| -> f64 {
        let mut u: Vec<f64> = w.iter().zip(&tail[d]).map(|(a, b)| a * b).collect();
        for &i in &gated_idx {
            if i >= d && table.vars[i].gate.open_for_sure(choice, d) {
                for (x, b) in u.iter_mut().zip(&m.ub[i]) {
                    *x *= b;
                }
            }
        }
        sum(&u)
    };
    let mut heap = BinaryHeap::new();
    heap.push(Node {
        priority: bound(0, &[], &m.pi),
        choice: Vec::new(),
        serial: 0,
        weights: m.pi.clone(),
    });
    let mut serial = 1u64;
    let mut seen: BTreeSet<Choice> = taken.clone();
    let mut out = Search {
        found: Vec::new(),
        expanded: 0,
        capped: false,
        undecodable: 0,
    };
    while out.found.len() < k && out.expanded < max_nodes {
        let Some(node) = heap.pop() else {
            break;
        };
        out.expanded += 1;
        let d = node.choice.len();
        if d == n {
            let head = responsible(&node.weights);
            let Some(sig) = signer.sign(&node.choice, head) else {
                out.undecodable += 1;
                continue;
            };
            if seen.insert(sig.clone()) {
                out.found.push(Found {
                    choice: node.choice,
                    probability: node.priority,
                    head,
                    signature: sig,
                });
            }
            continue;
        }
        if hidden[d] || !table.vars[d].gate.open(&node.choice) {
            let mut child = node.choice;
            child.push(DEAD);
            heap.push(Node {
                priority: bound(d + 1, &child, &node.weights),
                choice: child,
                serial,
                weights: node.weights,
            });
            serial += 1;
            continue;
        }
        for o in 0..table.vars[d].options as i16 {
            let mut w = node.weights.clone();
            m.times(&mut w, d, o);
            let mut child = node.choice.clone();
            child.push(o);
            heap.push(Node {
                priority: bound(d + 1, &child, &w),
                choice: child,
                serial,
                weights: w,
            });
            serial += 1;
        }
    }
    out.capped = out.found.len() < k && !heap.is_empty();
    out
}

/// What [`keep`] decided, in the mixture's head indices.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// The heads whose own starts stay, in the confidence head's order (descending, ties to the lower head).
    pub kept: Vec<usize>,
    /// The repeats dropped: the `replace` lowest-ranked, in the confidence head's order.
    pub dropped: Vec<usize>,
    /// The new choices, in descending probability.
    pub new: Search,
}

/// The core of `decode_keep` over a mixture (see the [module docs](self)): `own[h]` is head `h`'s own signature and
/// `confidence[h]` its confidence. The `replace` lowest-ranked repeats are dropped and that many plus `extra` new
/// choices found, none with a signature some head has.
///
/// # Panics
/// If `own` and `confidence` are not one per head of the mixture.
pub fn keep(
    pb: &Problem<'_>,
    own: &[Choice],
    confidence: &[f32],
    cfg: JointCfg,
    signer: &mut dyn Signer,
) -> Kept {
    let m = pb.mixture;
    assert!(own.len() == m.heads && confidence.len() == m.heads);
    let mut order: Vec<usize> = (0..m.heads).collect();
    // Descending confidence, ties to the lower head (a stable sort; `-0` and `+0` tie), as today's decode orders.
    order.sort_by(|a, b| {
        confidence[*b]
            .partial_cmp(&confidence[*a])
            .unwrap_or(core::cmp::Ordering::Equal)
    });
    let mut taken: BTreeSet<Choice> = BTreeSet::new();
    let mut repeats = Vec::new();
    for &h in &order {
        if !taken.insert(own[h].clone()) {
            repeats.push(h);
        }
    }
    let dropped: Vec<usize> = repeats[repeats.len().saturating_sub(cfg.replace)..].to_vec();
    let kept: Vec<usize> = order
        .iter()
        .copied()
        .filter(|h| !dropped.contains(h))
        .collect();
    let want = dropped.len() + cfg.extra;
    let new = if want > 0 {
        top_k(pb, want, &taken, signer)
    } else {
        Search {
            found: Vec::new(),
            expanded: 0,
            capped: false,
            undecodable: 0,
        }
    };
    Kept { kept, dropped, new }
}

/// One head as today's decode left it: its hypothesis index, confidence, row and decoded patch.
#[derive(Clone, Copy, Debug)]
pub struct Head<'a> {
    /// Which of the model's hypotheses.
    pub hypothesis: usize,
    /// Its confidence (finite).
    pub confidence: f32,
    /// Its row.
    pub row: &'a [f32],
    /// Its decoded patch (today's start).
    pub patch: &'a Patch,
}

/// A new start: a joint choice no head chose, decoded on its head's row.
#[derive(Clone, Debug, PartialEq)]
pub struct JointStart {
    /// The hypothesis whose row it takes.
    pub hypothesis: usize,
    /// The choice's probability under the mixture.
    pub probability: f64,
    /// The choice.
    pub choice: Choice,
    /// The decoded patch.
    pub patch: Patch,
}

/// What [`decode_keep`] gives a job.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    /// The settings.
    pub cfg: JointCfg,
    /// The heads kept, as indices into the `heads` given, in the order of the starts (descending confidence, ties
    /// to the lower hypothesis).
    pub kept: Vec<usize>,
    /// The heads dropped as repeats, as indices into `heads`.
    pub dropped: Vec<usize>,
    /// The new starts, in descending probability, after the kept ones.
    pub added: Vec<JointStart>,
    /// Nodes the search popped.
    pub expanded: usize,
    /// Whether the node cap ended the search before it found every new start it wanted.
    pub capped: bool,
    /// Choices the search skipped because their row did not decode.
    pub undecodable: usize,
}

/// The production signer: a choice decoded on its head's row under the job's hearing, read back, keyed.
struct DecodeSigner<'a> {
    table: &'a Table,
    layout: &'a OutputLayout,
    hearing: &'a Hearing,
    reading: Reading,
    rows: &'a [&'a [f32]],
}

impl DecodeSigner<'_> {
    fn decode(&self, choice: &[i16], head: usize) -> Option<Patch> {
        let row = self.table.row_of(self.rows[head], choice);
        self.layout.decode_as(&row, self.hearing, self.reading).ok()
    }
}

impl Signer for DecodeSigner<'_> {
    fn sign(&mut self, choice: &[i16], head: usize) -> Option<Choice> {
        let p = self.decode(choice, head)?;
        Some(self.table.key(&self.table.read(&p)))
    }
}

/// **The decode lane JNT builds** (docs/s2b-heads.md, "The decode lane JNT builds"): today's starts (`heads`, each
/// decoded by today's [`OutputLayout::decode_as`] under `hearing` with `reading`) with the `cfg.replace`
/// lowest-ranked repeats replaced by, and `cfg.extra` more, new starts: the most probable joint choices whose decoded
/// discrete content (up to the listed swaps and negations) no head's start has, each on the row of the head most
/// responsible for it. The mixture is over `heads` alone (a head today's decode dropped is out of it too), in
/// ascending hypothesis order.
///
/// With [`JointCfg::OFF`], or no repeat to replace and no `extra`, nothing is searched and the kept heads are all of
/// them in today's order.
#[must_use]
pub fn decode_keep(
    layout: &OutputLayout,
    heads: &[Head<'_>],
    hearing: &Hearing,
    reading: Reading,
    cfg: JointCfg,
) -> Decoded {
    let mut empty = Decoded {
        cfg,
        kept: Vec::new(),
        dropped: Vec::new(),
        added: Vec::new(),
        expanded: 0,
        capped: false,
        undecodable: 0,
    };
    if heads.is_empty() {
        return empty;
    }
    // The mixture's heads in ascending hypothesis order.
    let mut by_hyp: Vec<usize> = (0..heads.len()).collect();
    by_hyp.sort_by_key(|&i| heads[i].hypothesis);
    let table = Table::of(layout);
    let rows: Vec<&[f32]> = by_hyp.iter().map(|&i| heads[i].row).collect();
    let confidence: Vec<f32> = by_hyp.iter().map(|&i| heads[i].confidence).collect();
    let own: Vec<Choice> = by_hyp
        .iter()
        .map(|&i| table.key(&table.read(heads[i].patch)))
        .collect();
    if cfg.is_off() {
        let mut order: Vec<usize> = (0..heads.len()).collect();
        order.sort_by(|a, b| {
            confidence[*b]
                .partial_cmp(&confidence[*a])
                .unwrap_or(core::cmp::Ordering::Equal)
        });
        empty.kept = order.into_iter().map(|h| by_hyp[h]).collect();
        return empty;
    }
    let m = Mixture::new(&table, &rows, &confidence);
    let hidden = table.hidden(layout, hearing);
    let mut signer = DecodeSigner {
        table: &table,
        layout,
        hearing,
        reading,
        rows: &rows,
    };
    let pb = Problem {
        table: &table,
        mixture: &m,
        hidden: &hidden,
        max_nodes: MAX_NODES,
    };
    let k = keep(&pb, &own, &confidence, cfg, &mut signer);
    let mut added = Vec::with_capacity(k.new.found.len());
    for f in &k.new.found {
        // The signer decoded it already; decoding is a pure function of the row and the hearing.
        if let Some(patch) = signer.decode(&f.choice, f.head) {
            added.push(JointStart {
                hypothesis: heads[by_hyp[f.head]].hypothesis,
                probability: f.probability,
                choice: f.choice.clone(),
                patch,
            });
        }
    }
    Decoded {
        cfg,
        kept: k.kept.iter().map(|&h| by_hyp[h]).collect(),
        dropped: k.dropped.iter().map(|&h| by_hyp[h]).collect(),
        added,
        expanded: k.new.expanded,
        capped: k.new.capped,
        undecodable: k.new.undecodable,
    }
}

/// What the joint decode did to one job's starts: what [`ModelProposals`](crate::create::ModelProposals) keeps and the
/// job's notes say. Absent when the decode is off.
#[derive(Clone, Debug, PartialEq)]
pub struct JointReport {
    /// The settings.
    pub cfg: JointCfg,
    /// The hypotheses dropped as repeats, in the confidence head's order.
    pub replaced: Vec<usize>,
    /// Per new start, after the kept ones in the starts: the hypothesis whose row it takes and its probability.
    pub added: Vec<(usize, f64)>,
    /// Nodes the search popped.
    pub expanded: usize,
    /// Whether the node cap ([`MAX_NODES`]) ended the search before it found every start it wanted.
    pub capped: bool,
    /// Choices skipped because their row did not decode.
    pub undecodable: usize,
}

impl JointReport {
    /// The job's notes: one line naming the decode and what it did, and one when the cap ended the search.
    #[must_use]
    pub fn notes(&self, model: &str) -> Vec<String> {
        let list = |v: Vec<String>| {
            if v.is_empty() {
                "none".to_owned()
            } else {
                v.join(", ")
            }
        };
        let mut out = vec![format!(
            "model {model}: joint decode {} (replace {}, extra {}): hypotheses replaced as repeats: {}; new starts \
             (probability, row): {}",
            self.cfg.id(),
            self.cfg.replace,
            self.cfg.extra,
            list(self.replaced.iter().map(ToString::to_string).collect()),
            list(
                self.added
                    .iter()
                    .map(|(h, p)| format!("{p:.3e} on hypothesis {h}"))
                    .collect()
            ),
        )];
        if self.capped {
            out.push(format!(
                "model {model}: the joint decode's search stopped at its cap of {MAX_NODES} nodes; the {} new starts it \
                 found stand",
                self.added.len()
            ));
        }
        out
    }
}

/// A job's model starts after the joint decode ([`starts`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Starts {
    /// Today's decoded hypotheses that stay (hypothesis, confidence, patch), in today's order.
    pub kept: Vec<(usize, f32, Patch)>,
    /// The new starts, after them.
    pub added: Vec<JointStart>,
    /// What the decode did; `None` when it is off.
    pub report: Option<JointReport>,
}

/// The joint decode on today's decoded hypotheses (`decoded`: hypothesis, confidence, patch, in descending
/// confidence, ties to the lower hypothesis, as [`Model::propose`](crate::create::Model::propose) orders them; `row(h)`
/// is hypothesis `h`'s row): the kept ones in the same order, the new starts after them, and the report. With
/// [`JointCfg::OFF`] `decoded` comes back as it is and nothing else is computed: today's decode, bit for bit.
#[must_use]
pub fn starts<'r>(
    layout: &OutputLayout,
    decoded: Vec<(usize, f32, Patch)>,
    row: impl Fn(usize) -> &'r [f32],
    hearing: &Hearing,
    cfg: JointCfg,
) -> Starts {
    if cfg.is_off() {
        return Starts {
            kept: decoded,
            added: Vec::new(),
            report: None,
        };
    }
    let d = {
        let heads: Vec<Head<'_>> = decoded
            .iter()
            .map(|(h, c, p)| Head {
                hypothesis: *h,
                confidence: *c,
                row: row(*h),
                patch: p,
            })
            .collect();
        decode_keep(layout, &heads, hearing, Reading::Scalar, cfg)
    };
    let report = JointReport {
        cfg,
        replaced: d.dropped.iter().map(|&i| decoded[i].0).collect(),
        added: d
            .added
            .iter()
            .map(|a| (a.hypothesis, a.probability))
            .collect(),
        expanded: d.expanded,
        capped: d.capped,
        undecodable: d.undecodable,
    };
    let mut slots: Vec<Option<(usize, f32, Patch)>> = decoded.into_iter().map(Some).collect();
    Starts {
        kept: d.kept.iter().filter_map(|&i| slots[i].take()).collect(),
        added: d.added,
        report: Some(report),
    }
}

#[cfg(test)]
mod tests;
