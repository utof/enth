//! The harmonic bar editor of `spectrum` and `pad` (lane UIB): profile A's and profile B's 24 levels as bars, painted
//! with the pointer, the morphed result drawn beside them, and the macros as knobs.
//!
//! - **Bars.** Each bar is its level parameter's control (`a1` … `a24`, `b1` … `b24`, under [`ids::param`]): its
//!   height is the level over its range, −60 dB (off) at the bottom and 0 dB at the top, and the other profile's level
//!   is a thin tick across it, so A and B read against each other. A press on a bar sets it to the pointer's height
//!   and a drag paints across bars (every bar the pointer crossed since the last frame gets the line between the two
//!   points), on a tenth of a dB; the bottom band (`size.bodies.off_band`) is off. One press is one gesture
//!   ([`Grip::Body`]): one undo step however many bars it painted. Right-click is the control menu ("Type value…",
//!   "Reset to default"), as on a knob.
//! - **Result.** The third graph is the morphed result at the morph's set value (after the macros, each profile at
//!   equal power, the equal-power mix per harmonic, in dB below its loudest harmonic): a picture computed from the
//!   parameters ([`shapes::morph_result`]), not a measurement of the sound.
//! - **Knobs.** Morph and the macros (tilt, odd/even, formant, formant gain), and for `pad` its width, width scale
//!   and spread, then pitch and level, are the generic card's knobs; "More" shows the phase settings and the seed.
//!
//! - **Sound files** (lane UIC): a file dropped on profile A's or B's graph sets its 24 levels as `enth spectrum FILE
//!   --into ID.a` (or `.b`) does, from the same window at the file's start: one undo step, one table build.
//!
//! A bar the overlay hides is not drawn; a dimmed one is drawn dimmed and stays editable; a locked one carries the
//! lock glyph and a stroke skips it (the session would refuse its edit). The levels are structural (the table is
//! rebuilt) and not automatable, so painting writes no host automation.

use egui::{Align2, CursorIcon, Rect, Sense, Ui, WidgetInfo, pos2, vec2};
use enth_patch::catalogue::{SPECTRUM_HARMONICS, SPECTRUM_OFF_DB};
use enth_patch::{ModuleId, ModuleKind};

use super::{Body, controls, controls_height, keyed};
use crate::Theme;
use crate::editor::cards::card::{LOCKED, hovered};
use crate::editor::cards::format::value_text;
use crate::editor::cards::intent::{Grip, Hovered, Intent, Intents};
use crate::editor::cards::shapes::{self, SpectrumMacros};
use crate::editor::cards::view::{CardKey, CardView, ParamView};
use crate::editor::cards::{ids, menu};
use crate::editor::modulate;
use crate::editor::overlay::{self, Emphasis};
use crate::editor::sounds::{self, Target};
use crate::widgets::CardShape;

/// The harmonic bar editor.
pub(super) const BODY: Body = Body {
    name: "harmonic bars",
    kinds: &[ModuleKind::Spectrum, ModuleKind::Pad],
    shown,
    height,
    show,
};

/// A `spectrum`'s knobs before "More", in order: the morph, the macros, pitch and level.
const SPECTRUM_KNOBS: [&str; 8] = [
    "morph",
    "tilt",
    "odd_even",
    "formant",
    "formant_gain",
    "semi",
    "fine",
    "level",
];

/// A `pad`'s: the morph, its band width (`width`, `width_scale`) and stereo `spread`, the macros, pitch and level.
const PAD_KNOBS: [&str; 11] = [
    "morph",
    "width",
    "width_scale",
    "spread",
    "tilt",
    "odd_even",
    "formant",
    "formant_gain",
    "semi",
    "fine",
    "level",
];

/// The graphs a body draws: profile A, profile B and the result.
const GRAPHS: usize = 3;

/// Which profile and harmonic (1-based) a parameter key names: `a1` … `a24`, `b1` … `b24`.
pub(crate) fn level_of(key: &str) -> Option<(bool, usize)> {
    let b = match key.as_bytes().first()? {
        b'a' => false,
        b'b' => true,
        _ => return None,
    };
    let k: usize = key[1..].parse().ok()?;
    (1..=SPECTRUM_HARMONICS).contains(&k).then_some((b, k))
}

/// The key of profile `b`'s harmonic `k` (1-based).
fn level_key(b: bool, k: usize) -> String {
    format!("{}{k}", if b { 'b' } else { 'a' })
}

fn knob_keys(view: &CardView) -> &'static [&'static str] {
    match view.kind {
        crate::editor::cards::CardKind::Module(ModuleKind::Pad) => &PAD_KNOBS,
        _ => &SPECTRUM_KNOBS,
    }
}

/// Before "More": the levels (the bars) and the knobs in [`SPECTRUM_KNOBS`] or [`PAD_KNOBS`].
fn shown(view: &CardView, p: &ParamView) -> bool {
    level_of(p.spec.key).is_some() || knob_keys(view).contains(&p.spec.key)
}

/// The knobs before "More", and behind it (everything else but the levels, in spec order).
fn knob_groups(view: &CardView) -> (Vec<&ParamView>, Vec<&ParamView>) {
    let keys = knob_keys(view);
    let more = view
        .params
        .iter()
        .filter(|p| {
            level_of(p.spec.key).is_none()
                && !keys.contains(&p.spec.key)
                && p.emphasis != Emphasis::Hidden
        })
        .collect();
    (keyed(view, keys), more)
}

/// Where the graphs go in a body `width` wide: as many to a row as fit (`size.bodies.bars_min_width` each), the rest
/// on the rows below.
struct Geometry {
    per_row: usize,
    width: f32,
    caption: f32,
    bars: f32,
}

impl Geometry {
    fn new(ui: &Ui, t: &Theme, view: &CardView, width: f32) -> Self {
        let b = &t.size.bodies;
        let gap = t.space.gap;
        let per_row =
            (((width + gap) / (b.bars_min_width + gap)).floor() as usize).clamp(1, GRAPHS);
        Self {
            per_row,
            width: (width - (per_row - 1) as f32 * gap) / per_row as f32,
            caption: ui.ctx().fonts_mut(|f| f.row_height(&t.text.label)),
            bars: if view.dense {
                b.dense_bars_height
            } else {
                b.bars_height
            },
        }
    }

    /// One graph's height: its caption, a hairline, its bars.
    fn graph(&self, t: &Theme) -> f32 {
        self.caption + t.space.hairline + self.bars
    }

    fn rows(&self) -> usize {
        GRAPHS.div_ceil(self.per_row)
    }

    fn height(&self, t: &Theme) -> f32 {
        let rows = self.rows() as f32;
        rows * self.graph(t) + (rows - 1.0) * t.space.gap
    }

    /// Graph `i`'s caption row and bars in a body whose top left is `min`.
    fn rects(&self, t: &Theme, min: egui::Pos2, i: usize) -> Graph {
        let (row, col) = (i / self.per_row, i % self.per_row);
        let top_left = pos2(
            min.x + col as f32 * (self.width + t.space.gap),
            min.y + row as f32 * (self.graph(t) + t.space.gap),
        );
        let caption = Rect::from_min_size(top_left, vec2(self.width, self.caption));
        Graph {
            caption,
            bars: Rect::from_min_size(
                pos2(top_left.x, caption.bottom() + t.space.hairline),
                vec2(self.width, self.bars),
            ),
        }
    }
}

/// One graph's parts.
#[derive(Clone, Copy)]
struct Graph {
    /// The caption row: the graph's name on the left, the bar under the pointer on the right.
    caption: Rect,
    /// The recessed area of the bars.
    bars: Rect,
}

impl Graph {
    /// The recessed background and its grid lines.
    fn background(&self, ui: &Ui, t: &Theme) {
        let c = &t.color;
        let painter = ui.painter();
        painter.rect_filled(self.bars, t.radius.small, c.surface.recessed);
        let rows = t.size.display.grid_rows;
        for i in 1..rows {
            let y = self.bars.top() + self.bars.height() * f32::from(i) / f32::from(rows);
            painter.hline(self.bars.x_range(), y, t.stroke.thin(c.line.grid));
        }
    }

    /// The caption's name (left) and reading (right).
    fn caption(&self, ui: &Ui, t: &Theme, name: &str, reading: Option<String>) {
        let painter = ui.painter();
        painter.text(
            self.caption.left_center(),
            Align2::LEFT_CENTER,
            name,
            t.text.label.clone(),
            t.color.text.label,
        );
        if let Some(reading) = reading {
            painter.text(
                self.caption.right_center(),
                Align2::RIGHT_CENTER,
                reading,
                t.text.value.clone(),
                t.color.text.primary,
            );
        }
    }

    /// The width of one bar, with `size.bodies.bar_gap` between bars.
    fn bar_width(&self, t: &Theme) -> f32 {
        let n = SPECTRUM_HARMONICS as f32;
        (self.bars.width() - (n - 1.0) * t.size.bodies.bar_gap) / n
    }

    /// Bar `i`'s (0-based) column, the bars' full height.
    fn column(&self, t: &Theme, i: usize) -> Rect {
        let w = self.bar_width(t);
        Rect::from_min_size(
            pos2(
                self.bars.left() + i as f32 * (w + t.size.bodies.bar_gap),
                self.bars.top(),
            ),
            vec2(w, self.bars.height()),
        )
    }

    /// The bar (0-based) under `x`, the nearest one at either end.
    fn index_at(&self, t: &Theme, x: f32) -> usize {
        let step = self.bar_width(t) + t.size.bodies.bar_gap;
        (((x - self.bars.left()) / step).floor().max(0.0) as usize).min(SPECTRUM_HARMONICS - 1)
    }

    /// The y of a level's top.
    fn y_of(&self, db: f32) -> f32 {
        self.bars.bottom() - self.bars.height() * shapes::level_fraction(db)
    }
}

fn height(ui: &Ui, t: &Theme, view: &CardView, width: f32) -> f32 {
    let g = Geometry::new(ui, t, view, width);
    let (knobs, more) = knob_groups(view);
    let mut h = g.height(t) + t.space.gap + controls_height(ui, t, view, &knobs, width);
    if view.more_open && !more.is_empty() {
        h += t.space.gap + controls_height(ui, t, view, &more, width);
    }
    h
}

/// A stroke of the pointer over one profile's bars, kept in egui's temporary memory under [`ids::body`] from the
/// press to the release.
#[derive(Clone, Copy, Debug)]
struct Paint {
    /// Profile B's bars (else A's): a stroke stays on the profile it started on.
    b: bool,
    /// The bar (0-based) and the height (0..1) it painted last.
    last: Option<(usize, f32)>,
}

fn show(ui: &mut Ui, t: &Theme, view: &CardView, shape: CardShape, out: &mut Intents) {
    let CardKey::Module(module) = &view.key else {
        return;
    };
    let width = ui.available_width();
    let g = Geometry::new(ui, t, view, width);
    let (knobs, more) = knob_groups(view);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = vec2(t.space.tight, t.space.tight);
        let (area, _) = ui.allocate_exact_size(vec2(width, g.height(t)), Sense::hover());
        let id = ids::body(module);
        let mut paint = ui.data(|d| d.get_temp::<Paint>(id));
        let down = ui.input(|i| i.pointer.primary_down());
        for b in [false, true] {
            let graph = g.rects(t, area.min, usize::from(b));
            profile(ui, t, view, module, b, graph, &mut paint, out);
        }
        result(ui, t, view, module, g.rects(t, area.min, 2), out);
        // A sound file over a profile's graph fills its 24 levels (lane UIC): the drop areas, and over the graphs
        // what is being read for one of them or the error of the last.
        for b in [false, true] {
            let graph = g.rects(t, area.min, usize::from(b));
            sounds::target(
                ui,
                t,
                view,
                graph.caption.union(graph.bars),
                Target::Profile(b),
                out,
            );
            sounds::file_line(
                ui,
                t,
                view,
                area,
                Target::Profile(b),
                Align2::CENTER_CENTER,
                out,
            );
        }
        // The release ends the stroke (wherever the pointer went): one gesture, one undo step.
        if paint.is_some() && !down {
            out.push(Intent::End(Grip::Body(module.clone())));
            paint = None;
        }
        ui.data_mut(|d| match paint {
            Some(p) => {
                d.insert_temp(id, p);
            }
            None => d.remove::<Paint>(id),
        });
        ui.add_space(t.space.gap - t.space.tight);
        controls(ui, t, view, shape, &knobs, out);
        if view.more_open && !more.is_empty() {
            ui.add_space(t.space.gap - t.space.tight);
            controls(ui, t, view, shape, &more, out);
        }
    });
}

/// The text of a level: "off" at the bottom of its range (the list syntax's word), else the value as the editor
/// writes it ("−12.0 dB").
pub(crate) fn level_text(p: &ParamView) -> String {
    if p.value <= SPECTRUM_OFF_DB {
        "off".to_owned()
    } else {
        value_text(p.spec, p.value)
    }
}

/// One profile's graph: its caption ("A", and the bar under the pointer), its bars, their edits.
#[allow(
    clippy::too_many_arguments,
    reason = "a graph's whole context: where, theme, card, module, profile, rectangles, stroke, intents"
)]
fn profile(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    module: &ModuleId,
    b: bool,
    graph: Graph,
    paint: &mut Option<Paint>,
    out: &mut Intents,
) {
    let c = &t.color;
    graph.background(ui, t);
    let painter = ui.painter().clone();
    let down = ui.input(|i| i.pointer.primary_down());
    let stroke_here = paint.is_some_and(|s| s.b == b);
    let mut reading: Option<String> = None;
    let mut levels: Vec<Option<&ParamView>> = Vec::with_capacity(SPECTRUM_HARMONICS);
    for k in 1..=SPECTRUM_HARMONICS {
        let p = view
            .param(&level_key(b, k))
            .filter(|p| p.emphasis != Emphasis::Hidden);
        levels.push(p);
        let Some(p) = p else { continue };
        let col = graph.column(t, k - 1);
        let response = ui.interact(col, ids::param(&p.addr), Sense::click_and_drag());
        let text = level_text(p);
        response.widget_info(|| {
            let mut info = WidgetInfo::slider(ui.is_enabled(), f64::from(p.norm()), p.spec.name);
            info.current_text_value = Some(text.clone());
            info
        });
        // The bar under the pointer (or the one a stroke painted last) is washed, and the caption reads it.
        let under = response.hovered()
            || (stroke_here && paint.and_then(|s| s.last).is_some_and(|l| l.0 == k - 1));
        if under {
            painter.rect_filled(col, t.radius.small, c.accent.value_wash);
            reading = Some(format!("{k}: {text}"));
        }
        let dimmed = p.emphasis == Emphasis::Dimmed || modulate::refused(p);
        let ink = if dimmed {
            c.text.dimmed
        } else {
            c.accent.value
        };
        if p.value > SPECTRUM_OFF_DB {
            let bar = Rect::from_min_max(pos2(col.left(), graph.y_of(p.value)), col.max);
            painter.rect_filled(bar, 0.0, ink);
        }
        // The other profile's level, a tick across the bar: A and B read against each other.
        if let Some(other) = view.param(&level_key(!b, k))
            && other.value > SPECTRUM_OFF_DB
            && other.emphasis != Emphasis::Hidden
        {
            painter.hline(
                col.x_range(),
                graph.y_of(other.value),
                t.stroke.thin(c.text.label),
            );
        }
        if let Some(score) = p.score {
            overlay::paint_score(&painter, t, col, score);
        }
        if let Some(pointer) = p.hint {
            overlay::paint_hint(&painter, t, col, pointer);
        }
        if p.emphasis == Emphasis::Highlighted {
            overlay::paint_highlight(&painter, t, col);
        }
        if p.locked {
            overlay::paint_lock(&painter, t, col);
        }
        modulate::target(ui, t, view, p, &response, out);
        menu::attach(t, view.kind, p, &response, out);
        menu::entry(ui, t, p, col, out);
        if under {
            out.hovered = Some(if p.locked {
                ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
                Hovered {
                    value: text,
                    modulation: LOCKED.to_owned(),
                    ..hovered(view, p)
                }
            } else {
                Hovered {
                    value: text,
                    ..hovered(view, p)
                }
            });
        }
        // A primary press on a bar starts a stroke: one gesture until the release.
        if paint.is_none() && down && response.is_pointer_button_down_on() {
            *paint = Some(Paint { b, last: None });
            out.push(Intent::Begin(Grip::Body(module.clone())));
        }
        // A click pressed and released within one frame (no stroke saw it) sets the bar: one edit.
        if paint.is_none()
            && !p.locked
            && response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            let height = (graph.bars.bottom() - at.y) / graph.bars.height();
            let off = t.size.bodies.off_band / graph.bars.height();
            let value = shapes::painted_level(height, off);
            if value.to_bits() != p.value.to_bits() {
                out.push(Intent::Set {
                    addr: p.addr.clone(),
                    value,
                });
            }
        }
    }
    graph.caption(ui, t, if b { "B" } else { "A" }, reading);
    // The stroke: every bar between the last painted one and the pointer's, on the line between the two heights.
    let Some(stroke) = paint.as_mut().filter(|s| s.b == b && down) else {
        return;
    };
    let Some(at) = ui.input(|i| i.pointer.interact_pos()) else {
        return;
    };
    let bars = graph.bars;
    let index = graph.index_at(t, at.x);
    let height = (bars.bottom() - at.y) / bars.height();
    let off = t.size.bodies.off_band / bars.height();
    let (from, from_height) = stroke.last.unwrap_or((index, height));
    let (lo, hi) = (from.min(index), from.max(index));
    for (i, p) in levels.iter().enumerate().take(hi + 1).skip(lo) {
        let Some(p) = p.filter(|p| !p.locked) else {
            continue;
        };
        let along = if hi == lo {
            1.0
        } else {
            (i as f32 - from as f32) / (index as f32 - from as f32)
        };
        let value = shapes::painted_level(from_height + (height - from_height) * along, off);
        if value.to_bits() != p.value.to_bits() {
            out.push(Intent::Set {
                addr: p.addr.clone(),
                value,
            });
        }
    }
    stroke.last = Some((index, height));
}

/// The result graph: the morphed result at the morph's set value, harmonic by harmonic (a picture, not editable);
/// the caption and the status line read the harmonic under the pointer, in dB below the loudest.
fn result(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    module: &ModuleId,
    graph: Graph,
    out: &mut Intents,
) {
    let c = &t.color;
    let value = |key: &str| view.param(key).map_or(0.0, |p| p.value);
    let levels = |b: bool| -> [f32; SPECTRUM_HARMONICS] {
        std::array::from_fn(|i| {
            view.param(&level_key(b, i + 1))
                .map_or(SPECTRUM_OFF_DB, |p| p.value)
        })
    };
    let macros = SpectrumMacros {
        tilt_db: value("tilt"),
        odd_even: value("odd_even"),
        formant: value("formant"),
        formant_gain_db: value("formant_gain"),
    };
    let morph = view.param("morph");
    let mix = shapes::morph_result(
        &levels(false),
        &levels(true),
        macros,
        morph.map_or(0.0, ParamView::norm),
    );
    graph.background(ui, t);
    let painter = ui.painter().clone();
    let response = ui.interact(
        graph.caption.union(graph.bars),
        ids::body(module).with("result"),
        Sense::hover(),
    );
    let pointer = response.hover_pos();
    let mut reading = None;
    for (i, &db) in mix.iter().enumerate() {
        let col = graph.column(t, i);
        if db > SPECTRUM_OFF_DB {
            let top = graph.y_of(db);
            let bar = Rect::from_min_max(pos2(col.left(), top), col.max);
            painter.rect_filled(bar, 0.0, c.accent.value_wash);
            painter.hline(bar.x_range(), top, t.stroke.thin(c.accent.value));
        }
        if pointer.is_some_and(|at| graph.index_at(t, at.x) == i)
            && let Some(level) = view.param(&level_key(false, i + 1))
        {
            let text = if db <= SPECTRUM_OFF_DB {
                "off".to_owned()
            } else {
                value_text(level.spec, db)
            };
            out.hovered = Some(Hovered {
                path: format!(
                    "{} {} Result {}",
                    view.title,
                    crate::theme::glyph::PATH,
                    i + 1
                ),
                value: text.clone(),
                modulation: String::new(),
            });
            reading = Some(format!("{}: {text}", i + 1));
        }
    }
    let at = morph.map_or_else(String::new, |p| value_text(p.spec, p.value));
    graph.caption(ui, t, &format!("Result at {at}"), reading);
}
