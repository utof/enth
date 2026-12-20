//! The presentation table: how a card shows its parameters. UI data, not catalogue data: the catalogue says what a
//! parameter is, this says how it fits a 56 px knob cell or a lane card.
//!
//! - The control follows from the spec alone ([`control`]): a knob for numbers, a stepped knob for integers and
//!   long enums, a segmented control for short enums, a switch for toggles.
//! - Short labels where the catalogue's display name doesn't fit a cell ("Pulse width" → "Width"), and short item
//!   labels where an enum's names don't fit a segment or a knob's value line ("Low-pass" → "LP").
//! - The enum the header names after the title (an oscillator's wave, a filter's mode).
//!
//! A test checks that every entry names a key and an item that exist in the catalogue.

use enth_params::{EnumItem, Kind, ParamSpec, Tier};
use enth_patch::ModuleKind;

use super::view::{CardKind, VISIBLE_TIER};
use crate::Theme;
use crate::theme::Category;

/// Which control a parameter gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// A continuous knob (`Float`).
    Knob,
    /// A knob with this many steps (`Int`, or an enum longer than `size.cards.max_segments`): it snaps, and a slow
    /// drag accumulates until the next step.
    Stepped(u32),
    /// A segmented control (an enum of at most `size.cards.max_segments` items).
    Segmented,
    /// An on/off switch (`Toggle`).
    Toggle,
}

/// The control for `spec`.
pub fn control(theme: &Theme, spec: &ParamSpec) -> Control {
    match spec.kind {
        Kind::Float { .. } => Control::Knob,
        Kind::Enum(items) if items.len() <= usize::from(theme.size.cards.max_segments) => {
            Control::Segmented
        }
        Kind::Int { .. } | Kind::Enum(_) => Control::Stepped(spec.step_count().unwrap_or(1)),
        Kind::Toggle => Control::Toggle,
    }
}

/// Whether the knob's arc starts at the centre: a range symmetric around zero (semitones, cents, pan).
pub fn bipolar(spec: &ParamSpec) -> bool {
    matches!(spec.kind, Kind::Float { min, max, .. } if min < 0.0 && min == -max)
}

/// The key of a card kind in the tables below (a module kind's catalogue key, or `voice`, `master`).
pub fn kind_key(kind: CardKind) -> &'static str {
    match kind {
        CardKind::Module(k) => k.key(),
        CardKind::Voice => "voice",
        CardKind::Master => "master",
    }
}

/// The short name a card title starts with ("Osc 1", "Env 2").
pub fn short_name(kind: ModuleKind) -> &'static str {
    match kind {
        ModuleKind::Osc => "Osc",
        ModuleKind::Noise => "Noise",
        ModuleKind::Svf => "Filter",
        ModuleKind::Adsr => "Env",
        ModuleKind::Lfo => "LFO",
        ModuleKind::Reverb => "Reverb",
        ModuleKind::Comp => "Comp",
        // S2a's kinds (in the Add menu since INT-S2a listed them; SKS and EDS own their cards).
        ModuleKind::Dist => "Dist",
        ModuleKind::Wt => "WT",
        ModuleKind::Ott => "OTT",
        ModuleKind::Comb => "Comb",
        ModuleKind::Formant => "Formant",
        ModuleKind::Mseg => "MSEG",
        ModuleKind::Chorus => "Chorus",
        ModuleKind::Phaser => "Phaser",
        ModuleKind::Eq => "EQ",
        ModuleKind::Delay => "Delay",
        ModuleKind::Ladder => "Ladder",
        // Lane VOX's hidden kind: not in the Add menu; a patch that has one still shows its card.
        ModuleKind::Vocal => "Vocal",
        // Lane WID's hidden kinds (not in the Add menu; a patch may still hold one).
        ModuleKind::Width => "Width",
        ModuleKind::ReverbSend => "Rev send",
        ModuleKind::DelaySend => "Dly send",
        ModuleKind::Spectrum => "Spectrum",
        ModuleKind::Safety => "Safety",
        ModuleKind::Glottis => "Glottis",
        // Lane SNP's hidden kind.
        ModuleKind::Partials => "Partials",
        // Lane RES's hidden kind.
        ModuleKind::Modal => "Modal",
        // Lane PAD's hidden kind.
        ModuleKind::Pad => "Pad",
        // Lane STR's hidden kind.
        ModuleKind::String => "String",
        // Lane TEX's hidden kind.
        ModuleKind::Attack => "Attack",
        ModuleKind::Grain => "Grain",
        // Lane LAG's hidden kind.
        ModuleKind::Lag => "Lag",
        // Lane V3F's hidden kind.
        ModuleKind::Tract => "Tract",
        // Lane MRF's hidden kind.
        ModuleKind::Harmonics => "Harmonics",
    }
}

/// The category stripe of a card. The built-ins take the neutral modulator grey.
pub fn category(kind: CardKind) -> Category {
    match kind {
        CardKind::Module(k) => match k.section() {
            enth_patch::Section::Generators => Category::Generator,
            enth_patch::Section::VoiceFx => Category::Filter,
            enth_patch::Section::Modulators => Category::Modulator,
            enth_patch::Section::Fx => Category::Effect,
        },
        CardKind::Voice | CardKind::Master => Category::Modulator,
    }
}

/// The tiers a card of this kind shows before its "More" disclosure: [`VISIBLE_TIER`] (basic and intermediate), except
/// for a kind with more intermediate controls than a strip's row holds. `wt` has 18 parameters, 5 of them basic: it
/// shows those and keeps the other 13 behind "More", in rows of what the strip fits (lane SKS; lane EDS's dense cards
/// may change this).
pub fn visible_tier(kind: CardKind) -> Tier {
    match kind {
        CardKind::Module(ModuleKind::Wt) => Tier::Basic,
        _ => VISIBLE_TIER,
    }
}

/// Short labels for parameters whose catalogue name is too long for a knob cell: (kind, key, label).
pub const LABELS: &[(&str, &str, &str)] = &[
    ("osc", "semi", "Semi"),
    ("osc", "pw", "Width"),
    ("osc", "sync", "Sync"),
    ("osc", "table", "Table"),
    ("osc", "phase_mode", "Start"),
    ("osc", "phase", "Phase"),
    ("svf", "resonance", "Reso"),
    ("svf", "keytrack", "Key track"),
    ("lfo", "phase_mode", "Start"),
    ("lfo", "phase", "Phase"),
    ("wt", "table", "Table"),
    ("wt", "warp_amount", "Amount"),
    ("wt", "phase_mode", "Start"),
    ("wt", "phase", "Phase"),
    ("reverb", "room", "Room"),
    ("reverb", "early", "Early"),
    ("reverb", "low_damp", "Low damp"),
    ("reverb", "high_damp", "High damp"),
    // Lane WID's hidden `reverb_send` starts with the reverb's table: the same labels.
    ("reverb_send", "room", "Room"),
    ("reverb_send", "early", "Early"),
    ("reverb_send", "low_damp", "Low damp"),
    ("reverb_send", "high_damp", "High damp"),
    ("voice", "mode", "Mode"),
    ("master", "level", "Level"),
    // Lane VOX's hidden `vocal`: the levels and the consonant's three knobs.
    ("vocal", "level1", "Level 1"),
    ("vocal", "level2", "Level 2"),
    ("vocal", "level3", "Level 3"),
    ("vocal", "consonant", "Cons"),
    ("vocal", "consonant_freq", "Cons freq"),
    ("vocal", "consonant_width", "Cons width"),
    // Lane V3F's hidden `tract`: the breath's and the consonant's knobs.
    ("tract", "breath_width", "Br width"),
    ("tract", "breath_level1", "Breath 1"),
    ("tract", "breath_level2", "Breath 2"),
    ("tract", "breath_level3", "Breath 3"),
    ("tract", "breath_level4", "Breath 4"),
    ("tract", "consonant", "Cons"),
    ("tract", "cons1_freq", "C1 freq"),
    ("tract", "cons1_width", "C1 width"),
    ("tract", "cons1_level", "C1 level"),
    ("tract", "cons2_freq", "C2 freq"),
    ("tract", "cons2_width", "C2 width"),
    ("tract", "cons2_level", "C2 level"),
    // Lane SPC's hidden `spectrum` (no card of its own yet; these keep the generic card's cells readable).
    ("spectrum", "semi", "Semi"),
    ("spectrum", "formant_gain", "F gain"),
    ("spectrum", "odd_even", "Odd/ev"),
    ("spectrum", "phase_mode", "Start"),
    ("spectrum", "phase", "Phase"),
    // Lane GLO's hidden `glottis`, the same way.
    ("glottis", "semi", "Semi"),
    ("glottis", "breath_pulse", "Pulse"),
    ("glottis", "phase_mode", "Start"),
    ("glottis", "phase", "Phase"),
    // Lane SNP's hidden `partials` (no card of its own yet; the same).
    ("partials", "semi", "Semi"),
    ("partials", "decay_tilt", "Tilt"),
    ("partials", "phase_mode", "Start"),
    // Lane UIB: its card's "More" shows it as a knob cell, dense too ("Start phase" is 59 px).
    ("partials", "phase", "Phase"),
    // Lane RES's hidden `modal` (no card of its own yet; the same).
    ("modal", "semi", "Semi"),
    ("modal", "keytrack", "Track"),
    ("modal", "structure", "Struct"),
    ("modal", "brightness", "Bright"),
    // Lane PAD's hidden `pad` (no card of its own yet; the same).
    ("pad", "semi", "Semi"),
    ("pad", "formant_gain", "F gain"),
    ("pad", "odd_even", "Odd/ev"),
    ("pad", "phase_mode", "Mode"),
    ("pad", "width_scale", "Scale"),
    // Lane STR's hidden `string` (no card of its own yet; the same).
    ("string", "semi", "Semi"),
    ("string", "keytrack", "Track"),
    ("string", "stiffness", "Stiff"),
    // Lane TEX's hidden `attack` (no card of its own yet; the same).
    ("attack", "semi", "Semi"),
    ("attack", "track", "Track"),
    ("attack", "root", "Root"),
    ("attack", "velocity", "Vel"),
    ("grain", "position", "Pos"),
    ("grain", "position_spread", "Scatter"),
    ("grain", "length", "Length"),
    ("grain", "density", "Density"),
    ("grain", "semi", "Semi"),
    ("grain", "track", "Track"),
    ("grain", "root", "Root"),
    ("grain", "pitch_spread", "Detune"),
    ("grain", "shape", "Shape"),
    ("grain", "stereo_spread", "Width"),
    // Lane MRF's hidden `harmonics` (no card of its own yet; the same as `partials`).
    ("harmonics", "semi", "Semi"),
    ("harmonics", "phase_mode", "Start"),
    ("harmonics", "phase", "Phase"),
];

/// Short item labels for segments and a stepped knob's value line: (kind, key, item key, label).
pub const ITEMS: &[(&str, &str, &str, &str)] = &[
    ("osc", "wave", "table", "Table"),
    ("osc", "phase_mode", "seeded", "Seed"),
    ("svf", "mode", "lp", "LP"),
    ("svf", "mode", "bp", "BP"),
    ("svf", "mode", "hp", "HP"),
    ("lfo", "shape", "saw_up", "Saw up"),
    ("lfo", "shape", "saw_down", "Saw dn"),
    ("lfo", "shape", "sample_hold", "S & H"),
    ("lfo", "shape", "smooth_random", "Smooth"),
    ("lfo", "scope", "voice", "Voice"),
    ("lfo", "phase_mode", "seeded", "Seed"),
    ("wt", "table", "fm", "FM"),
    ("wt", "table", "fm_octave", "FM oct"),
    ("wt", "table", "formant", "Formant"),
    ("wt", "table", "metal", "Metal"),
    ("wt", "warp", "asymmetric", "Asym"),
    ("wt", "phase_mode", "seeded", "Seed"),
    // S2a's segmented modes, short enough for a lane card's row beside its label (lane EDS): `ladder` as `svf`'s are,
    // `chorus` and `mseg` by their longest item.
    ("ladder", "mode", "lp24", "LP 24"),
    ("ladder", "mode", "lp12", "LP 12"),
    ("ladder", "mode", "bp", "BP"),
    ("ladder", "mode", "hp", "HP"),
    ("chorus", "mode", "ensemble", "Ens"),
    ("mseg", "mode", "one_shot", "Once"),
    ("mseg", "mode", "sustain_loop", "Sustain"),
];

/// Shorter labels for the dense layout's cells (lane EDS), which are `size.dense.cell_width` wide (48 px) where layout 1's
/// are 56: the labels of S2a's parameters whose name does not fit them. (kind, key, label). A test measures every label
/// of every S2a kind against the dense cell.
pub const DENSE_LABELS: &[(&str, &str, &str)] = &[
    ("chorus", "feedback", "Feedbk"),
    ("phaser", "feedback", "Feedbk"),
    ("delay", "feedback", "Feedbk"),
    ("comb", "feedback", "Feedbk"),
    ("wt", "feedback", "Feedbk"),
    ("svf", "keytrack", "Key trk"),
    ("comb", "keytrack", "Key trk"),
    ("ladder", "keytrack", "Key trk"),
    ("comb", "semi", "Semi"),
    ("wt", "semi", "Semi"),
    ("wt", "pm_index", "PM idx"),
    ("delay", "ping_pong", "Ping"),
    ("comp", "threshold", "Thresh"),
    ("voice", "polyphony", "Voices"),
    ("dist", "keep_lows", "Keep low"),
    ("formant", "f1", "Form 1"),
    ("formant", "f2", "Form 2"),
    ("formant", "resonance", "Reso"),
    ("ladder", "resonance", "Reso"),
    ("ott", "downward", "Down"),
    ("ott", "high_gain", "Hi gain"),
    ("eq", "low_freq", "Lo shelf"),
    ("eq", "high_freq", "Hi shelf"),
    ("eq", "high_gain", "Hi gain"),
    ("eq", "bell1_gain", "B1 gain"),
    ("eq", "bell2_gain", "B2 gain"),
    ("vocal", "f1", "Form 1"),
    ("vocal", "f2", "Form 2"),
    ("vocal", "f3", "Form 3"),
    ("vocal", "resonance", "Reso"),
    ("vocal", "consonant_freq", "C freq"),
    ("vocal", "consonant_width", "C width"),
    // Lane V3F's hidden `tract` (2026-12-20).
    ("tract", "f1", "Form 1"),
    ("tract", "f2", "Form 2"),
    ("tract", "f3", "Form 3"),
    ("tract", "bw1", "Wid 1"),
    ("tract", "bw2", "Wid 2"),
    ("tract", "bw3", "Wid 3"),
    ("tract", "breath_width", "B width"),
    ("tract", "breath_level1", "Br 1"),
    ("tract", "breath_level2", "Br 2"),
    ("tract", "breath_level3", "Br 3"),
    ("tract", "breath_level4", "Br 4"),
    ("tract", "cons1_width", "C1 wid"),
    ("tract", "cons1_level", "C1 lvl"),
    ("tract", "cons2_width", "C2 wid"),
    ("tract", "cons2_level", "C2 lvl"),
    // Lane WID's hidden kinds (2026-12-14).
    ("width", "crossover", "Split"),
    ("width", "low_width", "Lows"),
    ("width", "high_width", "Highs"),
    ("width", "stereoize", "Stereo"),
    ("reverb_send", "pre_delay", "Pre"),
    ("reverb_send", "pre_sync", "Pre sync"),
    ("reverb_send", "pre_beats", "Pre div"),
    ("reverb_send", "duck_threshold", "Thresh"),
    ("reverb_send", "duck_release", "Release"),
    ("delay_send", "feedback", "Feedbk"),
    ("delay_send", "ping_pong", "Ping"),
    ("delay_send", "pre_delay", "Pre"),
    ("delay_send", "pre_sync", "Pre sync"),
    ("delay_send", "pre_beats", "Pre div"),
    ("delay_send", "duck_threshold", "Thresh"),
    ("delay_send", "duck_release", "Release"),
];

/// Shorter item labels for the dense layout's stepped knobs, whose value line is a cell wide (lane EDS): (kind, key,
/// item key, label).
pub const DENSE_ITEMS: &[(&str, &str, &str, &str)] = &[
    ("dist", "mode", "asymmetric", "Asym"),
    ("dist", "mode", "triangle_fold", "Tri fold"),
    ("dist", "mode", "downsample", "Decim"),
];

/// The enum parameter a card's header names after its title (an oscillator's wave, a filter's mode), if any.
pub const HEADER_ENUM: &[(&str, &str)] = &[
    ("osc", "wave"),
    ("noise", "color"),
    ("svf", "mode"),
    ("lfo", "shape"),
    ("wt", "table"),
    ("voice", "mode"),
];

/// A parameter's label in a cell: the short label if it has one, else the catalogue's name.
pub fn label(kind: CardKind, spec: &ParamSpec) -> &'static str {
    let k = kind_key(kind);
    LABELS
        .iter()
        .find(|(kk, key, _)| *kk == k && *key == spec.key)
        .map_or(spec.name, |(_, _, label)| label)
}

/// A parameter's label in a cell of the dense layout (lane EDS): [`DENSE_LABELS`] first, then [`label`].
pub fn label_in(kind: CardKind, spec: &ParamSpec, dense: bool) -> &'static str {
    let k = kind_key(kind);
    dense
        .then(|| {
            DENSE_LABELS
                .iter()
                .find(|(kk, key, _)| *kk == k && *key == spec.key)
                .map(|(_, _, label)| *label)
        })
        .flatten()
        .unwrap_or_else(|| label(kind, spec))
}

/// An enum item's label in the dense layout (lane EDS): [`DENSE_ITEMS`] first, then [`item_label`].
pub fn item_label_in(
    kind: CardKind,
    spec: &ParamSpec,
    item: &EnumItem,
    dense: bool,
) -> &'static str {
    let k = kind_key(kind);
    dense
        .then(|| {
            DENSE_ITEMS
                .iter()
                .find(|(kk, key, ik, _)| *kk == k && *key == spec.key && *ik == item.key)
                .map(|(.., label)| *label)
        })
        .flatten()
        .unwrap_or_else(|| item_label(kind, spec, item))
}

/// An enum item's short label (segments, a stepped knob's value), else its catalogue name.
pub fn item_label(kind: CardKind, spec: &ParamSpec, item: &EnumItem) -> &'static str {
    let k = kind_key(kind);
    ITEMS
        .iter()
        .find(|(kk, key, ik, _)| *kk == k && *key == spec.key && *ik == item.key)
        .map_or(item.name, |(.., label)| label)
}

/// The key of the enum the header names, if this kind has one.
pub fn header_enum(kind: CardKind) -> Option<&'static str> {
    let k = kind_key(kind);
    HEADER_ENUM
        .iter()
        .find(|(kk, _)| *kk == k)
        .map(|(_, key)| *key)
}

#[cfg(test)]
mod tests {
    use enth_params::ParamSpec;
    use enth_patch::catalogue::Builtin;

    use super::*;

    fn params_of(kind: &str) -> &'static [ParamSpec] {
        match kind {
            "voice" => Builtin::Voice.params(),
            "master" => Builtin::Master.params(),
            k => ModuleKind::from_key(k)
                .unwrap_or_else(|| panic!("{k} is no kind"))
                .params(),
        }
    }

    fn spec(kind: &str, key: &str) -> &'static ParamSpec {
        params_of(kind)
            .iter()
            .find(|p| p.key == key)
            .unwrap_or_else(|| panic!("{kind} has no parameter {key}"))
    }

    #[test]
    fn the_table_names_only_catalogue_keys_and_items() {
        for (kind, key, _) in LABELS {
            spec(kind, key);
        }
        for (kind, key, item, _) in ITEMS.iter().chain(DENSE_ITEMS) {
            assert!(
                spec(kind, key).enum_index(item).is_some(),
                "{kind}.{key} has no item {item}"
            );
        }
        for (kind, key, _) in DENSE_LABELS {
            spec(kind, key);
        }
        for (kind, key) in HEADER_ENUM {
            assert!(
                spec(kind, key).enum_items().is_some(),
                "{kind}.{key} is no enum"
            );
        }
    }

    #[test]
    fn every_parameter_of_every_kind_gets_a_control_that_fits_its_spec() {
        let theme = Theme::dark();
        let kinds = ModuleKind::ALL
            .iter()
            .map(|k| k.key())
            .chain(["voice", "master"]);
        for kind in kinds {
            for p in params_of(kind) {
                match (control(&theme, p), p.kind) {
                    (Control::Knob, Kind::Float { .. })
                    | (Control::Toggle, Kind::Toggle)
                    | (Control::Stepped(_), Kind::Int { .. }) => {}
                    (Control::Segmented, Kind::Enum(items)) => {
                        assert!(items.len() <= usize::from(theme.size.cards.max_segments));
                    }
                    (Control::Stepped(steps), Kind::Enum(items)) => {
                        assert_eq!(steps as usize, items.len() - 1, "{kind}.{}", p.key);
                    }
                    (c, k) => panic!("{kind}.{}: {c:?} for {k:?}", p.key),
                }
            }
        }
    }
}
