//! Purpose-made card bodies (lane UIB; lane UIC's waveform): the registry that gives a module kind its own body in place of the generic
//! card's display and knob cells.
//!
//! A card whose kind is in [`BODIES`] keeps everything a card has (its title row, enable switch, "More" or "Less",
//! "…" menu, ⊕ source handle, and the overlays on the whole card) and draws its body with the registered [`Body`]'s
//! functions; every other kind draws the generic card, as before. A body is a table of plain functions, so adding one
//! is a module with those functions and one row in [`BODIES`] (docs/editor.md, "Card bodies"):
//!
//! - [`Body::shown`] says which parameters show before "More" ([`CardView::shown`] asks it): a body may promote
//!   parameters of the advanced tier (the harmonic levels it draws as bars) or demote some (a table's unused rows).
//! - [`Body::height`] is the body's height in a strip of a given width (a strip's height is fixed before it draws;
//!   a lane card is as tall as what it draws).
//! - [`Body::show`] draws it into the card's body and pushes its intents.
//!
//! What every body keeps: each value it draws is a parameter's own control under [`ids::param`](super::ids::param)
//! (so the reach test, hover and the status line find it, and its id survives a re-layout); every edit is an
//! [`Intent`] the editor sends through the session (one undo step per gesture); the overlay's emphasis, locks, hints,
//! highlights and scores apply to each control; values are written with
//! [`format::value_text`](super::format::value_text). Its knobs are the generic card's own
//! [`control`](super::control) (with their modulation rings, menus and drop targets).
//!
//! [`Intent`]: super::Intent

mod harmonics;
mod table;
mod waveform;

use egui::Ui;
use enth_patch::ModuleKind;

use super::card::{self, Form};
use super::intent::Intents;
use super::view::{CardKind, CardView, ParamView};
use crate::Theme;
use crate::editor::overlay::Emphasis;
use crate::widgets::{CardShape, Knob};

/// A purpose-made body: the functions a card calls instead of the generic ones.
pub struct Body {
    /// Its name, for docs and tests ("harmonic bars").
    pub name: &'static str,
    /// The kinds that draw it.
    pub kinds: &'static [ModuleKind],
    /// Whether a parameter shows before "More" on a card with this body.
    pub shown: fn(&CardView, &ParamView) -> bool,
    /// The body's height in a strip whose body is `width` wide.
    pub height: fn(&Ui, &Theme, &CardView, f32) -> f32,
    /// Draws the body into the `Ui` (a strip's body, or a lane card's width under its title row) and pushes its
    /// intents.
    pub show: fn(&mut Ui, &Theme, &CardView, CardShape, &mut Intents),
}

/// The registry: every purpose-made body. A kind appears in one body at most.
pub static BODIES: &[Body] = &[harmonics::BODY, table::BODY, waveform::BODY];

/// The kinds whose structural edits inside a drag wait for the drag's release: their plan takes longer than a frame to
/// build, on the editor's thread (a `pad` rebuilds its table: lane PAD measured 30 to 90 ms, and a stroke over its bars
/// took 78 ms a frame before this, lane UIB). The editor holds such an edit, shows it on its control, and hands the
/// session all of a drag's held edits at its release, in its gesture: one plan, one undo step. A `spectrum`'s plan is
/// built in 4 to 7 ms, so it stays live while it is painted.
pub static HELD: &[ModuleKind] = &[ModuleKind::Pad];

/// Whether an edit of `addr` inside a drag waits for the release ([`HELD`]): a structural parameter of a held kind.
pub fn held(patch: &enth_patch::Patch, addr: &enth_patch::ParamAddr) -> bool {
    let enth_patch::Target::Module(id) = addr.target() else {
        return false;
    };
    patch.find(id).is_some_and(|(_, m)| HELD.contains(&m.kind))
        && patch.spec(addr).is_some_and(|s| s.flags.structural)
}

/// The body registered for a card's kind; `None` for the generic card (and for the built-ins).
pub fn of(kind: CardKind) -> Option<&'static Body> {
    let CardKind::Module(kind) = kind else {
        return None;
    };
    BODIES.iter().find(|b| b.kinds.contains(&kind))
}

/// How many times the waveform body (lane UIC) has computed a sound's peaks in this context: once per sound and width,
/// then kept in egui's temporary memory (the tests check that a frame computes none).
pub fn peaks_computed(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp::<u64>(waveform::computed_id()))
        .unwrap_or(0)
}

/// Lays out `group` as knob cells: a strip's rows as wide as the body (`room`), a lane card's rows spread over its
/// width with its enums first. The generic card's [`control`](card::control) draws each, so a body's knobs are the
/// generic card's knobs (modulation rings, menus, drop targets, overlays).
pub(super) fn controls(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    shape: CardShape,
    group: &[&ParamView],
    out: &mut Intents,
) {
    match shape {
        CardShape::Strip => {
            let room = ui.available_width();
            for row in card::strip_group_rows(ui, t, view, group, usize::MAX, room) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = t.space.tight;
                    for p in row {
                        card::control(ui, t, view, p, Form::Cell, out);
                    }
                });
            }
        }
        CardShape::Stacked => card::lane_group(ui, t, view, group, out),
    }
}

/// The height [`controls`] takes in a strip whose body is `width` wide: its rows of knob cells and the gaps between.
pub(super) fn controls_height(
    ui: &Ui,
    t: &Theme,
    view: &CardView,
    group: &[&ParamView],
    width: f32,
) -> f32 {
    let rows = card::strip_group_rows(ui, t, view, group, usize::MAX, width).len() as f32;
    if rows == 0.0 {
        return 0.0;
    }
    rows * Knob::cell_size(t, ui).y + (rows - 1.0) * t.space.tight
}

/// The parameters with these keys, in this order, that the overlay does not hide.
pub(super) fn keyed<'v>(view: &'v CardView, keys: &[&str]) -> Vec<&'v ParamView> {
    keys.iter()
        .filter_map(|k| view.param(k))
        .filter(|p| p.emphasis != Emphasis::Hidden)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_has_one_body_at_most_and_every_body_kind_is_hidden() {
        let mut seen = Vec::new();
        for body in BODIES {
            for kind in body.kinds {
                assert!(!seen.contains(kind), "{kind:?} is in two bodies");
                seen.push(*kind);
                // The bodies are for lane SPC's, PAD's, SNP's, RES's and TEX's hidden kinds: no list shows them yet, so
                // no Recreate round, lesson or generated patch holds one (tests/bodies.rs proves it).
                assert!(
                    kind.spec().hidden,
                    "{kind:?} is listed: check what lists it"
                );
            }
        }
    }

    #[test]
    fn the_built_ins_and_the_listed_kinds_keep_the_generic_card() {
        assert!(of(CardKind::Voice).is_none());
        assert!(of(CardKind::Master).is_none());
        for kind in ModuleKind::ALL {
            if !kind.spec().hidden {
                assert!(of(CardKind::Module(*kind)).is_none(), "{kind:?}");
            }
        }
    }
}
