//! The waveform body of `attack` and `grain` (lane UIC): the stored sound drawn as its peaks, the parameters that say
//! which part of it plays as markers on it, a line that names it, and the other parameters as knobs.
//!
//! - **Peaks.** A column per pixel holds the lowest and highest sample of its stretch of the sound
//!   ([`shapes::peaks`]), computed once per sound and width and kept in egui's temporary memory under the asset's id
//!   ([`peaks`]), not each frame. The part a note plays is drawn bright, an `attack`'s fade lighter, the rest dim.
//! - **Markers.** Each is its parameter's own control (under [`ids::param`]): a drag moves it along the sound (the
//!   point grabbed stays under the pointer), a double-click or the right-click menu's "Type value…" types a value, and
//!   one drag is one gesture (one undo step; a host gesture, as every marker's parameter is automatable). Each has a
//!   lane of its own, a third of the sound's height, so markers at the same place stay apart. Drawn where the set
//!   values put them at the root key (on every key with track off), where a heard millisecond covers
//!   [`shapes::sound_rate`] of the sound ([`shapes::SoundMarks`]):
//!   - `attack`: `start` (top), the end of `length` (middle; dragged to the sound's end it is the whole sound, the
//!     range's top) and the end of `fade` (bottom).
//!   - `grain`: `position_spread` (top: the stretch grains start in, from position − spread to position + spread; its
//!     edge on the side with more room is dragged, the other drawn), `position` (middle), and `length` (bottom: the end
//!     of a grain that starts at the position).
//! - **Line.** Above the sound: its name, what is being read for it ("Reading piano.wav…") or the last error (in the
//!   error colour, its hint on the status line, a click clears it); on the right its length and rate, or the marker
//!   under the pointer.
//! - **No sound** (none stored, or its data missing from the patch): the card's note in the sound's place ("No sound
//!   stored", "Sound data missing"), and the marker parameters are knobs with the others.
//!
//! The whole picture is the card's drop area for a sound file ([`sounds::target`]). Every marker keeps the overlays:
//! hidden is not drawn, dimmed is drawn dimmed and stays editable, locked carries the lock glyph and takes no drag or
//! typed value, highlights, hints and scores outline its lane.

use std::sync::Arc;

use egui::{Align2, CursorIcon, Mesh, Rect, Sense, Ui, WidgetInfo, pos2, vec2};
use enth_patch::ModuleKind;
use enth_patch::asset::Asset;

use super::{Body, controls, controls_height, keyed};
use crate::Theme;
use crate::editor::cards::card::{LOCKED, hovered};
use crate::editor::cards::format::value_text;
use crate::editor::cards::intent::{Grip, Hovered, Intent, Intents};
use crate::editor::cards::shapes::{self, SoundMarks, SoundParams, SoundPart};
use crate::editor::cards::view::{CardKey, CardKind, CardView, ParamView};
use crate::editor::cards::{ids, menu};
use crate::editor::modulate;
use crate::editor::overlay::{self, Emphasis};
use crate::editor::sounds::{self, Target};
use crate::widgets::CardShape;

/// The marker lanes: a third of the sound's height each.
const LANES: usize = 3;

/// The waveform.
pub(super) const BODY: Body = Body {
    name: "waveform",
    kinds: &[ModuleKind::Attack, ModuleKind::Grain],
    shown,
    height,
    show,
};

/// An `attack`'s markers, top lane to bottom.
const ATTACK_MARKERS: [&str; LANES] = ["start", "length", "fade"];

/// A `grain`'s.
const GRAIN_MARKERS: [&str; LANES] = ["position_spread", "position", "length"];

/// A `grain`'s markers as knobs, when there is no sound to draw them on: in the order of its parameters.
const GRAIN_MARKER_KNOBS: [&str; LANES] = ["position", "position_spread", "length"];

/// An `attack`'s knobs before "More" (its `root` is behind it).
const ATTACK_KNOBS: [&str; 5] = ["track", "semi", "fine", "velocity", "level"];

/// A `grain`'s (its `root` and `seed` are behind "More").
const GRAIN_KNOBS: [&str; 8] = [
    "density",
    "shape",
    "pitch_spread",
    "stereo_spread",
    "track",
    "semi",
    "fine",
    "level",
];

fn grain(view: &CardView) -> bool {
    view.kind == CardKind::Module(ModuleKind::Grain)
}

fn marker_keys(view: &CardView) -> &'static [&'static str; LANES] {
    if grain(view) {
        &GRAIN_MARKERS
    } else {
        &ATTACK_MARKERS
    }
}

fn knob_keys(view: &CardView) -> &'static [&'static str] {
    if grain(view) {
        &GRAIN_KNOBS
    } else {
        &ATTACK_KNOBS
    }
}

/// The sound the markers are drawn on: the card's, when its samples are there.
fn drawn(view: &CardView) -> Option<&Arc<Asset>> {
    view.sound
        .as_ref()
        .filter(|a| a.pcm().is_some_and(|p| !p.is_empty()))
}

/// Before "More": the markers and the knobs in [`ATTACK_KNOBS`] or [`GRAIN_KNOBS`].
fn shown(view: &CardView, p: &ParamView) -> bool {
    marker_keys(view).contains(&p.spec.key) || knob_keys(view).contains(&p.spec.key)
}

/// The knobs before "More" (the markers' parameters first when there is no sound to draw them on), and behind it.
fn knob_groups(view: &CardView) -> (Vec<&ParamView>, Vec<&ParamView>) {
    let markers = marker_keys(view);
    let knobs = knob_keys(view);
    let mut keys: Vec<&str> = Vec::new();
    if drawn(view).is_none() {
        keys.extend(if grain(view) {
            GRAIN_MARKER_KNOBS.iter()
        } else {
            markers.iter()
        });
    }
    keys.extend(knobs.iter());
    let more = view
        .params
        .iter()
        .filter(|p| {
            !markers.contains(&p.spec.key)
                && !knobs.contains(&p.spec.key)
                && p.emphasis != Emphasis::Hidden
        })
        .collect();
    (keyed(view, &keys), more)
}

/// The line above the sound and the sound.
struct Geometry {
    caption: Rect,
    wave: Rect,
}

impl Geometry {
    fn new(ui: &Ui, t: &Theme, view: &CardView, min: egui::Pos2, width: f32) -> Self {
        let b = &t.size.bodies;
        let caption = Rect::from_min_size(
            min,
            vec2(width, ui.ctx().fonts_mut(|f| f.row_height(&t.text.label))),
        );
        let height = if view.dense {
            b.dense_wave_height
        } else {
            b.wave_height
        };
        Self {
            caption,
            wave: Rect::from_min_size(
                pos2(min.x, caption.bottom() + t.space.hairline),
                vec2(width, height),
            ),
        }
    }

    fn height(&self) -> f32 {
        self.wave.bottom() - self.caption.top()
    }

    /// Marker lane `i` (0 top … 2 bottom).
    fn lane(&self, i: usize) -> Rect {
        let h = self.wave.height() / LANES as f32;
        Rect::from_min_size(
            pos2(self.wave.left(), self.wave.top() + i as f32 * h),
            vec2(self.wave.width(), h),
        )
    }

    /// The x of `s` seconds into a sound `d` long.
    fn x_of(&self, s: f64, d: f64) -> f32 {
        self.wave.left() + self.wave.width() * (s / d).clamp(0.0, 1.0) as f32
    }
}

fn height(ui: &Ui, t: &Theme, view: &CardView, width: f32) -> f32 {
    let g = Geometry::new(ui, t, view, egui::Pos2::ZERO, width);
    let (knobs, more) = knob_groups(view);
    let mut h = g.height() + t.space.gap + controls_height(ui, t, view, &knobs, width);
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
        let g = Geometry::new(ui, t, view, ui.cursor().min, width);
        ui.allocate_exact_size(vec2(width, g.height()), Sense::hover());
        picture(ui, t, view, &g, out);
        ui.add_space(t.space.gap - t.space.tight);
        controls(ui, t, view, shape, &knobs, out);
        if view.more_open && !more.is_empty() {
            ui.add_space(t.space.gap - t.space.tight);
            controls(ui, t, view, shape, &more, out);
        }
    });
}

/// The id a sound's peaks are kept under in egui's temporary memory, for a picture `columns` wide.
fn peaks_id(sound: &Asset, columns: usize) -> egui::Id {
    egui::Id::unique(("enth.waveform.peaks", sound.id().words(), columns))
}

/// The id of the count of peaks computed, in egui's temporary memory (the tests read it: [`super::peaks_computed`]).
pub(super) fn computed_id() -> egui::Id {
    egui::Id::unique("enth.waveform.peaks_computed")
}

/// `sound`'s peaks in `columns` columns: kept from an earlier frame, or computed now and kept.
fn peaks(ctx: &egui::Context, sound: &Asset, columns: usize) -> Arc<Vec<[f32; 2]>> {
    let id = peaks_id(sound, columns);
    if let Some(kept) = ctx.data(|d| d.get_temp::<Arc<Vec<[f32; 2]>>>(id)) {
        return kept;
    }
    let peaks = Arc::new(shapes::peaks(sound.pcm().unwrap_or_default(), columns));
    ctx.data_mut(|d| {
        d.insert_temp(id, Arc::clone(&peaks));
        let n = d.get_temp::<u64>(computed_id()).unwrap_or(0);
        d.insert_temp(computed_id(), n + 1);
    });
    peaks
}

/// The markers' model from the card's values.
fn marks(view: &CardView, sound: &Asset) -> SoundMarks {
    let value = |key: &str| view.param(key).map_or(0.0, |p| p.value);
    let params = if grain(view) {
        SoundParams::Grain {
            position: value("position"),
            spread: value("position_spread"),
            length_ms: value("length"),
        }
    } else {
        SoundParams::Attack {
            start_ms: value("start"),
            length_ms: value("length"),
            fade_ms: value("fade"),
        }
    };
    SoundMarks {
        sound_s: sound.seconds(),
        rate: shapes::sound_rate(value("semi"), value("fine")),
        params,
    }
}

/// The line above the sound: what is being read, the last error (and its hint), or the sound's name (empty when it has
/// none, or there is no sound).
fn state_line(view: &CardView) -> (String, Option<String>) {
    let file = view.file.clone().unwrap_or_default();
    if let Some(name) = file.reading_on(Target::Sound) {
        return (sounds::reading_text(name), None);
    }
    if let Some((line, hint)) = file.error {
        return (line, Some(hint));
    }
    let name = view
        .sound
        .as_ref()
        .and_then(|a| a.name.clone())
        .unwrap_or_default();
    (name, None)
}

/// The line, the sound and its markers, and the drop area over both.
fn picture(ui: &mut Ui, t: &Theme, view: &CardView, g: &Geometry, out: &mut Intents) {
    let CardKey::Module(module) = &view.key else {
        return;
    };
    let c = &t.color;
    let painter = ui.painter().clone();
    painter.rect_filled(g.wave, t.radius.small, c.surface.recessed);
    let (line, hint) = state_line(view);
    let area = g.caption.union(g.wave);
    // The picture as a whole: the status line reads the line (or the note), and a click clears an error.
    let response = ui.interact(area, ids::body(module).with("waveform"), Sense::click());
    if response.hovered() {
        let note = view.note.filter(|_| line.is_empty());
        out.hovered = Some(match note {
            Some(note) => Hovered {
                path: view.title.clone(),
                value: note.text().to_owned(),
                modulation: note.help(module),
            },
            None => Hovered {
                path: view.title.clone(),
                value: line.clone(),
                modulation: hint
                    .clone()
                    .unwrap_or_else(|| "drop a sound file here to replace it".to_owned()),
            },
        });
    }
    if hint.is_some() && response.clicked() {
        out.push(Intent::Sound(sounds::SoundIntent::Dismiss(module.clone())));
    }
    let mut reading = None;
    if let Some(sound) = drawn(view) {
        let m = marks(view, sound);
        wave(ui, t, g, sound, &m);
        let keys = marker_keys(view);
        for (lane, key) in keys.iter().enumerate() {
            if let Some(text) = marker(ui, t, view, g, &m, key, lane, out) {
                reading = Some(text);
            }
        }
    } else if let Some(note) = view.note {
        painter.text(
            g.wave.center(),
            Align2::CENTER_CENTER,
            note.text(),
            t.text.label.clone(),
            c.text.label,
        );
    }
    // The line: on the left what the sound is (or what is happening to it), on the right its length and rate, or the
    // marker under the pointer.
    painter.text(
        g.caption.left_center(),
        Align2::LEFT_CENTER,
        &line,
        t.text.label.clone(),
        if hint.is_some() {
            c.score.bad
        } else {
            c.text.label
        },
    );
    let right = reading.or_else(|| {
        view.sound
            .as_ref()
            .map(|s| shapes::sound_info(s.seconds(), s.rate()))
    });
    if let Some(right) = right {
        painter.text(
            g.caption.right_center(),
            Align2::RIGHT_CENTER,
            right,
            t.text.value.clone(),
            c.text.primary,
        );
    }
    sounds::target(ui, t, view, area, Target::Sound, out);
}

/// The peaks, a column per pixel, coloured by the part of the sound each column is in; a `grain`'s spread washed and
/// the grain at its position outlined.
fn wave(ui: &Ui, t: &Theme, g: &Geometry, sound: &Asset, m: &SoundMarks) {
    let c = &t.color;
    let painter = ui.painter().with_clip_rect(g.wave);
    let d = m.sound_s;
    if let (Some(lo), Some(hi)) = (m.other_edge(), m.at("position_spread")) {
        let (lo, hi) = (lo.min(hi), lo.max(hi));
        let band = Rect::from_x_y_ranges(g.x_of(lo, d)..=g.x_of(hi, d), g.wave.y_range());
        painter.rect_filled(band, 0.0, c.accent.value_wash);
    }
    let columns = g.wave.width().round().max(1.0) as usize;
    let peaks = peaks(ui.ctx(), sound, columns);
    let mid = g.wave.center().y;
    let half = g.wave.height() / 2.0;
    let step = g.wave.width() / columns as f32;
    let mut mesh = Mesh::default();
    for (i, [lo, hi]) in peaks.iter().enumerate() {
        let x = g.wave.left() + i as f32 * step;
        let s = (i as f64 + 0.5) / columns as f64 * d;
        let ink = match m.part(s) {
            SoundPart::Played => c.accent.value,
            SoundPart::Fading => c.text.label,
            SoundPart::Outside => c.text.dimmed,
        };
        let top = mid - hi * half;
        let bottom = (mid - lo * half).max(top + t.space.hairline);
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(x, top), pos2(x + step, bottom)),
            ink,
        );
    }
    painter.add(mesh);
    painter.hline(g.wave.x_range(), mid, t.stroke.thin(c.line.grid));
    if let Some((from, to)) = m.grain_at_position() {
        let window = Rect::from_x_y_ranges(g.x_of(from, d)..=g.x_of(to, d), g.wave.y_range());
        painter.rect_stroke(
            window,
            t.radius.small,
            t.stroke.thin(c.text.primary),
            egui::StrokeKind::Inside,
        );
    }
}

/// One marker in its lane: its line across the sound, its flag in its lane, its drag, menu, typed value and overlays,
/// and the status line's reading. The caption's reading when the pointer is over it.
#[allow(
    clippy::too_many_arguments,
    reason = "a marker's whole context: where, theme, card, geometry, model, key, lane, intents"
)]
fn marker(
    ui: &mut Ui,
    t: &Theme,
    view: &CardView,
    g: &Geometry,
    m: &SoundMarks,
    key: &str,
    lane: usize,
    out: &mut Intents,
) -> Option<String> {
    let p = view.param(key).filter(|p| p.emphasis != Emphasis::Hidden)?;
    let at = m.at(key)?;
    let d = m.sound_s;
    let c = &t.color;
    let b = &t.size.bodies;
    let x = g.x_of(at, d);
    let lane_rect = g.lane(lane);
    let grab = Rect::from_x_y_ranges(
        (x - b.marker_grab / 2.0)..=(x + b.marker_grab / 2.0),
        lane_rect.y_range(),
    );
    let response = ui.interact(grab, ids::param(&p.addr), Sense::click_and_drag());
    let text = value_text(p.spec, p.value);
    response.widget_info(|| {
        let mut info = WidgetInfo::slider(ui.is_enabled(), f64::from(p.norm()), p.spec.name);
        info.current_text_value = Some(text.clone());
        info
    });
    let active = response.hovered() || response.dragged();
    let dimmed = p.emphasis == Emphasis::Dimmed || modulate::refused(p);
    let ink = if dimmed {
        c.text.dimmed
    } else {
        c.text.primary
    };
    let painter = ui
        .painter()
        .with_clip_rect(g.wave.expand(b.marker_grab / 2.0));
    let stroke = if active {
        t.stroke.thick(ink)
    } else {
        t.stroke.thin(ink)
    };
    painter.vline(x, g.wave.y_range(), stroke);
    if key == "position_spread"
        && let Some(other) = m.other_edge()
    {
        painter.vline(
            g.x_of(other, d),
            lane_rect.y_range(),
            t.stroke.thin(c.text.label),
        );
    }
    let flag = Rect::from_center_size(
        pos2(x, lane_rect.center().y),
        vec2(b.marker_flag, lane_rect.height() - 2.0 * t.space.tight),
    );
    if active {
        painter.rect_filled(grab, t.radius.small, c.accent.value_wash);
    }
    painter.rect_filled(flag, t.radius.small, ink);
    let painter = ui.painter();
    if let Some(score) = p.score {
        overlay::paint_score(painter, t, grab, score);
    }
    if let Some(pointer) = p.hint {
        overlay::paint_hint(painter, t, grab, pointer);
    }
    if p.emphasis == Emphasis::Highlighted {
        overlay::paint_highlight(painter, t, grab);
    }
    if p.locked {
        overlay::paint_lock(painter, t, grab);
    }
    modulate::target(ui, t, view, p, &response, out);
    if !p.locked {
        drag(ui, g, m, key, p, x, &response, out);
        menu::attach(t, view.kind, p, &response, out);
        if response.double_clicked() {
            menu::open_entry(ui.ctx(), p);
        }
    }
    menu::entry(ui, t, p, grab, out);
    if !active {
        return None;
    }
    out.hovered = Some(if p.locked {
        ui.ctx().set_cursor_icon(CursorIcon::NotAllowed);
        Hovered {
            value: text.clone(),
            modulation: LOCKED.to_owned(),
            ..hovered(view, p)
        }
    } else {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        Hovered {
            value: text.clone(),
            ..hovered(view, p)
        }
    });
    Some(format!("{}: {text}", p.spec.name))
}

/// A marker's drag: `Begin` when it starts, a `Set` of the value that puts the marker where the pointer took the point
/// grabbed, `End` when it stops. At the sound's end a marker already there stays (its value may reach past the end,
/// which the picture cannot show); an `attack`'s length dragged there becomes the whole sound.
#[allow(
    clippy::too_many_arguments,
    reason = "a drag's whole context: where, geometry, model, key, parameter, marker x, response, intents"
)]
fn drag(
    ui: &Ui,
    g: &Geometry,
    m: &SoundMarks,
    key: &str,
    p: &ParamView,
    x: f32,
    response: &egui::Response,
    out: &mut Intents,
) {
    let grip = || Grip::Param(p.addr.clone());
    let offset_id = response.id.with("grab");
    if response.drag_started() {
        out.push(Intent::Begin(grip()));
        let origin = ui.input(|i| i.pointer.press_origin()).map_or(x, |o| o.x);
        ui.ctx().data_mut(|d| d.insert_temp(offset_id, origin - x));
    }
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let offset = ui
            .ctx()
            .data(|d| d.get_temp::<f32>(offset_id))
            .unwrap_or(0.0);
        let d = m.sound_s;
        let column = g.wave.width().max(1.0);
        let along = f64::from(((pointer.x - offset - g.wave.left()) / column).clamp(0.0, 1.0));
        let s = along * d;
        let half_pixel = d / f64::from(column) / 2.0;
        let to_end = s >= d - half_pixel;
        let already = m.at(key).is_some_and(|a| a >= d - half_pixel);
        if !(to_end && already)
            && let Some(value) = m.value(key, s, to_end)
        {
            let value = p.spec.clamp(value);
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
        ui.ctx().data_mut(|d| d.remove::<f32>(offset_id));
    }
}
