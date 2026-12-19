//! No module card is cut while a column takes the window's right side (lane UIL): the Create panel, the duel card, the
//! Ear panel and the lesson pane, each opened over a real `Session` the way the plugin's glue drives them, over the P1
//! default and the maximum patch, at the plugin's 1200 × 800 and at 1920 × 1080.
//!
//! The live check of 2026-12-05 saw layout 1's cards cut beside the Create panel: a strip squeezed to 408 px lost its
//! fifth cell, and the modulator band showed half of its third card ("Mo", "Uni", "G") and none of its fourth. The
//! rule since: **no card is cut sideways.** Beside the Create, duel or Ear column the editor draws the layout `beside`
//! (dense cards in lanes); beside the lesson pane the layout `learn` keeps its full-size cards, whose strips wrap
//! their cells and whose band wraps its cards. What the height cannot hold scrolls down its own region, and the
//! overflow report says by how much.
//!
//! Checked two ways: the frame's overflow report (nothing on the x axis of a card region, and the y figures pinned),
//! and every named control that shows in a card region, whose rectangle must lie inside the region's width.
#![cfg(all(
    feature = "create",
    feature = "learn",
    feature = "duel",
    feature = "ear"
))]

mod common;

use std::sync::Arc;

use egui::{Rect, UiBuilder, Vec2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, SnapshotResults};
use enth_learn::Progress;
use enth_learn::store::{MemStore, Origin, PackSource, load_library};
use enth_patch::Patch;
use enth_session::Session;
use enth_session::create::CreateEdit;
use enth_session::duel::DuelEdit;
use enth_session::ear::EarEdit;
use enth_session::learn::LearnEdit;
use enth_ui::Theme;
use enth_ui::editor::duel::ShellDuel;
use enth_ui::editor::ear::{EarGame, ShellEar};
use enth_ui::editor::layout::Density;
use enth_ui::editor::{Editor, Region};

/// The bundled example pack, as the plugin embeds it.
const EXAMPLE: &[u8] = include_bytes!("../../enth-plugin/packs/example.enthpack");

/// The card regions' names in the overflow report.
const CARD_REGIONS: [Region; 4] = [
    Region::Sources,
    Region::VoiceFx,
    Region::Modulators,
    Region::Effects,
];

struct App {
    theme: Theme,
    editor: Editor,
    session: Session,
}

/// What takes the window's right side.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Column {
    Create,
    Duel,
    Ear,
    Learn,
    /// The lesson pane and the Create panel together.
    LearnAndCreate,
}

impl Column {
    /// The labels to click, in order.
    fn openers(self) -> &'static [&'static str] {
        match self {
            Column::Create => &["Create"],
            Column::Duel => &["Open duel card"],
            Column::Ear => &["Ear"],
            Column::Learn => &["Learn"],
            Column::LearnAndCreate => &["Learn", "Create"],
        }
    }

    /// The width the column takes from the cards.
    fn width(self, t: &Theme) -> f32 {
        match self {
            Column::Create => t.size.create.pane,
            Column::Duel => t.size.duel.pane,
            Column::Ear => t.size.ear.pane,
            Column::Learn => t.size.learn.pane,
            Column::LearnAndCreate => t.size.learn.pane + t.space.gap + t.size.create.pane,
        }
    }
}

/// Two of the shell's ear games, so the Ear column shows its picker as the plugin's does.
fn ear_games() -> Vec<EarGame> {
    [(1, "Spot the change", 7), (5, "Interval stacks", 10)]
        .into_iter()
        .map(|(id, title, levels)| EarGame {
            id,
            generator: 1,
            title: title.to_owned(),
            levels,
            items: 3,
            ..EarGame::default()
        })
        .collect()
}

fn harness(patch: Patch, size: Vec2, render: bool) -> Harness<'static, App> {
    let theme = Theme::dark();
    let mut editor = Editor::new(&theme);
    let mut store = MemStore::new();
    store.insert(
        Origin::Bundled,
        "example.enthpack",
        PackSource::Archive(EXAMPLE.to_vec()),
    );
    let library = load_library(&mut store);
    assert!(library.problems.is_empty(), "{:?}", library.problems);
    editor.set_library(&library, Progress::new());
    let app = App {
        theme: theme.clone(),
        editor,
        session: Session::new(patch),
    };
    let mut builder = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(move |ctx| theme.apply(ctx));
    if render {
        builder = builder.renderer(common::cpu_renderer());
    }
    builder.build_ui_state(
        |ui, app: &mut App| {
            let down = ui.input(|i| i.pointer.any_down());
            let rect = ui.ctx().content_rect();
            let mut root = ui.new_child(UiBuilder::new().max_rect(rect));
            // The shell says every view is available, as the plugin with all four features does.
            app.editor.set_lesson(LearnEdit::lesson(&app.session));
            app.editor.set_create(CreateEdit::create(&app.session));
            app.editor
                .set_duel(DuelEdit::duel(&app.session), ShellDuel::default());
            app.editor.set_ear(
                EarEdit::ear(&app.session),
                ShellEar {
                    games: ear_games(),
                    said: None,
                    progress: Arc::new(Progress::new()),
                    today: 20_500,
                    matched: None,
                    confusable: Vec::new(),
                },
            );
            app.editor
                .frame(&mut root, &app.theme, &mut app.session, down);
            app.editor.apply_learn(&mut app.session);
            app.editor.apply_create(&mut app.session);
            app.editor.apply_duel(&mut app.session);
            app.editor.apply_ear(&mut app.session, 0, 1);
            drop(app.editor.take_ear_records());
            app.session.drain_requests().for_each(drop);
            app.session.drain_learn_requests().for_each(drop);
            app.session.drain_create_requests().for_each(drop);
            app.session.drain_duel_requests().for_each(drop);
            app.session.drain_ear_requests().for_each(drop);
        },
        app,
    )
}

/// A harness with `column` open over `patch`.
fn open(column: Column, patch: Patch, size: Vec2, render: bool) -> Harness<'static, App> {
    let mut h = harness(patch, size, render);
    h.run_steps(2);
    for label in column.openers() {
        h.get_by_label(label).click();
        h.run_steps(3);
    }
    h
}

/// The card regions' overflow, by region name, from the frame report.
fn card_overflow(h: &Harness<'_, App>) -> Vec<(&'static str, Vec2)> {
    let names: Vec<&str> = CARD_REGIONS.iter().map(|r| r.name()).collect();
    h.state()
        .editor
        .report()
        .overflow
        .iter()
        .filter(|(part, _)| names.contains(part))
        .copied()
        .collect()
}

fn overflow_of(h: &Harness<'_, App>, region: Region) -> Vec2 {
    card_overflow(h)
        .into_iter()
        .find(|(part, _)| *part == region.name())
        .map_or(Vec2::ZERO, |(_, o)| o)
}

/// The card regions the frame placed.
fn card_rects(h: &Harness<'_, App>) -> Vec<(Region, Rect)> {
    let report = h.state().editor.report();
    CARD_REGIONS
        .iter()
        .filter_map(|r| report.rect(*r).map(|rect| (*r, rect)))
        .collect()
}

/// Every named control that shows in a card region and reaches past the region's left or right edge: (region, label,
/// its rectangle). kittest gives a control's whole rectangle, also where its region scrolled it out of sight, so a
/// control that lies inside the width of another card region is that region's (scrolled down past its bottom edge, into
/// the region under it), not a cut one.
fn cut_sideways(h: &Harness<'_, App>) -> Vec<(Region, String, Rect)> {
    let mut cut = Vec::new();
    let regions = card_rects(h);
    for (region, rect) in card_rects(h) {
        for node in
            h.query_all_by(|n| n.raw_bounds().is_some() && n.label().is_some_and(|l| !l.is_empty()))
        {
            let r = node.rect();
            let shows = r.intersects(rect.shrink(1.0)) && r.width() > 0.0 && r.height() > 0.0;
            // The region's own background and whatever holds the whole region are not controls in it.
            let holds = r.left() <= rect.left() + 0.5 && r.right() >= rect.right() - 0.5;
            let elsewhere = regions.iter().any(|(other, o)| {
                *other != region && r.left() >= o.left() - 0.5 && r.right() <= o.right() + 0.5
            });
            let out = r.left() < rect.left() - 0.5 || r.right() > rect.right() + 0.5;
            if shows && !holds && !elsewhere && out {
                cut.push((region, node.accesskit_node().label().unwrap_or_default(), r));
            }
        }
    }
    cut
}

/// The checks every case passes: the column is open and the cards keep clear of it, no card region reports anything
/// on the x axis, and no named control is cut at a region's side.
fn assert_nothing_is_cut_sideways(h: &Harness<'_, App>, column: Column, size: Vec2, what: &str) {
    let t = &h.state().theme;
    let split = size.x - t.space.gap - column.width(t);
    let rects = card_rects(h);
    assert!(
        rects.len() >= 3,
        "{what}: the card regions are there: {rects:?}"
    );
    for (region, rect) in &rects {
        assert!(
            rect.right() <= split + 0.5,
            "{what}: {region:?} keeps clear of the column at {split}: {rect:?}"
        );
    }
    let sideways: Vec<_> = card_overflow(h)
        .into_iter()
        .filter(|(_, o)| o.x > 0.5)
        .collect();
    assert!(
        sideways.is_empty(),
        "{what}: cards cut sideways: {sideways:?}"
    );
    let cut = cut_sideways(h);
    assert!(
        cut.is_empty(),
        "{what}: controls cut at a region's side: {cut:?}"
    );
}

/// The sizes: the plugin's window, and a large one.
fn sizes() -> [Vec2; 2] {
    [Theme::dark().size.window.default, vec2(1920.0, 1080.0)]
}

/// Without a column the cards are as they were: layout 1, nothing scrolling, at both sizes. (The check that finds a cut
/// control is the one the other tests use, so it must pass here too.)
#[test]
fn without_a_column_layout_1_is_as_it_was() {
    for size in sizes() {
        let mut h = harness(common::patches::p1_default(), size, false);
        h.run_steps(2);
        let report = h.state().editor.report();
        assert_eq!(report.density, Density::Normal);
        assert_eq!(card_overflow(&h), Vec::new(), "{size:?}");
        assert_eq!(cut_sideways(&h), Vec::new(), "{size:?}");
    }
}

/// The Create panel, the duel card and the Ear panel over the P1 default: the layout `beside` draws dense cards in
/// lanes, no card is cut sideways at either size, and the only scrolling is down the two lanes at 1200 × 800, by the
/// pinned amounts (the P1 default's ten cards need more lane than 800 px leaves beside a column; from 900 px of
/// height nothing scrolls).
#[test]
fn beside_create_duel_and_ear_no_card_of_the_p1_default_is_cut() {
    for column in [Column::Create, Column::Duel, Column::Ear] {
        for size in sizes() {
            let what = format!("{column:?} at {size:?}");
            let h = open(column, common::patches::p1_default(), size, false);
            assert_eq!(h.state().editor.report().density, Density::Dense, "{what}");
            assert_nothing_is_cut_sideways(&h, column, size, &what);
            println!("{what}: {:?}", h.state().editor.report().overflow);
            if size.y > 800.0 {
                assert_eq!(card_overflow(&h), Vec::new(), "{what}: nothing scrolls");
            } else {
                assert_eq!(overflow_of(&h, Region::Sources), Vec2::ZERO, "{what}");
                // Every source tile (the drag sources) is in sight, over the route list, which scrolls by less than
                // a row for the P1 default's eight routes.
                let all = &h.state().editor.report().overflow;
                assert!(
                    all.iter().all(|(part, _)| *part != "overview.tiles"),
                    "{what}: {all:?}"
                );
                let routes = all
                    .iter()
                    .find(|(part, _)| *part == "overview.matrix")
                    .map_or(Vec2::ZERO, |(_, o)| *o);
                assert!(routes.x < 0.5 && routes.y < 16.0, "{what}: {all:?}");
                let effects = overflow_of(&h, Region::Effects).y;
                let modulators = overflow_of(&h, Region::Modulators).y;
                assert!(
                    effects < 36.0,
                    "{what}: the effects lane scrolls by {effects}"
                );
                assert!(
                    modulators < 96.0,
                    "{what}: the modulators lane scrolls by {modulators}"
                );
            }
        }
        // 1200 × 900 is where the P1 default fits beside a column.
        let size = vec2(1200.0, 900.0);
        let h = open(column, common::patches::p1_default(), size, false);
        assert_eq!(card_overflow(&h), Vec::new(), "{column:?} at {size:?}");
    }
}

/// The lesson pane over the P1 default, alone and with the Create panel: the layout `learn` keeps layout 1's cards,
/// and what does not fit its narrower column wraps (the strips their cells, the band its cards) and scrolls down.
#[test]
fn beside_the_lesson_pane_no_card_of_the_p1_default_is_cut() {
    for column in [Column::Learn, Column::LearnAndCreate] {
        for size in sizes() {
            let what = format!("{column:?} at {size:?}");
            let h = open(column, common::patches::p1_default(), size, false);
            assert!(
                h.state().editor.report().rect(Region::Lesson).is_some(),
                "{what}: the lesson pane shows"
            );
            // Alone the lesson pane keeps `learn`'s full-size cards; with a column as well they are dense.
            let density = if column == Column::Learn {
                Density::Normal
            } else {
                Density::Dense
            };
            assert_eq!(h.state().editor.report().density, density, "{what}");
            assert_nothing_is_cut_sideways(&h, column, size, &what);
            println!("{what}: {:?}", h.state().editor.report().overflow);
        }
    }
    // At 1920 × 1080 the lesson pane leaves the P1 default room: nothing scrolls.
    let h = open(
        Column::Learn,
        common::patches::p1_default(),
        vec2(1920.0, 1080.0),
        false,
    );
    assert_eq!(card_overflow(&h), Vec::new());
}

/// The maximum patch (4 generators, 4 voice effects, 8 effects, 8 modulators) scrolls in every layout; beside every
/// column it scrolls down only.
#[test]
fn beside_every_column_the_maximum_patch_scrolls_down_only() {
    for column in [
        Column::Create,
        Column::Duel,
        Column::Ear,
        Column::Learn,
        Column::LearnAndCreate,
    ] {
        for size in sizes() {
            let what = format!("{column:?} at {size:?}, the maximum patch");
            let h = open(column, common::patches::maximum(), size, false);
            assert_nothing_is_cut_sideways(&h, column, size, &what);
            println!("{what}: {:?}", h.state().editor.report().overflow);
        }
    }
}

/// A layout of the shell's own (`ENTH_LAYOUT`) is kept beside a column: only layout 1 gives way to `beside`.
#[test]
fn a_layout_of_the_shells_own_is_kept_beside_a_column() {
    let size = Theme::dark().size.window.default;
    let mut h = harness(common::patches::p1_default(), size, false);
    let mut spec = enth_ui::editor::layout::LayoutSpec::lanes();
    "mine".clone_into(&mut spec.name);
    let theme = h.state().theme.clone();
    h.state_mut().editor.set_layout(spec, &theme).unwrap();
    h.run_steps(2);
    h.get_by_label("Create").click();
    h.run_steps(3);
    assert_eq!(h.state().editor.report().density, Density::Normal);
    // Its strips and its band still wrap instead of cutting their cards.
    assert_nothing_is_cut_sideways(&h, Column::Create, size, "a layout of the shell's own");
}

/// Snapshots (lavapipe): the P1 default beside the Create panel, beside the duel card and beside the lesson pane, at
/// 1200 × 800. The Ear panel's own picture is lane EUI's (`tests/ear.rs`).
#[test]
fn column_snapshots() {
    let size = Theme::dark().size.window.default;
    let mut results = SnapshotResults::new();
    for (column, name) in [
        (Column::Create, "editor_beside_create_p1"),
        (Column::Duel, "editor_beside_duel_p1"),
        (Column::Learn, "editor_learn_p1"),
    ] {
        let mut h = open(column, common::patches::p1_default(), size, true);
        h.run();
        h.snapshot(name);
        results.extend_harness(&mut h);
    }
    results.unwrap();
}
