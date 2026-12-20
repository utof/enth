//! **Lane JDT (2026-12-15).** Where the reference's partials lie, so a partial focus can follow an instrument that is
//! not harmonic (docs/agent-cli.md, "Where the pitch comes from"; docs/dsp/match.md, "The phrase objective").
//!
//! The reference patch's heard pitched components ([`Tuning`]'s layers), each with its partial set from the table of
//! pitch facts ([`super::facts::Partials`]): whole harmonics; the stiff-string law of `string` (`docs/dsp/string.md`);
//! the ratio lists of `modal` (after `structure`, a mode at −60 dB or silenced by `position` left out) and
//! `partials` (after `stretch` and `detune`), read from the engine's own functions; one sine for a ladder that rings.
//! A `string` or `modal` at `mix` 100 % with no route into its mix replaces what comes into it (its input is no
//! longer heard); a `comb` and a resonator at a lower mix add theirs to it.
//!
//! **Per window** (its `max_harmonic` and `width_cents`): when every component follows the note fully, sits within a
//! quarter of the band's width of a whole number of octaves from it (lane FXJ), and every partial lies within that
//! of a whole harmonic of its own fundamental, the harmonic focus already sits on them and the window is laid out
//! as before, bit for bit. Otherwise its bands sit on the
//! components' partials (`Model`), and the output names the model. A component whose partials the judge cannot
//! place (a kind the table does not classify, `wt` phase-modulated off a whole ratio) keeps the harmonic focus, with
//! a warning that the reference is not harmonic there.

use enth_dsp::modal as modal_dsp;
use enth_dsp::string as string_dsp;
use enth_patch::{ModuleInstance, Patch};

use super::facts::{self, Partials as Kind, Role};
use super::tuning::{self, Tuning};
use super::{Partials, midi_hz};

/// The level at which a ratio list's entry is off (dB), the catalogue's `PARTIALS_OFF_DB`.
const OFF_DB: f32 = enth_patch::catalogue::PARTIALS_OFF_DB;
/// A `modal` mode whose strike-position weight is under this (amplitude, −40 dB) is left out.
const POSITION_SILENT: f64 = 0.01;
/// Ratios shown in a model's words.
const SHOWN: usize = 6;
/// The stiff string's partials placed by the law: `docs/dsp/string.md` puts partial 7 on it and measures partials 2
/// to 8 against it; above, its four allpass sections fall under the law (measured by lane JDT on a render at
/// `stiffness` 80 %, A2: partials 1 to 8 within 8 cents of it, then −18 cents at 9, −68 at 12, −168 at 16), so a
/// model places partials 1 to 8 and scores no band above them.
pub const STIFF_FIT: u32 = 8;

/// A component's partials, as ratios to its own fundamental.
#[derive(Clone, Debug, PartialEq)]
pub enum Set {
    /// Whole multiples.
    Harmonic,
    /// The stiff-string law with this `B`.
    Stiff(f64),
    /// A list: `(the entry's number, its ratio)`.
    List(Vec<(u32, f64)>),
}

/// One heard pitched component of the reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Component {
    /// The module's id.
    pub id: String,
    /// Its partials.
    pub set: Set,
    /// Its pitch against the played note (cents), at middle C when it does not follow the note fully.
    pub cents: f64,
    /// How much it follows the note.
    pub keytrack: f64,
}

impl Component {
    /// Its fundamental for the MIDI note `m` (Hz).
    pub fn f0(&self, m: f64) -> f64 {
        if self.keytrack == 1.0 {
            midi_hz(m + self.cents / 100.0)
        } else {
            midi_hz(60.0 + self.keytrack * (m - 60.0) + self.cents / 100.0)
        }
    }

    /// Its partials up to `max` that the judge can place (harmonics: partials 1 … `max`; the stiff string: 1 …
    /// [`STIFF_FIT`] at most; a list: every entry), numbered, as ratios to its fundamental.
    pub fn ratios(&self, max: u32) -> Vec<(u32, f64)> {
        match &self.set {
            Set::Harmonic => (1..=max).map(|k| (k, f64::from(k))).collect(),
            Set::Stiff(b) => (1..=max.min(STIFF_FIT))
                .map(|k| (k, string_dsp::law(f64::from(k), *b)))
                .collect(),
            Set::List(l) => l.clone(),
        }
    }

    /// Its partials lie within `tol` cents of whole harmonics of its fundamental, up to `max` (the stiff string by
    /// the law over the whole range: above [`STIFF_FIT`] it lies under the law, off the harmonics all the same).
    fn harmonic_within(&self, max: u32, tol: f64) -> bool {
        let off = |r: f64| {
            let k = r.round();
            k < 1.0 || (1200.0 * enth_dsp::util::math::log2(r / k)).abs() > tol
        };
        match &self.set {
            Set::Harmonic => true,
            Set::Stiff(b) => !(1..=max).any(|k| off(string_dsp::law(f64::from(k), *b))),
            Set::List(l) => !l.iter().any(|(_, r)| off(*r)),
        }
    }

    fn words(&self) -> String {
        let set = match &self.set {
            Set::Harmonic => "harmonic".to_owned(),
            Set::Stiff(b) => format!(
                "stiff string, B {}, partials 1 to {STIFF_FIT} by the law",
                round_sig(*b)
            ),
            Set::List(l) => {
                let mut s: Vec<String> = l.iter().take(SHOWN).map(|(_, r)| round_sig(*r)).collect();
                if l.len() > SHOWN {
                    s.push(format!("… {} in all", l.len()));
                }
                format!("ratios {}", s.join(", "))
            }
        };
        let mut w = format!("{} {set}", self.id);
        if self.keytrack != 1.0 {
            let _ = std::fmt::Write::write_fmt(
                &mut w,
                format_args!(
                    ", keytrack {} % from middle C",
                    round_sig(self.keytrack * 100.0)
                ),
            );
        }
        if self.cents.abs() >= 0.5 {
            let _ = std::fmt::Write::write_fmt(
                &mut w,
                format_args!(", {:+} cents", self.cents.round()),
            );
        }
        w
    }
}

/// Four significant digits.
fn round_sig(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{x}");
    }
    let mag = enth_dsp::util::math::log10(x.abs()).floor();
    let scale = enth_dsp::util::math::pow(10.0, 3.0 - mag);
    format!("{}", (x * scale).round() / scale)
}

/// The reference's partials.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    /// Its heard pitched components, in patch order (what a resonator at full mix replaces left out).
    pub components: Vec<Component>,
    /// What the judge cannot place, in words: a window then keeps the harmonic focus, with a warning.
    pub unplaced: Vec<String>,
}

/// How a partial focus window is laid out against a reference.
#[derive(Clone, Debug, PartialEq)]
pub enum Placement {
    /// On the harmonics of the notes, as without a reference.
    Harmonic,
    /// On the reference's partials.
    Model,
    /// On the harmonics, though the reference is not harmonic there (the words say why).
    HarmonicWarned(String),
}

fn module<'a>(p: &'a Patch, id: &str) -> Option<&'a ModuleInstance> {
    p.modules().map(|(_, m)| m).find(|m| m.id.as_str() == id)
}

/// A resonator at `mix` 100 % with no route into its mix: what comes into it is no longer heard.
fn replaces(p: &Patch, m: &ModuleInstance) -> bool {
    m.get("mix") == Some(100.0)
        && !p
            .routes
            .iter()
            .any(|r| r.dst.module_id() == Some(&m.id) && r.dst.param() == "mix")
}

impl Model {
    /// The partials of `p`, whose tuning is `t`.
    pub fn of(p: &Patch, t: &Tuning) -> Model {
        let mut out = Model::default();
        for u in t.unknown() {
            out.unplaced.push(format!(
                "{u} is a kind the judge's table of pitch facts does not classify"
            ));
        }
        // A layer that plays an asset has the asset's own pitch, which the judge does not know (lane FXJ): no
        // partials are placed for it, as before it changed nothing of the layout.
        for l in t.layers.iter().filter(|l| !l.asset) {
            let Some(m) = module(p, &l.id) else { continue };
            let Some(f) = facts::of(m.kind) else { continue };
            let set = match f.partials {
                Kind::None => continue,
                Kind::Harmonic => Set::Harmonic,
                Kind::StiffString => {
                    let b = string_dsp::inharmonicity(m.get("stiffness").unwrap_or(0.0) * 0.01);
                    if b > 0.0 {
                        Set::Stiff(b)
                    } else {
                        Set::Harmonic
                    }
                }
                Kind::List => {
                    let r = enth_engine::modules::Partials::ratios(&m.values);
                    Set::List(
                        (1..=r.len())
                            .filter(|k| m.get(&format!("l{k}")).is_some_and(|v| v > OFF_DB))
                            .map(|k| (k as u32, f64::from(r[k - 1])))
                            .collect(),
                    )
                }
                Kind::Modes => {
                    let r = enth_engine::modules::Modal::ratios(&m.values);
                    let position = m.get("position").unwrap_or(0.0);
                    Set::List(
                        (1..=r.len())
                            .filter(|k| m.get(&format!("l{k}")).is_some_and(|v| v > OFF_DB))
                            .filter(|k| {
                                modal_dsp::position_weight(position, k - 1) >= POSITION_SILENT
                            })
                            .map(|k| (k as u32, r[k - 1]))
                            .collect(),
                    )
                }
                Kind::Ring => Set::List(vec![(1, 1.0)]),
                // Lane MRF: the harmonics at their detuned ratios, those heard in either spectrum (the morph may move
                // between them during a phrase).
                Kind::Detuned => {
                    let r = enth_engine::modules::Harmonics::ratios(&m.values);
                    let on = |key: String| m.get(&key).is_some_and(|v| v > OFF_DB);
                    Set::List(
                        (1..=r.len())
                            .filter(|k| on(format!("a{k}")) || on(format!("b{k}")))
                            .map(|k| (k as u32, f64::from(r[k - 1])))
                            .collect(),
                    )
                }
            };
            if f.role == Role::Resonator && replaces(p, m) {
                out.components.clear();
            }
            out.components.push(Component {
                id: l.id.clone(),
                set,
                cents: l.cents,
                keytrack: l.keytrack,
            });
            // Audio-rate inputs from another generator off a whole ratio put sidebands where no list says.
            for r in &p.routes {
                if r.dst.module_id() == Some(&m.id)
                    && facts::audio_in(m.kind, r.dst.param())
                    && let Some(why) = tuning::off_whole(p, m, f, &r.src)
                {
                    out.unplaced.push(format!("{}: {why}", m.id));
                }
            }
        }
        out
    }

    /// How a window with this partial focus is laid out. A component sits on the notes' harmonics when it follows
    /// the note fully, its own fundamental lies within a quarter of the band's width of a whole number of octaves
    /// from the note (lane FXJ, rv3 F2: a reference tuned off the note by `fine` −32 had its partials at the bands'
    /// edges), and its partials lie on whole harmonics of that fundamental.
    pub fn placement(&self, p: &Partials) -> Placement {
        let tol = p.width_cents / 4.0;
        let on_octaves = |c: f64| (c - 1200.0 * (c / 1200.0).round()).abs() <= tol;
        let harmonic = self.components.iter().all(|c| {
            c.keytrack == 1.0 && on_octaves(c.cents) && c.harmonic_within(p.max_harmonic, tol)
        });
        if harmonic {
            return Placement::Harmonic;
        }
        if !self.unplaced.is_empty() {
            return Placement::HarmonicWarned(self.unplaced.join("; "));
        }
        Placement::Model
    }

    /// Its components in words: `modal1 ratios 1, 2.756, 5.404, 8.933`.
    pub fn words(&self) -> String {
        self.components
            .iter()
            .map(Component::words)
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::test_patch as patch;

    fn focus() -> Partials {
        Partials {
            width_cents: 60.0,
            max_harmonic: 40,
            transpose_st: 0.0,
            tail_s: 0.5,
        }
    }

    #[test]
    fn harmonic_patches_keep_the_harmonic_focus() {
        for json in [
            r#"{"schema":1,"generators":[{"id":"osc1","kind":"osc"}]}"#,
            r#"{"schema":1,"generators":[{"id":"noise1","kind":"noise"}],"voice_fx":[{"id":"string1","kind":"string"}]}"#,
            r#"{"schema":1,"generators":[{"id":"noise1","kind":"noise"}],"voice_fx":[{"id":"modal1","kind":"modal"}]}"#,
            r#"{"schema":1,"generators":[{"id":"osc1","kind":"osc","params":{"semi":-12}}]}"#,
            r#"{"schema":1,"generators":[{"id":"noise1","kind":"noise"}]}"#,
        ] {
            let p = patch(json);
            let m = Model::of(&p, &Tuning::of(&p));
            assert_eq!(m.placement(&focus()), Placement::Harmonic, "{json}: {m:?}");
        }
    }

    #[test]
    fn a_bell_and_a_stiff_string_are_placed_on_their_partials() {
        let bell = patch(
            r#"{"schema":1,"generators":[{"id":"noise1","kind":"noise"}],
 "voice_fx":[{"id":"modal1","kind":"modal","params":{"r2":2.756,"r3":5.404,"r4":8.933,
   "l5":-60,"l6":-60,"l7":-60,"l8":-60,"l9":-60,"l10":-60,"l11":-60,"l12":-60,"l13":-60,"l14":-60,"l15":-60,"l16":-60}}]}"#,
        );
        let m = Model::of(&bell, &Tuning::of(&bell));
        assert_eq!(m.placement(&focus()), Placement::Model);
        assert_eq!(m.components.len(), 1, "{m:?}");
        assert_eq!(m.words(), "modal1 ratios 1, 2.756, 5.404, 8.933");
        let stiff = patch(
            r#"{"schema":1,"generators":[{"id":"noise1","kind":"noise"}],
 "voice_fx":[{"id":"string1","kind":"string","params":{"stiffness":60,"mix":70}}]}"#,
        );
        let m = Model::of(&stiff, &Tuning::of(&stiff));
        assert_eq!(m.placement(&focus()), Placement::Model);
        assert_eq!(
            m.words(),
            "string1 stiff string, B 0.000864, partials 1 to 8 by the law"
        );
        // Partial 8 at 8·√((1 + 64 B)/(1 + B)), and none above it.
        let r = m.components[0].ratios(40);
        assert_eq!(r.len(), 8);
        let want = 8.0 * ((1.0 + 64.0 * 0.000_864) / 1.000_864_f64).sqrt();
        assert!((r[7].1 - want).abs() < 1e-6, "{r:?}");
        // A ratio list that is harmonic within the tolerance keeps the harmonic focus; a narrower one does not.
        let near = patch(
            r#"{"schema":1,"generators":[{"id":"noise1","kind":"noise"}],
 "voice_fx":[{"id":"modal1","kind":"modal","params":{"r3":3.02}}]}"#,
        );
        let m = Model::of(&near, &Tuning::of(&near));
        assert_eq!(m.placement(&focus()), Placement::Harmonic);
        let narrow = Partials {
            width_cents: 20.0,
            ..focus()
        };
        assert_eq!(m.placement(&narrow), Placement::Model);
    }

    /// Lane FXJ (rv3 F2): a harmonic layer tuned off the note by more than a quarter of the band's width (15 cents
    /// at 60) is laid out on its own partials; within it, or a whole number of octaves away, on the harmonics.
    #[test]
    fn a_harmonic_layer_off_the_note_is_placed_on_its_own_partials() {
        let osc = |params: &str| {
            let p = patch(&format!(
                r#"{{"schema":1,"generators":[{{"id":"osc1","kind":"osc","params":{{{params}}}}}]}}"#
            ));
            Model::of(&p, &Tuning::of(&p)).placement(&focus())
        };
        assert_eq!(osc(r#""fine":-32"#), Placement::Model);
        assert_eq!(osc(r#""semi":7"#), Placement::Model);
        for on in [
            r#""fine":-7"#,
            r#""fine":15"#,
            r#""semi":-12"#,
            r#""semi":12,"fine":10"#,
        ] {
            assert_eq!(osc(on), Placement::Harmonic, "{on}");
        }
    }

    #[test]
    fn keytrack_off_full_and_unplaceable_sidebands() {
        let half = patch(
            r#"{"schema":1,"generators":[{"id":"noise1","kind":"noise"}],
 "voice_fx":[{"id":"string1","kind":"string","params":{"keytrack":50}}]}"#,
        );
        let m = Model::of(&half, &Tuning::of(&half));
        assert_eq!(m.placement(&focus()), Placement::Model);
        // A2 (MIDI 45) at 50 %: 60 − 7.5 = 52.5.
        assert!((m.components[0].f0(45.0) - midi_hz(52.5)).abs() < 1e-9);
        let fm = patch(
            r#"{"schema":1,"generators":[{"id":"wt1","kind":"wt"},
 {"id":"osc1","kind":"osc","params":{"wave":"sine","semi":7,"level":0}}],
 "voice_fx":[{"id":"modal1","kind":"modal","params":{"r2":2.756,"mix":50}}],
 "routes":[{"src":"osc1","dst":"wt1.pm","depth":50}]}"#,
        );
        let m = Model::of(&fm, &Tuning::of(&fm));
        match m.placement(&focus()) {
            Placement::HarmonicWarned(w) => assert!(w.contains("wt1: osc1 at 3/2"), "{w}"),
            other => panic!("{other:?}"),
        }
    }
}
