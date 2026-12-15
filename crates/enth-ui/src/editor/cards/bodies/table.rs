//! The partial and mode table of `partials` and `modal` (lane UIB): a row per partial (or mode) with its ratio, level
//! and decay, editable in place, a plot of the bank beside it, and the global shapers as knobs.
//!
//! - **Rows.** Row `k` holds `r{k}`, `l{k}` and `d{k}`, each its parameter's own control (under [`ids::param`]): a
//!   vertical drag moves it as a knob would (the same travel, Shift for fine), a double-click opens the "Type value…"
//!   field (the menu's item, which a right-click also offers), and the value reads as the editor writes it, with the
//!   list syntax's words: a level at −60 dB is "off", a `partials` decay at 60 s "hold". Before "More" the table shows
//!   the rows that sound (up to the last one whose level is not off) and one more to start the next; "More" shows all
//!   16. A cell's drag is one gesture, as a knob's (one undo step; a host gesture when the address is automated).
//! - **Plot.** A line per sounding row at its ratio (a log axis over the ratios' range, the octaves as grid lines), as
//!   tall as its level: for `partials` after `stretch`, for `modal` after its `structure` stretch and its `position`
//!   strike weights ([`shapes::partial_lines`], [`shapes::modal_lines`]). A picture from the parameters; the row under
//!   the pointer is drawn brighter.
//! - **Knobs.** `partials`: stretch, decay tilt, detune, pitch and level ("More": the phase settings and the seed).
//!   `modal`: its four shapers (structure, brightness, damping, position), pitch, key tracking, strike, mix and gain.
//!
//! - **Sound files** (lane UIC): a file dropped on the table sets its ratios, levels and decays as `enth spectrum
//!   FILE --partials --into ID` does, from the same windows at the file's start: one undo step, one table build.
//!
//! Every cell keeps the overlays: hidden is not drawn, dimmed is drawn dimmed and stays editable, locked carries the
//! lock glyph and takes no drag or typed value, and highlights, hints and scores outline it.

use egui::{Align2, CursorIcon, Rect, Sense, Ui, WidgetInfo, pos2, vec2};
use enth_patch::ModuleKind;
use enth_patch::catalogue::{PARTIALS, PARTIALS_HOLD_MS, PARTIALS_OFF_DB, PartialField};

use super::{Body, controls, controls_height, keyed};
use crate::Theme;
use crate::editor::cards::card::{LOCKED, hovered};
use crate::editor::cards::format::value_text;
use crate::editor::cards::intent::{Grip, Hovered, Intent, Intents};
use crate::editor::cards::shapes;
use crate::editor::cards::view::{CardKind, CardView, ParamView};
use crate::editor::cards::{ids, menu};
use crate::editor::modulate;
use crate::editor::overlay::{self, Emphasis};
use crate::editor::sounds::{self, Target};
use crate::widgets::CardShape;

/// The partial table.
pub(super) const BODY: Body = Body {
    name: "partial table",
    kinds: &[ModuleKind::Partials, ModuleKind::Modal],
    shown,
    height,
    show,
};

/// A `partials` bank's knobs before "More": its three global shapers, pitch and level.
const PARTIALS_KNOBS: [&str; 6] = ["stretch", "decay_tilt", "detune", "semi", "fine", "level"];

/// A `modal` bank's: Rings' four shapers, pitch, key tracking, the strike, the mix and the gain.
const MODAL_KNOBS: [&str; 9] = [
    "structure",
    "brightness",
    "damping",
    "position",
    "semi",
    "keytrack",
    "strike",
    "mix",
    "gain",
];

/// The table's columns after the row number.
const FIELDS: [PartialField; 3] = [
    PartialField::Ratio,
    PartialField::Level,
    PartialField::Decay,
];

/// Which field and row (1-based) a parameter key names: `r1` … `r16`, `l1` … `l16`, `d1` … `d16`.
fn row_of(key: &str) -> Option<(PartialField, usize)> {
    let field = match key.as_bytes().first()? {
        b'r' => PartialField::Ratio,
        b'l' => PartialField::Level,
        b'd' => PartialField::Decay,
        _ => return None,
    };
    let k: usize = key[1..].parse().ok()?;
    (1..=PARTIALS).contains(&k).then_some((field, k))
}

/// The key of `field` in row `k`.
fn key_of(field: PartialField, k: usize) -> String {
    let letter = match field {
        PartialField::Ratio => 'r',
        PartialField::Level => 'l',
        PartialField::Decay => 'd',
    };
    format!("{letter}{k}")
}

fn modal(view: &CardView) -> bool {
    view.kind == CardKind::Module(ModuleKind::Modal)
}

fn knob_keys(view: &CardView) -> &'static [&'static str] {
    if modal(view) {
        &MODAL_KNOBS
    } else {
        &PARTIALS_KNOBS
    }
}

/// The rows before "More": every row up to the last one whose level is not off, and one more to start the next.
fn rows_shown(view: &CardView) -> usize {
    let sounding = (1..=PARTIALS)
        .rev()
        .find(|&k| {
            view.param(&key_of(PartialField::Level, k))
                .is_some_and(|p| p.value > PARTIALS_OFF_DB)
        })
        .unwrap_or(0);
    (sounding + 1).min(PARTIALS)
}

/// The rows drawn now: [`rows_shown`], or all 16 with "More" open.
fn rows_drawn(view: &CardView) -> usize {
    if view.more_open {
        PARTIALS
    } else {
        rows_shown(view)
    }
}

/// Before "More": the rows in use and the next, and the knobs in [`PARTIALS_KNOBS`] or [`MODAL_KNOBS`].
fn shown(view: &CardView, p: &ParamView) -> bool {
    match row_of(p.spec.key) {
        Some((_, k)) => k <= rows_shown(view),
        None => knob_keys(view).contains(&p.spec.key),
    }
}

/// The knobs before "More", and behind it (everything else but the rows, in spec order).
fn knob_groups(view: &CardView) -> (Vec<&ParamView>, Vec<&ParamView>) {
    let keys = knob_keys(view);
    let more = view
        .params
        .iter()
        .filter(|p| {
            row_of(p.spec.key).is_none()
                && !keys.contains(&p.spec.key)
                && p.emphasis != Emphasis::Hidden
        })
        .collect();
    (keyed(view, keys), more)
}

/// Where the table and the plot go in a body `width` wide. A strip puts the plot on the left and the rows beside it in
/// as many blocks of columns as fit; a lane card puts the plot above one block.
struct Geometry {
    row: f32,
    column: f32,
    plot: Rect,
    /// The blocks' top left corners, and the rows each holds.
    blocks: Vec<(egui::Pos2, std::ops::Range<usize>)>,
    height: f32,
}

impl Geometry {
    fn new(t: &Theme, view: &CardView, shape: CardShape, min: egui::Pos2, width: f32) -> Self {
        let b = &t.size.bodies;
        let gap = t.space.gap;
        let (row, column, plot_height) = if view.dense {
            (
                b.dense_row_height,
                b.dense_column_width,
                b.dense_plot_height,
            )
        } else {
            (b.row_height, b.column_width, b.plot_height)
        };
        let block = b.index_width + FIELDS.len() as f32 * column;
        let rows = rows_drawn(view);
        match shape {
            CardShape::Strip => {
                let plot = Rect::from_min_size(min, vec2(b.plot_width, plot_height));
                let room = width - b.plot_width - gap;
                let count = (((room + gap) / (block + gap)).floor() as usize).clamp(1, rows.max(1));
                let per = rows.div_ceil(count).max(1);
                let blocks: Vec<_> = (0..count)
                    .map(|i| {
                        let at = pos2(plot.right() + gap + i as f32 * (block + gap), min.y);
                        (at, (i * per + 1)..((i + 1) * per).min(rows) + 1)
                    })
                    .filter(|(_, r)| !r.is_empty())
                    .collect();
                let table = (1 + per) as f32 * row;
                Self {
                    row,
                    column,
                    plot,
                    blocks,
                    height: table.max(plot_height),
                }
            }
            CardShape::Stacked => {
                let plot = Rect::from_min_size(min, vec2(width, plot_height));
                let at = pos2(min.x, plot.bottom() + gap);
                Self {
                    row,
                    column,
                    plot,
                    blocks: vec![(at, 1..rows + 1)],
                    height: plot_height + gap + (1 + rows) as f32 * row,
                }
            }
        }
    }
}

fn height(ui: &Ui, t: &Theme, view: &CardView, width: f32) -> f32 {
    let g = Geometry::new(t, view, CardShape::Strip, egui::Pos2::ZERO, width);
    let (knobs, more) = knob_groups(view);
    let mut h = g.height + t.space.gap + controls_height(ui, t, view, &knobs, width);
    if view.more_open && !more.is_empty() {
        h += t.space.gap + controls_height(ui, t, view, &more, width);
    }
    h
}

fn show(ui: &mut Ui, t: &Theme, view: &CardView, shape: CardShape, out: &mut Intents) {
    let width = ui.available_width();
    let (knobs, more) = knob_groups(view);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(t.space.tight, t.space.tight);
        let min = ui.cursor().min;
        let g = Geometry::new(t, view, shape, min, width);
        ui.allocate_exact_size(vec2(width, g.height), Sense::hover());
        let mut under = None;
        for (at, rows) in &g.blocks {
            header(ui, t, &g, *at);
            for k in rows.clone() {
                let y = at.y + (k - rows.start + 1) as f32 * g.row;
                if row(ui, t, view, &g, pos2(at.x, y), k, out) {
                    under = Some(k);
                }
            }
        }
        plot(ui, t, view, g.plot, under);
        // A sound file over the table fills its ratios, levels and decays (lane UIC): the drop area, and over it what
        // is being read or the error of the last.
        let area = Rect::from_min_size(min, vec2(width, g.height));
        sounds::target(ui, t, view, area, Target::Bank, out);
        sounds::file_line(ui, t, view, area, Target::Bank, Align2::CENTER_CENTER, out);
        ui.add_space(t.space.gap - t.space.tight);
        controls(ui, t, view, shape, &knobs, out);
        if view.more_open && !more.is_empty() {
            ui.add_space(t.space.gap - t.space.tight);
            controls(ui, t, view, shape, &more, out);
        }
    });
}

/// A block's header row: "#", then the columns' names.
fn header(ui: &Ui, t: &Theme, g: &Geometry, at: egui::Pos2) {
    let painter = ui.painter();
    let index = t.size.bodies.index_width;
    let y = at.y + g.row / 2.0;
    painter.text(
        pos2(at.x, y),
        Align2::LEFT_CENTER,
        "#",
        t.text.label.clone(),
        t.color.text.label,
    );
    for (i, name) in ["Ratio", "Level", "Decay"].into_iter().enumerate() {
        let right = at.x + index + (i + 1) as f32 * g.column - t.space.tight;
        painter.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            name,
            t.text.label.clone(),
            t.color.text.label,
        );
    }
}

/// Row `k` at `at` (its top left): its number and its three cells. Whether the pointer is over one of its cells.
fn row(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    g: &Geometry,
    at: egui::Pos2,
    k: usize,
    out: &mut Intents,
) -> bool {
    let index = t.size.bodies.index_width;
    ui.painter().text(
        pos2(at.x, at.y + g.row / 2.0),
        Align2::LEFT_CENTER,
        k.to_string(),
        t.text.label.clone(),
        t.color.text.label,
    );
    let mut under = false;
    for (i, field) in FIELDS.into_iter().enumerate() {
        let rect = Rect::from_min_size(
            pos2(at.x + index + i as f32 * g.column, at.y),
            vec2(g.column, g.row),
        );
        if let Some(p) = view
            .param(&key_of(field, k))
            .filter(|p| p.emphasis != Emphasis::Hidden)
        {
            under |= cell(ui, t, view, p, field, rect, out);
        }
    }
    under
}

/// A cell's text: the value as the editor writes it, "off" for a level at the bottom of its range and "hold" for a
/// `partials` decay at the top of its (a `modal` decay of 60 s rings 60 s).
fn cell_text(view: &CardView, p: &ParamView, field: PartialField) -> String {
    match field {
        PartialField::Level if p.value <= PARTIALS_OFF_DB => "off".to_owned(),
        PartialField::Decay if p.value >= PARTIALS_HOLD_MS && !modal(view) => "hold".to_owned(),
        _ => value_text(p.spec, p.value),
    }
}

/// One cell: its value, its drag (as a knob's), its double-click and right-click ("Type value…"), its overlays and
/// the status line's reading. Whether the pointer is over it.
fn cell(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    p: &ParamView,
    field: PartialField,
    rect: Rect,
    out: &mut Intents,
) -> bool {
    let c = &t.color;
    let response = ui.interact(rect, ids::param(&p.addr), Sense::click_and_drag());
    let text = cell_text(view, p, field);
    response.widget_info(|| {
        let mut info = WidgetInfo::slider(ui.is_enabled(), f64::from(p.norm()), p.spec.name);
        info.current_text_value = Some(text.clone());
        info
    });
    let active = response.hovered() || response.dragged();
    let painter = ui.painter().with_clip_rect(rect);
    if active {
        painter.rect_filled(rect, t.radius.small, c.accent.value_wash);
    }
    let dimmed = p.emphasis == Emphasis::Dimmed || modulate::refused(p);
    let ink = if dimmed {
        c.text.dimmed
    } else {
        c.text.primary
    };
    painter.text(
        pos2(rect.right() - t.space.tight, rect.center().y),
        Align2::RIGHT_CENTER,
        &text,
        t.text.value.clone(),
        ink,
    );
    let painter = ui.painter();
    if let Some(score) = p.score {
        overlay::paint_score(painter, t, rect, score);
    }
    if let Some(pointer) = p.hint {
        overlay::paint_hint(painter, t, rect, pointer);
    }
    if p.emphasis == Emphasis::Highlighted {
        overlay::paint_highlight(painter, t, rect);
    }
    if p.locked {
        overlay::paint_lock(painter, t, rect);
    }
    modulate::target(ui, t, view, p, &response, out);
    if !p.locked {
        edit(ui, t, p, &response, out);
        menu::attach(t, view.kind, p, &response, out);
        if response.double_clicked() {
            menu::open_entry(ui.ctx(), p);
        }
    }
    menu::entry(ui, t, p, rect, out);
    if active {
        out.hovered = Some(if p.locked {
            ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
            Hovered {
                value: text,
                modulation: LOCKED.to_owned(),
                ..hovered(view, p)
            }
        } else {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
            Hovered {
                value: text,
                ..hovered(view, p)
            }
        });
    }
    response.contains_pointer()
}

/// A cell's drag: as a knob's, up raises the value over `size.knob.drag_travel` points for the whole range (Shift:
/// `fine_ratio` of that), `Begin` when it starts, a `Set` when the value changes, `End` when it stops.
fn edit(ui: &Ui, t: &Theme, p: &ParamView, response: &egui::Response, out: &mut Intents) {
    let k = &t.size.knob;
    let grip = || Grip::Param(p.addr.clone());
    if response.drag_started() {
        out.push(Intent::Begin(grip()));
    }
    if response.dragged() {
        let travel = -response.drag_delta().y;
        if travel != 0.0 {
            let fine = if ui.input(|i| i.modifiers.shift) {
                k.fine_ratio
            } else {
                1.0
            };
            let norm = (p.norm() + travel / k.drag_travel * fine).clamp(0.0, 1.0);
            let value = p.spec.clamp(p.spec.from_norm(norm));
            if value.to_bits() != p.value.to_bits() {
                out.push(Intent::Set {
                    addr: p.addr.clone(),
                    value,
                });
            }
        }
    }
    if response.drag_stopped() {
        out.push(Intent::End(grip()));
    }
}

/// The plot: the octave lines, and a line per sounding row at its ratio, as tall as its level; `under`, the row under
/// the pointer, brighter.
fn plot(ui: &Ui, t: &Theme, view: &CardView, rect: Rect, under: Option<usize>) {
    let c = &t.color;
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, t.radius.small, c.surface.recessed);
    let x_of = |x: f32| rect.left() + rect.width() * x;
    for ratio in shapes::PLOT_OCTAVES {
        if let Some(x) = shapes::ratio_x(ratio) {
            painter.vline(x_of(x), rect.y_range(), t.stroke.thin(c.line.grid));
        }
    }
    let value = |key: &str| view.param(key).map_or(0.0, |p| p.value);
    let list = |field: PartialField| -> Vec<f32> {
        (1..=PARTIALS)
            .map(|k| {
                view.param(&key_of(field, k))
                    .map_or(PARTIALS_OFF_DB, |p| p.value)
            })
            .collect()
    };
    let (ratios, levels) = (list(PartialField::Ratio), list(PartialField::Level));
    let lines = if modal(view) {
        shapes::modal_lines(&ratios, &levels, value("structure"), value("position"))
    } else {
        shapes::partial_lines(&ratios, &levels, value("stretch"))
    };
    for (k, x, height) in lines {
        let x = x_of(x);
        let top = rect.bottom() - rect.height() * height;
        let ink = if under == Some(k + 1) {
            c.text.primary
        } else {
            c.accent.value
        };
        painter.vline(x, top..=rect.bottom(), t.stroke.thick(ink));
    }
}
