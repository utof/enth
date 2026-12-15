//! The modulation overview: one row per routed destination, one column per source that has routes, each cell the
//! route's depth. A cell drag is one gesture of `SetDepth`s (on an empty cell it creates the route); a double-click
//! removes the route. It is the same data the CLI prints.
//!
//! A route's **via** (lane VIA, ADR-0009), a second source that scales it, shows as a small `×` in the grid cell's
//! corner (its hover names the via) and as `× <via>` after the source in the route list; the right-click menu has **Scale by**, the sources a route
//! can take as its via (only global ones for a global target), and **Not scaled** to take it away. Each choice is one
//! [`Intent::SetVia`] (one undo step).

use egui::{Align2, Rect, Ui, pos2};
use enth_patch::catalogue::Rate;
use enth_patch::{MacroIndex, ModSource, ParamAddr, Patch, RouteAddr, Section};

use super::region_ui;
use crate::Theme;
use crate::editor::cards::present;
use crate::editor::cards::view::{CardView, source_name};
use crate::editor::cards::{Grip, Intent, Intents, ids};
use crate::theme::Score;
use crate::widgets::MatrixGrid;

/// The routes as a grid.
#[derive(Clone, Debug, PartialEq)]
pub struct MatrixView {
    /// Columns: the sources that have routes: generators (audio routes, S2a) first, then modulators, velocity, key, the
    /// mod wheel and macros.
    pub sources: Vec<(ModSource, String)>,
    /// Rows: the routed destinations, in the order of the patch's cards and their parameters.
    pub targets: Vec<(ParamAddr, String)>,
    /// Per row of `targets`: it is an audio input (S2a: `wt`'s `pm` and `am`), fed by generators' output through audio
    /// routes, whose depth is a share of the source's output (lane SKS).
    pub audio: Vec<bool>,
    /// Depths in percent, row-major (`targets.len() × sources.len()`); 0 where there is no route.
    pub depths: Vec<f32>,
    /// The cells that hold a route (a route may have depth 0), row-major: the compact route list's rows (lane ED2).
    pub routes: Vec<usize>,
    /// Score rings on cells, row-major (a Recreate round's route rows, lane RUI; from the editor's overlay): empty
    /// outside a round.
    pub scores: Vec<(usize, Score)>,
    /// The cells whose route has a via (lane VIA), with the via and its name, in cell order.
    pub vias: Vec<(usize, ModSource, String)>,
    /// The sources a route can be scaled by (lane VIA): the enabled modulators in patch order, then velocity, key, the
    /// mod wheel, pressure, timbre and the eight macros, each with its name and whether it has one value per voice.
    pub via_choices: Vec<(ModSource, String, bool)>,
    /// Per row of `targets`: the target is global (an effect's, `master.*`, a global LFO's), so only a global source
    /// can scale a route into it.
    pub global: Vec<bool>,
}

impl MatrixView {
    /// The patch's routes.
    pub fn of(patch: &Patch) -> Self {
        let mut sources: Vec<(ModSource, String)> = Vec::new();
        let mut order: Vec<ModSource> = patch.routes.iter().map(|r| r.src.clone()).collect();
        order.sort_by_key(|src| source_rank(patch, src));
        order.dedup();
        for src in order {
            sources.push((src.clone(), source_name(patch, &src)));
        }
        let mut targets: Vec<(ParamAddr, String)> = Vec::new();
        let mut audio: Vec<bool> = Vec::new();
        let cards = Section::ALL
            .into_iter()
            .flat_map(|s| patch.section(s).iter().map(|m| CardView::module(patch, m)))
            .chain([CardView::voice(patch), CardView::master(patch)]);
        for card in cards {
            for p in &card.params {
                if !p.routes.is_empty() {
                    let name = format!("{} {}", card.title, present::label(card.kind, p.spec));
                    targets.push((p.addr.clone(), name));
                    audio.push(p.spec.flags.audio);
                }
            }
        }
        let mut depths = vec![0.0; targets.len() * sources.len()];
        let mut routes = Vec::with_capacity(patch.routes.len());
        let mut vias = Vec::new();
        for r in &patch.routes {
            let row = targets.iter().position(|(a, _)| *a == r.dst);
            let col = sources.iter().position(|(s, _)| *s == r.src);
            if let (Some(row), Some(col)) = (row, col) {
                let cell = row * sources.len() + col;
                depths[cell] = r.depth;
                routes.push(cell);
                if let Some(via) = patch.via_of(r) {
                    vias.push((cell, via.clone(), source_name(patch, via)));
                }
            }
        }
        routes.sort_unstable();
        vias.sort_unstable_by_key(|(cell, _, _)| *cell);
        let global = targets
            .iter()
            .map(|(a, _)| patch.target_rate(a.target()) == Some(Rate::Global))
            .collect();
        let builtins = [
            ModSource::Velocity,
            ModSource::Key,
            ModSource::ModWheel,
            ModSource::Pressure,
            ModSource::Timbre,
        ]
        .into_iter()
        .chain((0..8).filter_map(|i| MacroIndex::new(i).map(ModSource::Macro)));
        let via_choices = patch
            .modulators
            .iter()
            .filter(|m| m.enabled)
            .map(|m| ModSource::Module(m.id.clone()))
            .chain(builtins)
            .map(|src| {
                let voice = patch.source_rate(&src) == Some(Rate::Voice);
                (src.clone(), source_name(patch, &src), voice)
            })
            .collect();
        MatrixView {
            sources,
            targets,
            audio,
            depths,
            routes,
            scores: Vec::new(),
            vias,
            via_choices,
            global,
        }
    }

    /// The via of the route in `cell` (lane VIA), with its name.
    pub fn via(&self, cell: usize) -> Option<(&ModSource, &str)> {
        self.vias
            .iter()
            .find(|(c, _, _)| *c == cell)
            .map(|(_, v, n)| (v, n.as_str()))
    }

    /// The same view with `score` asked of every route (a Recreate round's rings, lane RUI).
    #[must_use]
    pub fn scored(mut self, score: impl Fn(&RouteAddr) -> Option<Score>) -> Self {
        let columns = self.sources.len();
        self.scores = self
            .routes
            .iter()
            .filter_map(|&cell| {
                let route = RouteAddr {
                    src: self.sources[cell % columns].0.clone(),
                    dst: self.targets[cell / columns].0.clone(),
                };
                score(&route).map(|s| (cell, s))
            })
            .collect();
        self
    }

    /// The score ring on `cell`, if any.
    pub fn score(&self, cell: usize) -> Option<Score> {
        self.scores
            .iter()
            .find(|(c, _)| *c == cell)
            .map(|(_, s)| *s)
    }
}

/// The **Scale by** submenu of the route in `cell` (lane VIA): the sources it can take as its via, the current one
/// ticked, and **Not scaled** when it has one. Nothing for an audio route or an empty cell.
pub(super) fn via_menu(
    ui: &mut Ui,
    v: &MatrixView,
    cell: usize,
    route: &RouteAddr,
    out: &mut Intents,
) {
    let row = cell / v.sources.len().max(1);
    if v.audio[row] || !v.routes.contains(&cell) {
        return;
    }
    let current = v.via(cell).map(|(src, _)| src.clone());
    ui.menu_button("Scale by", |ui| {
        for (src, name, voice) in &v.via_choices {
            if v.global[row] && *voice {
                continue;
            }
            let on = current.as_ref() == Some(src);
            if ui
                .selectable_label(on, format!("Scale by {name}"))
                .on_hover_text(format!(
                    "{name} scales the route: at 0 it adds nothing, at full it adds its whole depth"
                ))
                .clicked()
            {
                if !on {
                    out.push(Intent::SetVia {
                        route: route.clone(),
                        via: Some(src.clone()),
                    });
                }
                ui.close();
            }
        }
        if current.is_some() {
            ui.separator();
            if ui.button("Not scaled").clicked() {
                out.push(Intent::SetVia {
                    route: route.clone(),
                    via: None,
                });
                ui.close();
            }
        }
    });
}

/// The via mark in a grid cell's corner (lane VIA): `×` in the modulation colour.
fn paint_via(ui: &Ui, t: &Theme, rect: Rect) {
    ui.painter().text(
        pos2(rect.right() - t.space.hairline, rect.top()),
        Align2::RIGHT_TOP,
        "\u{d7}",
        t.text.label.clone(),
        t.color.accent.modulation,
    );
}

/// Generators (audio routes) and modulators in patch order, then velocity, key, the mod wheel, macros by index,
/// pressure and timbre.
fn source_rank(patch: &Patch, src: &ModSource) -> (u8, usize) {
    match src {
        ModSource::Module(id) => match patch.generators.iter().position(|m| &m.id == id) {
            Some(i) => (0, i),
            None => (
                1,
                patch
                    .modulators
                    .iter()
                    .position(|m| &m.id == id)
                    .unwrap_or(usize::MAX),
            ),
        },
        ModSource::Velocity => (2, 0),
        ModSource::Key => (3, 0),
        ModSource::ModWheel => (4, 0),
        ModSource::Macro(i) => (5, i.get()),
        ModSource::Pressure => (6, 0),
        ModSource::Timbre => (7, 0),
    }
}

/// The matrix region.
pub struct Matrix<'a> {
    theme: &'a Theme,
    view: &'a MatrixView,
}

impl<'a> Matrix<'a> {
    pub fn new(theme: &'a Theme, view: &'a MatrixView) -> Self {
        Self { theme, view }
    }

    /// Draws a captioned panel with the grid into `rect` (scrolling when it doesn't fit).
    pub fn show(self, ui: &mut Ui, rect: Rect, out: &mut Intents) {
        let t = self.theme;
        let v = self.view;
        let mut ui = region_ui(ui, rect, "matrix");
        ui.painter()
            .rect_filled(rect, t.radius.medium, t.color.surface.card);
        let inner = rect.shrink(t.space.gap);
        let caption = ui.painter().text(
            inner.left_top(),
            Align2::LEFT_TOP,
            "Modulation",
            t.text.label.clone(),
            t.color.text.label,
        );
        let body = Rect::from_min_max(
            pos2(inner.left(), caption.bottom() + t.space.tight),
            inner.max,
        );
        if v.targets.is_empty() {
            ui.painter().text(
                body.left_top(),
                Align2::LEFT_TOP,
                format!(
                    "No routes yet: drag a source's {} onto a knob",
                    crate::theme::glyph::HANDLE
                ),
                t.text.label.clone(),
                t.color.text.dimmed,
            );
            return;
        }
        let mut grid_ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
        let source_names: Vec<&str> = v.sources.iter().map(|(_, n)| n.as_str()).collect();
        let target_names: Vec<&str> = v.targets.iter().map(|(_, n)| n.as_str()).collect();
        let mut amounts: Vec<f32> = v.depths.iter().map(|d| d / 100.0).collect();
        let cells = egui::ScrollArea::both()
            .id_salt("scroll")
            .auto_shrink(false)
            .show(&mut grid_ui, |ui| {
                MatrixGrid::new(t, "matrix", &source_names, &target_names, &mut amounts)
                    .id(ids::matrix())
                    .show_cells(ui)
                    .1
            })
            .inner;
        let columns = v.sources.len();
        for (index, cell) in cells.iter().enumerate() {
            if let Some(score) = v.score(index) {
                crate::editor::overlay::paint_score(ui.painter(), t, cell.rect, score);
            }
            let (row, col) = (index / columns, index % columns);
            let route = RouteAddr {
                src: v.sources[col].0.clone(),
                dst: v.targets[row].0.clone(),
            };
            let before = v.depths[index];
            // Lane VIA: the via mark and the Scale by menu.
            let cell = match v.via(index) {
                Some((_, name)) => {
                    paint_via(&ui, t, cell.rect);
                    cell.clone().on_hover_text(format!(
                        "Scaled by {name}: at 0 it adds nothing, at full the whole depth"
                    ))
                }
                None => cell.clone(),
            };
            cell.context_menu(|ui| via_menu(ui, v, index, &route, out));
            if cell.double_clicked() {
                if before != 0.0 {
                    out.push(Intent::Unroute(route));
                }
                continue;
            }
            if cell.drag_started() {
                out.push(Intent::Begin(Grip::Route(route.clone())));
            }
            let depth = enth_params::DEPTH.clamp(amounts[index] * 100.0);
            if cell.dragged() && depth.to_bits() != before.to_bits() {
                out.push(Intent::SetDepth {
                    route: route.clone(),
                    depth,
                });
            }
            if cell.drag_stopped() {
                out.push(Intent::End(Grip::Route(route)));
            }
        }
    }
}
