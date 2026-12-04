//! **Owner: lane DS2.** The 15 anchors of `ds2`'s `preset` source, their projection onto layout 2, and the
//! random-subset perturbation (rule `anchors`, amendment A3).
//!
//! **The anchors** are `ds1`'s 11 (the anchor half of the preset candidates, `ds1/anchors/`, read as they are) and
//! the four S2a create templates, as byte copies taken at this freeze (`ds2/anchors/s2a-*.patch.json`, from
//! `content/templates/s2a/`), so a later retune of a template never moves `ds2` v1's samples. None is on the
//! exclusion lists (the sampler refuses to build otherwise); EVD lists the sketches and its targets, not these.
//!
//! **Projection** ([`project`]) puts a preset on template 1 the way `ds1` put one on template 0: the template with
//! every layout-2 entry the preset has copied in, the switches of the modules it has, and the routes that sit on
//! layout 2's cells. What the layout cannot hold is dropped (other modules: `osc3`, `ladder1`, `eq1`, `phaser1`, a
//! second `dist`; routes off the cells) or reset (every parameter outside the layout keeps the template's value). Six
//! things are **converted** rather than reset, because the same sound can be said on the layout:
//!
//! | The preset has | Projection writes | Exact? |
//! | --- | --- | --- |
//! | a synced LFO or MSEG (`sync` on, `beats`) | its speed at 140 BPM (the engine's default, which every render here uses) as `rate` in Hz or `length` in ms, `sync` off | yes |
//! | a unipolar LFO | the bipolar LFO at half each depth, each destination's base raised by half the depth (`n + d·u = n + d/2 + (d/2)·b`) | yes, while the base stays in range |
//! | a bipolar MSEG | the unipolar MSEG at twice each depth, each base lowered by the depth | yes, while the base stays in range |
//! | MSEG levels that do not span 0–100 % | the levels stretched to 0–100 %, each depth scaled by the span, each base moved by the offset (rule `mseg-shape`) | yes, while the base stays in range |
//! | a start phase off the quarter turns, or more than 8 MSEG points | the nearest quarter turn; the first 8 points | no (reported) |
//! | a PM route's depth, `wt1.pm` and `formant1.shift` | folded into `wt1.pm_index` (and the depths into it) and into `f1` and `f2` | yes |
//!
//! An anchor that has no `osc1` (the growl and FM templates sound through `wt1`) keeps template 1's `osc1`, which is
//! always on, as a **sine**: the quietest timbre the layout can give it. [`measure`] reports what every anchor
//! loses, in parameters and in sound (the pooled log-mel distance at the bank's reference note, in nepers; one
//! just-noticeable step is about 0.125).
//!
//! **Perturbation** ([`non_default`], [`perturb`]): the `preset` source moves a random subset of the anchor's
//! entries that differ from the template (values, choices, switches, routes), `k` uniform over 1 to their count; a
//! continuous value by a normal step of σ (0.05–0.2, one per sample) in the normalised domain, within its row's
//! range; a choice to another of its items (a symmetric LFO's phase to 0 or 90°); a switch flipped; a route removed
//! with 25 %, else its depth moved by σ (a PM route's depth is fixed, so it is kept or removed). Then every rule
//! applies (`sampler::apply_rules`), as for the other sources.
#![allow(
    clippy::disallowed_methods,
    reason = "tooling: renders and measures; the arithmetic goes through libm"
)]

use enth_challenge::random::v2::{GAUGES, PARAMS, Range};
use enth_dsp::util::math;
use enth_dsp::util::rng::Rng;
use enth_patch::catalogue::Beats;
use enth_patch::{ModSource, ModuleId, ParamAddr, Patch, file};
use enth_render::Performance;
use enth_solver::nearest::REF_NOTE;
use enth_solver::propose::decode::{OutputLayout, PM_DEPTH};

use super::sampler::{
    ANCHOR_BPM, MSEG_LENGTH_CAP_MS, depth_step, enable, key_of, round_entries, set, set_route,
};
use crate::ds1::anchors::{FILES as DS1_FILES, embedding, sha256_hex};

/// The four S2a create templates, as frozen byte copies: `(stem, bytes)`. The stems are the templates' own.
pub const S2A_FILES: [(&str, &str); 4] = [
    ("fm_bass", include_str!("anchors/s2a-fm_bass.patch.json")),
    ("growl", include_str!("anchors/s2a-growl.patch.json")),
    ("reese", include_str!("anchors/s2a-reese.patch.json")),
    ("wobble", include_str!("anchors/s2a-wobble.patch.json")),
];

/// The new kinds an anchor can have, in `v2::KINDS`' terms (`mseg1` counts when routed).
pub const KIND_IDS: [&str; 7] = [
    "dist1", "wt1", "ott1", "mseg1", "chorus1", "comb1", "formant1",
];

/// One anchor: the preset and its projection onto layout 2.
#[derive(Clone, Debug)]
pub struct Anchor {
    /// The file stem (`warm-reese`, `growl`).
    pub stem: &'static str,
    /// Where it comes from: `ds1` or `s2a`.
    pub origin: &'static str,
    /// The preset's `meta.name`.
    pub name: String,
    /// SHA-256 of the file's bytes, lowercase hex.
    pub sha256: String,
    /// The preset as saved.
    pub original: Patch,
    /// The preset projected onto layout 2.
    pub projected: Patch,
    /// What projection converted, dropped or could not hold, in words.
    pub notes: Vec<String>,
}

impl Anchor {
    /// The new kinds the projected anchor has (switched on, or for `mseg1` routed).
    pub fn kinds(&self) -> Vec<&'static str> {
        kinds_on(&self.projected)
    }
}

/// The new kinds `p` has: each of [`KIND_IDS`] switched on, `mseg1` when a route leaves it.
pub fn kinds_on(p: &Patch) -> Vec<&'static str> {
    KIND_IDS
        .iter()
        .copied()
        .filter(|id| {
            if *id == "mseg1" {
                p.routes.iter().any(|r| r.src.to_string() == "mseg1")
            } else {
                ModuleId::new(id)
                    .ok()
                    .and_then(|m| p.find(&m).map(|(_, x)| x.enabled))
                    .unwrap_or(false)
            }
        })
        .collect()
}

/// The 15 anchors, projected onto `layout`.
///
/// # Errors
/// A file that does not load or project.
pub fn load(layout: &OutputLayout) -> Result<Vec<Anchor>, String> {
    DS1_FILES
        .iter()
        .map(|(s, t)| (*s, *t, "ds1"))
        .chain(S2A_FILES.iter().map(|(s, t)| (*s, *t, "s2a")))
        .map(|(stem, text, origin)| {
            let loaded =
                file::load(text).map_err(|e| format!("anchor {stem} does not load: {e}"))?;
            let original = loaded.patch;
            let (mut projected, notes) =
                project(layout, &original).map_err(|e| format!("anchor {stem}: {e}"))?;
            // Rule `rounding` on the anchor itself, so a perturbation moves only what it draws: the converted
            // values (a speed at 140 BPM, a moved base, a scaled depth) to 3 significant digits and 5 % steps.
            round_entries(&mut projected, layout).map_err(|e| format!("anchor {stem}: {e}"))?;
            let depths: Vec<(ModSource, ParamAddr, f32)> = projected
                .routes
                .iter()
                .filter(|r| depth_step(r.depth) != r.depth)
                .map(|r| (r.src.clone(), r.dst.clone(), depth_step(r.depth)))
                .collect();
            for (s, d, depth) in depths {
                set_route(&mut projected, &s, &d, Some(depth))
                    .map_err(|e| format!("anchor {stem}: {e}"))?;
            }
            Ok(Anchor {
                stem,
                origin,
                name: original.meta.name.clone(),
                sha256: sha256_hex(text.as_bytes()),
                original,
                projected,
                notes,
            })
        })
        .collect()
}

fn op_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn pa(s: &str) -> Result<ParamAddr, String> {
    s.parse().map_err(|e| format!("{s}: {e:?}"))
}

fn val(p: &Patch, a: &str) -> Option<f32> {
    p.value(&a.parse().ok()?)
}

fn has_module(p: &Patch, id: &str) -> bool {
    ModuleId::new(id).is_ok_and(|m| p.find(&m).is_some())
}

fn kind_of(p: &Patch, id: &ModuleId) -> Option<enth_patch::ModuleKind> {
    p.find(id).map(|(_, m)| m.kind)
}

/// The length of a `Beats` item at [`ANCHOR_BPM`], in ms.
fn beats_ms(beats: f32) -> Option<f64> {
    let b = Beats::from_value(beats)?;
    let (num, den) = b.length();
    Some(60_000.0 / ANCHOR_BPM * f64::from(num) / f64::from(den))
}

/// A route on `p` whose depth moved: each destination of `src`'s routes gets `shift(depth)` added to its base, in
/// the normalised domain, and the depth becomes `scale · depth`. Returns whether every base stayed in range.
fn rescale_source(
    p: &mut Patch,
    src: &str,
    scale: f32,
    shift: &dyn Fn(f32) -> f32,
) -> Result<bool, String> {
    let mine: Vec<(ModSource, ParamAddr, f32)> = p
        .routes
        .iter()
        .filter(|r| r.src.to_string() == src)
        .map(|r| (r.src.clone(), r.dst.clone(), r.depth))
        .collect();
    let mut exact = true;
    for (s, d, depth) in mine {
        let spec = p.spec(&d).ok_or_else(|| format!("no {d}"))?;
        let n = spec.to_norm(p.value(&d).unwrap_or(spec.default)) + shift(depth);
        if !(0.0..=1.0).contains(&n) {
            exact = false;
        }
        set(p, &d, spec.from_norm(n.clamp(0.0, 1.0))).map_err(op_err)?;
        let new = (scale * depth).clamp(-100.0, 100.0);
        if new != scale * depth {
            exact = false;
        }
        set_route(p, &s, &d, Some(new)).map_err(op_err)?;
    }
    Ok(exact)
}

/// `patch` projected onto layout 2, with what projection did in words (see the module docs).
///
/// # Errors
/// An op that fails (a value template 1's catalogue refuses).
pub fn project(layout: &OutputLayout, patch: &Patch) -> Result<(Patch, Vec<String>), String> {
    let mut notes = Vec::new();
    let template = layout.template();
    let mut p = template.clone();
    let same_kind = |id: &ModuleId| matches!((kind_of(patch, id), kind_of(template, id)), (Some(a), Some(b)) if a == b);
    // The layout's entries the preset has, on modules of the same kind.
    for e in layout.continuous().iter().chain(layout.categorical()) {
        let Some(id) = e.addr.module_id() else {
            if let Some(v) = patch.value(&e.addr) {
                set(&mut p, &e.addr, e.spec.clamp(v)).map_err(op_err)?;
            }
            continue;
        };
        if !same_kind(id) {
            continue;
        }
        let Some(mut v) = patch.value(&e.addr) else {
            continue;
        };
        if !e.choices.is_empty() && e.item_of(v).is_none() {
            let a = e.addr.to_string();
            let snapped = if key_of(&a) == "phase" {
                (v / 90.0).round() * 90.0 % 360.0
            } else {
                // A whole-number choice past its list (more than 8 MSEG points): the nearest listed value.
                e.choices
                    .iter()
                    .copied()
                    .min_by(|x, y| (x - v).abs().total_cmp(&(y - v).abs()))
                    .unwrap_or(e.template)
            };
            notes.push(format!("{a}: {v} -> {snapped} (the layout's choices)"));
            v = snapped;
        }
        set(&mut p, &e.addr, e.spec.clamp(v)).map_err(op_err)?;
    }
    // Switches of the modules the preset has.
    for e in layout.enables() {
        let on = patch.find(&e.id).is_some_and(|(_, m)| m.enabled) && same_kind(&e.id);
        if on {
            enable(&mut p, &e.id, true).map_err(op_err)?;
        }
    }
    for (_, m) in patch.modules() {
        if !has_module(template, m.id.as_str()) || !same_kind(&m.id) {
            notes.push(format!(
                "dropped module {} ({:?}, {})",
                m.id,
                m.kind,
                if m.enabled { "on" } else { "off" }
            ));
        } else if !m.enabled && !layout.enables().iter().any(|e| e.id == m.id) {
            notes.push(format!(
                "{} is off in the preset; template 1 has it on",
                m.id
            ));
        }
    }
    if !has_module(patch, "osc1") {
        set(&mut p, &pa("osc1.wave")?, 0.0).map_err(op_err)?;
        notes.push("no osc1: template 1's osc1 (always on) as a sine".to_owned());
    }
    // Speeds: a synced LFO or MSEG at 140 BPM.
    for (id, key) in [("lfo1", "rate"), ("lfo2", "rate"), ("mseg1", "length")] {
        let mid = ModuleId::new(id).map_err(|e| format!("{e:?}"))?;
        if !same_kind(&mid) || val(patch, &format!("{id}.sync")) != Some(1.0) {
            continue;
        }
        let Some(ms) = val(patch, &format!("{id}.beats")).and_then(beats_ms) else {
            continue;
        };
        let v = if key == "rate" { 1000.0 / ms } else { ms } as f32;
        set(&mut p, &pa(&format!("{id}.{key}"))?, v).map_err(op_err)?;
        notes.push(format!("{id}: synced -> {key} {v:.3} at {ANCHOR_BPM} BPM"));
    }
    // Routes on the cells, PM depth and wt1.pm folded into pm_index.
    let cells: Vec<(ModSource, ParamAddr, Option<f32>)> = layout
        .routes()
        .iter()
        .map(|c| (c.src.clone(), c.dst.clone(), None))
        .chain(
            layout
                .audio()
                .iter()
                .map(|a| (a.cell.src.clone(), a.cell.dst.clone(), a.fixed_depth)),
        )
        .collect();
    let trim = val(patch, "wt1.pm").unwrap_or(100.0) / 100.0;
    let mut pm_fold: Option<f32> = None;
    for r in &patch.routes {
        let cell = cells.iter().find(|(s, d, _)| *s == r.src && *d == r.dst);
        let src_ok = match &r.src {
            ModSource::Module(id) => same_kind(id),
            _ => true,
        };
        let dst_ok = r.dst.module_id().is_none_or(same_kind);
        match cell {
            Some((s, d, fixed)) if r.depth != 0.0 && src_ok && dst_ok => {
                let depth = match fixed {
                    Some(f) => {
                        pm_fold = Some(r.depth / 100.0 * trim);
                        *f
                    }
                    None => r.depth,
                };
                set_route(&mut p, s, d, Some(depth)).map_err(op_err)?;
            }
            _ => notes.push(format!("dropped route {}->{} {}", r.src, r.dst, r.depth)),
        }
    }
    if let Some(f) = pm_fold.filter(|f| *f != 1.0) {
        let a = pa("wt1.pm_index")?;
        let v = val(&p, "wt1.pm_index").unwrap_or(1.0);
        set(&mut p, &a, (v * f).clamp(0.0, 10.0)).map_err(op_err)?;
        let into: Vec<(ModSource, f32)> = p
            .routes
            .iter()
            .filter(|r| r.dst == a)
            .map(|r| (r.src.clone(), depth_step(r.depth * f)))
            .collect();
        for (s, d) in into {
            set_route(&mut p, &s, &a, Some(d)).map_err(op_err)?;
        }
        notes.push(format!(
            "PM depth and wt1.pm ({f:.3}) folded into wt1.pm_index"
        ));
    }
    // A unipolar LFO: bipolar at half the depth, the base raised by half.
    for id in ["lfo1", "lfo2"] {
        if val(patch, &format!("{id}.polarity")) == Some(1.0) {
            let exact = rescale_source(&mut p, id, 0.5, &|d| d / 200.0)?;
            notes.push(format!(
                "{id}: unipolar -> bipolar at half depth, bases raised{}",
                if exact { "" } else { " (a base clipped)" }
            ));
        }
    }
    // The MSEG: bipolar to unipolar, levels stretched to 0-100 %, at most 8 points, time1 at 0, the length cap.
    if same_kind(&ModuleId::new("mseg1").map_err(|e| format!("{e:?}"))?) {
        if val(patch, "mseg1.polarity") == Some(0.0) {
            let exact = rescale_source(&mut p, "mseg1", 2.0, &|d| -d / 100.0)?;
            notes.push(format!(
                "mseg1: bipolar -> unipolar at twice the depth{}",
                if exact { "" } else { " (a base clipped)" }
            ));
        }
        let n = val(&p, "mseg1.points").unwrap_or(2.0).round() as usize;
        let levels: Vec<f32> = (1..=n.min(8))
            .filter_map(|i| val(&p, &format!("mseg1.level{i}")))
            .collect();
        let lo = levels.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = levels.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        if hi > lo && (lo > 0.0 || hi < 100.0) {
            for i in 1..=n.min(8) {
                let a = format!("mseg1.level{i}");
                let l = val(&p, &a).unwrap_or(0.0);
                set(&mut p, &pa(&a)?, (100.0 * (l - lo) / (hi - lo)).round()).map_err(op_err)?;
            }
            let span = (hi - lo) / 100.0;
            let exact = rescale_source(&mut p, "mseg1", span, &|d| d / 100.0 * lo / 100.0)?;
            notes.push(format!(
                "mseg1: levels {lo}-{hi} stretched to 0-100, depths x{span:.2}{}",
                if exact { "" } else { " (a base clipped)" }
            ));
        }
        if val(patch, "mseg1.time1").is_some_and(|t| t != 0.0) {
            notes.push("mseg1.time1 reset to 0".to_owned());
        }
        if let Some(len) = val(&p, "mseg1.length")
            && len > MSEG_LENGTH_CAP_MS
        {
            set(&mut p, &pa("mseg1.length")?, MSEG_LENGTH_CAP_MS).map_err(op_err)?;
            notes.push(format!(
                "mseg1.length {len} capped at {MSEG_LENGTH_CAP_MS} ms"
            ));
        }
    }
    // formant1.shift moves both peaks: fold it into f1 and f2.
    if let Some(shift) = val(patch, "formant1.shift").filter(|s| *s != 0.0)
        && same_kind(&ModuleId::new("formant1").map_err(|e| format!("{e:?}"))?)
    {
        for a in ["formant1.f1", "formant1.f2"] {
            let addr = pa(a)?;
            let spec = p.spec(&addr).ok_or("formant")?;
            let v = val(&p, a).unwrap_or(spec.default);
            let moved = (f64::from(v) * math::pow(2.0, f64::from(shift) / 12.0)) as f32;
            set(&mut p, &addr, spec.clamp(moved)).map_err(op_err)?;
        }
        notes.push(format!("formant1.shift {shift} st folded into f1 and f2"));
    }
    // The gauges that stay at template 1's value although the preset set them.
    for g in &GAUGES {
        let module = g.addr.split('.').next().unwrap_or("");
        if !has_module(patch, module) || matches!(g.addr, "wt1.pm" | "formant1.shift") {
            continue;
        }
        if let Some(v) = val(patch, g.addr).filter(|v| *v != g.value) {
            let folded = matches!(g.addr, "mseg1.sync" | "mseg1.beats" | "mseg1.polarity");
            if !folded {
                notes.push(format!("{}: {v} -> {} (a gauge)", g.addr, g.value));
            }
        }
    }
    // The context entry: the preset's own tuning within the entry's range.
    if let Some(v) = val(patch, "osc1.fine") {
        set(&mut p, &pa("osc1.fine")?, v.clamp(-50.0, 50.0)).map_err(op_err)?;
    }
    enth_patch::validate::validate(&p).map_err(|e| format!("{e:?}"))?;
    Ok((p, notes))
}

/// One entry of a projected anchor that differs from the template: what the perturbation may move.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// A continuous entry (its index in `layout.continuous()`).
    Value(usize),
    /// A categorical group (its index in `layout.categorical()`).
    Choice(usize),
    /// A structure switch (its index in `layout.enables()`).
    Switch(usize),
    /// A present route: control or audio, and whether its depth is fixed.
    Route(ModSource, ParamAddr, bool),
}

/// The entries of `p` that differ from the layout's template (rule `anchors`: what a perturbation draws from).
pub fn non_default(layout: &OutputLayout, p: &Patch) -> Vec<Entry> {
    let mut out = Vec::new();
    for (i, e) in layout.continuous().iter().enumerate() {
        if p.value(&e.addr).is_some_and(|v| v != e.template) {
            out.push(Entry::Value(i));
        }
    }
    for (i, e) in layout.categorical().iter().enumerate() {
        if p.value(&e.addr).is_some_and(|v| v != e.template) {
            out.push(Entry::Choice(i));
        }
    }
    let t = layout.template();
    for (i, e) in layout.enables().iter().enumerate() {
        let on = |q: &Patch| q.find(&e.id).is_some_and(|(_, m)| m.enabled);
        if on(p) != on(t) {
            out.push(Entry::Switch(i));
        }
    }
    for r in &p.routes {
        let fixed = layout
            .audio()
            .iter()
            .any(|a| a.cell.src == r.src && a.cell.dst == r.dst && a.fixed_depth.is_some());
        out.push(Entry::Route(r.src.clone(), r.dst.clone(), fixed));
    }
    out
}

fn gauss(r: &mut Rng) -> f64 {
    let u1 = 1.0 - r.unit_f64();
    let u2 = r.unit_f64();
    (-2.0 * math::log(u1)).sqrt() * math::cos(2.0 * std::f64::consts::PI * u2)
}

/// Move one non-default entry of `p` (see the module docs).
///
/// # Errors
/// An op that fails.
pub fn perturb(
    layout: &OutputLayout,
    p: &mut Patch,
    entry: &Entry,
    sigma: f64,
    r: &mut Rng,
) -> Result<(), super::sampler::DrawError> {
    match entry {
        Entry::Value(i) => {
            let e = &layout.continuous()[*i];
            let a = e.addr.to_string();
            let n = f64::from(e.spec.to_norm(p.value(&e.addr).unwrap_or(e.template)));
            let moved = e
                .spec
                .from_norm((n + sigma * gauss(r)).clamp(0.0, 1.0) as f32);
            let row = PARAMS.iter().find(|row| row.addr == a);
            let v = match row.map(|row| row.range) {
                Some(Range::Whole(lo, hi)) => moved.round().clamp(f32::from(lo), f32::from(hi)),
                Some(Range::Span(lo, hi)) => {
                    super::sampler::sig3(moved.clamp(lo, hi)).clamp(lo, hi)
                }
                _ => super::sampler::sig3(moved),
            };
            set(p, &e.addr, e.spec.clamp(v))
        }
        Entry::Choice(i) => {
            let e = &layout.categorical()[*i];
            let a = e.addr.to_string();
            let now = p.value(&e.addr).unwrap_or(e.template);
            let mut items: Vec<f32> = e.choices.iter().copied().filter(|c| *c != now).collect();
            if key_of(&a) == "phase" {
                let shape = p
                    .value(
                        &a.replace("phase", "shape").parse().map_err(|_| {
                            super::sampler::DrawError::Ops(format!("{a}: no shape"))
                        })?,
                    )
                    .unwrap_or(0.0);
                if !(shape == 2.0 || shape == 3.0) {
                    items.retain(|c| *c < 180.0);
                }
            } else if key_of(&a) == "shape" {
                // The two random shapes follow the render seed (never drawn, as generator v1).
                items.retain(|c| *c < 5.0);
            }
            if items.is_empty() {
                return Ok(());
            }
            let v = items[r.below(items.len() as u64) as usize];
            set(p, &e.addr, v)
        }
        Entry::Switch(i) => {
            let e = &layout.enables()[*i];
            let on = p.find(&e.id).is_some_and(|(_, m)| m.enabled);
            enable(p, &e.id, !on)
        }
        Entry::Route(src, dst, fixed) => {
            let now = p
                .routes
                .iter()
                .find(|x| &x.src == src && &x.dst == dst)
                .map(|x| x.depth);
            let Some(d) = now else { return Ok(()) };
            if r.below(4) == 0 {
                return set_route(p, src, dst, None);
            }
            if *fixed {
                return set_route(p, src, dst, Some(PM_DEPTH));
            }
            let n = f64::from(f32::midpoint(d / 100.0, 1.0));
            let n = (n + sigma * gauss(r)).clamp(0.0, 1.0);
            set_route(
                p,
                src,
                dst,
                Some(depth_step(((2.0 * n - 1.0) * 100.0) as f32)),
            )
        }
    }
}

/// What projecting one anchor changes, in sound: the pooled log-mel distance (nepers) between the preset and its
/// projection at the bank's reference performance (C3, velocity 0.8, held 1 s of 2 s, 48 kHz).
pub fn nepers(original: &Patch, projected: &Patch) -> Option<f64> {
    let perf = reference();
    match (
        embedding(original, &perf, 48_000),
        embedding(projected, &perf, 48_000),
    ) {
        (Some(x), Some(y)) => x.distance(&y),
        _ => None,
    }
}

/// The bank's reference performance (as `ds1 anchors`).
pub fn reference() -> Performance {
    Performance::note(REF_NOTE, 0.8, 1.0, 2.0)
}

/// Every parameter outside the layout whose projected value differs from the preset's, as `addr: from -> to`
/// (`osc1.fine` aside: the sampler draws it).
pub fn resets(layout: &OutputLayout, a: &Anchor) -> Vec<String> {
    let in_layout = |addr: &ParamAddr| {
        layout
            .continuous()
            .iter()
            .chain(layout.categorical())
            .any(|e| &e.addr == addr)
    };
    let mut out = Vec::new();
    for (_, m) in a.original.modules() {
        if a.projected.find(&m.id).is_none() {
            continue;
        }
        for spec in m.kind.params() {
            let Ok(addr) = ParamAddr::module(m.id.clone(), spec.key) else {
                continue;
            };
            if in_layout(&addr) || addr.to_string() == "osc1.fine" {
                continue;
            }
            if let (Some(from), Some(to)) = (a.original.value(&addr), a.projected.value(&addr))
                && from != to
            {
                out.push(format!("{addr}: {from} -> {to}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use enth_patch::{Op, apply};

    use super::*;

    fn op(p: &mut Patch, o: Op) {
        apply(p, o).unwrap();
    }

    #[test]
    fn the_fifteen_anchors_load_and_project_onto_layout_2() {
        let l = OutputLayout::v2();
        let anchors = load(&l).unwrap();
        assert_eq!(anchors.len(), 15);
        let mods = |p: &Patch| {
            p.modules()
                .map(|(s, m)| (s, m.id.clone(), m.kind))
                .collect::<Vec<_>>()
        };
        for a in &anchors {
            assert_eq!(mods(&a.projected), mods(l.template()), "{}", a.stem);
            // Only cell routes survive, and a PM route's depth is 100.
            for r in &a.projected.routes {
                let control = l.routes().iter().any(|c| c.src == r.src && c.dst == r.dst);
                let audio = l
                    .audio()
                    .iter()
                    .find(|c| c.cell.src == r.src && c.cell.dst == r.dst);
                assert!(
                    control || audio.is_some(),
                    "{}: {}->{}",
                    a.stem,
                    r.src,
                    r.dst
                );
                if let Some(f) = audio.and_then(|c| c.fixed_depth) {
                    assert_eq!(r.depth, f, "{}", a.stem);
                }
            }
            // Every choice is on its list (encode refuses a phase off the quarter turns).
            for e in l.categorical() {
                let v = a.projected.value(&e.addr).unwrap();
                assert!(e.item_of(v).is_some(), "{}: {} = {v}", a.stem, e.addr);
            }
        }
        let s2a: Vec<&Anchor> = anchors.iter().filter(|a| a.origin == "s2a").collect();
        assert_eq!(s2a.len(), 4);
    }

    #[test]
    fn projection_converts_what_the_layout_can_say() {
        let l = OutputLayout::v2();
        let anchors = load(&l).unwrap();
        let get = |stem: &str| anchors.iter().find(|a| a.stem == stem).unwrap();
        // The wobble template: a synced unipolar sine at 270 degrees becomes an eighth at 140 BPM, bipolar at half
        // depth with the cutoff's base raised.
        let w = get("wobble");
        let rate = val(&w.projected, "lfo1.rate").unwrap();
        assert!(
            (rate - 1000.0 / (60_000.0 / 140.0 / 2.0) as f32).abs() < 0.01,
            "{rate}"
        );
        let depth = w.projected.routes[0].depth;
        assert_eq!(depth.abs(), 25.0, "{:?}", w.projected.routes);
        assert!(
            w.notes.iter().any(|n| n.contains("unipolar")),
            "{:?}",
            w.notes
        );
        // The growl template: a synced MSEG becomes a length, its levels stretched to 0-100, the second dist and
        // the eq dropped, osc1 a sine.
        let g = get("growl");
        let len = val(&g.projected, "mseg1.length").unwrap();
        assert!((len - 60_000.0 / 140.0).abs() < 0.5, "{len}");
        assert_eq!(val(&g.projected, "mseg1.level1"), Some(0.0));
        assert!(g.notes.iter().any(|n| n.contains("dist2")), "{:?}", g.notes);
        assert_eq!(val(&g.projected, "osc1.wave"), Some(0.0));
        assert!(kinds_on(&g.projected).contains(&"mseg1"));
        // Projecting twice changes nothing.
        for a in &anchors {
            let (again, _) = project(&l, &a.projected).unwrap();
            assert_eq!(again.routes.len(), a.projected.routes.len(), "{}", a.stem);
        }
    }

    #[test]
    fn non_default_lists_what_differs_from_the_template() {
        let l = OutputLayout::v2();
        assert_eq!(non_default(&l, l.template()), Vec::new());
        let mut p = l.template().clone();
        op(
            &mut p,
            Op::SetParam {
                addr: "filter1.cutoff".parse().unwrap(),
                value: 500.0,
            },
        );
        op(
            &mut p,
            Op::SetEnabled {
                id: ModuleId::new("dist1").unwrap(),
                enabled: true,
            },
        );
        let e = non_default(&l, &p);
        assert_eq!(e.len(), 2, "{e:?}");
        assert!(matches!(e[1], Entry::Switch(_)));
    }
}
