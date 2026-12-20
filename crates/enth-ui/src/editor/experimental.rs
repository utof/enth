//! **Owner: lane UIA** (2026-12-15). The hidden module kinds in the Synth editor, behind the instance's
//! "Experimental modules" switch, and the plain words the editor says about them.
//!
//! - **The kinds** ([`kinds`]): every hidden kind of a section ([`ModuleSpec::hidden`]), in catalogue order. The Add
//!   menus offer them in an "Experimental" part of their own ([`super::add_module`]) while the switch is on, and only
//!   in the Synth editor: in Recreate mode and while a lesson is live the editor offers neither the switch nor the
//!   kinds, so Recreate's Add menu is what it was. Nothing below this crate reads the switch: the challenge generator,
//!   the answer codes, `enth create`, the bank and every other generator list [`ModuleKind::listed`], which is
//!   unchanged.
//! - **The switch** is `UiState::experimental`, per instance like every other editor preference (the layout, the
//!   scale; the MIDI menu's settings live beside them): saved with the host project, off by default, omitted from the
//!   saved state while off. Toggling it is not an undo step; it marks the project dirty, as the MIDI menu does.
//! - **One plain line per kind** ([`line`]): what the module does, never how it sounds (this lane did not listen to
//!   them). The catalogue's own sentences describe sounds, so they are not used here.
//! - **The asset kinds** (`attack`, `grain`) play a sound kept in the patch. One added from the menu has none and plays
//!   silence: its menu item's tooltip says so before it is added ([`item_hint`]), and its card is lane UIB's
//!   ([`CardView::note`](super::cards::view::CardView::note)): "No sound stored" where its sound would be (lane UIC's
//!   waveform), and on the status line over it the two ways to store one: drop a sound file there, or the
//!   `enth asset add` command.
//!
//! [`ModuleSpec::hidden`]: enth_patch::catalogue::ModuleSpec::hidden

use enth_patch::{ModuleKind, Section};

/// The heading of the Add menus' experimental part, and the name of its submenu.
pub const HEADING: &str = "Experimental";

/// The switch's label in the header's Add menu.
pub const SWITCH: &str = "Experimental modules";

/// What the switch's tooltip says.
pub const SWITCH_HINT: &str = "Also offer the new module kinds that are not in the regular list yet, for this \
    instance (saved with the project). Recreate, lessons and generated patches never use them.";

/// What the experimental submenu's tooltip says.
pub const MENU_HINT: &str = "New module kinds, not in the regular list yet. Recreate, lessons and generated patches \
    never use them.";

/// The hidden kinds of `section`, in catalogue order: what the "Experimental" part of an Add menu offers.
pub fn kinds(section: Section) -> impl Iterator<Item = ModuleKind> {
    ModuleKind::ALL
        .iter()
        .copied()
        .filter(move |k| k.is_hidden() && k.section() == section)
}

/// One plain line about what a module of `kind` does, for the menus' tooltips; `None` for the listed kinds, whose
/// names are known from the lessons. An exhaustive match, so a new kind says what it does here before it builds.
pub fn line(kind: ModuleKind) -> Option<&'static str> {
    use ModuleKind as K;
    match kind {
        K::Vocal => Some(
            "Three formant peaks with their own levels and widths, plus breath and consonant noise, per voice.",
        ),
        K::Width => Some("Stereo width by frequency after the voices: the lows stay mono."),
        K::ReverbSend => {
            Some("A reverb with a pre-delay; its tail is turned down while the dry signal plays.")
        }
        K::DelaySend => {
            Some("A delay with a pre-delay; its echoes are turned down while the dry signal plays.")
        }
        K::Spectrum => {
            Some("Two sets of harmonic levels, A and B, and a morph from one to the other.")
        }
        K::Safety => Some("Keeps every output sample under a ceiling, after the master level."),
        K::Glottis => Some(
            "A voice's pulse source, from pressed to breathy, with breath noise and a pitch flutter.",
        ),
        K::Partials => {
            Some("16 sine partials, each with its own ratio to the note, level and decay.")
        }
        K::Modal => Some(
            "16 resonant modes per voice, each with its own pitch ratio, level and ring time, struck by the voice.",
        ),
        K::Pad => Some(
            "Each harmonic of a profile spread into a band of detuned copies, played from a precomputed loop.",
        ),
        K::String => Some(
            "A string model per voice, excited by the voice, with decay, damping, stiffness and pick position.",
        ),
        K::Attack => Some("Plays a sound kept in the patch once at each note's start."),
        K::Grain => Some(
            "Plays short grains of a sound kept in the patch, with position, pitch and pan spreads.",
        ),
        K::Lag => Some(
            "Follows what is routed into its input, moving up and down at their own times: a jump becomes a ramp.",
        ),
        K::Tract => Some(
            "A vowel with four formants of set widths, plus breath and hiss through filters of their own, per voice.",
        ),
        K::Harmonics => Some(
            "12 harmonics with two sets of levels and a morph between them; each can be detuned and decay.",
        ),
        K::Osc
        | K::Noise
        | K::Svf
        | K::Adsr
        | K::Lfo
        | K::Reverb
        | K::Comp
        | K::Dist
        | K::Wt
        | K::Ott
        | K::Comb
        | K::Formant
        | K::Mseg
        | K::Chorus
        | K::Phaser
        | K::Eq
        | K::Delay
        | K::Ladder => None,
    }
}

/// The tooltip of an experimental kind's menu item: its [`line`], and for an asset kind that it starts with no sound
/// stored.
pub fn item_hint(kind: ModuleKind) -> String {
    let line = line(kind).unwrap_or_default();
    if kind.takes_asset() {
        format!(
            "{line} Added from here it has no sound stored and plays silence: drop a sound file on its card, or store one with enth asset add PATCH SOUND --to MODULE."
        )
    } else {
        line.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every hidden kind has a plain line and is offered in exactly its own section; no listed kind is.
    #[test]
    fn every_hidden_kind_is_offered_once_with_a_line() {
        let offered: Vec<ModuleKind> = Section::ALL.into_iter().flat_map(kinds).collect();
        let hidden: Vec<ModuleKind> = ModuleKind::ALL
            .iter()
            .copied()
            .filter(|k| k.is_hidden())
            .collect();
        assert_eq!(offered.len(), hidden.len());
        for kind in &hidden {
            assert!(offered.contains(kind), "{kind}");
            assert!(kinds(kind.section()).any(|k| k == *kind), "{kind}");
            let line = line(*kind).unwrap_or_else(|| panic!("{kind} has no line"));
            assert!(line.ends_with('.') && line.len() < 110, "{kind}: {line:?}");
        }
        for kind in ModuleKind::listed() {
            assert_eq!(line(kind), None, "{kind}");
            assert!(!offered.contains(&kind), "{kind}");
        }
        // The fourteen of 2026-12-15 (six sources, three voice effects, four effects and lane LAG's modulator), lane
        // V3F's voice effect and lane MRF's source of 2026-12-20.
        let count = |s: Section| kinds(s).count();
        assert_eq!(Section::ALL.map(count), [7, 4, 4, 1]);
    }

    #[test]
    fn an_asset_kinds_menu_item_says_it_starts_with_no_sound_stored() {
        for kind in [ModuleKind::Attack, ModuleKind::Grain] {
            let hint = item_hint(kind);
            assert!(hint.starts_with(line(kind).unwrap()), "{hint}");
            assert!(hint.contains("no sound stored"), "{hint}");
            // The drop first, the command second (lane UIC).
            let drop = hint.find("drop a sound file").expect("the drop");
            assert!(
                hint.find("enth asset add").is_some_and(|c| c > drop),
                "{hint}"
            );
        }
        assert_eq!(item_hint(ModuleKind::Pad), line(ModuleKind::Pad).unwrap());
    }
}
