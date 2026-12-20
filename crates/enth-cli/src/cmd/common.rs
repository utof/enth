//! Pieces several commands share: resolving `--ops`/`--set`, describing changes in real units, and turning
//! descriptors into output objects.

use std::collections::BTreeMap;

use enth_analysis::{Descriptors, Feature};
use enth_params::{ParamSpec, Scale, Unit};
use enth_patch::addr::ModSource;
use enth_patch::catalogue::ModuleKind;
use enth_patch::{Op, ParamAddr, Patch, apply, apply_all, wire};
use serde_json::Value;

use crate::cli::Edits;
use crate::error::{self, CliError, Ctx};
use crate::out::round4;
use crate::schema::{
    ChangeOut, DescribeOut, DetuneOut, EnvelopeOut, FilterSweepOut, LoudnessOut, ModulationOut,
    PerfOut, PitchOut, Reading, SpectrumOut, TonalOut, TremoloOut, ids,
};

/// A parameter value as a unit string with 4 significant digits (`1.2kHz`, `40ms`, `saw`, `on`).
pub fn show(spec: Option<&ParamSpec>, v: f32) -> String {
    match spec {
        Some(s) => s.display_rounded(v, 4).to_string(),
        None => round4(f64::from(v)).to_string(),
    }
}

fn depth_text(d: f32) -> String {
    format!("{}%", round4(f64::from(d)))
}

/// The text of an `--ops` argument: inline, `@file`, or `-` for stdin.
fn ops_text(src: &str, stdin: &str) -> Result<String, CliError> {
    let s = src.trim();
    if s == "-" {
        return Ok(stdin.to_owned());
    }
    if let Some(path) = s.strip_prefix('@') {
        let bytes = crate::patchio::read_bytes(std::path::Path::new(path))?;
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    Ok(s.to_owned())
}

/// Applied edits: the ops in order, the patch after them, and the ops that undo them.
pub struct Edited {
    /// The ops applied, resolved.
    pub ops: Vec<Op>,
    /// The patch after them.
    pub after: Patch,
    /// The inverse transaction (apply to `after` to get the original back).
    pub inverse: Vec<Op>,
}

impl Edited {
    /// The applied ops, in exact wire form.
    pub fn ops_json(&self, before: &Patch) -> Vec<Value> {
        as_array(wire::to_json(before, &self.ops))
    }

    /// The inverse ops, in exact wire form.
    pub fn inverse_json(&self) -> Vec<Value> {
        as_array(wire::to_json(&self.after, &self.inverse))
    }
}

/// A JSON array's elements.
pub fn as_array(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        other => vec![other],
    }
}

/// Resolve `--ops` (first) and `--set` (then) against `patch` and apply them as one transaction.
pub fn resolve_edits(patch: &Patch, edits: &Edits, stdin: &str) -> Result<Edited, CliError> {
    let mut scratch = patch.clone();
    let mut ops: Vec<Op> = Vec::new();
    if let Some(src) = &edits.ops {
        let text = ops_text(src, stdin)?;
        let parsed = wire::resolve_str(&scratch, &text).map_err(|inv| {
            error::from_invalid(
                &inv,
                Ctx {
                    patch: Some(&scratch),
                    ..Ctx::default()
                },
            )
        })?;
        apply_all(&mut scratch, &parsed).map_err(|e| {
            error::from_patch_error(&format!("ops[{}]", e.index), &e.error, Ctx::default())
        })?;
        ops.extend(parsed);
    }
    if !edits.set.is_empty() {
        let pairs = edits.set.join(",");
        let parsed = wire::set_ops(&scratch, &pairs).map_err(|inv| {
            error::from_invalid(
                &inv,
                Ctx {
                    patch: Some(&scratch),
                    set_pairs: &edits.set,
                    ..Ctx::default()
                },
            )
        })?;
        apply_all(&mut scratch, &parsed).map_err(|e| {
            error::from_patch_error(&format!("set[{}]", e.index), &e.error, Ctx::default())
        })?;
        ops.extend(parsed);
    }
    let mut after = patch.clone();
    let inverse = apply_all(&mut after, &ops).map_err(|e| {
        error::from_patch_error(&format!("ops[{}]", e.index), &e.error, Ctx::default())
    })?;
    Ok(Edited {
        ops,
        after,
        inverse,
    })
}

/// `changes` for `apply` and `step` (lane CLQ): a route's `means` describes the patch at that point in the op list,
/// so where the patch after every op (`after`) says something else (a later op set the destination, or removed or
/// re-routed the route), it says so, and points at `ranges`, which is computed on `after`.
pub fn mark_stale(mut changes: Vec<ChangeOut>, after: &Patch) -> Vec<ChangeOut> {
    for c in &mut changes {
        let Some(means) = c.means.take() else {
            continue;
        };
        let now = after
            .routes
            .iter()
            .find(|r| format!("{} -> {}", r.src, r.dst) == c.target);
        c.means = Some(match now {
            Some(r) if route_means(after, &r.src, &r.dst, r.depth).as_ref() == Some(&means) => {
                means
            }
            Some(_) => format!(
                "at this point in the op list: {means}; `ranges` has the route after every op"
            ),
            None => format!("at this point in the op list: {means}; a later op removed the route"),
        });
    }
    changes
}

/// What each op changes, in real units, applied in order from `before`.
pub fn changes(before: &Patch, ops: &[Op]) -> Vec<ChangeOut> {
    let mut p = before.clone();
    let mut out = Vec::with_capacity(ops.len());
    for op in ops {
        out.push(change(&p, op));
        let _ = apply(&mut p, op);
    }
    out
}

/// The range a source swings over, and how to say "at its full swing": envelopes, velocity, the mod wheel and
/// macros run 0 to 1, an LFO or an MSEG -1 to 1 when bipolar (lane CLQ: an MSEG's `polarity` was not read before),
/// `key` is `(note - 60) / 120`.
fn source_swing(p: &Patch, src: &ModSource) -> (f64, String) {
    match src {
        ModSource::Module(id) => match (p.find(id), super::ranges::bipolar(p, id)) {
            (_, Some(true)) => (-1.0, format!("as {id} swings -1 to 1 (bipolar)")),
            (Some((_, m)), Some(false)) if m.kind == ModuleKind::Lfo => {
                (0.0, format!("at the top of {id} (unipolar, 0 to 1)"))
            }
            _ => (0.0, format!("at full {id} (0 to 1)")),
        },
        ModSource::Key => (
            0.0,
            "at key 1.0, ten octaves above C4 (key is (note - 60) / 120)".to_owned(),
        ),
        other => (0.0, format!("at full {other} (0 to 1)")),
    }
}

/// A route's `means` with its via (lane VIA): what the route does at full via, and how the via scales it.
///
/// A via that is the route's own source (E1 of the fourth review) squares it: the route adds depth times `s²`, which
/// runs 0 to 1 whatever way the source swings, so the tail is the one-way form ("goes 300Hz -> 150.4Hz") at `s²` = 1,
/// never the source's own two-way swing (review 8, F4: it said "swings 598.6Hz..150.4Hz … as lfo1 swings -1 to 1",
/// a rise the engine never plays).
fn scaled_by(
    p: &Patch,
    src: &ModSource,
    dst: &ParamAddr,
    depth: f32,
    via: Option<&ModSource>,
) -> Option<String> {
    let Some(via) = via else {
        return route_means(p, src, dst, depth);
    };
    let means = if via == src && !p.spec(dst)?.flags.audio {
        route_means_as(
            p,
            dst,
            depth,
            (
                0.0,
                format!("at either end of {src}'s swing ({src} squared is 1)"),
            ),
        )?
    } else {
        route_means(p, src, dst, depth)?
    };
    let (lo, _) = source_swing(p, via);
    let scale = match via {
        // E1 (fourth review): the source times itself, never the other way.
        _ if via == src => format!(
            "scaled by {via} itself (the route adds depth times {via} squared): nothing at {via} = 0, the same way at either end of its swing"
        ),
        ModSource::Key => "scaled by key, (note - 60) / 120: nothing at C4, the other way below it, half at five octaves up"
            .to_owned(),
        ModSource::Timbre => {
            "scaled by timbre, which runs -1 to 1: nothing at the centre, the other way below it".to_owned()
        }
        _ if lo < 0.0 => format!(
            "scaled by {via}, which runs -1 to 1: at 0 the route adds nothing, at -1 it moves the other way"
        ),
        _ => format!("scaled by {via} (0 to 1): at 0 the route adds nothing"),
    };
    Some(format!("{scale}; at full {via}: {means}"))
}

/// The change from `a` to `b` of a parameter, as a musical interval where that is what it is.
fn interval(spec: &ParamSpec, a: f32, b: f32) -> String {
    let (a, b) = (f64::from(a), f64::from(b));
    match (spec.unit, spec.scale()) {
        (_, Some(Scale::Log)) if a > 0.0 && b > 0.0 => {
            format!(
                "{:+} oct",
                round4(enth_analysis::units::cents(b, a) / 1200.0)
            )
        }
        (Unit::Semitones | Unit::Cents | Unit::Octaves, _) => {
            format!("{:+} {}", round4(b - a), spec.unit.suffix())
        }
        _ => format!("{:+}{}", round4(b - a), spec.unit.suffix()),
    }
}

/// What a route's depth does to its destination (eval finding 2: `+12st` became 12.5 % silently): the value at
/// the source's full swing, as an interval, and the range the percentage is of. Routes move the destination's
/// normalised position by depth/100 times the source, clamped to the range (design.md §1).
pub fn route_means(p: &Patch, src: &ModSource, dst: &ParamAddr, depth: f32) -> Option<String> {
    if p.spec(dst)?.flags.audio {
        return audio_route_means(p, src, dst, depth);
    }
    route_means_as(p, dst, depth, source_swing(p, src))
}

/// [`route_means`] of a modulation (not audio) route whose source swings from `swing.0` (-1 or 0) to 1, said as
/// `swing.1`.
fn route_means_as(p: &Patch, dst: &ParamAddr, depth: f32, swing: (f64, String)) -> Option<String> {
    let spec = p.spec(dst)?;
    let base = p.value(dst)?;
    let (min, max) = (spec.min(), spec.max());
    let n0 = f64::from(spec.to_norm(base));
    let d = f64::from(depth) / 100.0;
    let at = |s: f64| spec.from_norm((n0 + d * s) as f32);
    let clamped = |s: f64| !(0.0..=1.0).contains(&(n0 + d * s));
    let (lo_src, how) = swing;
    let hi = at(1.0);
    let range = format!(
        "{}% of {dst}'s {}..{} {} range",
        round4(f64::from(depth)),
        show(Some(spec), min),
        show(Some(spec), max),
        spec.scale().map_or("linear", Scale::name)
    );
    let clip = if clamped(1.0) || (lo_src < 0.0 && clamped(lo_src)) {
        ", clamped at the end of the range"
    } else {
        ""
    };
    Some(if lo_src < 0.0 {
        let lo = at(lo_src);
        format!(
            "{dst} swings {}..{} around {} ({} / {}) {how}{clip}; {range}",
            show(Some(spec), lo),
            show(Some(spec), hi),
            show(Some(spec), base),
            interval(spec, base, lo),
            interval(spec, base, hi),
        )
    } else {
        format!(
            "{dst} goes {} -> {} ({}) {how}{clip}; {range}",
            show(Some(spec), base),
            show(Some(spec), hi),
            interval(spec, base, hi),
        )
    })
}

/// What an audio route's depth does (S2a, lane SKS): the share of the source generator's output (a sample from -1
/// to 1, before the source's level) that reaches the audio input, and what the input does with it (`docs/dsp/wt.md`):
/// `pm` bends the phase by `pm_index * pm * depth * x` radians, `am` multiplies the gain `am + depth * x`. The depth is
/// not a distance along the input's own range, so none of the modulation text applies.
fn audio_route_means(p: &Patch, src: &ModSource, dst: &ParamAddr, depth: f32) -> Option<String> {
    let value = f64::from(p.value(dst)?);
    let owner = dst.module_id()?;
    let d = f64::from(depth) / 100.0;
    let share = format!("{}% of {src}'s output", round4(f64::from(depth)));
    Some(match dst.param() {
        "pm" => {
            let index = ParamAddr::module(owner.clone(), "pm_index")
                .ok()
                .and_then(|a| p.value(&a))
                .map_or(1.0, f64::from);
            let peak = index * value / 100.0 * d.abs();
            let heard = if peak == 0.0 {
                "; nothing is heard until pm_index, pm and the depth are all above 0"
            } else {
                ""
            };
            format!(
                "{src} phase-modulates {owner}: the phase moves by up to +-{} rad as {src} swings -1 to 1 \
                 (pm_index {} x pm {}% x {share}){heard}; an audio route's depth is a share of {src}'s output, \
                 not of {dst}'s range",
                round4(peak),
                round4(index),
                round4(value),
            )
        }
        "am" => {
            let base = value / 100.0;
            let swing = d.abs();
            if base == 0.0 {
                format!(
                    "{src} ring-modulates {owner}: its gain is {share} itself, -{} to +{} as {src} swings -1 to 1, so \
                     the carrier disappears (am 0%)",
                    round4(swing),
                    round4(swing),
                )
            } else {
                format!(
                    "{src} amplitude-modulates {owner}: its gain swings {}..{} around {} as {src} swings -1 to 1 \
                     (am {}% {} {}% of {src}'s output)",
                    round4(base - swing),
                    round4(base + swing),
                    round4(base),
                    round4(value),
                    if depth < 0.0 { "-" } else { "+" },
                    round4(f64::from(depth.abs())),
                )
            }
        }
        _ => format!("{src}'s output, {share}, is added to the audio input {dst}"),
    })
}

fn change(p: &Patch, op: &Op) -> ChangeOut {
    let c = |op: &str, target: String, from: Option<String>, to: Option<String>| ChangeOut {
        op: op.to_owned(),
        target,
        from,
        to,
        means: None,
    };
    let on_off = |b: bool| if b { "on" } else { "off" }.to_owned();
    let route_depth = |src: &str, dst: &str| {
        p.routes
            .iter()
            .find(|r| r.src.to_string() == src && r.dst.to_string() == dst)
            .map(|r| depth_text(r.depth))
    };
    match op {
        Op::SetParam { addr, value } => {
            let spec = p.spec(addr);
            c(
                "set",
                addr.to_string(),
                p.value(addr).map(|v| show(spec, v)),
                Some(show(spec, *value)),
            )
        }
        Op::AddModule { at, module } => c(
            "add",
            module.id.to_string(),
            None,
            Some(format!("{} at {at}", module.kind.key())),
        ),
        Op::RemoveModule { id } => c(
            "remove",
            id.to_string(),
            p.find(id).map(|(_, m)| m.kind.key().to_owned()),
            None,
        ),
        Op::Move { id, to } => c(
            "move",
            id.to_string(),
            p.find(id).map(|(pos, _)| pos.to_string()),
            Some(to.to_string()),
        ),
        Op::InsertRoute { route, .. } => ChangeOut {
            means: route_means(p, &route.src, &route.dst, route.depth),
            ..c(
                "route",
                format!("{} -> {}", route.src, route.dst),
                None,
                Some(depth_text(route.depth)),
            )
        },
        Op::RemoveRoute { route } => c(
            "unroute",
            route.to_string(),
            route_depth(&route.src.to_string(), &route.dst.to_string()),
            None,
        ),
        Op::SetDepth { route, depth } => ChangeOut {
            means: scaled_by(
                p,
                &route.src,
                &route.dst,
                *depth,
                p.via(&route.src, &route.dst),
            ),
            ..c(
                "route",
                route.to_string(),
                route_depth(&route.src.to_string(), &route.dst.to_string()),
                Some(depth_text(*depth)),
            )
        },
        Op::SetEnabled { id, enabled } => c(
            "enable",
            id.to_string(),
            p.find(id).map(|(_, m)| on_off(m.enabled)),
            Some(on_off(*enabled)),
        ),
        Op::SetAmpEnv { id } => c(
            "amp_env",
            "voice.amp_env".to_owned(),
            Some(p.voice.amp_env.to_string()),
            Some(id.to_string()),
        ),
        Op::SetMacro { index, value } => c(
            "macro",
            format!("macro{}", index.one_based()),
            p.macros
                .get(index.get())
                .map(|m| round4(f64::from(m.value)).to_string()),
            Some(round4(f64::from(*value)).to_string()),
        ),
        Op::SetMacroName { index, name } => c(
            "macro",
            format!("macro{}.name", index.one_based()),
            p.macros.get(index.get()).and_then(|m| m.name.clone()),
            name.clone(),
        ),
        Op::SetSlot { slot, addr } => c(
            "slot",
            format!("slot{}", slot.one_based()),
            p.slots
                .get(slot.get())
                .and_then(|s| s.as_ref().map(ToString::to_string)),
            addr.as_ref().map(ToString::to_string),
        ),
        Op::SetLabel { id, label } => c(
            "label",
            id.to_string(),
            p.find(id).and_then(|(_, m)| m.label.clone()),
            label.clone(),
        ),
        Op::SetMeta { meta } => {
            let fields = [
                ("name", p.meta.name.clone(), meta.name.clone()),
                ("author", p.meta.author.clone(), meta.author.clone()),
                (
                    "description",
                    p.meta.description.clone(),
                    meta.description.clone(),
                ),
                ("tags", p.meta.tags.join(" "), meta.tags.join(" ")),
            ];
            let changed: Vec<&(&str, String, String)> =
                fields.iter().filter(|(_, a, b)| a != b).collect();
            let side = |after: bool| {
                changed
                    .iter()
                    .map(|(k, a, b)| format!("{k}: {}", if after { b } else { a }))
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            c(
                "meta",
                "meta".to_owned(),
                Some(side(false)),
                Some(side(true)),
            )
        }
        Op::SetAsset { id, asset } => {
            let state = |a: Option<&enth_patch::Asset>| {
                a.map(|a| {
                    format!(
                        "{} frames at {} Hz{}",
                        a.frames(),
                        a.rate(),
                        if a.is_present() { "" } else { ", missing" }
                    )
                })
            };
            c(
                "asset",
                id.short(),
                state(p.assets.get(id).map(AsRef::as_ref)),
                state(asset.as_deref()),
            )
        }
        Op::UseAsset { module, asset } => c(
            "use_asset",
            module.to_string(),
            p.assets.uses.get(module).map(enth_patch::AssetId::short),
            asset.as_ref().map(enth_patch::AssetId::short),
        ),
        Op::SetVia { route, via } => {
            let depth = p
                .routes
                .iter()
                .find(|r| r.src == route.src && r.dst == route.dst)
                .map(|r| r.depth);
            ChangeOut {
                means: depth.and_then(|d| scaled_by(p, &route.src, &route.dst, d, via.as_ref())),
                ..c(
                    "via",
                    route.to_string(),
                    p.via(&route.src, &route.dst).map(ToString::to_string),
                    via.as_ref().map(ToString::to_string),
                )
            }
        }
        Op::SetBendRange { semitones } => {
            let st = |r: Option<u8>| r.map(|r| format!("{r}st"));
            ChangeOut {
                means: Some(match semitones {
                    Some(r) => format!(
                        "the patch proposes that a full MIDI pitch bend means +-{r} semitones; the plugin adopts it when the patch is loaded as a preset or written by `enth rpp apply` (renders play the performance's bend_range)"
                    ),
                    None => "the patch proposes no pitch-bend range: a preset load keeps the instance's own"
                        .to_owned(),
                }),
                ..c(
                    "bend_range",
                    "bend_range".to_owned(),
                    st(p.bend_range),
                    st(*semitones),
                )
            }
        }
        other => c(other.name(), String::new(), None, None),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Descriptors
// ---------------------------------------------------------------------------------------------------------------

/// A descriptor reading for output: booleans as booleans.
pub fn reading(feature: Feature, v: f64) -> Reading {
    if feature.unit() == enth_analysis::units::Unit::Bool {
        Reading::Bool(v != 0.0)
    } else {
        Reading::Num(v)
    }
}

/// The paths every `step` echoes, whatever `--expect` names.
pub const HEADLINE: &[&str] = &[
    "pitch.note",
    "spectrum.centroid_hz",
    "envelope.attack_ms",
    "envelope.sustain_db",
    "envelope.duration_ms",
    "loudness.peak_dbfs",
    "loudness.clipping",
];

/// Every reading by path, plus `pitch.note` and `tonal.note`; null when not measured.
pub fn readings(d: &Descriptors) -> BTreeMap<String, Option<Reading>> {
    let mut m: BTreeMap<String, Option<Reading>> = Feature::ALL
        .iter()
        .map(|f| (f.path().to_owned(), d.get(*f).map(|v| reading(*f, v))))
        .collect();
    m.insert(
        "pitch.note".to_owned(),
        d.pitch.as_ref().map(|p| Reading::Text(p.note.clone())),
    );
    m.insert(
        "tonal.note".to_owned(),
        d.tonal.as_ref().map(|t| Reading::Text(t.note.clone())),
    );
    m
}

/// Why each null descriptor is null.
pub fn missing(d: &Descriptors) -> BTreeMap<String, String> {
    Feature::ALL
        .iter()
        .filter(|f| d.get(**f).is_none())
        .map(|f| {
            let why = if d.silent {
                "the sound is silent (sample peak below -80 dBFS)"
            } else {
                f.missing_reason()
            };
            (f.path().to_owned(), why.to_owned())
        })
        .collect()
}

/// The `enth.describe/2` object.
pub fn describe_out(source: &str, sample_rate: u32, perf: PerfOut, d: &Descriptors) -> DescribeOut {
    let lv = &d.loudness;
    DescribeOut {
        schema: ids::DESCRIBE.to_owned(),
        source: source.to_owned(),
        dur_s: d.dur_s,
        sample_rate,
        silent: d.silent,
        perf,
        pitch: d.pitch.as_ref().map(|p| PitchOut {
            f0_hz: p.f0_hz,
            note: p.note.clone(),
            cents_dev: p.cents_dev,
            stability: p.stability,
        }),
        tonal: d.tonal.as_ref().map(|t| TonalOut {
            f0_hz: t.f0_hz,
            note: t.note.clone(),
            cents_dev: t.cents_dev,
        }),
        envelope: d.envelope.map(|e| EnvelopeOut {
            attack_ms: e.attack_ms,
            decay_ms: e.decay_ms,
            sustain_db: e.sustain_db,
            release_ms: e.release_ms,
            duration_ms: e.duration_ms,
            ripple_db: e.ripple_db,
            beat_corrected: e.beat_corrected,
            release_extrapolated: e.release_extrapolated,
            duration_truncated: e.duration_truncated,
        }),
        spectrum: d.spectrum.map(|s| SpectrumOut {
            centroid_hz: s.centroid_hz,
            centroid_track_hz: s.centroid_track_hz.map(|t| t.to_vec()),
        }),
        noise_ratio: d.noise_ratio,
        detune: d.detune.map(|b| DetuneOut {
            beating_hz: b.beating_hz,
            depth_db: b.depth_db,
        }),
        modulation: ModulationOut {
            amp_lfo: d.modulation.amp_lfo.map(|t| TremoloOut {
                hz: t.hz,
                depth_db: t.depth_db,
            }),
            filter_sweep: d.modulation.filter_sweep.map(|s| FilterSweepOut {
                kind: s.kind.name().to_owned(),
                dir: s.dir.map(|d| d.name().to_owned()),
                ms: s.ms,
                hz: s.hz,
                depth_oct: s.depth_oct,
            }),
        },
        loudness: LoudnessOut {
            lufs_i: lv.lufs_i,
            peak_dbfs: lv.peak_dbfs,
            true_peak_dbtp: lv.true_peak_dbtp,
            clipped_pct: lv.clipped_pct,
            clipping: lv.clipping,
        },
        missing: missing(d),
    }
}
