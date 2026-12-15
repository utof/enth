//! The hidden module kinds behind the instance's "Experimental modules" switch (lane UIA), on a real `Session`:
//! kittest drives egui's input and finds controls by their accessibility labels; the behaviour is asserted on the
//! session (its patch, history, instance state and requests), never on pixels. Recreate mode and lessons, which
//! ignore the switch, are tested where their harnesses are (`tests/recreate.rs`, `tests/learn_panel.rs`).
//!
//! The snapshots (rendered on lavapipe, tests/common) show the header's Add menu with the switch off and on and the
//! "Experimental" submenu (a silent `attack` card is lane UIB's `card_attack_no_sound`, `tests/bodies.rs`). Update
//! them after a deliberate change, then look at every changed PNG:
//! `UPDATE_SNAPSHOTS=1 cargo test -p enth-ui --test experimental`.

mod common;

use egui::UiBuilder;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, SnapshotResults};
use enth_patch::{ModuleId, ModuleKind, Op, Patch, Section, canon};
use enth_session::presets::{parse_preset, starter_files};
use enth_session::{Session, ShellRequest, UiState};
use enth_ui::Theme;
use enth_ui::editor::Editor;
use enth_ui::editor::cards::CardView;
use enth_ui::editor::cards::view::Note;
use enth_ui::editor::experimental;

/// The editor, its session and every request the session made.
struct App {
    theme: Theme,
    editor: Editor,
    session: Session,
    requests: Vec<ShellRequest>,
}

/// The whole editor at the default window over `patch`, with the instance's switch `on` (set as a saved state would
/// set it, before the first frame), rendering on lavapipe when `render`. Tooltips show at once, so a test can read
/// them.
fn harness_with(patch: Patch, on: bool, render: bool) -> Harness<'static, App> {
    let theme = Theme::dark();
    let mut session = Session::new(patch);
    if on {
        session.set_ui(UiState {
            experimental: true,
            ..UiState::default()
        });
    }
    let app = App {
        editor: Editor::new(&theme),
        theme: theme.clone(),
        session,
        requests: Vec::new(),
    };
    let mut builder = Harness::builder()
        .with_size(theme.size.window.default)
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(move |ctx| {
            theme.apply(ctx);
            ctx.global_style_mut(|s| {
                s.interaction.tooltip_delay = 0.0;
                s.interaction.show_tooltips_only_when_still = false;
            });
        });
    if render {
        builder = builder.renderer(common::cpu_renderer());
    }
    let mut h = builder.build_ui_state(
        |ui, app: &mut App| {
            let down = ui.input(|i| i.pointer.any_down());
            app.session.pump();
            let rect = ui.ctx().content_rect();
            let mut root = ui.new_child(UiBuilder::new().max_rect(rect));
            app.editor
                .frame(&mut root, &app.theme, &mut app.session, down);
            app.requests.extend(app.session.drain_requests());
        },
        app,
    );
    h.run_steps(2);
    h
}

fn harness(patch: Patch, on: bool) -> Harness<'static, App> {
    harness_with(patch, on, false)
}

/// `Patch::init()` with one module in each of its empty sections too (a filter, a reverb), so a module added to any
/// section has one before it to move past, and every card stays in view.
fn one_of_each() -> Patch {
    let mut patch = Patch::init();
    for (section, id, kind) in [
        (Section::VoiceFx, "filter1", ModuleKind::Svf),
        (Section::Fx, "reverb1", ModuleKind::Reverb),
    ] {
        enth_patch::apply(
            &mut patch,
            Op::AddModule {
                at: enth_patch::Position { section, index: 0 },
                module: enth_patch::ModuleInstance::new(ModuleId::new(id).unwrap(), kind),
            },
        )
        .unwrap();
    }
    patch
}

/// Every hidden kind, in catalogue order.
fn hidden() -> Vec<ModuleKind> {
    ModuleKind::ALL
        .iter()
        .copied()
        .filter(|k| k.is_hidden())
        .collect()
}

/// The menu item (a button or a checkbox) labelled `label`: of several nodes with that label (a knob "Attack" on an
/// envelope's card), the last control, which is the open menu's.
fn item<'h>(h: &'h Harness<'_, App>, label: &'h str) -> Option<egui_kittest::Node<'h>> {
    h.query_all_by_label(label)
        .rfind(|n| matches!(n.accesskit_node().role(), Role::Button | Role::CheckBox))
}

/// Clicks the menu item or button labelled `label` and lets the editor apply it.
fn click(h: &mut Harness<'_, App>, label: &str) {
    item(h, label)
        .unwrap_or_else(|| panic!("no control labelled {label:?}"))
        .click();
    h.run_steps(3);
}

/// Opens the header's Add menu and its "Experimental" submenu.
fn open_experimental(h: &mut Harness<'_, App>) {
    click(h, "+ Add");
    click(h, experimental::HEADING);
}

/// The card title of the module `id` in the session's patch ("Glottis 1").
fn title(h: &Harness<'_, App>, id: &ModuleId) -> String {
    let patch = h.state().session.patch();
    let (_, module) = patch.find(id).unwrap();
    CardView::module(patch, module).title
}

/// Opens the card `title`'s "…" menu and clicks its item that moves the card one place earlier ("Move left" in a band,
/// "Move up" in a column).
fn move_earlier(h: &mut Harness<'_, App>, title: &str) {
    click(h, &format!("{title} menu"));
    let earlier = if item(h, "Move left").is_some() {
        "Move left"
    } else {
        "Move up"
    };
    if item(h, earlier).is_none() {
        let labels: Vec<String> = h
            .query_all_by(|_| true)
            .filter_map(|n| n.accesskit_node().label())
            .filter(|l| l.contains("Move") || l.contains("menu") || l.contains(title))
            .collect();
        panic!("no {earlier:?} after opening {title:?}'s menu: {labels:?}");
    }
    click(h, earlier);
}

/// Every text the last frame painted (tooltips, menus and popups included), one galley each.
fn painted(h: &Harness<'_, App>) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for clipped in &h.output().shapes {
        walk(&clipped.shape, &mut out);
    }
    out
}

/// Whether a painted text of the last frame contains `text`.
fn shows(h: &Harness<'_, App>, text: &str) -> bool {
    painted(h).iter().any(|t| t.contains(text))
}

/// Every node of the accessibility tree, in tree order: role, label, value, and whether it is disabled.
fn tree(h: &Harness<'_, App>) -> Vec<String> {
    h.query_all_by(|_| true)
        .map(|n| {
            let n = n.accesskit_node();
            format!(
                "{:?} {:?} {:?} {}",
                n.role(),
                n.label(),
                n.value(),
                n.is_disabled()
            )
        })
        .collect()
}

#[test]
fn the_switch_is_off_by_default_and_the_menu_then_offers_no_hidden_kind() {
    let mut h = harness(Patch::init(), false);
    assert!(!h.state().session.instance().ui.experimental);
    click(&mut h, "+ Add");
    for kind in ModuleKind::listed() {
        assert!(item(&h, kind.spec().name).is_some(), "{kind} is offered");
    }
    for kind in hidden() {
        assert!(
            item(&h, kind.spec().name).is_none(),
            "{kind} is offered with the switch off"
        );
    }
    assert!(item(&h, experimental::HEADING).is_none());
    let switch = item(&h, experimental::SWITCH).expect("the switch ends the header's menu");
    assert_eq!(switch.accesskit_node().role(), Role::CheckBox);
}

#[test]
fn the_switch_is_saved_with_the_instance_marks_the_project_dirty_and_is_no_undo_step() {
    let mut h = harness(Patch::init(), false);
    let before = h.state().session.save_instance();
    h.state_mut().requests.clear();
    click(&mut h, "+ Add");
    click(&mut h, experimental::SWITCH);
    let state = h.state();
    assert!(state.session.instance().ui.experimental);
    assert_eq!(state.requests, [ShellRequest::InstanceEdited]);
    assert!(!state.session.history().can_undo(), "not an undo step");
    assert!(
        state
            .session
            .save_instance()
            .contains(r#""experimental":true"#)
    );
    // The menu now ends with the "Experimental" submenu, the hidden kinds in it.
    click(&mut h, "+ Add");
    assert!(item(&h, experimental::HEADING).is_some());
    click(&mut h, experimental::HEADING);
    for kind in hidden() {
        assert!(item(&h, kind.spec().name).is_some(), "{kind} is offered");
    }
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    // Off again: the saved state is the bytes it was.
    click(&mut h, "+ Add");
    click(&mut h, experimental::SWITCH);
    assert!(!h.state().session.instance().ui.experimental);
    assert_eq!(h.state().session.save_instance(), before);
}

#[test]
fn every_hidden_kind_is_added_moved_removed_undone_and_redone_from_the_menu() {
    for kind in hidden() {
        let mut h = harness(one_of_each(), true);
        let start = h.state().session.patch().clone();
        let new = start.free_id(kind);
        open_experimental(&mut h);
        click(&mut h, kind.spec().name);
        let added = h.state().session.patch().clone();
        let (at, module) = added
            .find(&new)
            .unwrap_or_else(|| panic!("{kind}: {new} was added"));
        assert_eq!(module.kind, kind);
        assert_eq!(at.section, kind.section(), "{kind} keeps its role");
        assert_eq!(at.index, start.section(kind.section()).len(), "appended");
        assert_eq!(module.values, kind.defaults(), "{kind}: at its defaults");
        let step = h.state().session.history().next_undo().unwrap();
        assert!(
            matches!(step.forward.as_slice(), [Op::AddModule { .. }]),
            "{kind}: one op, one step: {step:?}"
        );
        click(&mut h, "Undo");
        assert!(
            canon::identical(h.state().session.patch(), &start),
            "{kind}: undone"
        );
        click(&mut h, "Redo");
        assert!(
            canon::identical(h.state().session.patch(), &added),
            "{kind}: redone"
        );

        // Reorder: one place earlier through its card's menu, one step; undo and redo.
        let card = title(&h, &new);
        move_earlier(&mut h, &card);
        let moved = h.state().session.patch().clone();
        let (now, _) = moved.find(&new).unwrap();
        assert_eq!(now.index + 1, at.index, "{kind}: moved one place earlier");
        let step = h.state().session.history().next_undo().unwrap();
        assert!(
            matches!(step.forward.as_slice(), [Op::Move { .. }]),
            "{kind}: one op, one step: {step:?}"
        );
        click(&mut h, "Undo");
        assert!(
            canon::identical(h.state().session.patch(), &added),
            "{kind}"
        );
        click(&mut h, "Redo");
        assert!(
            canon::identical(h.state().session.patch(), &moved),
            "{kind}"
        );

        // Remove through its card's menu, then undo the removal.
        click(&mut h, &format!("{card} menu"));
        click(&mut h, "Remove");
        assert!(
            h.state().session.patch().find(&new).is_none(),
            "{kind}: removed"
        );
        let step = h.state().session.history().next_undo().unwrap();
        assert!(
            matches!(step.forward.as_slice(), [Op::RemoveModule { .. }]),
            "{kind}: one op, one step: {step:?}"
        );
        click(&mut h, "Undo");
        assert!(
            canon::identical(h.state().session.patch(), &moved),
            "{kind}: the removal undone"
        );
    }
}

#[test]
fn a_region_menu_offers_the_hidden_kinds_of_its_own_sections_only() {
    let mut h = harness(Patch::init(), true);
    // The voice effects of `Patch::init()` are empty: their region shows the "+ Add" slot, whose menu holds that
    // section's kinds, and with the switch on its "Experimental" submenu holds the hidden voice effects.
    let slots: Vec<String> = h
        .query_all(
            egui_kittest::kittest::by()
                .predicate(|n| n.label().is_some_and(|l| l.starts_with("Add "))),
        )
        .filter_map(|n| n.accesskit_node().label())
        .collect();
    let slot = slots
        .iter()
        .find(|l| l.to_lowercase().contains("voice effect"))
        .unwrap_or_else(|| panic!("a voice effects slot: {slots:?}"))
        .clone();
    click(&mut h, &slot);
    click(&mut h, experimental::HEADING);
    for kind in hidden() {
        let offered = item(&h, kind.spec().name).is_some();
        assert_eq!(
            offered,
            kind.section() == Section::VoiceFx,
            "{kind} in the voice effects' menu"
        );
    }
    click(&mut h, ModuleKind::Modal.spec().name);
    assert_eq!(
        h.state().session.patch().voice_fx[0].kind,
        ModuleKind::Modal
    );
}

#[test]
fn a_full_section_disables_its_kinds_and_says_how_to_make_room() {
    // The effects section filled up to its limit (`MAX_FX`, through `Section::max_len`), with one module of each
    // listed effect kind in turn.
    let mut patch = Patch::init();
    let effects: Vec<ModuleKind> = ModuleKind::listed()
        .filter(|k| k.section() == Section::Fx)
        .collect();
    for index in 0..Section::Fx.max_len() {
        let kind = effects[index % effects.len()];
        enth_patch::apply(
            &mut patch,
            Op::AddModule {
                at: enth_patch::Position {
                    section: Section::Fx,
                    index,
                },
                module: enth_patch::ModuleInstance::new(
                    ModuleId::new(&format!("fx{}", index + 1)).unwrap(),
                    kind,
                ),
            },
        )
        .unwrap();
    }
    assert_eq!(patch.fx.len(), Section::Fx.max_len());
    let mut h = harness(patch.clone(), true);
    click(&mut h, "+ Add");
    for kind in ModuleKind::listed().filter(|k| k.section() == Section::Fx) {
        let node = item(&h, kind.spec().name).unwrap();
        assert!(node.accesskit_node().is_disabled(), "{kind} offered");
    }
    click(&mut h, experimental::HEADING);
    for kind in hidden() {
        let node = item(&h, kind.spec().name).unwrap();
        assert_eq!(
            node.accesskit_node().is_disabled(),
            kind.section() == Section::Fx,
            "{kind}"
        );
    }
    item(&h, ModuleKind::Width.spec().name).unwrap().hover();
    h.run_steps(8);
    let full = format!(
        "A patch holds at most {} effects: remove one to add another effect",
        Section::Fx.max_len()
    );
    assert!(
        shows(&h, &full),
        "the disabled item says why and what to do: {:?}",
        painted(&h)
    );
    assert!(canon::identical(h.state().session.patch(), &patch));
}

#[test]
fn a_patch_with_hidden_kinds_shows_every_module_whatever_the_switch_says() {
    for file in starter_files() {
        let patch = parse_preset(&file.key, &file.text).unwrap();
        let modules =
            patch.generators.len() + patch.voice_fx.len() + patch.fx.len() + patch.modulators.len();
        let mut trees = Vec::new();
        for on in [false, true] {
            let mut h = harness(patch.clone(), on);
            h.run_steps(3);
            let cards = h
                .query_all(
                    egui_kittest::kittest::by()
                        .predicate(|n| n.label().is_some_and(|l| l.starts_with("Move "))),
                )
                .filter_map(|n| n.accesskit_node().label())
                .filter(|l| !matches!(l.as_str(), "Move Voice" | "Move Master"))
                .count();
            assert_eq!(
                cards, modules,
                "{}: a card per module, switch {on}",
                file.key
            );
            trees.push(tree(&h));
        }
        assert_eq!(
            trees[0], trees[1],
            "{}: the switch changes no card",
            file.key
        );
    }
}

#[test]
fn an_asset_kind_added_from_the_menu_says_it_has_no_sound_and_how_to_add_one() {
    for kind in [ModuleKind::Attack, ModuleKind::Grain] {
        let mut h = harness(Patch::init(), true);
        let new = h.state().session.patch().free_id(kind);
        open_experimental(&mut h);
        // Its menu item says it starts with no sound stored.
        item(&h, kind.spec().name).unwrap().hover();
        h.run_steps(8);
        assert!(
            shows(&h, &experimental::item_hint(kind)),
            "{kind}: the item's tooltip: {:?}",
            painted(&h)
        );
        click(&mut h, kind.spec().name);
        h.run_steps(3);
        let patch = h.state().session.patch().clone();
        let (_, module) = patch.find(&new).unwrap();
        assert!(
            patch.assets.of(&new).is_none(),
            "{kind}: no sound in the patch"
        );
        // Its card is lane UIB's: "No sound stored" where its display would be, and the command over it.
        let view = CardView::module(&patch, module);
        assert_eq!(view.note, Some(Note::NoSound), "{kind}");
        assert!(
            shows(&h, Note::NoSound.text()),
            "{kind}: the card's note: {:?}",
            painted(&h)
        );
        let command = format!("enth asset add PATCH SOUND --to {new}");
        assert!(
            Note::NoSound.help(&new).contains(&command),
            "{}",
            Note::NoSound.help(&new)
        );
    }
}

#[test]
fn experimental_snapshots() {
    let mut results = SnapshotResults::new();
    // The header's Add menu, switch off: the regular kinds, then the switch.
    let mut h = harness_with(Patch::init(), false, true);
    click(&mut h, "+ Add");
    h.run_steps(8);
    h.snapshot("experimental_menu_off");
    results.extend_harness(&mut h);
    // Switch on: the "Experimental" submenu open beside it.
    let mut h = harness_with(Patch::init(), true, true);
    open_experimental(&mut h);
    item(&h, ModuleKind::Glottis.spec().name).unwrap().hover();
    h.run_steps(8);
    h.snapshot("experimental_menu_on");
    results.extend_harness(&mut h);
    results.unwrap();
}
