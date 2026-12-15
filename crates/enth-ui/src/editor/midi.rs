//! The instance's MIDI settings (lane PLG): the pitch-bend range and the MPE mode. They belong to the instance, not
//! the patch (the `enth` field's `midi` object, lanes PB and MPE), so a render or a score never sees them; until this
//! lane an agent could set them only by writing the saved state.
//!
//! A "MIDI" menu button in the header's right-hand row, drawn after every other button of the row, so it sits at the
//! row's left end and moves none of them (REAPER scenarios click several by position). Its menu:
//!
//! - **Bend range**: whole semitones, 0 to 96 (0 ignores pitch bend), the editor's drag field.
//! - **MPE**: Off, Lower zone or Upper zone, and the zone's **member channels**, 1 to 15. Turning a zone on starts at
//!   15 (the whole lower zone, MPE's usual layout); switching zones keeps the count. A state with both zones on (from
//!   a saved state or an agent) shows both counts and no zone selected; picking one replaces them.
//!
//! A change becomes [`Intent::BendRange`] or [`Intent::Mpe`], which the editor hands to `SessionEdit::set_bend_range`
//! or `set_mpe` at the end of the frame. Like every instance setting (the monitor bypass, the editor preferences) it
//! is not an undo step; unlike them it marks the host project dirty, because the user changed it.

use egui::{Button, RichText, Ui};
use enth_session::MpeZones;

use crate::Theme;
use crate::editor::cards::{Intent, Intents};
use crate::widgets::{NumberField, Segmented};

/// The most member channels a zone has (MPE: 15, the whole of one zone).
pub const MAX_MEMBERS: u8 = 15;

/// The member channels a zone starts with when it is turned on here.
pub const DEFAULT_MEMBERS: u8 = MAX_MEMBERS;

/// What the menu shows: the instance's settings as the session holds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiView {
    /// Semitones, 0 to 96.
    pub bend_range: u8,
    /// The saved zone layout, normalised.
    pub mpe: MpeZones,
}

impl Default for MidiView {
    fn default() -> Self {
        MidiView {
            bend_range: enth_session::DEFAULT_BEND_RANGE,
            mpe: MpeZones::OFF,
        }
    }
}

impl MidiView {
    /// The instance's settings as the session holds them.
    pub fn of(instance: &enth_session::InstanceState) -> Self {
        MidiView {
            bend_range: instance.bend_range(),
            mpe: instance.mpe(),
        }
    }
}

/// The MPE choice the segmented control shows: 0 off, 1 lower, 2 upper; both zones on selects none.
fn zone_index(z: MpeZones) -> usize {
    match (z.lower, z.upper) {
        (0, 0) => 0,
        (_, 0) => 1,
        (0, _) => 2,
        _ => usize::MAX,
    }
}

/// The zone layout for a choice, keeping `members` (1 to 15).
fn zones(index: usize, members: u8) -> MpeZones {
    let members = members.clamp(1, MAX_MEMBERS);
    match index {
        1 => MpeZones {
            lower: members,
            upper: 0,
        },
        2 => MpeZones {
            lower: 0,
            upper: members,
        },
        _ => MpeZones::OFF,
    }
}

/// The header's MIDI button and its menu.
pub(crate) fn header(row: &mut Ui, t: &Theme, view: MidiView, out: &mut Intents) {
    let text = RichText::new("MIDI").font(t.text.body.clone());
    row.menu_button(text, |ui| menu(ui, t, view, out))
        .response
        .on_hover_text("Pitch-bend range and MPE for this instance (saved with the project, not with the patch)");
}

/// The menu's rows.
fn menu(ui: &mut Ui, t: &Theme, view: MidiView, out: &mut Intents) {
    ui.set_min_width(t.size.editor.entry_width);
    ui.spacing_mut().item_spacing.y = t.space.gap;
    let mut range = f64::from(view.bend_range);
    let changed = ui
        .add(
            NumberField::new(t, &mut range, "Bend range")
                .range(0.0..=f64::from(enth_session::MAX_BEND_RANGE))
                .suffix(" st"),
        )
        .on_hover_text(
            "Semitones a full pitch bend moves (0 ignores pitch bend). Under MPE the member channels bend ±48 and \
             the master ±2, unless the sender sets a range itself (RPN 0).",
        )
        .changed();
    if changed {
        let range = range
            .round()
            .clamp(0.0, f64::from(enth_session::MAX_BEND_RANGE)) as u8;
        if range != view.bend_range {
            out.push(Intent::BendRange(range));
        }
    }
    ui.separator();
    let now = zone_index(view.mpe);
    let mut picked = now;
    ui.add(
        Segmented::new(t, "enth.midi.mpe", &mut picked, &["Off", "Lower", "Upper"]).label("MPE"),
    )
    .on_hover_text(
        "MPE: notes on the zone's member channels each bend, press and shape on their own channel",
    );
    let members = match now {
        1 => view.mpe.lower,
        2 => view.mpe.upper,
        _ => DEFAULT_MEMBERS,
    };
    if picked != now {
        out.push(Intent::Mpe(zones(picked, members)));
    }
    if now == usize::MAX {
        ui.label(
            RichText::new(format!(
                "Both zones: lower {}, upper {} channels",
                view.mpe.lower, view.mpe.upper
            ))
            .font(t.text.label.clone())
            .color(t.color.text.label),
        );
    }
    let mut count = f64::from(members);
    let on = now == 1 || now == 2;
    let edited = ui
        .add_enabled_ui(on, |ui| {
            ui.add(
                NumberField::new(t, &mut count, "Member channels")
                    .range(1.0..=f64::from(MAX_MEMBERS)),
            )
        })
        .inner
        .changed();
    if edited && on {
        let count = count.round().clamp(1.0, f64::from(MAX_MEMBERS)) as u8;
        if count != members {
            out.push(Intent::Mpe(zones(now, count)));
        }
    }
    if ui
        .add(Button::new(
            RichText::new("Close").font(t.text.body.clone()),
        ))
        .clicked()
    {
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zone_choice_round_trips_and_keeps_the_count() {
        for (z, i) in [
            (MpeZones::OFF, 0),
            (
                MpeZones {
                    lower: 15,
                    upper: 0,
                },
                1,
            ),
            (MpeZones { lower: 0, upper: 7 }, 2),
            (MpeZones { lower: 7, upper: 7 }, usize::MAX),
        ] {
            assert_eq!(zone_index(z), i, "{z:?}");
        }
        assert_eq!(zones(1, 9), MpeZones { lower: 9, upper: 0 });
        assert_eq!(zones(2, 9), MpeZones { lower: 0, upper: 9 });
        assert_eq!(zones(0, 9), MpeZones::OFF);
        assert_eq!(
            zones(1, 0),
            MpeZones { lower: 1, upper: 0 },
            "at least one member"
        );
        assert_eq!(
            zones(2, 40),
            MpeZones {
                lower: 0,
                upper: 15
            }
        );
    }
}
