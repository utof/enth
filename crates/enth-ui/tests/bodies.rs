//! The purpose-made card bodies (lane UIB): the harmonic bars of `spectrum` and `pad`, the partial table of
//! `partials` and `modal`. Snapshots of each body (layout 1's theme and the dense one), the edits through the real
//! editor and session (a stroke over the bars is one undo step), the overlays (a locked bar cannot be painted, a
//! hidden one is not drawn), and the texts fit their places.
//!
//! The snapshots and the edits run on patches this file builds ([`fixture`]), so a starter's edit changes nothing
//! here; the starters are read from disk at test time (`content/starters/`) only to check that every body in them
//! draws every parameter and that their values fit the cells.
#![allow(
    clippy::disallowed_methods,
    reason = "a test: it reads the starters and the lesson packs from content/"
)]

mod common;

use std::path::Path;

use egui::{Pos2, Rect, Ui, UiBuilder, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, SnapshotResults};
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, ParamAddr, Patch};
use enth_session::Session;
use enth_ui::Theme;
use enth_ui::editor::Editor;
use enth_ui::editor::cards::view::CardView;
use enth_ui::editor::cards::{Card, Grip, Intent, Intents, bodies, ids};
use enth_ui::editor::overlay::Emphasis;

/// Every starter patch, read from disk, with its name.
fn starters() -> Vec<(String, Patch)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/starters");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let Some(name) = name.strip_suffix(".patch.json") else {
            continue;
        };
        let text = std::fs::read_to_string(&path).unwrap();
        let patch = enth_patch::file::load(&text)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
            .patch;
        out.push((name.to_owned(), patch));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!out.is_empty(), "the starters are in {}", dir.display());
    out
}

/// Sets `key` of `m` to `value`.
fn set(m: &mut ModuleInstance, key: &str, value: f32) {
    let i = m
        .kind
        .spec()
        .params
        .iter()
        .position(|s| s.key == key)
        .unwrap_or_else(|| panic!("{:?} has no {key}", m.kind));
    m.values[i] = value;
}

/// A patch of this file's own with one module of a body kind, its values set to show what the body draws (a
/// starter's edit changes nothing here). `pad1` and `spectrum1` are generators: A falls 3 dB a harmonic to the
/// twelfth, B holds the odd harmonics to the 19th, and the macros are set. `partials1` (a generator) has five
/// partials sounding, and `modal1` (a voice effect after the init patch's `osc1`) six modes; their other rows are off.
fn fixture(module: &str) -> Patch {
    const OFF: f32 = -60.0;
    let mut patch = Patch::init();
    let (kind, generator) = match module {
        "pad1" => (ModuleKind::Pad, true),
        "spectrum1" => (ModuleKind::Spectrum, true),
        "partials1" => (ModuleKind::Partials, true),
        "modal1" => (ModuleKind::Modal, false),
        _ => panic!("no fixture for {module}"),
    };
    let mut m = ModuleInstance::new(id(module), kind);
    match kind {
        ModuleKind::Pad | ModuleKind::Spectrum => {
            for k in 1..=24 {
                let a = if k <= 12 { -3.0 * (k - 1) as f32 } else { OFF };
                let b = if k % 2 == 1 && k <= 19 {
                    -2.0 * (k - 1) as f32
                } else {
                    OFF
                };
                set(&mut m, &format!("a{k}"), a);
                set(&mut m, &format!("b{k}"), b);
            }
            for (key, value) in [
                ("morph", 35.0),
                ("tilt", -1.5),
                ("odd_even", 20.0),
                ("formant", 4.0),
                ("formant_gain", 6.0),
            ] {
                set(&mut m, key, value);
            }
            if kind == ModuleKind::Pad {
                set(&mut m, "width", 40.0);
                set(&mut m, "spread", 70.0);
            }
        }
        _ => {
            let rows: &[(f32, f32, f32)] = if kind == ModuleKind::Partials {
                &[
                    (1.0, 0.0, 6000.0),
                    (2.76, -4.0, 3500.0),
                    (5.4, -8.5, 2000.0),
                    (8.93, -12.0, 1200.0),
                    (13.34, -18.0, 700.0),
                ]
            } else {
                &[
                    (1.0, 0.0, 3000.0),
                    (2.0, -3.0, 2200.0),
                    (3.0, -6.0, 1500.0),
                    (4.0, -10.0, 900.0),
                    (5.0, -14.0, 600.0),
                    (6.0, -20.0, 400.0),
                ]
            };
            for k in 1..=16 {
                let (r, l, d) = rows
                    .get(k - 1)
                    .copied()
                    .unwrap_or((k as f32, OFF, 60_000.0));
                set(&mut m, &format!("r{k}"), r);
                set(&mut m, &format!("l{k}"), l);
                if kind == ModuleKind::Partials || k <= rows.len() {
                    set(&mut m, &format!("d{k}"), d);
                }
            }
            if kind == ModuleKind::Modal {
                set(&mut m, "structure", 30.0);
                set(&mut m, "position", 25.0);
            } else {
                set(&mut m, "stretch", 12.0);
            }
        }
    }
    if generator {
        patch.generators = vec![m];
    } else {
        patch.voice_fx = vec![m];
    }
    patch
}

fn id(s: &str) -> ModuleId {
    ModuleId::new(s).unwrap()
}

fn addr(s: &str) -> ParamAddr {
    s.parse().unwrap()
}

fn module_view(patch: &Patch, module: &str) -> CardView {
    let (_, m) = patch.find(&id(module)).unwrap();
    CardView::module(patch, m)
}

/// The width layout 1 gives a generator strip at the default window (1200 × 800): the sources region's.
const STRIP_WIDTH: f32 = 728.0;

/// How a card is drawn: a strip (generators) or a lane card (voice effects).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Strip,
    Lane,
}

/// The theme a layout draws its cards with: layout 1's, or the dense layout's.
fn theme(dense: bool) -> Theme {
    if dense {
        Theme::dark().dense()
    } else {
        Theme::dark()
    }
}

fn card_snapshot(results: &mut SnapshotResults, name: &str, view: CardView, shape: Shape) {
    let t = theme(view.dense);
    let theme_ = t.clone();
    let width = match shape {
        Shape::Strip => STRIP_WIDTH,
        Shape::Lane => t.size.card.lane_width,
    };
    let mut h = common::harness(
        &t,
        vec2(width + 2.0 * t.space.gap, 900.0),
        move |ui: &mut Ui, view: &mut CardView| {
            egui::Frame::new()
                .fill(theme_.color.surface.background)
                .inner_margin(theme_.space.gap)
                .show(ui, |ui| {
                    let mut out = Intents::default();
                    let card = Card::new(&theme_, view);
                    match shape {
                        Shape::Strip => card.strip().show(ui, &mut out),
                        Shape::Lane => card.stacked().show(ui, &mut out),
                    };
                });
        },
        view,
    );
    h.run();
    h.fit_contents();
    h.snapshot(name);
    results.extend_harness(&mut h);
}

/// Each body on its [`fixture`], as layout 1 and the dense layout draw it: its strip or lane card, and once with
/// "More" open.
#[test]
fn body_snapshots() {
    let mut results = SnapshotResults::new();
    let cases: [(&str, &str, Shape); 4] = [
        ("body_pad", "pad1", Shape::Strip),
        ("body_spectrum", "spectrum1", Shape::Strip),
        ("body_partials", "partials1", Shape::Strip),
        ("body_modal", "modal1", Shape::Lane),
    ];
    for (name, module, shape) in cases {
        let patch = fixture(module);
        let view = module_view(&patch, module);
        card_snapshot(&mut results, name, view.clone(), shape);
        let mut dense = view.clone();
        dense.dense = true;
        card_snapshot(&mut results, &format!("{name}_dense"), dense, shape);
        card_snapshot(
            &mut results,
            &format!("{name}_more"),
            view.with_more(true),
            shape,
        );
    }
    // A generator in a band of lane cards (a layout that stacks them, e.g. lane PLG's band arrangement).
    let patch = fixture("pad1");
    card_snapshot(
        &mut results,
        "body_pad_lane",
        module_view(&patch, "pad1"),
        Shape::Lane,
    );
    results.unwrap();
}

/// The editor and a session on a patch, as the plugin draws them.
struct App {
    theme: Theme,
    editor: Editor,
    session: Session,
}

fn editor(patch: Patch) -> Harness<'static, App> {
    let theme = Theme::dark();
    let app = App {
        editor: Editor::new(&theme),
        theme: theme.clone(),
        session: Session::new(patch),
    };
    Harness::builder()
        .with_size(theme.size.window.default)
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(move |ctx| theme.apply(ctx))
        .build_ui_state(
            |ui, app: &mut App| {
                let down = ui.input(|i| i.pointer.any_down());
                let rect = ui.ctx().content_rect();
                let mut root = ui.new_child(UiBuilder::new().max_rect(rect));
                app.editor
                    .frame(&mut root, &app.theme, &mut app.session, down);
                app.session.drain_requests();
            },
            app,
        )
}

/// The rectangle of the control labelled `label`.
fn rect_of<S>(h: &Harness<'_, S>, label: &str) -> Rect {
    h.get_by_label(label).rect()
}

/// Presses at `from`, moves to `to` in `frames` equal steps (a frame each), releases there.
fn stroke<S>(h: &mut Harness<'_, S>, from: Pos2, to: Pos2, frames: usize) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for i in 1..=frames {
        h.hover_at(from + (to - from) * i as f32 / frames as f32);
        h.step();
    }
    h.drop_at(to);
    h.step();
    h.step();
}

/// Right-clicks the control at `at` and clicks the menu item `item`.
fn menu<S>(h: &mut Harness<'_, S>, at: Pos2, item: &str) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(2);
    h.get_by_label(item).click();
    h.run_steps(3);
}

fn value(patch: &Patch, a: &str) -> f32 {
    patch.value(&addr(a)).unwrap()
}

/// A point at `fraction` of a bar's height (0 the bottom) in the middle of its column.
fn on_bar(bar: Rect, fraction: f32) -> Pos2 {
    egui::pos2(bar.center().x, bar.bottom() - bar.height() * fraction)
}

#[test]
fn a_stroke_over_the_bars_paints_every_bar_it_crosses_and_one_undo_restores_them_all() {
    let patch = fixture("pad1");
    let mut h = editor(patch.clone());
    h.run_steps(3);
    let from = rect_of(&h, "A harmonic 3");
    let to = rect_of(&h, "A harmonic 9");
    // From the bottom band of harmonic 3 (off) up to the top of harmonic 9 (0 dB), in four frames: the bars between
    // are on the line between the two, whichever frames the pointer skipped them in.
    stroke(&mut h, on_bar(from, 0.0), on_bar(to, 1.0), 4);
    let after = h.state().session.patch().clone();
    let levels: Vec<f32> = (3..=9)
        .map(|k| value(&after, &format!("pad1.a{k}")))
        .collect();
    assert_eq!(levels[0], -60.0, "the bottom band is off: {levels:?}");
    assert!(levels[6] > -1.0, "the top is about 0 dB: {levels:?}");
    assert!(
        levels.windows(2).all(|w| w[1] > w[0]),
        "the bars between rise along the stroke: {levels:?}"
    );
    for k in (1..=2).chain(10..=24) {
        let a = format!("pad1.a{k}");
        assert_eq!(
            value(&after, &a),
            value(&patch, &a),
            "{a} is outside the stroke"
        );
    }
    for k in 1..=24 {
        let b = format!("pad1.b{k}");
        assert_eq!(
            value(&after, &b),
            value(&patch, &b),
            "a stroke stays on profile A"
        );
    }
    // Every painted level is on a tenth of a dB.
    for v in &levels {
        assert!(((v * 10.0).round() - v * 10.0).abs() < 1e-3, "{v}");
    }
    let app = h.state_mut();
    let step = app.session.history().next_undo().expect("one step");
    assert_eq!(
        step.forward.len(),
        7,
        "one step, a SetParam per bar painted: {step:?}"
    );
    assert!(app.session.undo().unwrap(), "the stroke is in the history");
    assert!(
        enth_patch::canon::identical(&patch, app.session.patch()),
        "one undo restores every bar the stroke painted"
    );
}

#[test]
fn a_click_on_a_bar_sets_it_and_a_right_click_types_a_value() {
    let patch = fixture("spectrum1");
    let mut h = editor(patch);
    h.run_steps(3);
    let bar = rect_of(&h, "B harmonic 5");
    let at = on_bar(bar, 0.5);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
    assert_eq!(value(h.state().session.patch(), "spectrum1.b5"), -30.0);
    // The control menu of a bar is a knob's: "Type value…" with units.
    menu(&mut h, at, "Type value…");
    h.get_by_label("B harmonic 5 value").type_text("-12 dB");
    h.step();
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(value(h.state().session.patch(), "spectrum1.b5"), -12.0);
}

/// One card drawn alone, from a patch it edits through the intents' ops (as `tests/cards.rs` does), with an overlay
/// applied to its view: what a lesson or a Recreate round would ask for.
struct Bench {
    patch: Patch,
    module: ModuleId,
    tweak: fn(&mut CardView),
    log: Vec<Intent>,
}

impl Bench {
    fn frame(&mut self, ui: &mut Ui, t: &Theme) {
        let (_, m) = self.patch.find(&self.module).unwrap();
        let mut view = CardView::module(&self.patch, m);
        (self.tweak)(&mut view);
        let mut out = Intents::default();
        ui.set_width(STRIP_WIDTH);
        Card::new(t, &view).strip().show(ui, &mut out);
        for intent in out {
            for op in intent.ops(&self.patch) {
                enth_patch::apply(&mut self.patch, op).expect("an intent's op applies");
            }
            self.log.push(intent);
        }
    }
}

fn bench(patch: Patch, module: &str, tweak: fn(&mut CardView)) -> Harness<'static, Bench> {
    let t = Theme::dark();
    let theme = t.clone();
    Harness::builder()
        .with_size(vec2(STRIP_WIDTH + 2.0 * t.space.gap, 600.0))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(move |ctx| theme.apply(ctx))
        .build_ui_state(
            move |ui, b: &mut Bench| b.frame(ui, &t),
            Bench {
                patch,
                module: id(module),
                tweak,
                log: Vec::new(),
            },
        )
}

fn param_mut<'v>(view: &'v mut CardView, key: &str) -> &'v mut enth_ui::editor::cards::ParamView {
    view.params.iter_mut().find(|p| p.spec.key == key).unwrap()
}

#[test]
fn a_locked_bar_is_not_painted_a_hidden_one_is_not_drawn_and_a_dimmed_one_stays_editable() {
    let patch = fixture("pad1");
    let mut h = bench(patch.clone(), "pad1", |view| {
        param_mut(view, "a5").locked = true;
        param_mut(view, "a6").emphasis = Emphasis::Hidden;
        param_mut(view, "a7").emphasis = Emphasis::Dimmed;
    });
    h.run_steps(2);
    assert!(
        h.query_by_label("A harmonic 6").is_none(),
        "a hidden level is not drawn"
    );
    let from = rect_of(&h, "A harmonic 3");
    let to = rect_of(&h, "A harmonic 8");
    stroke(&mut h, on_bar(from, 1.0), on_bar(to, 1.0), 3);
    let b = h.state();
    for k in [3, 4, 7, 8] {
        assert_eq!(
            value(&b.patch, &format!("pad1.a{k}")),
            0.0,
            "a{k} is painted"
        );
    }
    for k in [5, 6] {
        let a = format!("pad1.a{k}");
        assert_eq!(
            value(&b.patch, &a),
            value(&patch, &a),
            "{a} is locked or hidden"
        );
    }
    // One stroke, one gesture: a Begin and an End on the body, and only Sets between.
    let begins: Vec<&Intent> = b
        .log
        .iter()
        .filter(|i| matches!(i, Intent::Begin(_)))
        .collect();
    let ends: Vec<&Intent> = b
        .log
        .iter()
        .filter(|i| matches!(i, Intent::End(_)))
        .collect();
    assert_eq!(begins, [&Intent::Begin(Grip::Body(id("pad1")))]);
    assert_eq!(ends, [&Intent::End(Grip::Body(id("pad1")))]);
    let first = b
        .log
        .iter()
        .position(|i| matches!(i, Intent::Begin(_)))
        .unwrap();
    let last = b
        .log
        .iter()
        .position(|i| matches!(i, Intent::End(_)))
        .unwrap();
    assert!(
        b.log[first + 1..last]
            .iter()
            .all(|i| matches!(i, Intent::Set { .. }))
    );
}

/// Every parameter of a body's card with "More" open is drawn once, as its own control: on the fixtures, and on every
/// module with a body in every starter (read from disk, whatever its values).
#[test]
fn every_level_is_its_own_control_and_every_parameter_is_drawn_once() {
    let mut cards: Vec<(String, Patch, ModuleId)> = ["pad1", "spectrum1", "partials1", "modal1"]
        .into_iter()
        .map(|module| (format!("fixture {module}"), fixture(module), id(module)))
        .collect();
    for (name, patch) in starters() {
        for (_, m) in patch.modules() {
            if bodies::of(enth_ui::editor::cards::view::CardKind::Module(m.kind)).is_some() {
                cards.push((name.clone(), patch.clone(), m.id.clone()));
            }
        }
    }
    for (name, patch, module) in cards {
        let (_, m) = patch.find(&module).unwrap();
        let view = CardView::module(&patch, m).with_more(true);
        assert!(bodies::of(view.kind).is_some(), "{module} has a body");
        let mut h = bench(patch.clone(), module.as_str(), |view| view.more_open = true);
        h.run_steps(2);
        let mut missing = Vec::new();
        for p in &view.params {
            if h.ctx.read_response(ids::param(&p.addr)).is_none() {
                missing.push(p.addr.to_string());
            }
        }
        assert!(
            missing.is_empty(),
            "{name}: {module}: not drawn: {missing:?}"
        );
    }
    // "More" holds a harmonic body's phase settings and seed; its bars and knobs show without it.
    for module in ["pad1", "spectrum1"] {
        let closed = module_view(&fixture(module), module);
        let behind: Vec<&str> = closed.hidden().map(|p| p.spec.key).collect();
        assert!(
            behind.contains(&"seed") && behind.contains(&"phase_mode"),
            "{behind:?}"
        );
        assert!(
            !behind
                .iter()
                .any(|k| k.starts_with('a') || k.starts_with('b'))
        );
    }
}

/// The status line over a bar reads its path and its level ("off" at the bottom).
#[test]
fn a_hovered_bar_reads_its_level_on_the_status_line() {
    let patch = fixture("pad1");
    let t = Theme::dark();
    let theme = t.clone();
    let mut h = Harness::builder()
        .with_size(vec2(STRIP_WIDTH + 2.0 * t.space.gap, 600.0))
        .with_pixels_per_point(1.0)
        .with_context_setup(move |ctx| theme.apply(ctx))
        .build_ui_state(
            move |ui, state: &mut (CardView, Option<enth_ui::editor::cards::Hovered>)| {
                let mut out = Intents::default();
                ui.set_width(STRIP_WIDTH);
                Card::new(&t, &state.0).strip().show(ui, &mut out);
                state.1 = out.hovered;
            },
            (module_view(&patch, "pad1"), None),
        );
    h.run_steps(2);
    let bar = rect_of(&h, "A harmonic 24");
    h.hover_at(bar.center());
    h.run_steps(2);
    let hovered = h.state().1.clone().expect("a reading");
    assert_eq!(hovered.value, "off");
    assert!(hovered.path.ends_with("A harmonic 24"), "{}", hovered.path);
    let bar = rect_of(&h, "A harmonic 2");
    h.hover_at(bar.center());
    h.run_steps(2);
    assert_eq!(h.state().1.clone().unwrap().value, "\u{2212}3 dB");
}

/// Where the control of `a` is drawn (by its id: two cards of a patch may have controls of the same name).
fn control_at<S>(h: &Harness<'_, S>, a: &str) -> Rect {
    h.ctx
        .read_response(ids::param(&addr(a)))
        .unwrap_or_else(|| panic!("{a} is drawn"))
        .interact_rect
}

#[test]
fn a_drag_on_a_cell_edits_its_row_and_one_undo_restores_it() {
    let patch = fixture("partials1");
    let mut h = editor(patch.clone());
    h.run_steps(3);
    let at = control_at(&h, "partials1.r2").center();
    // Up raises it, as a knob: 40 points of the knob's 200 for the whole (log) range.
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    for i in 1..=8 {
        h.hover_at(at - vec2(0.0, 5.0 * i as f32));
        h.step();
    }
    h.drop_at(at - vec2(0.0, 40.0));
    h.run_steps(3);
    let app = h.state_mut();
    let moved = value(app.session.patch(), "partials1.r2");
    assert!(moved > value(&patch, "partials1.r2") * 1.5, "{moved}");
    let step = app.session.history().next_undo().expect("one step");
    assert_eq!(step.forward.len(), 1, "one merged SetParam: {step:?}");
    assert!(app.session.undo().unwrap());
    assert!(enth_patch::canon::identical(&patch, app.session.patch()));
}

#[test]
fn a_double_click_on_a_cell_types_a_value_with_its_unit() {
    let mut h = editor(fixture("partials1"));
    h.run_steps(3);
    let at = control_at(&h, "partials1.d3").center();
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.step();
    }
    h.run_steps(3);
    h.get_by_label("Decay 3 value").type_text("1.5 s");
    h.step();
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(value(h.state().session.patch(), "partials1.d3"), 1500.0);
    // And the menu's "Type value…", as on every control.
    let at = control_at(&h, "partials1.l2").center();
    menu(&mut h, at, "Type value…");
    h.get_by_label("Level 2 value").type_text("-9");
    h.step();
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(value(h.state().session.patch(), "partials1.l2"), -9.0);
}

#[test]
fn the_table_shows_the_rows_in_use_and_one_more_and_more_shows_all() {
    let patch = fixture("partials1");
    let view = module_view(&patch, "partials1");
    let shown: Vec<&str> = view.shown().map(|p| p.spec.key).collect();
    // Five partials sound: rows 1 to 6 before "More".
    for k in 1..=6 {
        assert!(
            shown.contains(&format!("l{k}").as_str()),
            "row {k}: {shown:?}"
        );
    }
    assert!(!shown.contains(&"r7"), "{shown:?}");
    let mut h = bench(patch.clone(), "partials1", |_| {});
    h.run_steps(2);
    assert!(h.query_by_label("Ratio 6").is_some());
    assert!(h.query_by_label("Ratio 7").is_none());
    let mut h = bench(patch, "partials1", |view| view.more_open = true);
    h.run_steps(2);
    for k in 1..=16 {
        for name in ["Ratio", "Level", "Decay"] {
            assert!(
                h.query_by_label(&format!("{name} {k}")).is_some(),
                "{name} {k}"
            );
        }
    }
    // The cells read as the list syntax writes them: off, hold.
    let level = h.get_by_label("Level 7");
    assert_eq!(level.accesskit_node().value().as_deref(), Some("off"));
    let decay = h.get_by_label("Decay 7");
    assert_eq!(decay.accesskit_node().value().as_deref(), Some("hold"));
}

#[test]
fn a_locked_cell_takes_no_drag_and_a_hidden_one_is_not_drawn() {
    let patch = fixture("partials1");
    let mut h = bench(patch.clone(), "partials1", |view| {
        param_mut(view, "r2").locked = true;
        param_mut(view, "r3").emphasis = Emphasis::Hidden;
    });
    h.run_steps(2);
    assert!(h.query_by_label("Ratio 3").is_none());
    let at = rect_of(&h, "Ratio 2").center();
    stroke(&mut h, at, at - vec2(0.0, 40.0), 4);
    assert_eq!(
        value(&h.state().patch, "partials1.r2"),
        value(&patch, "partials1.r2")
    );
    assert!(h.state().log.is_empty(), "no intent: {:?}", h.state().log);
    // The cell beside it moves.
    let at = rect_of(&h, "Level 2").center();
    stroke(&mut h, at, at - vec2(0.0, 20.0), 4);
    assert!(value(&h.state().patch, "partials1.l2") > value(&patch, "partials1.l2"));
}

/// The texts of a cell fit its column, in layout 1's theme and the dense one: every value at the ends and the default
/// of its range, and every value of the fixtures and of the starters (read from disk).
#[test]
fn every_cell_and_caption_fits_its_place_in_both_densities() {
    let mut patches: Vec<Patch> = ["pad1", "spectrum1", "partials1", "modal1"]
        .map(fixture)
        .into();
    patches.extend(starters().into_iter().map(|(_, p)| p));
    let ctx = egui::Context::default();
    let mut cut = Vec::new();
    for dense in [false, true] {
        let t = theme(dense);
        t.apply(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        let width = |text: &str, font: &egui::FontId| {
            let job = egui::text::LayoutJob::simple_singleline(
                text.to_owned(),
                font.clone(),
                egui::Color32::WHITE,
            );
            ctx.fonts_mut(|f| f.layout_job(job).size().x)
        };
        let b = &t.size.bodies;
        let column = if dense {
            b.dense_column_width
        } else {
            b.column_width
        };
        for patch in &patches {
            for card in enth_ui::editor::cards::view::all(patch) {
                if bodies::of(card.kind).is_none() {
                    continue;
                }
                for p in &card.params {
                    let key = p.spec.key;
                    let is_cell = key.len() > 1
                        && matches!(key.as_bytes()[0], b'r' | b'l' | b'd')
                        && key[1..].parse::<usize>().is_ok();
                    if !is_cell {
                        continue;
                    }
                    let mut values = vec![p.spec.min(), p.spec.default, p.spec.max(), p.value];
                    values.dedup();
                    for v in values {
                        let text = enth_ui::editor::cards::format::value_text(p.spec, v);
                        let w = width(&text, &t.text.value);
                        if w > column - 2.0 * t.space.tight {
                            cut.push(format!(
                                "{} {text:?} {w:.1} > {column} (dense {dense})",
                                p.addr
                            ));
                        }
                    }
                }
            }
        }
        // A bar graph's caption: its name and the widest reading ("24: −59.9 dB") in the narrowest graph.
        let reading = format!("24: {}59.9 dB", '\u{2212}');
        let caption =
            width("Result at 100 %", &t.text.label) + t.space.gap + width(&reading, &t.text.value);
        if caption > b.bars_min_width {
            cut.push(format!(
                "caption {caption:.1} > {} (dense {dense})",
                b.bars_min_width
            ));
        }
    }
    assert!(cut.is_empty(), "cut off:\n{}", cut.join("\n"));
}

/// A `pad`'s levels rebuild its table (30 to 90 ms): a stroke holds them until the release, and the bars show them
/// meanwhile; a `spectrum`'s plan builds in a few ms, so its stroke reaches the session as it goes.
#[test]
fn a_pads_stroke_waits_for_the_release_and_shows_on_its_bars_meanwhile() {
    for (module, held) in [("pad1", true), ("spectrum1", false)] {
        let patch = fixture(module);
        let mut h = editor(patch.clone());
        h.run_steps(3);
        let a4 = format!("{module}.a4");
        let at = on_bar(rect_of(&h, "A harmonic 4"), 0.5);
        h.hover_at(at);
        h.step();
        h.drag_at(at);
        h.run_steps(3);
        let during = value(h.state().session.patch(), &a4);
        if held {
            assert_eq!(
                during,
                value(&patch, &a4),
                "{module}: held until the release"
            );
        } else {
            assert_eq!(during, -30.0, "{module}: live");
        }
        let shown = h.get_by_label("A harmonic 4").accesskit_node().value();
        assert_eq!(
            shown.as_deref(),
            Some("\u{2212}30 dB"),
            "{module}: the bar shows it"
        );
        h.drop_at(at);
        h.run_steps(3);
        assert_eq!(value(h.state().session.patch(), &a4), -30.0, "{module}");
        let app = h.state_mut();
        assert!(app.session.undo().unwrap());
        assert!(
            enth_patch::canon::identical(&patch, app.session.patch()),
            "{module}"
        );
    }
}

/// The kinds with a body are hidden (lane UIB), so no generator and no lesson holds one, and the Add menus offer one
/// only in their "Experimental" section while the instance's "Experimental modules" switch is on (lane UIA): with the
/// switch off, and always in Recreate mode and in a lesson (`tests/recreate.rs`, `tests/learn_panel.rs`), the menus
/// list the regular kinds only. A starter or a preset that holds one is drawn with its body (above).
#[test]
fn a_body_kind_is_offered_only_in_the_experimental_section_and_never_generated_or_in_a_lesson() {
    use enth_challenge::random;
    use enth_challenge::spec::{LATEST_GENERATOR, LATEST_TEMPLATE};
    use enth_patch::Section;
    use enth_ui::editor::experimental;
    let kinds: Vec<ModuleKind> = bodies::BODIES
        .iter()
        .flat_map(|b| b.kinds.iter().copied())
        .collect();
    assert_eq!(kinds.len(), 6, "{kinds:?}");
    for kind in &kinds {
        assert!(kind.is_hidden(), "{kind:?} is listed");
    }
    // The regular list of every Add menu (all a menu offers with the switch off, in Recreate mode and in a lesson)
    // holds none; the experimental list holds each in its own section only.
    for section in Section::ALL {
        for kind in enth_ui::editor::add_module::kinds(section) {
            assert!(
                !kinds.contains(&kind),
                "{kind:?} is in the {section:?} Add menu's regular list"
            );
        }
        for kind in &kinds {
            assert_eq!(
                experimental::kinds(section).any(|k| k == *kind),
                kind.section() == section,
                "{kind:?} in the {section:?} Add menu's experimental list"
            );
        }
    }
    // Through the editor: the header's Add menu with the switch off offers none; with it on, none until its
    // "Experimental" submenu opens, then each.
    let names: Vec<&str> = kinds.iter().map(|k| k.spec().name).collect();
    let offered = |h: &Harness<'_, App>| -> Vec<String> {
        h.query_all_by(|n| n.role() == egui::accesskit::Role::Button)
            .filter_map(|n| n.accesskit_node().label())
            .filter(|l| names.contains(&l.as_str()))
            .collect()
    };
    for on in [false, true] {
        let mut h = editor(Patch::init());
        h.state_mut().session.set_ui(enth_session::UiState {
            experimental: on,
            ..enth_session::UiState::default()
        });
        h.run_steps(2);
        // The header's "+ Add" (the last button of that name, as in tests/experimental.rs).
        h.query_all_by_label("+ Add")
            .rfind(|n| n.accesskit_node().role() == egui::accesskit::Role::Button)
            .expect("the header's + Add")
            .click();
        h.run_steps(8);
        assert_eq!(offered(&h), Vec::<String>::new(), "switch {on}: the menu");
        assert_eq!(
            h.query_by_label(experimental::HEADING).is_some(),
            on,
            "switch {on}: the Experimental submenu"
        );
        if on {
            h.get_by_label(experimental::HEADING).click();
            h.run_steps(8);
            let mut shown = offered(&h);
            shown.sort();
            let mut all: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
            all.sort();
            assert_eq!(shown, all, "the Experimental submenu offers each body kind");
        }
    }
    // Recreate's generator, every version and template, at every level and a spread of seeds.
    let mut drawn = 0;
    for generator in 1..=LATEST_GENERATOR {
        for template in 0..=LATEST_TEMPLATE {
            for difficulty in [0, 25, 50, 75, 100] {
                for seed in 0..40 {
                    let spec = enth_challenge::RandomSpec {
                        generator,
                        seed,
                        difficulty,
                        amounts: [None; enth_challenge::Category::COUNT],
                        musical: 50,
                        template,
                    };
                    let target =
                        random::target(&spec).unwrap_or_else(|e| panic!("{spec:?}: {e:?}"));
                    for (_, m) in target.patch.modules() {
                        assert!(!kinds.contains(&m.kind), "{spec:?} drew {:?}", m.kind);
                    }
                    drawn += 1;
                }
            }
        }
    }
    assert!(drawn >= 200);
    // Every lesson pack's patches and lessons.
    let lessons = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/lessons");
    let mut files = Vec::new();
    let mut stack = vec![lessons];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                files.push(path);
            }
        }
    }
    let mut patches = 0;
    for path in &files {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        if path.to_string_lossy().ends_with(".patch.json") {
            let patch = enth_patch::file::load(&text)
                .unwrap_or_else(|e| panic!("{}: {e:?}", path.display()))
                .patch;
            for (_, m) in patch.modules() {
                assert!(
                    !kinds.contains(&m.kind),
                    "{} holds {:?}",
                    path.display(),
                    m.kind
                );
            }
            patches += 1;
        }
        // A lesson names a module by its kind's key or by an id of that kind (`pad1`).
        for kind in &kinds {
            let key = kind.spec().key;
            for named in [
                format!("\"kind\":\"{key}\""),
                format!("\"kind\": \"{key}\""),
                format!("kind = \"{key}\""),
                format!("{key}1"),
            ] {
                assert!(!text.contains(&named), "{} names {named}", path.display());
            }
        }
    }
    assert!(patches > 0, "the lesson packs hold patches");
}

/// An `attack` or a `grain` with no sound stored says so where its display would be, and the status line over it says
/// how to store one (lane UIB).
#[test]
fn an_asset_kind_without_a_sound_says_so_on_its_card() {
    use enth_ui::editor::cards::view::Note;
    let mut patch = Patch::init();
    patch
        .generators
        .push(ModuleInstance::new(id("attack1"), ModuleKind::Attack));
    patch
        .generators
        .push(ModuleInstance::new(id("grain1"), ModuleKind::Grain));
    for module in ["attack1", "grain1"] {
        assert_eq!(
            module_view(&patch, module).note,
            Some(Note::NoSound),
            "{module}"
        );
    }
    // Every other kind has no note.
    for (_, m) in patch.modules() {
        if !m.kind.takes_asset() {
            assert_eq!(CardView::module(&patch, m).note, None, "{:?}", m.kind);
        }
    }
    let t = Theme::dark();
    let theme_ = t.clone();
    let at = egui::pos2(
        t.space.gap + t.size.card.display_width / 2.0,
        t.space.gap + t.size.card.collapsed_height + t.size.card.lane_display_height / 2.0,
    );
    let mut h = Harness::builder()
        .with_size(vec2(STRIP_WIDTH + 2.0 * t.space.gap, 200.0))
        .with_pixels_per_point(1.0)
        .with_context_setup(move |ctx| theme_.apply(ctx))
        .renderer(common::cpu_renderer())
        .build_ui_state(
            move |ui, state: &mut (CardView, Option<enth_ui::editor::cards::Hovered>)| {
                egui::Frame::new()
                    .fill(t.color.surface.background)
                    .inner_margin(t.space.gap)
                    .show(ui, |ui| {
                        let mut out = Intents::default();
                        Card::new(&t, &state.0).strip().show(ui, &mut out);
                        state.1 = out.hovered;
                    });
            },
            (module_view(&patch, "attack1"), None),
        );
    h.run();
    h.fit_contents();
    h.snapshot("card_attack_no_sound");
    // The display slot is left of the knob cells, under the title row.
    h.hover_at(at);
    h.run_steps(2);
    let hovered = h.state().1.clone().expect("a reading over the note");
    assert_eq!(hovered.value, "No sound stored");
    assert!(
        hovered.modulation.contains("enth asset add"),
        "{}",
        hovered.modulation
    );
}
