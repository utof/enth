//! **Lane JDG (2026-12-15).** What a patch's own parameters say about the pitches it plays, read before any estimate
//! from its sound (docs/agent-cli.md, "Judging a patch in a phrase"):
//!
//! - its **layers**: every heard pitched component and where it plays against the played note;
//! - everything else that moves a note's pitch: the voice's mode and glide, and every route into a pitch key with its
//!   source's settings (a vibrato LFO's rate and shape, an envelope's times, a macro's value).
//!
//! **Lane JDT (2026-12-15)** reads both from the table of pitch facts ([`super::facts`]) instead of generators'
//! `semi` and `fine` alone: a layer is a pitched generator (`osc`, `wt`, `spectrum`, `glottis`, `partials`, `pad`; an
//! `osc` synced to the first plays at its pitch) or a voice effect that rings at a pitch of its own (`string`,
//! `comb`, `modal`; a `ladder` from 95.2 % resonance), so noise into a `string` is pitched. A pitch key moves a
//! fundamental by a size the output gives in cents where it can: `semi` and `fine` by their units, `keytrack` per
//! octave from middle C, a negative `comb.feedback` an octave down, a ringing ladder's `cutoff` by its ratio. A kind
//! the table does not classify is never taken to keep the notes.
//!
//! Two patches with the same tuning play the same notes from the same performance, whatever their filters, drive or
//! levels do to the spectrum: so a candidate whose tuning is the reference's is never rejected for its notes, and
//! the pitch estimate only decides for a candidate whose own patch moves them. The layers also explain a harmonic
//! family under the played notes: a sub layer an octave under makes one at half the notes' pitch.

use enth_patch::catalogue::{ModuleKind, VoiceMode, VoiceParam};
use enth_patch::{ModSource, ModuleInstance, Patch, Section};

use super::facts::{self, Facts, How, Role};

/// Layers within this many cents of a simple ratio count as on it (the notes guard's own bound).
const SNAP_CENTS: f64 = 20.0;
/// The largest denominator a layer's ratio is snapped to.
const MAX_DEN: u32 = 8;
/// Middle C (Hz): where key tracking pivots.
const MIDDLE_C_HZ: f64 = 261.625_565_300_598_6;

/// One heard pitched component.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The module's id.
    pub id: String,
    /// Where it plays against the played note (cents), at middle C when it does not follow the note fully.
    pub cents: f64,
    /// How much it follows the note (1: fully; its pitch is `60 + keytrack·(note − 60)` semitones plus `cents`).
    pub keytrack: f64,
    /// A voice effect that rings at a pitch of its own (not a generator).
    pub rings: bool,
    /// It plays an asset (`attack`, `grain`; lane FXJ, rv3 F6): its pitch is the asset's own, which the judge does not
    /// know, moved by `semi` and `fine`, and with `track` on by the note's distance from `root` (`cents` takes the
    /// asset to sound on `root`; `keytrack` is 1 with `track` on, 0 with it off: one pitch on every note).
    pub asset: bool,
}

impl Layer {
    /// It follows the note fully, so `cents` is its distance from every note.
    pub fn follows(&self) -> bool {
        self.keytrack == 1.0
    }
}

/// How a recorded value moves a pitch: what decides whether two values differ, and the size in cents.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Size {
    /// This many cents per unit.
    Cents(f64),
    /// Key tracking in percent: per octave from middle C.
    Keytrack,
    /// A frequency (Hz).
    Hz,
    /// Only its sign matters: below 0 an octave under.
    Sign,
    /// No size (a toggle, a wobble).
    Plain,
    /// No size of its own: what it does is in its layer's `cents` (an `osc`'s `sync` to the first).
    InLayer,
    /// Whether a component sounds (`heard`) or rings (`rings`): 0 or 1.
    Heard,
}

/// One value of a pitched module that its tuning depends on.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    /// `osc1.fine`, or `osc1 heard`.
    addr: String,
    value: f64,
    size: Size,
}

impl Entry {
    fn same(&self, other: &Entry) -> bool {
        match self.size {
            Size::Sign => (self.value < 0.0) == (other.value < 0.0),
            _ => self.value.to_bits() == other.value.to_bits() || self.value == other.value,
        }
    }

    /// `osc1.fine 0 -> 45 (+45 cents)`: `self` is the candidate's, `w` the reference's.
    fn change(&self, w: f64) -> String {
        let v = self.value;
        let round = |x: f64| (x * 100.0).round() / 100.0;
        let size = match self.size {
            Size::Cents(c) => Some(format!("{:+} cents", round((v - w) * c))),
            Size::Keytrack => Some(format!(
                "{:+} cents per octave from middle C",
                round((v - w) * 12.0)
            )),
            Size::Hz if v > 0.0 && w > 0.0 => Some(format!(
                "{:+} cents",
                round(1200.0 * enth_dsp::util::math::log2(v / w))
            )),
            Size::Sign => Some(format!(
                "{:+} cents: below 0 it rings an octave under",
                if v < 0.0 { -1200.0 } else { 1200.0 }
            )),
            Size::Hz | Size::Plain | Size::InLayer | Size::Heard => None,
        };
        match size {
            Some(s) => format!("{} {w} -> {v} ({s})", self.addr),
            None => format!("{} {w} -> {v}", self.addr),
        }
    }
}

/// A patch's tuning: its layers and what else moves its pitch.
#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    /// The heard pitched components, in patch order (generators, then voice effects).
    pub layers: Vec<Layer>,
    /// Every pitched module's tuning, heard or not: what the differences name.
    values: Vec<Entry>,
    /// What else moves a pitch, one line each: the voice's glide (when it glides) and the pitch routes.
    movers: Vec<String>,
    /// Modules of a kind the table of pitch facts does not classify, as `id (kind)`.
    unknown: Vec<String>,
    /// Heard generators, pitched or not (what excites a resonator).
    excited: bool,
    /// Heard generators with no pitch (noise), by id.
    unpitched: Vec<String>,
    /// How many notes it plays at once: 1 in mono or legato, else its polyphony (lane FXJ, rv3 F5).
    capacity: usize,
    /// The voice setting that decides it, in words: `voice mode mono`, `polyphony 4`.
    voice: String,
    /// The layers that play an asset, by id, with the asset they play (its short id; `None` without one) and why the
    /// judge cannot take them to play the notes as written (lane FXJ, rv3 F6).
    assets: Vec<(String, Option<String>, String)>,
}

/// Whether a module's sound can be heard: enabled, and its `heard` parameter (a generator's `level`, an effect's
/// `mix`) above 0 or moved by a route (one without such a parameter is heard when enabled).
fn heard(p: &Patch, m: &ModuleInstance, f: Option<&Facts>) -> bool {
    if !m.enabled {
        return false;
    }
    let key = f.and_then(|f| f.heard).unwrap_or("level");
    match m.get(key) {
        None => true,
        Some(l) if l > 0.0 => true,
        Some(_) => p
            .routes
            .iter()
            .any(|r| r.dst.module_id() == Some(&m.id) && r.dst.param() == key && r.depth > 0.0),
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

/// A pitched generator's offset from the note in cents (`semi · 100 + fine`, from the units).
fn offset_cents(m: &ModuleInstance, f: &Facts) -> f64 {
    f.pitch
        .iter()
        .filter(|k| k.how == How::Offset)
        .filter_map(|k| {
            let per = facts::cents_per_unit(m.kind, k.key)?;
            m.get(k.key).map(|v| f64::from(v) * per)
        })
        .sum()
}

/// Whether a ladder (a shaper that [`facts::Rings`]) rings at its own pitch: heard, and its resonance at the threshold.
fn ringing(p: &Patch, m: &ModuleInstance, f: &Facts) -> bool {
    f.rings
        .is_some_and(|r| m.get(r.key).is_some_and(|v| v >= r.from) && heard(p, m, Some(f)))
}

impl Tuning {
    /// Read `p`'s tuning.
    pub fn of(p: &Patch) -> Tuning {
        let mode = VoiceMode::from_value(p.voice.get(VoiceParam::Mode)).unwrap_or(VoiceMode::Poly);
        let polyphony = p.voice.get(VoiceParam::Polyphony).round().max(1.0) as usize;
        let (capacity, voice) = match mode {
            VoiceMode::Poly => (polyphony, format!("polyphony {polyphony}")),
            m => (1, format!("voice mode {}", m.key())),
        };
        let mut t = Tuning {
            layers: Vec::new(),
            values: Vec::new(),
            movers: Vec::new(),
            unknown: Vec::new(),
            excited: false,
            unpitched: Vec::new(),
            capacity,
            voice,
            assets: Vec::new(),
        };
        // The first enabled `osc` is the sync master: a later one with `sync` on plays at its pitch.
        let master = p
            .section(Section::Generators)
            .iter()
            .find(|m| m.kind == ModuleKind::Osc && m.enabled);
        let master_cents = master
            .and_then(|m| facts::of(m.kind).map(|f| offset_cents(m, f)))
            .unwrap_or(0.0);
        let mut wobbles = Vec::new();
        for m in p.section(Section::Generators) {
            let Some(f) = facts::of(m.kind) else {
                t.unknown.push(format!("{} ({})", m.id, m.kind.key()));
                continue;
            };
            let on = heard(p, m, Some(f));
            t.excited |= on;
            match f.role {
                Role::Pitched => {}
                Role::Unpitched => {
                    if on {
                        t.unpitched.push(m.id.to_string());
                    }
                    continue;
                }
                _ => continue,
            }
            let slave = m.kind == ModuleKind::Osc
                && master.is_some_and(|x| x.id != m.id)
                && m.get("sync").is_some_and(|s| s > 0.5);
            // Lane FXJ (rv3 F6): a layer that plays an asset follows the note only with `track` on, from `root`.
            let asset = f.pitch.iter().any(|k| k.how == How::FromRoot);
            let track = m.get("track").is_some_and(|v| v > 0.5);
            let root = f64::from(m.get("root").unwrap_or(60.0));
            for k in f.pitch {
                let Some(v) = m.get(k.key) else { continue };
                let addr = format!("{}.{}", m.id, k.key);
                let size = match k.how {
                    How::Offset => match facts::cents_per_unit(m.kind, k.key) {
                        Some(c) => Size::Cents(c),
                        None => Size::Plain,
                    },
                    // The master ignores its own sync.
                    How::SyncToFirst if master.is_some_and(|x| x.id == m.id) => continue,
                    // `root` moves the layer 100 cents down per key with `track` on (nothing with it off); `track`
                    // decides whether it follows the note at all (its keytrack).
                    How::FromRoot if k.key == "root" && track => Size::Cents(-100.0),
                    How::SyncToFirst | How::FromRoot => Size::InLayer,
                    How::Wobble => {
                        if on && v != 0.0 {
                            wobbles.push(format!(
                                "{addr} {v}{}: it moves the pitch around the note",
                                m.kind.param(k.key).map_or("", |s| s.unit.suffix())
                            ));
                        }
                        Size::Plain
                    }
                    _ => Size::Plain,
                };
                t.values.push(Entry {
                    addr,
                    value: f64::from(v),
                    size,
                });
            }
            t.values.push(Entry {
                addr: format!("{} heard", m.id),
                value: if on { 1.0 } else { 0.0 },
                size: Size::Heard,
            });
            if on && asset {
                t.layers.push(Layer {
                    id: m.id.to_string(),
                    cents: offset_cents(m, f) + if track { (60.0 - root) * 100.0 } else { 0.0 },
                    keytrack: if track { 1.0 } else { 0.0 },
                    rings: false,
                    asset: true,
                });
                t.assets.push((
                    m.id.to_string(),
                    p.assets.uses.get(&m.id).map(enth_patch::AssetId::short),
                    if track {
                        format!(
                            "{} plays its asset at the note from root {root} (track on): the asset's own pitch is not known, so whether it plays the notes as written is not checked",
                            m.id
                        )
                    } else {
                        format!("{} plays its asset at one pitch on every note (track off)", m.id)
                    },
                ));
            } else if on {
                t.layers.push(Layer {
                    id: m.id.to_string(),
                    cents: if slave {
                        master_cents
                    } else {
                        offset_cents(m, f)
                    },
                    keytrack: 1.0,
                    rings: false,
                    asset: false,
                });
            }
        }
        for m in p.section(Section::VoiceFx) {
            let Some(f) = facts::of(m.kind) else {
                t.unknown.push(format!("{} ({})", m.id, m.kind.key()));
                continue;
            };
            if f.role == Role::Resonator {
                let mut layer = Layer {
                    id: m.id.to_string(),
                    cents: 0.0,
                    keytrack: 1.0,
                    rings: true,
                    asset: false,
                };
                for k in f.pitch {
                    let Some(v) = m.get(k.key) else { continue };
                    let v = f64::from(v);
                    let size = match k.how {
                        How::Offset => {
                            let c = facts::cents_per_unit(m.kind, k.key).unwrap_or(0.0);
                            layer.cents += v * c;
                            Size::Cents(c)
                        }
                        How::Keytrack => {
                            layer.keytrack = v / 100.0;
                            Size::Keytrack
                        }
                        How::OctaveUnderBelowZero => {
                            if v < 0.0 {
                                layer.cents -= 1200.0;
                            }
                            Size::Sign
                        }
                        _ => Size::Plain,
                    };
                    t.values.push(Entry {
                        addr: format!("{}.{}", m.id, k.key),
                        value: v,
                        size,
                    });
                }
                // A resonator rings only when something excites it.
                let on = heard(p, m, Some(f)) && t.excited;
                t.values.push(Entry {
                    addr: format!("{} heard", m.id),
                    value: if on { 1.0 } else { 0.0 },
                    size: Size::Heard,
                });
                if on {
                    t.layers.push(layer);
                }
            } else if let Some(r) = f.rings {
                let on = ringing(p, m, f) && t.excited;
                t.values.push(Entry {
                    addr: format!("{} rings", m.id),
                    value: if on { 1.0 } else { 0.0 },
                    size: Size::Heard,
                });
                if on {
                    let mut layer = Layer {
                        id: m.id.to_string(),
                        cents: 0.0,
                        keytrack: 0.0,
                        rings: true,
                        asset: false,
                    };
                    for k in r.pitch {
                        let Some(v) = m.get(k.key) else { continue };
                        let v = f64::from(v);
                        let size = match k.how {
                            How::Frequency => {
                                layer.cents = 1200.0 * enth_dsp::util::math::log2(v / MIDDLE_C_HZ);
                                Size::Hz
                            }
                            How::Keytrack => {
                                layer.keytrack = v / 100.0;
                                Size::Keytrack
                            }
                            _ => Size::Plain,
                        };
                        t.values.push(Entry {
                            addr: format!("{}.{}", m.id, k.key),
                            value: v,
                            size,
                        });
                    }
                    t.layers.push(layer);
                }
            }
        }
        for m in p
            .section(Section::Fx)
            .iter()
            .chain(p.section(Section::Modulators))
        {
            if facts::of(m.kind).is_none() {
                t.unknown.push(format!("{} ({})", m.id, m.kind.key()));
            }
        }
        // A glide moves every note's start: the voice's mode, glide and glide mode then belong to the tuning.
        if p.voice.get(VoiceParam::Glide) > 0.0 {
            t.movers.push(format!(
                "voice glide {} ms, mode {}, glide mode {}",
                p.voice.get(VoiceParam::Glide),
                p.voice.get(VoiceParam::Mode),
                p.voice.get(VoiceParam::GlideMode)
            ));
        }
        for r in &p.routes {
            let Some((_, m)) = r.dst.module_id().and_then(|id| p.find(id)) else {
                continue;
            };
            let Some(f) = facts::of(m.kind) else { continue };
            let param = r.dst.param();
            let moves = match f.role {
                Role::Pitched | Role::Resonator => f.pitch.iter().any(|k| k.key == param),
                Role::Shaper => {
                    ringing(p, m, f)
                        && f.rings
                            .is_some_and(|x| x.pitch.iter().any(|k| k.key == param))
                }
                _ => false,
            };
            if moves {
                // Lane VIA: a route's via is part of how it moves the pitch (its settings too); a route without one
                // reads as it always did.
                let via = p.via_of(r).map_or_else(String::new, |v| {
                    format!(" via {v} ({})", source_settings(p, v))
                });
                t.movers.push(format!(
                    "route {} -> {} {} % ({}){via}",
                    r.src,
                    r.dst,
                    r.depth,
                    source_settings(p, &r.src)
                ));
            } else if facts::audio_in(m.kind, param)
                && let Some(why) = off_whole(p, m, f, &r.src)
            {
                t.movers.push(format!(
                    "route {} -> {} {} % ({why})",
                    r.src, r.dst, r.depth
                ));
            }
        }
        t.movers.extend(wobbles);
        t
    }

    /// What differs between `self` (a candidate) and `other` (the reference), in words; empty when the two play the
    /// same notes from the same performance.
    pub fn differences(&self, other: &Tuning) -> Vec<String> {
        let mut out = Vec::new();
        for u in self.unknown.iter().chain(&other.unknown) {
            let line = format!(
                "{u}: a kind the judge's table of pitch facts does not classify, so its pitch is not known"
            );
            if !out.contains(&line) {
                out.push(line);
            }
        }
        for v in &self.values {
            let theirs = other.values.iter().find(|a| a.addr == v.addr);
            match (theirs, v.size) {
                (Some(w), _) if v.same(w) => {}
                (Some(_), Size::Heard) => out.push(heard_words(&v.addr, v.value > 0.5, false)),
                (Some(w), _) => out.push(v.change(w.value)),
                (None, Size::Heard) if v.value > 0.5 => {
                    out.push(heard_words(&v.addr, true, true));
                }
                (None, _) => {}
            }
        }
        for w in &other.values {
            if w.size == Size::Heard
                && w.value > 0.5
                && !self.values.iter().any(|a| a.addr == w.addr)
            {
                out.push(match w.addr.strip_suffix(" rings") {
                    Some(id) => format!("{id} is gone (it rang at its cutoff)"),
                    None => format!("{} is gone", w.addr.trim_end_matches(" heard")),
                });
            }
        }
        for (id, a, _) in &self.assets {
            if let Some((_, b, _)) = other.assets.iter().find(|x| &x.0 == id)
                && a != b
            {
                out.push(format!(
                    "{id} plays another asset ({} -> {}): the pitch of either is not known",
                    b.as_deref().unwrap_or("none"),
                    a.as_deref().unwrap_or("none")
                ));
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

    /// Without a reference: whether the patch plays the performance's notes as written. Every layer follows the note
    /// fully and sits within [`SNAP_CENTS`] of a whole number of octaves, at least one of them on the note itself,
    /// nothing else moves the pitch (no glide, no pitch route, no wobble), and every kind in it is classified.
    pub fn plays_the_notes(&self) -> bool {
        self.why_not_as_written().is_empty()
    }

    /// Why the patch does not play the notes as written, in words (empty when it does; [`Tuning::plays_the_notes`]).
    pub fn why_not_as_written(&self) -> Vec<String> {
        let near = |c: f64, target: f64| (c - target).abs() <= SNAP_CENTS;
        let mut why = Vec::new();
        if !self.unknown.is_empty() {
            why.push(format!(
                "{}: not in the judge's table of pitch facts",
                self.unknown.join(", ")
            ));
        }
        if self.layers.is_empty() {
            why.push(if self.unpitched.is_empty() {
                "nothing in it sounds pitched".to_owned()
            } else {
                format!(
                    "nothing in it is pitched: {} has no pitch, and no voice effect after it rings at one (string, comb, modal)",
                    self.unpitched.join(" and ")
                )
            });
        }
        why.extend(self.assets.iter().map(|(_, _, w)| w.clone()));
        for l in self.layers.iter().filter(|l| !l.asset) {
            if !l.follows() {
                why.push(format!(
                    "{} follows the note by {} % (keytrack), from middle C",
                    l.id,
                    (l.keytrack * 100.0 * 100.0).round() / 100.0
                ));
            } else if !near(l.cents, 1200.0 * (l.cents / 1200.0).round()) {
                why.push(format!(
                    "{} plays {} cents from the note, not a whole number of octaves",
                    l.id,
                    l.cents.round()
                ));
            }
        }
        if !self.layers.is_empty()
            && !self
                .layers
                .iter()
                .any(|l| !l.asset && l.follows() && near(l.cents, 0.0))
            && why.is_empty()
        {
            why.push("no layer plays on the note itself".to_owned());
        }
        why.extend(
            self.movers
                .iter()
                .map(|m| format!("it moves the pitch: {m}")),
        );
        why
    }

    /// The layers that ring at a pitch of their own when no generator is pitched (noise into a `string`): `string1`.
    /// Empty when a pitched generator sounds.
    pub fn pitched_by_effects(&self) -> Vec<String> {
        if self.layers.iter().any(|l| !l.rings) {
            return Vec::new();
        }
        self.layers.iter().map(|l| l.id.clone()).collect()
    }

    /// The heard generators with no pitch (noise), by id.
    pub fn unpitched(&self) -> &[String] {
        &self.unpitched
    }

    /// The modules of a kind the table of pitch facts does not classify, as `id (kind)`.
    pub fn unknown(&self) -> &[String] {
        &self.unknown
    }

    /// The common fundamental of the layers that follow the note fully, as a ratio of the played note (a saw on the
    /// note and a sub an octave under: 1/2), from each layer's ratio snapped to `p/q` (q at most 8, within
    /// [`SNAP_CENTS`]); layers that snap to no such ratio are left out. `None` without a layer that snaps.
    pub fn common_fundamental(&self) -> Option<(u32, u32)> {
        let mut acc: Option<(u32, u32)> = None;
        for l in self.layers.iter().filter(|l| l.follows() && !l.asset) {
            let Some(r) = snap(l.cents) else { continue };
            acc = Some(match acc {
                None => r,
                Some(a) => ratio_gcd(a, r),
            });
        }
        acc
    }

    /// How many notes it plays at once (1 in mono or legato, else its polyphony) and the setting that decides it in
    /// words (`voice mode mono`, `polyphony 4`).
    pub fn voices(&self) -> (usize, &str) {
        (self.capacity, &self.voice)
    }

    /// The layers under the note (a sub an octave under), as `osc3 (-1200 cents)`.
    pub fn under(&self) -> Vec<String> {
        self.layers
            .iter()
            .filter(|l| l.follows() && !l.asset && l.cents < -SNAP_CENTS)
            .map(|l| format!("{} ({} cents)", l.id, l.cents.round()))
            .collect()
    }

    /// How far `self` (a candidate) moves every note from where `other` (the reference) plays it, in cents, when the
    /// two patches say so exactly (lane FXJ, rv3 F1): every layer moved by one size (`osc1.semi 0 -> 12`: +1200), or
    /// else the layers' common fundamental moved (a saw and its octave layer both an octave up). `None` when nothing
    /// sizes the move: a kind the table does not classify, a route, glide or wobble that differs, a value of no size
    /// that differs, or layers with no common fundamental. A layer added an octave over the note moves nothing (0).
    pub fn exact_move(&self, other: &Tuning) -> Option<f64> {
        if !self.unknown.is_empty() || !other.unknown.is_empty() || self.movers != other.movers {
            return None;
        }
        // A layer that plays an asset is sized only against the same asset (lane FXJ, rv3 F6).
        if !self
            .assets
            .iter()
            .map(|(id, a, _)| (id, a))
            .eq(other.assets.iter().map(|(id, a, _)| (id, a)))
        {
            return None;
        }
        let sized = |a: &Tuning, b: &Tuning| {
            a.values.iter().all(|v| {
                v.size != Size::Plain
                    || b.values
                        .iter()
                        .find(|w| w.addr == v.addr)
                        .is_none_or(|w| v.same(w))
            })
        };
        if !sized(self, other) || !sized(other, self) {
            return None;
        }
        let same = self.layers.len() == other.layers.len()
            && self
                .layers
                .iter()
                .zip(&other.layers)
                .all(|(a, b)| a.id == b.id && a.keytrack == b.keytrack && a.rings == b.rings);
        if same
            && let Some(d) = one_size(
                self.layers
                    .iter()
                    .zip(&other.layers)
                    .map(|(a, b)| a.cents - b.cents),
            )
        {
            return Some(d);
        }
        let (a, b) = (self.fundamental()?, other.fundamental()?);
        Some(1200.0 * enth_dsp::util::math::log2(a / b))
    }

    /// Without a reference: where the patch plays every note against the performance's, in cents, when its own
    /// parameters say so exactly (lane FXJ, rv3 F1): every layer follows the note fully and nothing moves the pitch,
    /// and either every layer sits at one offset (`osc1.semi 12`: +1200) or the layers have a common fundamental.
    /// `None` otherwise (and for a patch that plays the notes as written: [`Tuning::plays_the_notes`] decides first).
    pub fn exact_from_the_notes(&self) -> Option<f64> {
        if !self.unknown.is_empty()
            || !self.movers.is_empty()
            || !self.assets.is_empty()
            || !self.layers.iter().all(Layer::follows)
        {
            return None;
        }
        if let Some(c) = one_size(self.layers.iter().map(|l| l.cents)) {
            return Some(c);
        }
        Some(1200.0 * enth_dsp::util::math::log2(self.fundamental()?))
    }

    /// The common fundamental of the layers as a ratio of the played note, when every layer follows the note fully
    /// and snaps to a ratio ([`Tuning::common_fundamental`] with none left out); `None` without layers.
    fn fundamental(&self) -> Option<f64> {
        if self.layers.is_empty()
            || !self
                .layers
                .iter()
                .all(|l| !l.asset && l.follows() && snap(l.cents).is_some())
        {
            return None;
        }
        self.common_fundamental()
            .map(|(p, q)| f64::from(p) / f64::from(q))
    }
}

/// The notes (`(on, off)` in seconds) that a voice playing `capacity` notes at once drops (lane FXJ, rv3 F5): a note
/// that a later one cuts within the first half of its length, as the engine steals the oldest held note when every
/// voice is taken (in mono or legato the one sounding). A legato line whose notes overlap by a little keeps its
/// notes; a chord played on one voice keeps one of them.
pub fn dropped(capacity: usize, notes: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut order: Vec<(f64, f64)> = notes.to_vec();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut held: Vec<(f64, f64)> = Vec::new();
    let mut out = Vec::new();
    for n in order {
        held.retain(|h| h.1 > n.0);
        while held.len() >= capacity.max(1) {
            // The oldest held note gives up its voice now.
            let (i, _) = held
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.0.total_cmp(&b.1.0))
                .unwrap_or_else(|| unreachable!("held is not empty"));
            let v = held.remove(i);
            if n.0 - v.0 < 0.5 * (v.1 - v.0) {
                out.push(v);
            }
        }
        held.push(n);
    }
    out
}

/// The one size every value has (within a hundredth of a cent); `None` for none or for sizes that differ.
fn one_size(mut it: impl Iterator<Item = f64>) -> Option<f64> {
    let first = it.next()?;
    it.all(|x| (x - first).abs() <= 0.01).then_some(first)
}

fn heard_words(addr: &str, now: bool, new: bool) -> String {
    match (addr.strip_suffix(" rings"), addr.strip_suffix(" heard")) {
        (Some(id), _) if new => format!("{id} is new and rings at its cutoff"),
        (Some(id), _) => format!(
            "{id} {}",
            if now {
                "rings at its cutoff now (self-oscillation)"
            } else {
                "no longer rings at its cutoff"
            }
        ),
        (None, Some(id)) if new => format!("{id} is new"),
        (None, Some(id)) => format!("{id} {}", if now { "sounds now" } else { "is silent now" }),
        (None, None) => addr.to_owned(),
    }
}

/// A route from a generator into `carrier`'s audio input (`wt`'s `pm`, `am`): why it moves the heard pitch, when the
/// two are not in a whole ratio (the sidebands then sit on a fundamental under the note); `None` when they are, or
/// when the source is not a generator.
pub(super) fn off_whole(
    p: &Patch,
    carrier: &ModuleInstance,
    f: &Facts,
    src: &ModSource,
) -> Option<String> {
    let ModSource::Module(id) = src else {
        return None;
    };
    let (pos, m) = p.find(id)?;
    if pos.section != Section::Generators {
        return None;
    }
    let g = facts::of(m.kind)?;
    if g.role != Role::Pitched {
        return None;
    }
    let cents = offset_cents(m, g) - offset_cents(carrier, f);
    match snap(cents) {
        Some((_, 1)) => None,
        Some((a, b)) => Some(format!(
            "{id} at {a}/{b} of {}'s pitch: its sidebands sit on 1/{b} of it",
            carrier.id
        )),
        None => Some(format!(
            "{id} {} cents from {}: its sidebands are not harmonics of the note",
            cents.round(),
            carrier.id
        )),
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

    /// Lane FXJ (rv3 F5): a chord on one voice drops all but one of its notes; a legato line that overlaps a little
    /// drops none; enough polyphony drops none.
    #[test]
    fn a_voice_too_few_drops_the_notes_a_chord_plays() {
        let chords = [(0.0, 1.0), (0.0, 1.0), (1.0, 2.0), (1.0, 2.0)];
        assert_eq!(dropped(1, &chords).len(), 2);
        assert_eq!(dropped(2, &chords), Vec::<(f64, f64)>::new());
        let legato = [(0.0, 0.53), (0.5, 1.03), (1.0, 1.5)];
        assert_eq!(dropped(1, &legato), Vec::<(f64, f64)>::new());
        // Three notes at once on two voices: the first is cut at once.
        assert_eq!(
            dropped(2, &[(0.0, 1.0), (0.0, 1.0), (0.0, 1.0)]),
            [(0.0, 1.0)]
        );
    }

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

    use super::super::test_patch as patch;

    /// Noise plucking a string: `string` holds its parameters, `extra` more voice effects.
    fn plucked(string: &str, extra: &str) -> Patch {
        patch(&format!(
            r#"{{"schema":1,"voice":{{"amp_env":"env1"}},
 "generators":[{{"id":"noise1","kind":"noise","params":{{"level":80}}}}],
 "voice_fx":[{{"id":"string1","kind":"string","params":{{{string}}}}}{extra}],
 "modulators":[{{"id":"env1","kind":"adsr","params":{{"attack":0,"sustain":100}}}}]}}"#
        ))
    }

    #[test]
    fn a_routes_via_is_part_of_its_pitch_move() {
        // Lane VIA: vibrato into a string's pitch (its semi), scaled by the mod wheel, then by macro 2 (its value counts).
        let mut p = plucked("", "");
        let lfo = enth_patch::ModuleInstance::new(
            enth_patch::ModuleId::new("lfo1").unwrap(),
            enth_patch::ModuleKind::Lfo,
        );
        p.modulators.push(lfo);
        p.routes.push(enth_patch::Route {
            src: "lfo1".parse().unwrap(),
            dst: "string1.semi".parse().unwrap(),
            depth: 5.0,
        });
        let plain = Tuning::of(&p);
        assert!(!plain.plays_the_notes());
        let addr: enth_patch::RouteAddr = "lfo1 -> string1.semi".parse().unwrap();
        let mut wheel = p.clone();
        wheel.vias.insert(addr.clone(), ModSource::ModWheel);
        let w = Tuning::of(&wheel);
        assert!(!w.plays_the_notes());
        let d = w.differences(&plain);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(
            d[0].starts_with("new or changed: route lfo1 -> string1.semi 5 % (lfo ")
                && d[0].ends_with(") via modwheel ()"),
            "{d:?}"
        );
        let mut m2 = p.clone();
        m2.vias.insert(addr, "macro2".parse().unwrap());
        m2.macros[1].value = 0.25;
        let d = Tuning::of(&m2).differences(&w);
        assert!(d[0].ends_with("via macro2 (value 0.25)"), "{d:?}");
    }

    #[test]
    fn noise_into_a_string_is_pitched() {
        let t = Tuning::of(&plucked("", ""));
        assert_eq!(t.layers.len(), 1, "{t:?}");
        assert!(t.plays_the_notes(), "{:?}", t.why_not_as_written());
        assert_eq!(t.pitched_by_effects(), ["string1"]);
        assert_eq!(t.differences(&t), Vec::<String>::new());
        // Without the string: nothing pitched, and the words say so.
        let bare = patch(
            r#"{"schema":1,"generators":[{"id":"noise1","kind":"noise","params":{"level":80}}]}"#,
        );
        let why = Tuning::of(&bare).why_not_as_written();
        assert!(
            why.iter().any(|w| w.contains("noise1 has no pitch")),
            "{why:?}"
        );
    }

    #[test]
    fn a_resonators_pitch_keys_differ_with_their_size() {
        let r = Tuning::of(&plucked("", ""));
        let up = Tuning::of(&plucked(r#""semi":1"#, ""));
        assert_eq!(up.differences(&r), ["string1.semi 0 -> 1 (+100 cents)"]);
        let half = Tuning::of(&plucked(r#""keytrack":50"#, ""));
        assert_eq!(
            half.differences(&r),
            ["string1.keytrack 100 -> 50 (-600 cents per octave from middle C)"]
        );
        assert!(!half.plays_the_notes());
        // Damping and stiffness move partials, not the fundamental.
        let stiff = Tuning::of(&plucked(r#""stiffness":80,"damping":70"#, ""));
        assert_eq!(stiff.differences(&r), Vec::<String>::new());
        // A comb: its semi, and a negative feedback an octave under; a positive change is no pitch change.
        let comb = |params: &str| {
            Tuning::of(&plucked(
                "",
                &format!(r#",{{"id":"comb1","kind":"comb","params":{{{params}}}}}"#),
            ))
        };
        let c = comb("");
        assert_eq!(
            comb(r#""semi":-2"#).differences(&c),
            ["comb1.semi 0 -> -2 (-200 cents)"]
        );
        assert_eq!(
            comb(r#""feedback":80"#).differences(&c),
            Vec::<String>::new()
        );
        assert_eq!(
            comb(r#""feedback":-50"#).differences(&c),
            ["comb1.feedback 50 -> -50 (-1200 cents: below 0 it rings an octave under)"]
        );
        // A route into a resonator's pitch moves it.
        let lfo = patch(
            r#"{"schema":1,"generators":[{"id":"noise1","kind":"noise"}],
 "voice_fx":[{"id":"string1","kind":"string"}],
 "modulators":[{"id":"lfo1","kind":"lfo"}],
 "routes":[{"src":"lfo1","dst":"string1.semi","depth":5}]}"#,
        );
        let d = Tuning::of(&lfo).differences(&r);
        assert!(
            d.iter().any(|x| x.contains("route lfo1 -> string1.semi")),
            "{d:?}"
        );
    }

    #[test]
    fn a_synced_osc_plays_at_the_first_ones_pitch() {
        let two = |semi: f64, sync: bool| {
            patch(&format!(
                r#"{{"schema":1,"generators":[{{"id":"osc1","kind":"osc"}},
 {{"id":"osc2","kind":"osc","params":{{"semi":{semi},"sync":{sync}}}}}]}}"#
            ))
        };
        let free = Tuning::of(&two(7.0, false));
        assert!(!free.plays_the_notes());
        let synced = Tuning::of(&two(7.0, true));
        assert!(
            synced.plays_the_notes(),
            "{:?}",
            synced.why_not_as_written()
        );
        assert_eq!(synced.differences(&free), ["osc2.sync 0 -> 1"]);
    }

    #[test]
    fn a_ringing_ladder_is_a_layer_at_its_cutoff() {
        let ladder = |res: f64, cutoff: f64| {
            patch(&format!(
                r#"{{"schema":1,"generators":[{{"id":"osc1","kind":"osc"}}],
 "voice_fx":[{{"id":"ladder1","kind":"ladder","params":{{"resonance":{res},"cutoff":{cutoff},"keytrack":100}}}}]}}"#
            ))
        };
        let quiet = Tuning::of(&ladder(50.0, 700.0));
        assert_eq!(quiet.layers.len(), 1);
        // Its cutoff is no pitch while it does not ring.
        assert_eq!(
            Tuning::of(&ladder(50.0, 900.0)).differences(&quiet),
            Vec::<String>::new()
        );
        let rings = Tuning::of(&ladder(100.0, 700.0));
        assert_eq!(rings.layers.len(), 2);
        let d = Tuning::of(&ladder(100.0, 800.0)).differences(&rings);
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(
            d[0].starts_with("ladder1.cutoff 700 -> 800 (+231.17 cents)"),
            "{d:?}"
        );
        assert!(
            rings
                .differences(&quiet)
                .iter()
                .any(|x| x.contains("rings at its cutoff now"))
        );
    }

    #[test]
    fn a_whole_ratio_pm_keeps_the_notes() {
        let fm = |semi: f64| {
            patch(&format!(
                r#"{{"schema":1,"generators":[{{"id":"wt1","kind":"wt"}},
 {{"id":"osc1","kind":"osc","params":{{"wave":"sine","semi":{semi},"level":0}}}}],
 "routes":[{{"src":"osc1","dst":"wt1.pm","depth":50}}]}}"#
            ))
        };
        assert!(Tuning::of(&fm(12.0)).plays_the_notes());
        let fifth = Tuning::of(&fm(7.0));
        let why = fifth.why_not_as_written();
        assert!(
            why.iter().any(|w| w.contains("sidebands sit on 1/2")),
            "{why:?}"
        );
    }

    /// Lane FXJ (rv3 F6, F1): an `attack` layer follows the note only with `track` on, from `root`; the asset's own
    /// pitch is not known, so no patch with one plays the notes as written by its parameters alone, while against
    /// the same layer a move of `root` is sized (12 keys down: an octave up).
    #[test]
    fn an_asset_layer_follows_from_root_only_with_track_on() {
        let attack = |params: &str| {
            Tuning::of(&patch(&format!(
                r#"{{"schema":1,"generators":[{{"id":"attack1","kind":"attack","params":{{{params}}}}}]}}"#
            )))
        };
        let off = attack(r#""track":false"#);
        assert_eq!(off.layers[0].keytrack, 0.0);
        assert!(
            off.why_not_as_written()[0].contains("one pitch on every note"),
            "{off:?}"
        );
        let on = attack(r#""track":true,"root":60"#);
        assert_eq!((on.layers[0].keytrack, on.layers[0].cents), (1.0, 0.0));
        assert!(!on.plays_the_notes() && on.exact_from_the_notes().is_none());
        assert!(on.why_not_as_written()[0].contains("not known"), "{on:?}");
        let up = attack(r#""track":true,"root":48"#);
        assert_eq!(up.exact_move(&on), Some(1200.0));
        assert_eq!(up.differences(&on), ["attack1.root 60 -> 48 (+1200 cents)"]);
        // With track off, root moves nothing.
        let off48 = attack(r#""track":false,"root":48"#);
        assert_eq!(off48.exact_move(&off), Some(0.0));
        // Track toggled: no one size.
        assert_eq!(on.exact_move(&off), None);
    }
}
