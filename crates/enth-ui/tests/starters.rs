//! The starting patches (`content/starters`, lane PST) in the whole editor: each opens, draws a card for every
//! module (nearly all of their kinds are hidden from the Add menu), shows its named macros on the macro bar, and a
//! drag on a macro moves that macro and nothing else. Assertions are on the session, never on pixels.
//!
//! `ENTH_STARTERS_PNG=<dir>` also writes what the editor shows for each patch, rendered on lavapipe (tests/common):
//! `ENTH_STARTERS_PNG=/tmp/starters VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json xvfb-run -a cargo test -p
//! enth-ui --test starters`.
#![allow(
    clippy::disallowed_methods,
    reason = "a test: ENTH_STARTERS_PNG asks for the pictures, written to a folder outside the crate"
)]

mod common;

use egui::{Pos2, Rect, UiBuilder, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use enth_patch::{Patch, Section};
use enth_session::Session;
use enth_ui::Theme;
use enth_ui::editor::cards::{CardKey, ids};
use enth_ui::editor::layout::{Density, Part};
use enth_ui::editor::{Editor, Layout, LayoutSpec, Region};

macro_rules! starter {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../content/starters/",
                $name,
                ".patch.json"
            )),
        )
    };
}

const STARTERS: [(&str, &str); 7] = [
    starter!("sung-lead"),
    starter!("choir-pad"),
    starter!("morph-lead"),
    starter!("bent-bass"),
    starter!("bell-glass"),
    starter!("mallet"),
    starter!("plucked-string"),
];

struct App {
    theme: Theme,
    editor: Editor,
    session: Session,
}

fn harness(patch: Patch, render: bool) -> Harness<'static, App> {
    let theme = Theme::dark();
    let app = App {
        editor: Editor::new(&theme),
        theme: theme.clone(),
        session: Session::new(patch),
    };
    let mut b = Harness::builder()
        .with_size(theme.size.window.default)
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(move |ctx| theme.apply(ctx));
    if render {
        b = b.renderer(common::cpu_renderer());
    }
    b.build_ui_state(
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

fn drag(h: &mut Harness<'_, App>, from: Pos2, delta: Vec2, frames: usize) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for i in 1..=frames {
        h.hover_at(from + delta * i as f32 / frames as f32);
        h.step();
    }
    h.drop_at(from + delta);
    h.step();
    h.step();
}

/// The macro bar's knob named `name`: of the controls with that label (a card may have a control of the same name,
/// "Breath" on `glottis` and `vocal`, "Damping" on `modal`), the highest on screen, where the bar is, under the header.
fn macro_knob(h: &Harness<'_, App>, name: &str) -> Pos2 {
    h.get_all_by_label(name)
        .map(|n| n.rect())
        .min_by(|a, b| a.center().y.total_cmp(&b.center().y))
        .unwrap_or_else(|| panic!("no control labelled {name:?}"))
        .center()
}

#[test]
fn every_starter_opens_with_a_card_per_module_and_its_macros_work() {
    let png = std::env::var_os("ENTH_STARTERS_PNG").map(std::path::PathBuf::from);
    for (name, text) in STARTERS {
        let patch = enth_patch::file::load(text)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
            .patch;
        let modules =
            patch.generators.len() + patch.voice_fx.len() + patch.fx.len() + patch.modulators.len();
        let named: Vec<(usize, String)> = patch
            .macros
            .iter()
            .enumerate()
            .filter_map(|(i, m)| m.name.clone().map(|n| (i, n)))
            .collect();
        assert!(
            (4..=6).contains(&named.len()),
            "{name}: {} named macros",
            named.len()
        );

        let mut h = harness(patch.clone(), png.is_some());
        h.run_steps(3);
        let cards: Vec<String> = h
            .query_all(
                egui_kittest::kittest::by()
                    .predicate(|n| n.label().is_some_and(|l| l.starts_with("Move "))),
            )
            .filter_map(|n| n.accesskit_node().label())
            .collect();
        println!("{name}: {modules} modules, cards {cards:?}");
        // The built-in voice's card is drawn too ("Move Voice").
        let module_cards = cards
            .iter()
            .filter(|l| !matches!(l.as_str(), "Move Voice" | "Move Master"))
            .count();
        assert_eq!(
            module_cards, modules,
            "{name}: one card per module: {cards:?}"
        );
        if let Some(dir) = &png {
            std::fs::create_dir_all(dir).unwrap();
            h.render()
                .expect("render")
                .save(dir.join(format!("{name}.png")))
                .unwrap();
        }

        for (i, label) in &named {
            let before = h.state().session.patch().clone();
            let at = macro_knob(&h, label);
            // Up from below half, down from above it.
            let dy = if before.macros[*i].value < 0.5 {
                -40.0
            } else {
                40.0
            };
            drag(&mut h, at, vec2(0.0, dy), 10);
            let after = h.state().session.patch();
            assert_ne!(
                after.macros[*i].value,
                before.macros[*i].value,
                "{name}: dragging {label:?} moves macro {}",
                i + 1
            );
            for (j, m) in after.macros.iter().enumerate() {
                if j != *i {
                    assert_eq!(
                        m.value,
                        before.macros[j].value,
                        "{name}: dragging {label:?} leaves macro {}",
                        j + 1
                    );
                }
            }
            assert_eq!(
                after.generators, before.generators,
                "{name}: a macro drag edits no module"
            );
            assert_eq!(after.voice_fx, before.voice_fx);
            assert_eq!(after.fx, before.fx);
        }
    }
}

/// The part of the patch a card shows (the layout's placement table puts parts into regions).
fn part_of(patch: &Patch, key: &CardKey) -> Part {
    match key {
        CardKey::Voice => Part::Voice,
        CardKey::Master => Part::Master,
        CardKey::Module(id) => match patch.find(id).map(|(at, _)| at.section) {
            Some(Section::Generators) => Part::Generators,
            Some(Section::VoiceFx) => Part::VoiceFx,
            Some(Section::Fx) => Part::Fx,
            Some(Section::Modulators) | None => Part::Modulators,
        },
    }
}

/// The rectangle of the region that shows `part` in the layout the last frame drew (layout 1, or `dense` in its place:
/// `FrameReport::density`, the plugin's choice for a patch of S2a's kinds), and whether that region is the header.
fn region_of(h: &Harness<'_, App>, part: Part) -> (Rect, bool) {
    let report = h.state().editor.report();
    let name = match report.density {
        Density::Dense => "dense",
        Density::Normal => "lanes",
    };
    let layout = Layout::new(LayoutSpec::builtin(name).unwrap(), &h.state().theme).unwrap();
    let region = [
        Region::Header,
        Region::Sources,
        Region::VoiceFx,
        Region::Modulators,
        Region::Effects,
    ]
    .into_iter()
    .find(|r| layout.parts_in(*r).any(|p| p == part))
    .unwrap_or_else(|| panic!("{name}: no region shows {part:?}"));
    let rect = report
        .rect(region)
        .unwrap_or_else(|| panic!("{name}: {region:?} has no space"));
    (rect, region == Region::Header)
}

/// Scrolls `area` with the mouse wheel, as a user would, until the widget `id` lies wholly inside it. `false` if it
/// never does: the widget is not drawn, or the wheel stops moving it before it is in view.
fn bring_into_view(h: &mut Harness<'_, App>, area: Rect, id: egui::Id) -> bool {
    let rect = |h: &Harness<'_, App>| h.ctx.read_response(id).map(|r| r.rect);
    let mut stuck = 0;
    for _ in 0..400 {
        let Some(r) = rect(h) else {
            return false;
        };
        if area.expand(0.5).contains_rect(r) {
            return true;
        }
        // The wheel moves the content: a negative y shows what is below.
        let dy = if r.bottom() > area.bottom() + 0.5 {
            -(r.bottom() - area.bottom()).min(60.0)
        } else if r.top() < area.top() - 0.5 {
            (area.top() - r.top()).min(60.0)
        } else {
            0.0
        };
        let dx = if r.right() > area.right() + 0.5 {
            -(r.right() - area.right()).min(60.0)
        } else if r.left() < area.left() - 0.5 {
            (area.left() - r.left()).min(60.0)
        } else {
            0.0
        };
        // Over the region's left gutter: a knob under the pointer takes the wheel for itself (it turns instead).
        h.hover_at(egui::pos2(area.left() + 3.0, area.center().y));
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(dx, dy),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(4);
        if rect(h) == Some(r) {
            stuck += 1;
            if stuck > 3 {
                return false;
            }
        } else {
            stuck = 0;
        }
    }
    false
}

/// Where the widget `id` comes to rest: the wheel scrolls smoothly, so a widget just brought into view may still move
/// for a few frames. `None` if it is not drawn.
fn at_rest(h: &mut Harness<'_, App>, id: egui::Id) -> Option<Rect> {
    let mut last = h.ctx.read_response(id)?.rect;
    for _ in 0..30 {
        h.run_steps(3);
        let now = h.ctx.read_response(id)?.rect;
        if now.min.distance(last.min) < 0.25 {
            return Some(now);
        }
        last = now;
    }
    Some(last)
}

/// Lane PLG: every module card and every parameter of a starting patch can be brought into view in the 1200 × 800
/// window, with the wheel over its region, in the layout the plugin draws (`auto_dense`: `dense` for a patch of S2a's
/// kinds) or in layout 1: the card's title row, its "More" (clicked open, so the advanced tier is drawn too), and then
/// each parameter's control in turn. A region that cuts a card with no way to scroll to it fails here.
///
/// One test per starter and layout (module [`every_module_and_parameter_of_every_starter_can_be_scrolled_into_view`],
/// lane TSH): as one test over both layouts and all seven starters it took 116 s, the longest test of the workspace,
/// and set the floor of every gate that runs enth-ui's tests. The assertions are the same, per pair.
fn scroll_check(name: &str, auto_dense: bool) -> usize {
    let text = STARTERS
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("{name} is not in STARTERS"))
        .1;
    let mut failures = Vec::new();
    let mut checked = 0;
    let patch = enth_patch::file::load(text).unwrap().patch;
    let mut h = harness(patch.clone(), false);
    h.state_mut().editor.set_auto_dense(auto_dense);
    h.run_steps(3);
    let drawn = format!("{name} ({:?})", h.state().editor.report().density);
    let before = h.state().session.patch().clone();
    for card in enth_ui::editor::cards::view::all(&patch) {
        let (area, in_header) = region_of(&h, part_of(&patch, &card.key));
        let card_id = ids::card(&card.key);
        // A built-in the layout puts in the header (the master) is a row of inline knobs: no title, no More.
        if in_header {
            for p in &card.params {
                checked += 1;
                if !bring_into_view(&mut h, area, ids::param(&p.addr)) {
                    failures.push(format!("{drawn}: {} is not in the header", p.addr));
                }
            }
            continue;
        }
        if !bring_into_view(&mut h, area, card_id.with("header")) {
            failures.push(format!(
                "{drawn}: the card {:?} cannot be scrolled into view",
                card.title
            ));
            continue;
        }
        if card.has_more() {
            let more = card_id.with("action");
            if !bring_into_view(&mut h, area, more) {
                failures.push(format!(
                    "{drawn}: {:?}'s More cannot be reached",
                    card.title
                ));
                continue;
            }
            let rest = at_rest(&mut h, more).unwrap();
            assert!(
                area.expand(0.5).contains_rect(rest),
                "{drawn}: {:?}'s More comes to rest out of view at {rest:?}",
                card.title
            );
            let at = rest.center();
            h.hover_at(at);
            h.step();
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            h.run_steps(3);
            assert!(
                h.state().editor.more_open(&card.key),
                "{drawn}: a click opens {:?}'s More",
                card.title
            );
        }
        for p in &card.params {
            checked += 1;
            if !bring_into_view(&mut h, area, ids::param(&p.addr)) {
                let shown = h.ctx.read_response(ids::param(&p.addr)).map(|r| r.rect);
                failures.push(format!(
                    "{drawn}: {} cannot be scrolled into view of {area:?} (drawn at {shown:?})",
                    p.addr
                ));
            }
        }
    }
    assert!(
        enth_patch::canon::identical(&before, h.state().session.patch()),
        "{drawn}: the wheel turned a knob instead of scrolling"
    );
    assert!(
        failures.is_empty(),
        "{} unreachable:\n{}",
        failures.len(),
        failures.join("\n")
    );
    checked
}

/// The scroll tests, two per starter: `plugin_layout` (`auto_dense` on, as the plugin draws) and `layout_1`.
macro_rules! scroll_tests {
    ($($module:ident => $name:literal),* $(,)?) => {
        /// The starters with scroll tests, in [`STARTERS`]' order.
        pub(super) const SCROLLED: &[&str] = &[$($name),*];
        $(
            mod $module {
                #[test]
                fn plugin_layout() {
                    let checked = super::super::scroll_check($name, true);
                    println!("{checked} parameter controls checked");
                }

                #[test]
                fn layout_1() {
                    let checked = super::super::scroll_check($name, false);
                    println!("{checked} parameter controls checked");
                }
            }
        )*
    };
}

mod every_module_and_parameter_of_every_starter_can_be_scrolled_into_view {
    scroll_tests! {
        sung_lead => "sung-lead",
        choir_pad => "choir-pad",
        morph_lead => "morph-lead",
        bent_bass => "bent-bass",
        bell_glass => "bell-glass",
        mallet => "mallet",
        plucked_string => "plucked-string",
    }
}

/// A starter added to [`STARTERS`] gets its scroll tests too: the list above is the same list.
#[test]
fn the_scroll_tests_cover_every_starter() {
    let starters: Vec<&str> = STARTERS.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        every_module_and_parameter_of_every_starter_can_be_scrolled_into_view::SCROLLED,
        starters.as_slice()
    );
}
