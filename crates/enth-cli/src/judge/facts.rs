//! **Lane JDT (2026-12-15).** Where every module kind's pitch comes from: one row per kind of the catalogue, which the
//! phrase judge reads twice (docs/agent-cli.md, "Where the pitch comes from"):
//!
//! - the **notes guard** ([`super::tuning`]): which modules make or re-tune a pitched component (a generator on the
//!   note, a voice effect that rings at a pitch of its own), which of their parameters move its fundamental and by how
//!   much, its key tracking, and which routes move it;
//! - the **focus** ([`super::model`]): where its partials lie (harmonics, a ratio list, the stiff-string law), so a
//!   partial focus can follow a reference that is not harmonic.
//!
//! **Derived from the catalogue where it can say it, hand-written where it cannot.** A row names parameters by key;
//! their units (semitones, cents, Hz, percent), ranges and whether a route can reach them are read from the
//! catalogue's `ParamSpec`s at run time, and the tests check every key against it. What the catalogue does not say is
//! written here: that `comb.semi` is a pitch (its spec says it moves `spectrum.harmonics_db`), that a negative
//! `comb.feedback` rings an octave under, that a `ladder` rings at its cutoff from 95.2 % `resonance` (lane FLT's
//! measurement), that `osc.sync` puts a later oscillator on the first one's pitch, which parameters move the partials
//! without moving the fundamental. The proposals to move such facts into the catalogue are in the lane's report.
//!
//! **A new kind is classified by adding its row to [`ROWS`]**: its role, the parameters that move its fundamental,
//! those that change its partial set, and its partials. The test `every_kind_has_a_row` fails for a kind without one,
//! and until it has one the judge never takes a patch with it to keep its notes (`unknown` in [`super::tuning`]).

use enth_params::Unit;
use enth_patch::Patch;
use enth_patch::catalogue::ModuleKind;

/// What a kind does with pitch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A generator that plays a pitched tone from the note.
    Pitched,
    /// A generator with no pitch (noise): a [`Role::Resonator`] after it gives the voice one.
    Unpitched,
    /// A voice effect that rings at a pitch of its own, from the note by its key tracking: whatever excites it (a
    /// noise burst, an oscillator's first cycle), the voice is pitched there.
    Resonator,
    /// A voice effect that shapes what passes without a pitch of its own (unless [`Facts::rings`] says when it rings).
    Shaper,
    /// A global effect after the voices: no pitch of its own.
    Global,
    /// A modulator: no sound. Its routes into a pitch key move the pitch (a vibrato, a pitch envelope).
    Modulator,
}

impl Role {
    /// Its name in the output.
    pub const fn name(self) -> &'static str {
        match self {
            Role::Pitched => "pitched",
            Role::Unpitched => "unpitched",
            Role::Resonator => "resonator",
            Role::Shaper => "shaper",
            Role::Global => "global",
            Role::Modulator => "modulator",
        }
    }
}

/// How a parameter moves a fundamental.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// By its value in its catalogue unit (semitones or cents): `semi`, `fine`.
    Offset,
    /// Key tracking in percent: the pitch is `60 + κ·(note − 60)` semitones plus the offsets, so below 100 % it is
    /// pulled toward middle C, and at 0 % every note rings at one pitch.
    Keytrack,
    /// The pitch is this frequency (Hz), key-tracked from middle C (a self-oscillating filter's cutoff).
    Frequency,
    /// Below 0 the pitch falls an octave (a comb's negative feedback puts its teeth between the harmonics).
    OctaveUnderBelowZero,
    /// On, an `osc` after the first enabled one restarts at that one's cycles and plays at its pitch.
    SyncToFirst,
    /// Moves the pitch around its centre (a slow wobble, a per-cycle jitter), as a vibrato route does: no one size.
    Wobble,
    /// Lane TEX's `attack` and `grain`, which play an asset at the asset's own pitch: `track` on plays it at the note's
    /// distance from `root` (off: every note at the asset's own speed). A change of either moves the pitch, by no one
    /// size.
    FromRoot,
}

/// A parameter that moves a fundamental.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PitchKey {
    /// Its key in the kind's parameter table.
    pub key: &'static str,
    /// How.
    pub how: How,
}

const fn key(key: &'static str, how: How) -> PitchKey {
    PitchKey { key, how }
}

/// Where a kind's partials lie, as multiples of its own fundamental.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Partials {
    /// It makes none (noise, a shaper, a global effect, a modulator).
    None,
    /// Whole multiples.
    Harmonic,
    /// The stiff-string law of `docs/dsp/string.md`: partial `k` at `k·√((1 + B k²)/(1 + B))` with `B` from
    /// `stiffness` (`enth_dsp::string::{inharmonicity, law}`); harmonic at 0 %.
    StiffString,
    /// `partials`' ratio list (`r1` … `r16`, a level at −60 dB off) after `stretch` and `detune`
    /// (`enth_engine::modules::Partials::ratios`).
    List,
    /// `modal`'s ratio list after `structure` (`enth_engine::modules::Modal::ratios`), a level at −60 dB or a strike
    /// position that silences a mode off.
    Modes,
    /// One sine at its pitch (a self-oscillating filter's ring).
    Ring,
    /// Whole multiples, each moved by its own detune: `harmonics`' 12 (`t1` … `t12`; lane MRF,
    /// `enth_engine::modules::Harmonics::ratios`), a harmonic off (−60 dB) in both spectra off.
    Detuned,
}

/// When a shaper rings at a pitch of its own (a filter that self-oscillates).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rings {
    /// The parameter that makes it ring.
    pub key: &'static str,
    /// From this value up (in its unit).
    pub from: f32,
    /// The parameters that set the ring's pitch while it rings.
    pub pitch: &'static [PitchKey],
}

/// One kind's pitch facts.
#[derive(Clone, Copy, Debug)]
pub struct Facts {
    /// The kind.
    pub kind: ModuleKind,
    /// What it does with pitch.
    pub role: Role,
    /// The parameters that move its fundamental, and how (a pitched generator's or a resonator's; routes into them
    /// move the pitch).
    pub pitch: &'static [PitchKey],
    /// The parameters that change where its partials lie, or which of them sound, without moving the fundamental.
    pub set: &'static [&'static str],
    /// The 16 ratios `r1` … `r16` and the 16 levels `l1` … `l16` belong to the set too.
    pub lists: bool,
    /// The parameter whose 0 silences it (a generator's `level`, an effect's `mix`), when it has one.
    pub heard: Option<&'static str>,
    /// When a shaper rings at a pitch of its own.
    pub rings: Option<Rings>,
    /// Where its partials lie.
    pub partials: Partials,
    /// In words, one line.
    pub words: &'static str,
}

/// The pitched generators' `semi` and `fine`.
const SEMI_FINE: &[PitchKey] = &[key("semi", How::Offset), key("fine", How::Offset)];
/// A resonator's `semi` and `keytrack`.
const SEMI_KEYTRACK: &[PitchKey] = &[key("semi", How::Offset), key("keytrack", How::Keytrack)];

const fn generator(
    kind: ModuleKind,
    pitch: &'static [PitchKey],
    set: &'static [&'static str],
    partials: Partials,
    words: &'static str,
) -> Facts {
    Facts {
        kind,
        role: Role::Pitched,
        pitch,
        set,
        lists: false,
        heard: Some("level"),
        rings: None,
        partials,
        words,
    }
}

const fn plain(kind: ModuleKind, role: Role, words: &'static str) -> Facts {
    Facts {
        kind,
        role,
        pitch: &[],
        set: &[],
        lists: false,
        heard: None,
        rings: None,
        partials: Partials::None,
        words,
    }
}

/// Every kind's row, in discriminant order.
pub static ROWS: &[Facts] = &[
    Facts {
        set: &["wave", "pw", "table", "position"],
        ..generator(
            ModuleKind::Osc,
            &[
                key("semi", How::Offset),
                key("fine", How::Offset),
                key("sync", How::SyncToFirst),
            ],
            &[],
            Partials::Harmonic,
            "a tone on the note plus semi and fine; with sync on, an osc after the first enabled one plays at that one's pitch",
        )
    },
    Facts {
        heard: Some("level"),
        ..plain(
            ModuleKind::Noise,
            Role::Unpitched,
            "unpitched; a resonator after it (string, comb, modal) gives the voice a pitch",
        )
    },
    plain(
        ModuleKind::Svf,
        Role::Shaper,
        "a filter: its cutoff and keytrack set no pitch (its top resonance, Q 25, does not self-oscillate)",
    ),
    plain(
        ModuleKind::Adsr,
        Role::Modulator,
        "no sound; a route from it into a pitch key is a pitch envelope",
    ),
    plain(
        ModuleKind::Lfo,
        Role::Modulator,
        "no sound; a route from it into a pitch key is a vibrato",
    ),
    plain(
        ModuleKind::Reverb,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    plain(
        ModuleKind::Comp,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    Facts {
        set: &["rate", "bits"],
        ..plain(
            ModuleKind::Dist,
            Role::Shaper,
            "adds harmonics of what passes; downsampling (rate) and bits fold some off the harmonics, which the judge does not compute",
        )
    },
    Facts {
        set: &[
            "table",
            "position",
            "warp",
            "warp_amount",
            "pm_index",
            "feedback",
            "unison",
            "detune",
        ],
        ..generator(
            ModuleKind::Wt,
            SEMI_FINE,
            &[],
            Partials::Harmonic,
            "a tone on the note plus semi and fine; PM or AM from another generator adds sidebands at its pitch, harmonic only when the two are in a whole ratio",
        )
    },
    plain(
        ModuleKind::Ott,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    Facts {
        kind: ModuleKind::Comb,
        role: Role::Resonator,
        pitch: &[
            key("semi", How::Offset),
            key("keytrack", How::Keytrack),
            key("feedback", How::OctaveUnderBelowZero),
        ],
        set: &["damping"],
        lists: false,
        heard: Some("mix"),
        rings: None,
        partials: Partials::Harmonic,
        words: "rings at the note by keytrack (from middle C) plus semi, an octave under with a negative feedback; its input passes too",
    },
    plain(
        ModuleKind::Formant,
        Role::Shaper,
        "a vowel filter: its shift moves the formants, not the pitch",
    ),
    plain(
        ModuleKind::Mseg,
        Role::Modulator,
        "no sound; a route from it into a pitch key moves the pitch",
    ),
    plain(
        ModuleKind::Chorus,
        Role::Global,
        "after the voices; its modulated delays wobble the pitch slightly around the note, not read",
    ),
    plain(
        ModuleKind::Phaser,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    plain(
        ModuleKind::Eq,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    plain(
        ModuleKind::Delay,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    Facts {
        rings: Some(Rings {
            key: "resonance",
            from: 95.2,
            pitch: &[
                key("cutoff", How::Frequency),
                key("keytrack", How::Keytrack),
            ],
        }),
        heard: Some("mix"),
        partials: Partials::Ring,
        ..plain(
            ModuleKind::Ladder,
            Role::Shaper,
            "a filter; from 95.2 % resonance it rings at its cutoff (keytracked from middle C), a sine the judge counts as a layer",
        )
    },
    plain(
        ModuleKind::Vocal,
        Role::Shaper,
        "a vowel filter: its breath and consonant noise are unpitched, its shift moves the formants, not the pitch",
    ),
    plain(
        ModuleKind::Width,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    plain(
        ModuleKind::ReverbSend,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    plain(
        ModuleKind::DelaySend,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    generator(
        ModuleKind::Spectrum,
        SEMI_FINE,
        &[],
        Partials::Harmonic,
        "a tone on the note plus semi and fine; its two spectra are harmonic levels",
    ),
    plain(
        ModuleKind::Safety,
        Role::Global,
        "after the voices; no pitch of its own",
    ),
    generator(
        ModuleKind::Glottis,
        &[
            key("semi", How::Offset),
            key("fine", How::Offset),
            key("flutter", How::Wobble),
            key("jitter", How::Wobble),
        ],
        &[],
        Partials::Harmonic,
        "a glottal pulse on the note plus semi and fine; flutter and jitter move its pitch around the note, as a vibrato does",
    ),
    Facts {
        lists: true,
        ..generator(
            ModuleKind::Partials,
            SEMI_FINE,
            &["stretch", "detune"],
            Partials::List,
            "16 sines on the note plus semi and fine at its own ratios (inharmonic by design), moved by stretch and detune",
        )
    },
    Facts {
        kind: ModuleKind::Modal,
        role: Role::Resonator,
        pitch: SEMI_KEYTRACK,
        set: &["structure", "position"],
        lists: true,
        heard: Some("mix"),
        rings: None,
        partials: Partials::Modes,
        words: "16 modes at its own ratios to its pitch, the note by keytrack (from middle C) plus semi; structure stretches the ratios",
    },
    generator(
        ModuleKind::Pad,
        SEMI_FINE,
        &["width", "width_scale"],
        Partials::Harmonic,
        "an ensemble on the note plus semi and fine: narrow bands around the harmonics (width)",
    ),
    Facts {
        kind: ModuleKind::String,
        role: Role::Resonator,
        pitch: SEMI_KEYTRACK,
        set: &["stiffness", "damping"],
        lists: false,
        heard: Some("mix"),
        rings: None,
        partials: Partials::StiffString,
        words: "rings at the note by keytrack (from middle C) plus semi; stiffness sharpens the upper partials by the stiff-string law, damping slightly at low notes",
    },
    // Lane TEX: the asset's own pitch, if it has one (a click or a breath has none). Lane FXJ (rv3 F6): its own pitch is
    // not known, so it is a layer that follows the note only with track on (from root), and never taken to play the
    // notes as written without a reference.
    generator(
        ModuleKind::Attack,
        &[
            key("semi", How::Offset),
            key("fine", How::Offset),
            key("track", How::FromRoot),
            key("root", How::FromRoot),
        ],
        &["start"],
        Partials::Harmonic,
        "plays its asset once per note at the asset's own pitch plus semi and fine, from the note's distance to root with track on (off: one pitch on every note); a click or breath has none. The judge does not know the asset's pitch: against a reference playing the same asset, semi, fine and root (with track on) move it by their size; otherwise the estimate decides",
    ),
    // Lane TEX: the same pitch rule, each grain scattered around it by pitch_spread.
    generator(
        ModuleKind::Grain,
        &[
            key("semi", How::Offset),
            key("fine", How::Offset),
            key("track", How::FromRoot),
            key("root", How::FromRoot),
            key("pitch_spread", How::Wobble),
        ],
        &["position", "position_spread", "length", "density"],
        Partials::Harmonic,
        "reads its asset as a cloud of grains at the asset's own pitch plus semi and fine, from the note's distance to root with track on (off: one pitch on every note); pitch_spread scatters each grain's pitch around it, and short dense grains add sidebands at the density. As attack's, the asset's own pitch is not known",
    ),
    // Lane LAG: a modulator, as `mseg`.
    plain(
        ModuleKind::Lag,
        Role::Modulator,
        "no sound; a route from it into a pitch key moves the pitch, slewed (a portamento-like glide)",
    ),
    // Lane V3F: a vowel filter, as `vocal`.
    plain(
        ModuleKind::Tract,
        Role::Shaper,
        "a vocal tract: its breath and consonant noise are unpitched, its shift moves the formants, not the pitch",
    ),
    // Lane MRF: 12 sines on whole multiples, each with its own small detune; the levels and the morph decide which
    // sound.
    generator(
        ModuleKind::Harmonics,
        SEMI_FINE,
        HARMONICS_SET,
        Partials::Detuned,
        "12 sines on the note plus semi and fine at whole multiples, each moved by its own detune (t1 … t12, up to 50 cents); the A and B levels and the morph decide which sound",
    ),
];

/// `harmonics`' parameters that move its partials or decide which sound, without moving the fundamental (lane MRF):
/// the morph, the 12 detunes and the 24 levels.
const HARMONICS_SET: &[&str] = &[
    "morph", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "t8", "t9", "t10", "t11", "t12", "a1", "a2",
    "a3", "a4", "a5", "a6", "a7", "a8", "a9", "a10", "a11", "a12", "b1", "b2", "b3", "b4", "b5",
    "b6", "b7", "b8", "b9", "b10", "b11", "b12",
];

/// The row of `kind`, when the table has one.
pub fn of(kind: ModuleKind) -> Option<&'static Facts> {
    ROWS.iter().find(|r| r.kind == kind)
}

/// Cents per unit of a parameter that moves the pitch by its value ([`How::Offset`]), from the catalogue: 100 for
/// semitones, 1 for cents, 1200 for octaves; `None` for any other unit.
pub fn cents_per_unit(kind: ModuleKind, key: &str) -> Option<f64> {
    match kind.param(key)?.unit {
        Unit::Semitones => Some(100.0),
        Unit::Cents => Some(1.0),
        Unit::Octaves => Some(1200.0),
        _ => None,
    }
}

/// Whether `key` is an audio input of `kind`, from the catalogue (`flags.audio`: `wt`'s `pm` and `am`): a route
/// from a generator into one adds sidebands at that generator's pitch, so the partial set changes, and when the two
/// pitches are not in a whole ratio the heard fundamental falls under the note (such a route is then a pitch mover).
pub fn audio_in(kind: ModuleKind, key: &str) -> bool {
    kind.param(key).is_some_and(|s| s.flags.audio)
}

impl Facts {
    /// Whether `param` changes where its partials lie or which sound ([`Facts::set`], and the lists when it has
    /// them).
    pub fn in_set(&self, param: &str) -> bool {
        self.set.contains(&param)
            || (self.lists
                && param
                    .strip_prefix('r')
                    .or_else(|| param.strip_prefix('l'))
                    .and_then(|n| n.parse::<usize>().ok())
                    .is_some_and(|n| (1..=16).contains(&n)))
    }
}

/// Where the candidate `a` and the reference `b` differ in a parameter that changes a module's partial set without
/// moving its fundamental ([`Facts::set`], the ratio and level lists), module by module of the same id and kind, as
/// `modal1.r2 2.756 -> 3.1` (the reference's value first).
pub fn set_differences(a: &Patch, b: &Patch) -> Vec<String> {
    let mut out = Vec::new();
    for (_, m) in a.modules() {
        let Some(f) = of(m.kind) else { continue };
        let Some((_, r)) = b.find(&m.id) else {
            continue;
        };
        if r.kind != m.kind {
            continue;
        }
        for s in m.kind.params().iter().filter(|s| f.in_set(s.key)) {
            if let (Some(x), Some(y)) = (r.get(s.key), m.get(s.key))
                && x.to_bits() != y.to_bits()
            {
                out.push(format!("{}.{} {x} -> {y}", m.id, s.key));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use enth_patch::Section;

    #[test]
    fn every_kind_has_a_row() {
        // A new kind must say where its pitch comes from: add its row to `ROWS` in crates/enth-cli/src/judge/facts.rs
        // (role, the parameters that move its fundamental, those that change its partials, its partials).
        let missing: Vec<String> = ModuleKind::ALL
            .iter()
            .filter(|k| of(**k).is_none())
            .map(|k| format!("`{}` ({})", k.key(), *k as u8))
            .collect();
        assert!(
            missing.is_empty(),
            "kinds with no row in the judge's table of pitch facts (crates/enth-cli/src/judge/facts.rs, ROWS): {}; \
             add one per kind (docs/agent-cli.md, \"Where the pitch comes from\")",
            missing.join(", ")
        );
        // One row per kind, in discriminant order.
        let kinds: Vec<ModuleKind> = ROWS.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, ModuleKind::ALL);
    }

    #[test]
    fn rows_agree_with_the_catalogue() {
        for r in ROWS {
            let k = r.kind;
            let spec = |key: &str| {
                k.param(key)
                    .unwrap_or_else(|| panic!("{}: no parameter `{key}`", k.key()))
            };
            // The role fits the section.
            let ok = match r.role {
                Role::Pitched | Role::Unpitched => k.section() == Section::Generators,
                Role::Resonator | Role::Shaper => k.section() == Section::VoiceFx,
                Role::Global => k.section() == Section::Fx,
                Role::Modulator => k.section() == Section::Modulators,
            };
            assert!(
                ok,
                "{}: role {} in {:?}",
                k.key(),
                r.role.name(),
                k.section()
            );
            let pitch_key = |key: &str| {
                r.pitch
                    .iter()
                    .chain(r.rings.iter().flat_map(|x| x.pitch.iter()))
                    .any(|k| k.key == key)
            };
            // Every key exists, with a unit that fits how it moves the pitch.
            for p in r
                .pitch
                .iter()
                .chain(r.rings.iter().flat_map(|x| x.pitch.iter()))
            {
                let s = spec(p.key);
                let unit_ok = match p.how {
                    How::Offset => cents_per_unit(k, p.key).is_some(),
                    How::Keytrack => s.unit == Unit::Percent,
                    How::Frequency => s.unit == Unit::Hz,
                    How::OctaveUnderBelowZero => s.min() < 0.0,
                    How::SyncToFirst | How::FromRoot => s.unit == Unit::None,
                    How::Wobble => true,
                };
                assert!(
                    unit_ok,
                    "{}.{}: {:?} with unit {:?}",
                    k.key(),
                    p.key,
                    p.how,
                    s.unit
                );
            }
            for key in r.set.iter().chain(r.heard.iter()) {
                spec(key);
            }
            if let Some(x) = r.rings {
                spec(x.key);
                assert_eq!(r.role, Role::Shaper, "{}", k.key());
            }
            if r.lists {
                for n in 1..=16 {
                    spec(&format!("r{n}"));
                    spec(&format!("l{n}"));
                }
            }
            // What makes sound has partials, and only it.
            let sounds = matches!(r.role, Role::Pitched | Role::Resonator) || r.rings.is_some();
            assert_eq!(sounds, r.partials != Partials::None, "{}", k.key());
            assert_eq!(
                matches!(r.role, Role::Pitched | Role::Resonator),
                !r.pitch.is_empty(),
                "{}",
                k.key()
            );
            // Derived: a parameter the catalogue says moves the pitch is a pitch key of its kind's row, and every
            // semitone parameter of a kind that makes a pitch is one (`comb.semi` says it moves the harmonics).
            for s in k.params() {
                let by_catalogue = s.perceptual == Some("pitch.f0_hz");
                let semitones =
                    s.unit == Unit::Semitones && matches!(r.role, Role::Pitched | Role::Resonator);
                if by_catalogue || semitones {
                    assert!(
                        pitch_key(s.key),
                        "{}.{}: the catalogue says it moves the pitch, and the row does not name it",
                        k.key(),
                        s.key
                    );
                }
            }
            // An audio input (derived) sits on a pitched generator, whose sidebands the notes guard reads.
            if k.params().iter().any(|s| s.flags.audio) {
                assert_eq!(r.role, Role::Pitched, "{}", k.key());
            }
            // A generator with a semitone parameter is pitched; one without is not.
            if k.section() == Section::Generators {
                let has = k.params().iter().any(|s| s.unit == Unit::Semitones);
                assert_eq!(has, r.role == Role::Pitched, "{}", k.key());
            }
        }
    }

    #[test]
    fn the_docs_table_has_every_kind() {
        // The table is documented once, where the judge is (docs/agent-cli.md, "Where the pitch comes from").
        let doc = include_str!("../../../../docs/agent-cli.md");
        for k in ModuleKind::ALL {
            assert!(
                doc.contains(&format!(
                    "\n| `{}` | {} |",
                    k.key(),
                    of(*k).map_or("", |r| r.role.name())
                )),
                "docs/agent-cli.md's table of pitch facts has no row `{}` with its role",
                k.key()
            );
        }
    }

    #[test]
    fn sizes_come_from_the_units() {
        assert_eq!(cents_per_unit(ModuleKind::Osc, "semi"), Some(100.0));
        assert_eq!(cents_per_unit(ModuleKind::Osc, "fine"), Some(1.0));
        assert_eq!(cents_per_unit(ModuleKind::String, "semi"), Some(100.0));
        assert_eq!(cents_per_unit(ModuleKind::Comb, "keytrack"), None);
        let modal = of(ModuleKind::Modal).unwrap_or_else(|| unreachable!("a row"));
        assert!(modal.in_set("r3") && modal.in_set("l16") && modal.in_set("structure"));
        assert!(!modal.in_set("r17") && !modal.in_set("semi") && !modal.in_set("d3"));
    }
}
