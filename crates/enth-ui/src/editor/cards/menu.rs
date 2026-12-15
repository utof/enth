//! A control's right-click menu and its "Type value…" field (lane ED1).
//!
//! The menu is the same on every parameter control (knob, segmented control, switch, the header's inline knobs):
//!
//! - **Type value…** opens a field over the control, pre-filled with the value as the editor shows it and selected.
//!   Enter parses it with units in either form ("1.2kHz", "1.20 kHz", "A4", "−12 st" with the U+2212 minus the
//!   design system displays) and pushes one [`Intent::Set`] (one undo step, no gesture). A value that does not parse
//!   keeps the field open with the parser's hint under it; Escape or a click elsewhere cancels.
//! - **Reset to default** pushes one `Set` of the spec's default.
//! - **Automate** exposes the parameter to the host through an automation slot ([`Intent::Automate`]); once a slot
//!   drives it, the menu names the slot and offers **Stop automating** ([`Intent::StopAutomating`]). Structural
//!   parameters (they recompile the plan) are not automatable, and the item says so.
//! - **Remove … modulation** (lane ED2): one item per route into the parameter ("Remove Env 2 modulation (+40 %)"),
//!   each one [`Intent::Unroute`] (one undo step).
//!
//! The open field lives in egui's temporary memory under [`ids::entry`], one at a time, keyed by the parameter's
//! address, so it follows its control through a re-layout.

use egui::text::CCursorRange;
use egui::{Area, Frame, Key, Order, Rect, Response, RichText, TextEdit, Ui};
use enth_patch::{ParamAddr, RouteAddr};

use super::format::{parse_value, signed_percent, value_text};
use super::ids;
use super::intent::{Intent, Intents};
use super::present;
use super::view::{CardKind, ParamView};
use crate::Theme;
use crate::theme::glyph;

/// The open "Type value…" field.
#[derive(Clone, Debug)]
struct Entry {
    addr: ParamAddr,
    text: String,
    /// The parser's hint after a value that did not parse.
    error: Option<String>,
    /// Focus was requested (and the text selected) on the first frame.
    focused: bool,
    /// The last frame the field was drawn; a field whose control stopped drawing is dropped.
    frame: u64,
}

/// Adds the right-click menu to a parameter control's response.
pub(super) fn attach(
    t: &Theme,
    kind: CardKind,
    p: &ParamView,
    response: &Response,
    out: &mut Intents,
) {
    response.context_menu(|ui| {
        ui.set_min_width(t.size.editor.entry_width);
        if ui.button("Type value…").clicked() {
            open_entry(ui.ctx(), p);
            ui.close();
        }
        let default = value_text(p.spec, p.spec.default);
        if ui.button(format!("Reset to default ({default})")).clicked() {
            if p.value.to_bits() != p.spec.default.to_bits() {
                out.push(Intent::Set {
                    addr: p.addr.clone(),
                    value: p.spec.default,
                });
            }
            ui.close();
        }
        ui.separator();
        automate(ui, t, kind, p, out);
        unroute(ui, p, out);
    });
}

/// Opens the "Type value…" field on `p`: the menu item, and a double-click on a cell of a partial table (lane UIB).
pub(super) fn open_entry(ctx: &egui::Context, p: &ParamView) {
    let entry = Entry {
        addr: p.addr.clone(),
        text: value_text(p.spec, p.value),
        error: None,
        focused: false,
        frame: ctx.cumulative_frame_nr(),
    };
    ctx.data_mut(|d| d.insert_temp(ids::entry(), entry));
}

/// Closes the "Type value…" field, if one is open, with nothing applied: the patch it was opened on was replaced
/// (lane FXC, review 2 F9).
pub(crate) fn close_entry(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Entry>(ids::entry()));
}

/// One "Remove … modulation" item per route into the parameter, newest last (lane ED2); "Remove … audio route" for an
/// audio input (lane SKS).
fn unroute(ui: &mut Ui, p: &ParamView, out: &mut Intents) {
    if p.routes.is_empty() {
        return;
    }
    ui.separator();
    for r in &p.routes {
        // An audio input (S2a) is fed by a generator's output, not modulated (lane SKS).
        let what = if p.spec.flags.audio {
            "audio route"
        } else {
            "modulation"
        };
        let text = format!("Remove {} {what} ({})", r.name, signed_percent(r.depth));
        if ui.button(text).clicked() {
            out.push(Intent::Unroute(RouteAddr {
                src: r.src.clone(),
                dst: p.addr.clone(),
            }));
            ui.close();
        }
    }
}

/// The automation items.
fn automate(ui: &mut Ui, t: &Theme, kind: CardKind, p: &ParamView, out: &mut Intents) {
    let name = present::label(kind, p.spec);
    if !p.spec.flags.automatable {
        ui.add_enabled(false, egui::Button::new("Automate"))
            .on_disabled_hover_text(format!(
                "{name} changes the patch's structure, so the host cannot automate it"
            ));
        return;
    }
    match p.slots.as_slice() {
        [] => {
            if ui
                .button("Automate")
                .on_hover_text("Expose it to the host as the next free automation slot")
                .clicked()
            {
                out.push(Intent::Automate(p.addr.clone()));
                ui.close();
            }
        }
        slots => {
            let names: Vec<String> = slots
                .iter()
                .map(|s| format!("slot {}", s.one_based()))
                .collect();
            ui.label(
                RichText::new(format!("Automated by {}", names.join(", ")))
                    .font(t.text.label.clone())
                    .color(t.color.text.label),
            );
            if ui.button("Stop automating").clicked() {
                out.push(Intent::StopAutomating(p.addr.clone()));
                ui.close();
            }
        }
    }
}

/// Draws the "Type value…" field over `anchor` if it is open for `p`, and pushes the typed value on Enter.
pub(super) fn entry(ui: &Ui, t: &Theme, p: &ParamView, anchor: Rect, out: &mut Intents) {
    let ctx = ui.ctx().clone();
    let Some(mut entry) = ctx.data(|d| d.get_temp::<Entry>(ids::entry())) else {
        return;
    };
    if entry.addr != p.addr {
        return;
    }
    let frame = ctx.cumulative_frame_nr();
    if frame > entry.frame + 1 {
        // Its control was not drawn last frame (scrolled away, removed): the field is stale.
        ctx.data_mut(|d| d.remove::<Entry>(ids::entry()));
        return;
    }
    entry.frame = frame;
    let edit_id = ids::param(&p.addr).with("entry");
    let mut open = true;
    Area::new(ids::param(&p.addr).with("entry_area"))
        .order(Order::Foreground)
        .fixed_pos(anchor.left_top())
        .show(&ctx, |ui| {
            Frame::popup(ui.style())
                .inner_margin(t.space.gap)
                .show(ui, |ui| {
                    ui.set_max_width(t.size.editor.entry_hint_width);
                    let mut output = TextEdit::singleline(&mut entry.text)
                        .id(edit_id)
                        .font(t.text.value.clone())
                        .desired_width(t.size.editor.entry_width)
                        .show(ui);
                    let response = output.response.response.clone();
                    let response = response.accessible_name(format!("{} value", p.spec.name));
                    if !entry.focused {
                        response.request_focus();
                        output
                            .state
                            .cursor
                            .set_char_range(Some(CCursorRange::select_all_str(&entry.text)));
                        output.state.store(ui.ctx(), edit_id);
                        entry.focused = true;
                    } else if response.lost_focus() {
                        if ui.input(|i| i.key_pressed(Key::Enter)) {
                            match parse_value(p.spec, &entry.text) {
                                Ok(value) => {
                                    let value = p.spec.clamp(value);
                                    if value.to_bits() != p.value.to_bits() {
                                        out.push(Intent::Set {
                                            addr: p.addr.clone(),
                                            value,
                                        });
                                    }
                                    open = false;
                                }
                                Err(e) => {
                                    entry.error = Some(e.hint());
                                    response.request_focus();
                                }
                            }
                        } else {
                            // Escape, or a click elsewhere: cancel, so a stray click never commits a half-typed value.
                            open = false;
                        }
                    }
                    if let Some(error) = &entry.error {
                        ui.label(
                            RichText::new(format!("{} {error}", glyph::BAD))
                                .font(t.text.label.clone())
                                .color(t.color.score.bad),
                        );
                    }
                });
        });
    ctx.data_mut(|d| {
        if open {
            d.insert_temp(ids::entry(), entry);
        } else {
            d.remove::<Entry>(ids::entry());
        }
    });
}
