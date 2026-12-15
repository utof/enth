//! The card presenter: one [`CardView`] drawn as a module card, with a control per parameter chosen from its spec.
//!
//! Everything a card draws runs inside a `Ui` whose scope id is the card's own ([`ids::card`]), and every control
//! interacts under the id of its address ([`ids::param`]), so a card drawn somewhere else next frame (another region,
//! another layout, another position in its section) keeps its drags and hovers.

use egui::{Rect, Response, Ui, UiBuilder};
use enth_patch::catalogue::{FilterMode, LfoShape, NoiseColor, Warp, Wave, Wavetable, WtTable};
use enth_patch::{ModSource, ModuleKind, Section};

use super::format::{signed_percent, value_text};
use super::intent::{Grip, Hovered, Intent, Intents};
use super::present::{self, Control};
use super::view::{CardKey, CardKind, CardView, ParamView};
use super::{bodies, envelope, ids, menu, shapes};
use crate::Theme;
use crate::editor::modulate::SourceDrag;
use crate::editor::overlay::Emphasis;
use crate::editor::{add_module, modulate};
use crate::widgets::{
    CardShape, Display, Emphasis as KnobEmphasis, Ink, Knob, ModuleCard, Segmented, Toggle, Trace,
};

/// What a card did this frame, besides its intents.
pub struct CardOutput {
    /// The whole card.
    pub rect: Rect,
    /// The header row (drag it to reorder; ED1 decides what a header drag does). A right-click on it opens the
    /// module's menu (lane AM).
    pub header: Response,
    /// The "…" module menu button (lane AM); `None` for the built-ins.
    pub menu: Option<Response>,
}

/// Draws one card.
pub struct Card<'a> {
    theme: &'a Theme,
    view: &'a CardView,
    shape: CardShape,
    /// The card sits in a band, left to right (its menu's moves read "left" and "right").
    along_x: bool,
    /// A strip wraps its knob cells by the width it is given (a dense layout, lane EDS), not at [`STRIP_ROW_CELLS`].
    fit_rows: bool,
}

impl<'a> Card<'a> {
    /// A stacked (lane) card, the shape of effects and modulators.
    pub fn new(theme: &'a Theme, view: &'a CardView) -> Self {
        Self {
            theme,
            view,
            shape: CardShape::Stacked,
            along_x: false,
            fit_rows: false,
        }
    }

    /// A strip wraps its knob cells by the width it is given instead of at [`STRIP_ROW_CELLS`] (lane EDS: the dense
    /// layout, whose strips are narrower than layout 1's and whose cells are smaller). Default off: layout 1's strips
    /// wrap at the constant, so a card never moves with the window's width, unless the strip is too narrow for the
    /// constant's row (lane UIL: beside a lesson pane or a column), where it wraps by its width as well.
    #[must_use]
    pub fn fit_rows(mut self, fit: bool) -> Self {
        self.fit_rows = fit;
        self
    }

    /// The card sits in a band, left to right: its menu's moves read "Move left" and "Move right" (lane AM).
    #[must_use]
    pub fn along_x(mut self, along_x: bool) -> Self {
        self.along_x = along_x;
        self
    }

    /// A strip: the display left of one row of controls (two with "More" open), the full width of the `Ui`.
    #[must_use]
    pub fn strip(mut self) -> Self {
        self.shape = CardShape::Strip;
        self
    }

    /// A stacked card: the display above the controls, `size.card.lane_width` wide.
    #[must_use]
    pub fn stacked(mut self) -> Self {
        self.shape = CardShape::Stacked;
        self
    }

    /// Draws the card where the `Ui`'s layout puts it and records its intents (and its hovered control) in `out`.
    pub fn show(self, ui: &mut Ui, out: &mut Intents) -> CardOutput {
        let t = self.theme;
        let view = self.view;
        let id = ids::card(&view.key);
        ui.scope_builder(UiBuilder::new().scope_id(id), |ui| {
            let mut enabled = view.enabled.unwrap_or(true);
            let more = view
                .has_more()
                .then_some(if view.more_open { "Less" } else { "More" });
            let mut card = ModuleCard::new(t, "card", &view.title, view.category(), &mut enabled)
                .id(id)
                .switchable(view.enabled.is_some())
                .menu(view.place.is_some());
            if let Some(kind) = view.kind_text() {
                card = card.kind(kind);
            }
            if let Some(more) = more {
                card = card.action(more);
            }
            // A generator's audio output is a drag source (lane EDS): its ⊕ handle makes an audio route.
            let source = generator_source(view);
            if let Some(src) = &source {
                card = card.source_handle(ids::source(src));
            }
            // A strip never holds more cells in a row than its width fits (lane UIL): beside a lesson pane or a column
            // a strip narrower than its row wraps the cells, where it used to cut them at its right edge.
            let fits = strip_row_cells(t, ui.available_width());
            let row_cells = if self.fit_rows {
                fits
            } else {
                STRIP_ROW_CELLS.min(fits)
            };
            // The width a strip's rows of cells have (lane PLG: a row wraps before a control that would cross it).
            let room = ui.available_width() - strip_fixed_width(t);
            // A kind with a purpose-made body (lane UIB) draws it in place of the display and the knob cells.
            let body = bodies::of(view.kind);
            card = match (self.shape, body) {
                (CardShape::Strip, Some(body)) => card.body((body.height)(
                    ui,
                    t,
                    view,
                    strip_body_width(t, ui.available_width()),
                )),
                (CardShape::Strip, None) => card.rows(strip_rows(ui, t, view, row_cells, room)),
                (CardShape::Stacked, _) => card.stacked(display_height(t, view)),
            };
            let mut display_out = Intents::default();
            let mut params_out = Intents::default();
            let shape = self.shape;
            let response = card.show(
                ui,
                |ui, rect| display(ui, t, view, rect, &mut display_out),
                |ui| match body {
                    Some(body) => (body.show)(ui, t, view, shape, &mut params_out),
                    None => params(ui, t, view, shape, row_cells, room, &mut params_out),
                },
            );
            out.extend(display_out);
            out.extend(params_out);
            if let (Some(src), Some(handle)) = (&source, &response.source) {
                source_handle(ui, t, view, src, handle, out);
            }
            // A Recreate round's ring on the enable toggle (lane RUI): the toggle sits at the header row's left end.
            if let Some(score) = view.enable_score
                && view.enabled.is_some()
            {
                let side = t.size.card.toggle;
                let header = response.header.rect;
                let toggle = Rect::from_center_size(
                    egui::pos2(header.left() + side / 2.0, header.center().y),
                    egui::vec2(side, side),
                );
                crate::editor::overlay::paint_score(ui.painter(), t, toggle, score);
            }
            // A revealed hint (lane HINT): the module it names, or one of its controls that "More" hides now.
            if view.hinted || view.hint_behind_more() {
                crate::editor::overlay::paint_hint(
                    ui.painter(),
                    t,
                    response.rect,
                    crate::editor::overlay::Pointer::Here,
                );
            }
            // A lesson step (lane LUI): the module it is about gets the thin highlight outline, and a module it locks
            // as a whole carries the lock glyph on its title row, left of the "…" button.
            if view.highlighted {
                crate::editor::overlay::paint_highlight(ui.painter(), t, response.rect);
            }
            if view.locked {
                let mut row = response.header.rect.shrink(t.space.tight);
                if let Some(left) = response
                    .action
                    .as_ref()
                    .or(response.menu.as_ref())
                    .map(|r| r.rect.left())
                {
                    row.max.x = left - t.space.tight;
                }
                crate::editor::overlay::paint_lock(ui.painter(), t, row);
            }
            if response.toggled
                && let CardKey::Module(module) = &view.key
            {
                out.push(Intent::Enable {
                    id: module.clone(),
                    enabled,
                });
            }
            if response.action.as_ref().is_some_and(Response::clicked) {
                out.push(Intent::ShowMore {
                    card: view.key.clone(),
                    open: !view.more_open,
                });
            }
            // Lane AM: the module menu (the "…" button, a right-click on the title row) and its "Rename…" field.
            add_module::card_menu(
                t,
                view,
                response.menu.as_ref(),
                &response.header,
                self.along_x,
                out,
            );
            add_module::rename_field(ui, t, view, response.header.rect, out);
            CardOutput {
                rect: response.rect,
                header: response.header,
                menu: response.menu,
            }
        })
        .inner
    }
}

/// The source a card's ⊕ handle drags: a generator's audio output (lane EDS), as `ModSource::Module`.
fn generator_source(view: &CardView) -> Option<ModSource> {
    match (&view.key, view.kind) {
        (CardKey::Module(id), CardKind::Module(kind))
            if view.audio_source && kind.section() == Section::Generators =>
        {
            Some(ModSource::Module(id.clone()))
        }
        _ => None,
    }
}

/// A generator's ⊕ handle (lane EDS): dragging it sets the [`SourceDrag`] payload every audio input checks itself
/// against (`modulate::check`), draws the orange wire to the pointer, and says on the status line what it is.
fn source_handle(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    src: &ModSource,
    handle: &Response,
    out: &mut Intents,
) {
    handle.dnd_set_drag_payload(SourceDrag {
        src: src.clone(),
        name: view.title.clone(),
    });
    if handle.dragged() {
        modulate::wire(ui, t, handle.rect.center(), ids::source(src));
    }
    // While the handle is dragged over a control, the control's reading wins (it is drawn earlier, and a dragged
    // widget also counts as hovered).
    let over_target = handle.dragged() && out.hovered.is_some();
    if (handle.hovered() || handle.dragged()) && !over_target {
        out.hovered = Some(Hovered {
            path: format!("{} {} audio", view.title, crate::theme::glyph::PATH),
            value: "audio output".to_owned(),
            modulation: format!(
                "drag {} onto a PM or AM input to modulate it with this audio",
                crate::theme::glyph::HANDLE
            ),
        });
    }
}

/// The display's height in a stacked card: none for the built-ins, which have nothing to picture, and none for a
/// kind that draws no picture yet ([`has_picture`], lane EDS).
fn display_height(t: &Theme, view: &CardView) -> f32 {
    match view.kind {
        CardKind::Module(kind)
            if has_picture(kind) || view.note.is_some() || kind.takes_asset() =>
        {
            t.size.card.lane_display_height
        }
        CardKind::Module(_) | CardKind::Voice | CardKind::Master => 0.0,
    }
}

/// Whether [`display`] draws a picture for `kind`. S2a's other reserved kinds draw none yet, and a card of one has no
/// display slot (lane EDS: layout 1 reserved an empty 40 px for them).
fn has_picture(kind: ModuleKind) -> bool {
    !matches!(
        kind,
        ModuleKind::Dist
            | ModuleKind::Ott
            | ModuleKind::Comb
            | ModuleKind::Formant
            | ModuleKind::Mseg
            | ModuleKind::Chorus
            | ModuleKind::Phaser
            | ModuleKind::Eq
            | ModuleKind::Delay
            | ModuleKind::Ladder
            | ModuleKind::Vocal
            | ModuleKind::Width
            | ModuleKind::ReverbSend
            | ModuleKind::DelaySend
            | ModuleKind::Spectrum
            | ModuleKind::Safety
            | ModuleKind::Glottis
            | ModuleKind::Partials
            | ModuleKind::Modal
            | ModuleKind::Pad
            | ModuleKind::String
            | ModuleKind::Attack
            | ModuleKind::Grain
    )
}

/// The card's display: a picture of the module's sound or shape from its real values; the envelope's is editable.
fn display(ui: &mut Ui, t: &Theme, view: &CardView, rect: Rect, out: &mut Intents) {
    let CardKind::Module(kind) = view.kind else {
        return;
    };
    // An asset kind's display (lane UIC): its note, what is being read for it or its error line, and the drop area
    // for a sound file.
    if matches!(kind, ModuleKind::Attack | ModuleKind::Grain) {
        sound_display(ui, t, view, rect, out);
        return;
    }
    if let Some(note) = view.note {
        note_display(ui, t, view, note, rect, out);
        return;
    }
    let value = |key: &str| view.param(key).map_or(0.0, |p| p.value);
    let norm = |key: &str| view.param(key).map_or(0.0, ParamView::norm);
    let size = rect.size();
    match kind {
        ModuleKind::Osc => {
            let wave = shapes::osc(
                Wave::from_value(value("wave")),
                norm("pw"),
                Wavetable::from_value(value("table")),
                norm("position"),
            );
            Display::new(t, Trace::Wave(&wave), size).paint(ui, rect);
        }
        ModuleKind::Noise => {
            let noise = shapes::noise(NoiseColor::from_value(value("color")));
            Display::new(t, Trace::Wave(&noise), size).paint(ui, rect);
        }
        ModuleKind::Svf => {
            let (mode, cutoff, resonance) = (
                FilterMode::from_value(value("mode")),
                norm("cutoff"),
                norm("resonance"),
            );
            let curve = |x| shapes::filter(mode, cutoff, resonance, x);
            Display::new(t, Trace::Curve(&curve), size).paint(ui, rect);
        }
        ModuleKind::Adsr => {
            if let CardKey::Module(id) = &view.key {
                envelope::show(ui, t, view, id, rect, out);
            }
        }
        ModuleKind::Lfo => {
            let shape = LfoShape::from_value(value("shape"));
            let curve = |x| shapes::lfo(shape, x);
            Display::new(t, Trace::Curve(&curve), size)
                .ink(Ink::Modulation)
                .paint(ui, rect);
        }
        ModuleKind::Reverb => {
            let (room, decay, wet, early) =
                (value("room"), value("decay"), value("wet"), value("early"));
            let curve = |x| shapes::reverb(room, decay, wet, early, x);
            Display::new(t, Trace::Curve(&curve), size).paint(ui, rect);
        }
        ModuleKind::Comp => {
            let (threshold, ratio, knee, makeup) = (
                value("threshold"),
                value("ratio"),
                value("knee"),
                value("makeup"),
            );
            let curve = |x| shapes::compressor(threshold, ratio, knee, makeup, x);
            Display::new(t, Trace::Curve(&curve), size).paint(ui, rect);
        }
        ModuleKind::Wt => {
            let wave = shapes::wt(
                WtTable::from_value(value("table")),
                norm("position"),
                Warp::from_value(value("warp")),
                value("warp_amount") / 100.0,
            );
            Display::new(t, Trace::Wave(&wave), size).paint(ui, rect);
        }
        // S2a's other reserved kinds draw no picture yet (lane EDS gives them one); nor do lane WID's hidden kinds, nor
        // lane SPC's hidden `spectrum` until a listing lane gives it one (its spectra would be the picture).
        ModuleKind::Dist
        | ModuleKind::Ott
        | ModuleKind::Comb
        | ModuleKind::Formant
        | ModuleKind::Mseg
        | ModuleKind::Chorus
        | ModuleKind::Phaser
        | ModuleKind::Eq
        | ModuleKind::Delay
        | ModuleKind::Ladder
        | ModuleKind::Vocal
        | ModuleKind::Width
        | ModuleKind::ReverbSend
        | ModuleKind::DelaySend
        | ModuleKind::Spectrum
        | ModuleKind::Safety
        | ModuleKind::Glottis
        | ModuleKind::Partials
        | ModuleKind::Modal
        | ModuleKind::Pad
        | ModuleKind::String
        | ModuleKind::Attack
        | ModuleKind::Grain => {}
    }
}

/// A card's one-line note in its display's place (lane UIB): an `attack` or a `grain` with no sound stored says so,
/// and the status line over it says how to store one.
fn note_display(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    note: super::view::Note,
    rect: Rect,
    out: &mut Intents,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, t.radius.small, t.color.surface.recessed);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        note.text(),
        t.text.label.clone(),
        t.color.text.label,
    );
    let CardKey::Module(module) = &view.key else {
        return;
    };
    let response = ui.interact(
        rect,
        ids::card(&view.key).with("note"),
        egui::Sense::hover(),
    );
    if response.hovered() {
        out.hovered = Some(Hovered {
            path: view.title.clone(),
            value: note.text().to_owned(),
            modulation: note.help(module),
        });
    }
}

/// An `attack`'s or a `grain`'s display (lane UIC): the drop area of its sound, with one line: what is being read,
/// the last error, the note (no sound, data missing), or the sound's name.
fn sound_display(ui: &mut Ui, t: &Theme, view: &CardView, rect: Rect, out: &mut Intents) {
    let file = view.file.clone().unwrap_or_default();
    match (&file.reading, &file.error, view.note) {
        (Some((name, _)), _, _) => line_display(
            ui,
            t,
            view,
            rect,
            &crate::editor::sounds::reading_text(name),
            None,
            out,
        ),
        (None, Some((line, hint)), _) => {
            line_display(ui, t, view, rect, line, Some(hint), out);
        }
        (None, None, Some(note)) => note_display(ui, t, view, note, rect, out),
        (None, None, None) => {
            let name = view
                .sound
                .as_ref()
                .and_then(|a| a.name.clone())
                .unwrap_or_default();
            line_display(ui, t, view, rect, &name, None, out);
        }
    }
    crate::editor::sounds::target(ui, t, view, rect, crate::editor::sounds::Target::Sound, out);
}

/// One line in a display's place, and its reading on the status line; an error line (`hint`) is drawn in the error
/// colour and a click clears it.
fn line_display(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    rect: Rect,
    line: &str,
    hint: Option<&String>,
    out: &mut Intents,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, t.radius.small, t.color.surface.recessed);
    let color = if hint.is_some() {
        t.color.score.bad
    } else {
        t.color.text.label
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        line,
        t.text.label.clone(),
        color,
    );
    let CardKey::Module(module) = &view.key else {
        return;
    };
    let response = ui.interact(
        rect,
        ids::card(&view.key).with("note"),
        egui::Sense::click(),
    );
    if response.hovered() {
        out.hovered = Some(Hovered {
            path: view.title.clone(),
            value: line.to_owned(),
            modulation: hint.cloned().unwrap_or_default(),
        });
    }
    if hint.is_some() && response.clicked() {
        out.push(Intent::Sound(crate::editor::sounds::SoundIntent::Dismiss(
            module.clone(),
        )));
    }
}

/// How a control is shaped where it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Form {
    /// A knob cell: label above, the control on the knob's centre line, the value below.
    Cell,
    /// A row this wide (a lane card's enum): label on the left, the control at the right end.
    Row(f32),
    /// A knob with its label and value to its right, in a cell this wide (the header's built-ins). A card with one
    /// parameter (master) shows its title as the label.
    Inline(f32),
}

/// The controls: the shown tiers, then (with "More" open) a thin rule and the rest. A strip puts each group in one
/// row of cells. A lane card puts a group's enums first, one row each, then its cells in rows spread across the
/// card's width.
fn params(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    shape: CardShape,
    row_cells: usize,
    room: f32,
    out: &mut Intents,
) {
    let shown: Vec<&ParamView> = view.shown().collect();
    let hidden: Vec<&ParamView> = if view.more_open {
        view.hidden().collect()
    } else {
        Vec::new()
    };
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(t.space.tight, t.space.tight);
        for (index, group) in [shown, hidden].into_iter().enumerate() {
            if group.is_empty() {
                continue;
            }
            if index > 0 && shape == CardShape::Stacked {
                rule(ui, t);
            }
            match shape {
                CardShape::Strip => {
                    // One row per group, or more when it holds more cells than a row does (lane SKS), or when a
                    // wider control would cross the strip's edge (lane PLG).
                    for row in strip_group_rows(ui, t, view, &group, row_cells, room) {
                        ui.horizontal_top(|ui| {
                            for p in row {
                                control(ui, t, view, p, Form::Cell, out);
                            }
                        });
                    }
                }
                CardShape::Stacked => lane_group(ui, t, view, &group, out),
            }
        }
    });
}

/// The knob cells one row of a strip holds: an oscillator's eight shown controls, the most a strip's row has at the
/// editor's default window. A group of more (a `wt`'s 13 parameters behind "More", lane SKS) takes more rows; a card
/// whose groups hold no more than this lays out as it always did, whatever the width it is given.
const STRIP_ROW_CELLS: usize = 8;

/// The knob cells one row of a strip holds when it wraps by the width it is given (`fit_rows`, lane EDS): the strip's
/// width less its stripe, its padding, the display and the gap after it, over a cell and the gap between cells.
fn strip_row_cells(t: &Theme, width: f32) -> usize {
    let room = width - strip_fixed_width(t);
    (((room + t.space.tight) / (t.size.knob.cell_width + t.space.tight)).floor() as usize).max(1)
}

/// What a strip's width holds besides its knob cells: its stripe, its padding, the display and the gap after it.
fn strip_fixed_width(t: &Theme) -> f32 {
    t.stroke.thick + 2.0 * t.space.gap + t.size.card.display_width + t.space.pad
}

/// The width of a strip's body (lane UIB: a purpose-made body takes it whole): the strip's width less its stripe and
/// its padding.
fn strip_body_width(t: &Theme, width: f32) -> f32 {
    width - t.stroke.thick - 2.0 * t.space.gap
}

/// The narrowest a strip can be drawn whole: its display and one knob cell to a row. A region narrower than this
/// cuts its strips, and says so in its overflow (lane UIL).
pub fn strip_min_width(t: &Theme) -> f32 {
    strip_fixed_width(t) + t.size.knob.cell_width
}

/// The rows of knob cells a strip needs: each of the shown and the opened groups takes one row, or more when its cells
/// do not fit one (`row_cells` to a row, within `room`: [`strip_group_rows`]).
fn strip_rows(ui: &Ui, t: &Theme, view: &CardView, row_cells: usize, room: f32) -> usize {
    let shown: Vec<&ParamView> = view.shown().collect();
    let hidden: Vec<&ParamView> = if view.more_open {
        view.hidden().collect()
    } else {
        Vec::new()
    };
    let rows = |group: &[&ParamView]| strip_group_rows(ui, t, view, group, row_cells, room).len();
    (rows(&shown) + rows(&hidden)).max(1)
}

/// A strip group's rows: at most `row_cells` controls to a row, as always, and a row also ends before a control that
/// would take it past `room`, the width the strip has for its cells (lane PLG). Only a segmented control can be wider
/// than a knob cell (its track or its label), so a row of knobs and switches lays out exactly as before; a group with a
/// wide segmented control in a full row (a `spectrum`'s "More" in layout 1, whose fourth cell crossed the region's
/// edge with no way to scroll to it) takes one more row instead.
pub(super) fn strip_group_rows<'v>(
    ui: &Ui,
    t: &Theme,
    view: &CardView,
    group: &[&'v ParamView],
    row_cells: usize,
    room: f32,
) -> Vec<Vec<&'v ParamView>> {
    let gap = t.space.tight;
    let mut rows: Vec<Vec<&'v ParamView>> = Vec::new();
    let mut width = 0.0;
    for &p in group {
        let w = cell_width(ui, t, view, p);
        match rows.last_mut() {
            Some(row) if row.len() < row_cells && width + gap + w <= room + 0.5 => {
                width += gap + w;
                row.push(p);
            }
            _ => {
                rows.push(vec![p]);
                width = w;
            }
        }
    }
    rows
}

/// The width a control takes in a strip's knob cell: a knob cell's, or a segmented control's own; none for a control
/// the overlay hides (it is not drawn).
fn cell_width(ui: &Ui, t: &Theme, view: &CardView, p: &ParamView) -> f32 {
    if p.emphasis == Emphasis::Hidden {
        return 0.0;
    }
    match present::control(t, p.spec) {
        Control::Segmented => {
            let labels: Vec<&str> = p
                .spec
                .enum_items()
                .unwrap_or(&[])
                .iter()
                .map(|i| present::item_label_in(view.kind, p.spec, i, view.dense))
                .collect();
            let mut selected = 0;
            Segmented::new(t, "measure", &mut selected, &labels)
                .label(present::label_in(view.kind, p.spec, view.dense))
                .cell_width(ui)
        }
        Control::Knob | Control::Stepped(_) | Control::Toggle => t.size.knob.cell_width,
    }
}

/// One group of a lane card: its segmented enums as rows, then its cells spread over rows.
pub(super) fn lane_group(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    group: &[&ParamView],
    out: &mut Intents,
) {
    let width = ui.available_width();
    let (rows, cells): (Vec<&ParamView>, Vec<&ParamView>) = group
        .iter()
        .partition(|p| present::control(t, p.spec) == Control::Segmented);
    for p in rows {
        control(ui, t, view, p, Form::Row(width), out);
    }
    // Whole cells per row, spread so the first and last touch the card's edges.
    let cell = t.size.knob.cell_width;
    let per_row = ((width + t.space.tight) / (cell + t.space.tight))
        .floor()
        .max(1.0);
    let spread = if per_row > 1.0 {
        (width - per_row * cell) / (per_row - 1.0)
    } else {
        0.0
    };
    for chunk in cells.chunks(per_row as usize) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = spread;
            for p in chunk {
                control(ui, t, view, p, Form::Cell, out);
            }
        });
    }
}

/// The thin rule between a lane card's shown and advanced controls.
pub(super) fn rule(ui: &mut Ui, t: &Theme) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), t.space.tight),
        egui::Sense::hover(),
    );
    ui.painter().hline(
        rect.x_range(),
        rect.center().y,
        t.stroke.thin(t.color.line.grid),
    );
}

/// One parameter's control, and its intents: the control the spec asks for, its right-click menu ("Type value…",
/// "Reset to default", "Automate"), the "Type value…" field while it is open, and the status line's reading while
/// it is hovered. The overlay's emphasis applies: a hidden parameter is not drawn, a dimmed one is drawn in the
/// dimmed ink and stays editable.
pub(crate) fn control(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    p: &ParamView,
    form: Form,
    out: &mut Intents,
) {
    if p.emphasis == Emphasis::Hidden {
        return;
    }
    let label = match form {
        Form::Inline(_) if view.params.len() == 1 => view.title.as_str(),
        _ => present::label_in(view.kind, p.spec, view.dense),
    };
    let dimmed = p.emphasis == Emphasis::Dimmed;
    // While a source's ⊕ is dragged, a control it cannot modulate draws dimmed (lane ED2, `editor::modulate`).
    let response = if modulate::refused(p) {
        ui.scope(|ui| {
            ui.multiply_opacity(t.state.disabled_opacity);
            control_body(ui, t, view, p, label, form, dimmed, out)
        })
        .inner
    } else {
        control_body(ui, t, view, p, label, form, dimmed, out)
    };
    // A score ring on a switch or a segmented control (a knob draws its own on its dial; lane RUI).
    if let Some(score) = p.score
        && matches!(
            present::control(t, p.spec),
            Control::Segmented | Control::Toggle
        )
    {
        crate::editor::overlay::paint_score(ui.painter(), t, response.rect, score);
    }
    // A revealed hint points here (lane HINT): an outline, and ↑ or ↓ when the hint says which way.
    if let Some(pointer) = p.hint {
        crate::editor::overlay::paint_hint(ui.painter(), t, response.rect, pointer);
    }
    // A lesson step (lane LUI): what it is about is outlined, what it locks carries the lock glyph.
    if p.emphasis == Emphasis::Highlighted {
        crate::editor::overlay::paint_highlight(ui.painter(), t, response.rect);
    }
    if p.locked {
        crate::editor::overlay::paint_lock(ui.painter(), t, response.rect);
    }
    modulate::target(ui, t, view, p, &response, out);
    menu::attach(t, view.kind, p, &response, out);
    menu::entry(ui, t, p, response.rect, out);
    if response.hovered() || response.dragged() {
        out.hovered = Some(hovered(view, p));
        // A locked control says why, as a refused drag-to-modulate target does (the session refuses its edits).
        if p.locked && p.drop.is_none() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::NotAllowed);
            out.hovered = Some(Hovered {
                path: view.path(p.spec),
                value: value_text(p.spec, p.value),
                modulation: LOCKED.to_owned(),
            });
        }
    }
}

/// What the status line says over a control the lesson step locks (lane LUI).
pub const LOCKED: &str =
    "Locked in this step: the lesson keeps it where it is, so you hear only what it teaches";

/// The control the spec asks for, and its edits.
#[allow(
    clippy::too_many_arguments,
    reason = "the control's whole context: where, theme, card, parameter, label, form, dimming, intents"
)]
fn control_body(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    p: &ParamView,
    label: &str,
    form: Form,
    dimmed: bool,
    out: &mut Intents,
) -> Response {
    let id = ids::param(&p.addr);
    match present::control(t, p.spec) {
        Control::Knob | Control::Stepped(_) => knob(ui, t, view, p, label, form, out),
        Control::Segmented => {
            let items = p.spec.enum_items().unwrap_or(&[]);
            let labels: Vec<&str> = items
                .iter()
                .map(|i| present::item_label_in(view.kind, p.spec, i, view.dense))
                .collect();
            let mut selected = p.value as usize;
            let mut segmented = Segmented::new(t, "segmented", &mut selected, &labels)
                .id(id)
                .label(label);
            if let Form::Row(width) | Form::Inline(width) = form {
                segmented = segmented.inline(width);
            }
            let response = ui
                .scope(|ui| {
                    if dimmed {
                        ui.multiply_opacity(t.state.disabled_opacity);
                    }
                    ui.add(segmented)
                })
                .inner;
            if response.changed() {
                out.push(Intent::Select {
                    addr: p.addr.clone(),
                    index: selected,
                });
            }
            response
        }
        Control::Toggle => {
            let mut on = p.value >= 0.5;
            let response = ui
                .scope(|ui| {
                    if dimmed {
                        ui.multiply_opacity(t.state.disabled_opacity);
                    }
                    ui.add(Toggle::new(t, &mut on, label).id(id))
                })
                .inner;
            if response.changed() {
                out.push(Intent::Toggle {
                    addr: p.addr.clone(),
                    on,
                });
            }
            response
        }
    }
}

/// A knob (stepped for integers and long enums): `Begin` when a drag starts, `Set` when the value it writes
/// changes, `End` when the drag stops. A double-click reset is a lone `Set`.
fn knob(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    p: &ParamView,
    label: &str,
    form: Form,
    out: &mut Intents,
) -> Response {
    let spec = p.spec;
    let mut norm = p.norm();
    let text = match spec.enum_item(p.value) {
        Some(item) if spec.enum_items().is_some() => {
            present::item_label_in(view.kind, spec, item, view.dense).to_owned()
        }
        _ => value_text(spec, p.value),
    };
    let mut knob = Knob::new(t, &mut norm, label)
        .id(ids::param(&p.addr))
        .value_text(text)
        .default_value(spec.to_norm(spec.default))
        .bipolar(present::bipolar(spec))
        .score(p.score);
    if p.emphasis == Emphasis::Dimmed {
        knob = knob.emphasis(KnobEmphasis::Dimmed);
    }
    if let Form::Inline(width) = form {
        knob = knob.inline(width);
    }
    if let Control::Stepped(steps) = present::control(t, spec) {
        knob = knob.steps(steps);
    }
    if let Some(live) = p.live {
        knob = knob.modulated(live);
    }
    if let Some((lo, hi)) = p.range {
        knob = knob.range(lo, hi);
    }
    let response = ui.add(knob);
    if matches!(p.emphasis, Emphasis::Normal | Emphasis::Highlighted) && !p.locked {
        modulate::depth_handle(
            ui,
            t,
            view,
            p,
            &response,
            matches!(form, Form::Inline(_)),
            label,
            out,
        );
    }
    let grip = || Grip::Param(p.addr.clone());
    if response.drag_started() {
        out.push(Intent::Begin(grip()));
    }
    if response.changed() {
        let value = spec.clamp(spec.from_norm(norm));
        if value.to_bits() != p.value.to_bits() {
            out.push(Intent::Set {
                addr: p.addr.clone(),
                value,
            });
        }
    }
    if response.drag_stopped() {
        out.push(Intent::End(grip()));
    }
    response
}

/// The status line's reading of a control: its path, its value, the routes into it with their depths, and the
/// automation slots that drive it.
pub(super) fn hovered(view: &CardView, p: &ParamView) -> Hovered {
    // An audio input's routes are generators' audio, a share of each output (lane SKS).
    let audio = p.spec.flags.audio;
    let mut modulation: Vec<String> = p
        .routes
        .iter()
        .map(|r| {
            let kind = if audio { " audio" } else { "" };
            format!("{}{kind} {}", r.name, signed_percent(r.depth))
        })
        .collect();
    modulation.extend(
        p.slots
            .iter()
            .map(|s| format!("automation slot {}", s.one_based())),
    );
    Hovered {
        path: view.path(p.spec),
        value: value_text(p.spec, p.value),
        modulation: modulation.join(", "),
    }
}
