//! **Lane JDG (2026-12-15).** What a patch's own parameters say about the pitches it plays, read before any estimate
//! from its sound (docs/agent-cli.md, "Judging a patch in a phrase"):
//!
//! - its **layers**: every audible pitched generator (one with `semi` and `fine`) and where it plays against the
//!   played note, `semi · 100 + fine` cents (a sub oscillator: −1200);
//! - everything else that moves a note's pitch: the voice's mode and glide, and every route into a generator's
//!   `semi` or `fine` with its source's settings (a vibrato LFO's rate and shape, an envelope's times, a macro's
//!   value).
//!
//! Two patches with the same tuning play the same notes from the same performance, whatever their filters, drive or
//! levels do to the spectrum: so a candidate whose tuning is the reference's is never rejected for its notes, and
//! the pitch estimate only decides for a candidate whose own patch moves them. The layers also explain a harmonic
//! family under the played notes: a sub layer an octave under makes one at half the notes' pitch.

use enth_patch::catalogue::VoiceParam;
use enth_patch::{ModSource, Patch, Section};

/// A parameter key that moves a generator's pitch.
const KEYS: [&str; 2] = ["semi", "fine"];
/// Layers within this many cents of a simple ratio count as on it (the notes guard's own bound).
const SNAP_CENTS: f64 = 20.0;
/// The largest denominator a layer's ratio is snapped to.
const MAX_DEN: u32 = 8;

/// One audible pitched generator.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The generator's id.
    pub id: String,
    /// Where it plays against the played note (cents).
    pub cents: f64,
}

/// A patch's tuning: its layers and what else moves its pitch.
#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    /// The audible pitched generators, in patch order.
    pub layers: Vec<Layer>,
    /// Every pitched generator's tuning, audible or not, as `(address, value)`: what the differences name.
    values: Vec<(String, f64)>,
    /// What else moves a pitch, one line each: the voice's glide (when it glides) and the pitch routes.
    movers: Vec<String>,
}

/// Whether a generator's sound can be heard: enabled, and its `level` above 0 or moved by a route (a generator
/// without a `level` is heard when enabled).
fn audible(p: &Patch, m: &enth_patch::ModuleInstance) -> bool {
    if !m.enabled {
        return false;
    }
    match m.get("level") {
        None => true,
        Some(l) if l > 0.0 => true,
        Some(_) => p
            .routes
            .iter()
            .any(|r| r.dst.module_id() == Some(&m.id) && r.dst.param() == "level" && r.depth > 0.0),
    }
}

fn source_settings(p: &Patch, src: &ModSource) -> String {
    match src {
        ModSource::Module(id) => match p.find(id) {
            Some((_, m)) => format!(
                "{} {:?}{}",
                m.kind.spec().key,
                m.values,
                if m.enabled { "" } else { " off" }
            ),
            None => "missing".to_owned(),
        },
        ModSource::Macro(i) => format!("value {}", p.macros[i.get()].value),
        // Played sources: nothing in the patch sets them (a pressure or timbre route into a pitch is a mover, so
        // such a patch is never taken to play the notes as written).
        ModSource::Velocity
        | ModSource::Key
        | ModSource::ModWheel
        | ModSource::Pressure
        | ModSource::Timbre => String::new(),
    }
}

impl Tuning {
    /// Read `p`'s tuning.
    pub fn of(p: &Patch) -> Tuning {
        let mut layers = Vec::new();
        let mut values = Vec::new();
        for m in p.section(Section::Generators) {
            let (semi, fine) = (m.get(KEYS[0]), m.get(KEYS[1]));
            if semi.is_none() && fine.is_none() {
                continue;
            }
            let (s, f) = (
                f64::from(semi.unwrap_or(0.0)),
                f64::from(fine.unwrap_or(0.0)),
            );
            for (key, v) in KEYS.iter().zip([semi, fine]) {
                if let Some(v) = v {
                    values.push((format!("{}.{key}", m.id), f64::from(v)));
                }
            }
            values.push((
                format!("{} heard", m.id),
                if audible(p, m) { 1.0 } else { 0.0 },
            ));
            if audible(p, m) {
                layers.push(Layer {
                    id: m.id.to_string(),
                    cents: 100.0 * s + f,
                });
            }
        }
        let mut movers = Vec::new();
        // A glide moves every note's start: the voice's mode, glide and glide mode then belong to the tuning.
        if p.voice.get(VoiceParam::Glide) > 0.0 {
            movers.push(format!(
                "voice glide {} ms, mode {}, glide mode {}",
                p.voice.get(VoiceParam::Glide),
                p.voice.get(VoiceParam::Mode),
                p.voice.get(VoiceParam::GlideMode)
            ));
        }
        for r in &p.routes {
            let to_generator = r
                .dst
                .module_id()
                .and_then(|id| p.find(id))
                .is_some_and(|(pos, _)| pos.section == Section::Generators);
            if to_generator && KEYS.contains(&r.dst.param()) {
                movers.push(format!(
                    "route {} -> {} {} % ({})",
                    r.src,
                    r.dst,
                    r.depth,
                    source_settings(p, &r.src)
                ));
            }
        }
        Tuning {
            layers,
            values,
            movers,
        }
    }

    /// What differs between `self` (a candidate) and `other` (the reference), in words; empty when the two play the
    /// same notes from the same performance.
    pub fn differences(&self, other: &Tuning) -> Vec<String> {
        let mut out = Vec::new();
        for (addr, v) in &self.values {
            let heard = addr.strip_suffix(" heard");
            match (other.values.iter().find(|(a, _)| a == addr), heard) {
                (Some((_, w)), _) if w == v => {}
                (Some(_), Some(id)) => out.push(format!(
                    "{id} {}",
                    if *v > 0.5 {
                        "sounds now"
                    } else {
                        "is silent now"
                    }
                )),
                (Some((_, w)), None) => out.push(format!("{addr} {w} -> {v}")),
                (None, Some(id)) if *v > 0.5 => out.push(format!("{id} is new")),
                (None, _) => {}
            }
        }
        for (addr, w) in &other.values {
            if addr.ends_with(" heard") && *w > 0.5 && !self.values.iter().any(|(a, _)| a == addr) {
                out.push(format!("{} is gone", addr.trim_end_matches(" heard")));
            }
        }
        for m in &self.movers {
            if !other.movers.contains(m) {
                out.push(format!("new or changed: {m}"));
            }
        }
        for m in &other.movers {
            if !self.movers.contains(m) {
                out.push(format!("no longer: {m}"));
            }
        }
        out
    }

    /// Without a reference: whether the patch plays the performance's notes as written. Every layer sits within
    /// [`SNAP_CENTS`] of a whole number of octaves, at least one of them on the note itself, and nothing else moves
    /// the pitch (no glide, no pitch route).
    pub fn plays_the_notes(&self) -> bool {
        let near = |c: f64, target: f64| (c - target).abs() <= SNAP_CENTS;
        self.movers.is_empty()
            && !self.layers.is_empty()
            && self.layers.iter().any(|l| near(l.cents, 0.0))
            && self
                .layers
                .iter()
                .all(|l| near(l.cents, 1200.0 * (l.cents / 1200.0).round()))
    }

    /// The common fundamental of the layers as a ratio of the played note (a saw on the note and a sub an octave
    /// under: 1/2), from each layer's ratio snapped to `p/q` (q at most 8, within [`SNAP_CENTS`]); layers that snap
    /// to no such ratio are left out. `None` without a layer that snaps.
    pub fn common_fundamental(&self) -> Option<(u32, u32)> {
        let mut acc: Option<(u32, u32)> = None;
        for l in &self.layers {
            let Some(r) = snap(l.cents) else { continue };
            acc = Some(match acc {
                None => r,
                Some(a) => ratio_gcd(a, r),
            });
        }
        acc
    }

    /// The layers under the note (a sub an octave under), as `osc3 (-1200 cents)`.
    pub fn under(&self) -> Vec<String> {
        self.layers
            .iter()
            .filter(|l| l.cents < -SNAP_CENTS)
            .map(|l| format!("{} ({} cents)", l.id, l.cents.round()))
            .collect()
    }
}

/// `cents` as a ratio `p/q` in lowest terms (q at most [`MAX_DEN`]), when it lies within [`SNAP_CENTS`] of one.
fn snap(cents: f64) -> Option<(u32, u32)> {
    let r = enth_dsp::util::math::exp2(cents / 1200.0);
    (1..=MAX_DEN).find_map(|q| {
        let p = (r * f64::from(q)).round();
        if p < 1.0 || p > 64.0 {
            return None;
        }
        let snapped = p / f64::from(q);
        let off = 1200.0 * enth_dsp::util::math::log2(r / snapped);
        (off.abs() <= SNAP_CENTS).then(|| {
            let p = p as u32;
            let g = gcd(p, q);
            (p / g, q / g)
        })
    })
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// The largest ratio both `a` and `b` are whole multiples of: `gcd(p1·q2, p2·q1) / (q1·q2)`, in lowest terms.
fn ratio_gcd(a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
    let num = gcd(a.0 * b.1, b.0 * a.1);
    let den = a.1 * b.1;
    let g = gcd(num, den);
    (num / g, den / g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratios_snap_and_combine() {
        assert_eq!(snap(0.0), Some((1, 1)));
        assert_eq!(snap(-7.0), Some((1, 1)));
        assert_eq!(snap(-1200.0), Some((1, 2)));
        assert_eq!(snap(702.0), Some((3, 2)));
        assert_eq!(snap(45.0), None);
        assert_eq!(ratio_gcd((1, 1), (1, 2)), (1, 2));
        assert_eq!(ratio_gcd((1, 1), (3, 2)), (1, 2));
        assert_eq!(ratio_gcd((1, 1), (2, 1)), (1, 1));
    }
}
