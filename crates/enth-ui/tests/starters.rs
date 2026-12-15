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

use egui::{Pos2, UiBuilder, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use enth_patch::Patch;
use enth_session::Session;
use enth_ui::Theme;
use enth_ui::editor::Editor;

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
