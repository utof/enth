//! The header's MIDI menu (lane PLG): the instance's pitch-bend range and MPE mode, over a real `Session`, at the
//! plugin's 1200 × 800.
//!
//! - Off by default (the editor's snapshots and the REAPER click points keep their header); on, it sits at the
//!   right-hand row's left end and overlaps no other header control, with the Recreate and Learn entries the plugin
//!   shows when their features are on.
//! - The bend range and the MPE mode (off, lower or upper zone, and the zone's member channels) reach the session's
//!   instance state, saved in the `enth` field as lanes PB and MPE defined it, and each change asks the shell to mark
//!   the project dirty (`ShellRequest::InstanceEdited`). None is an undo step, like every instance setting.

mod common;

use egui::accesskit::Role;
use egui::{Rect, UiBuilder};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use enth_patch::Patch;
use enth_session::{MpeZones, Session, ShellRequest};
use enth_ui::Theme;
use enth_ui::editor::{Editor, Region};

struct App {
    theme: Theme,
    editor: Editor,
    session: Session,
    requests: Vec<ShellRequest>,
    header: Option<Rect>,
}

fn harness(patch: Patch, midi: bool) -> Harness<'static, App> {
    let theme = Theme::dark();
    let mut editor = Editor::new(&theme);
    editor.set_midi_settings(midi);
    #[cfg(feature = "learn")]
    {
        use enth_learn::Progress;
        use enth_learn::store::{MemStore, Origin, PackSource, load_library};
        let mut store = MemStore::new();
        store.insert(
            Origin::Bundled,
            "example.enthpack",
            PackSource::Archive(
                include_bytes!("../../enth-plugin/packs/example.enthpack").to_vec(),
            ),
        );
        editor.set_library(&load_library(&mut store), Progress::new());
    }
    let app = App {
        editor,
        theme: theme.clone(),
        session: Session::new(patch),
        requests: Vec::new(),
        header: None,
    };
    let mut h = Harness::builder()
        .with_size(theme.size.window.default)
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(move |ctx| theme.apply(ctx))
        .build_ui_state(
            |ui, app: &mut App| {
                let down = ui.input(|i| i.pointer.any_down());
                let rect = ui.ctx().content_rect();
                let mut root = ui.new_child(UiBuilder::new().max_rect(rect));
                // The plugin hands the editor its round view every frame, so its header shows Recreate.
                #[cfg(feature = "recreate")]
                app.editor
                    .set_round(enth_session::game::GameEdit::round(&app.session));
                app.editor
                    .frame(&mut root, &app.theme, &mut app.session, down);
                app.header = app.editor.report().rect(Region::Header);
                app.requests.extend(app.session.drain_requests());
            },
            app,
        );
    h.run_steps(2);
    h
}

fn midi_button(h: &Harness<'_, App>) -> Rect {
    h.get_by_role_and_label(Role::Button, "MIDI").rect()
}

/// Opens the menu (if it is closed).
fn open(h: &mut Harness<'_, App>) {
    if h.query_by_label("Bend range").is_none() {
        h.get_by_role_and_label(Role::Button, "MIDI").click();
        h.run_steps(3);
    }
    assert!(h.query_by_label("Bend range").is_some(), "the menu opened");
}

fn spin(h: &mut Harness<'_, App>, label: &str, value: f64) {
    h.get_by_role_and_label(Role::SpinButton, label)
        .set_value_accesskit(value);
    h.run_steps(3);
}

fn take(h: &mut Harness<'_, App>) -> Vec<ShellRequest> {
    std::mem::take(&mut h.state_mut().requests)
}

#[test]
fn the_menu_is_off_until_the_shell_turns_it_on() {
    let h = harness(common::patches::p1_default(), false);
    assert!(h.query_by_label("MIDI").is_none());
}

#[test]
fn the_midi_button_overlaps_no_other_header_control() {
    let h = harness(common::patches::p1_default(), true);
    let header = h.state().header.expect("a header");
    let midi = midi_button(&h);
    assert!(header.contains_rect(midi), "{midi:?} inside {header:?}");
    #[cfg(feature = "recreate")]
    assert!(
        h.query_by_label("Recreate").is_some(),
        "the plugin's Recreate entry shows"
    );
    #[cfg(feature = "learn")]
    assert!(
        h.query_by_label("Learn").is_some(),
        "the plugin's Learn entry shows"
    );
    let mut others = 0;
    for node in
        h.query_all_by(|n| matches!(n.role(), Role::Button | Role::SpinButton | Role::Slider))
    {
        let r = node.rect();
        let label = node.accesskit_node().label();
        if label.as_deref() == Some("MIDI") || !header.contains_rect(r) {
            continue;
        }
        others += 1;
        assert!(
            !r.intersects(midi.expand(1.0)),
            "MIDI {midi:?} touches {label:?} at {r:?}"
        );
    }
    assert!(
        others >= 3,
        "Undo, Redo and the presets group at least ({others})"
    );
}

#[test]
fn the_bend_range_and_mpe_reach_the_instance_state_and_mark_the_project_dirty() {
    let mut h = harness(common::patches::p1_default(), true);
    take(&mut h);
    open(&mut h);
    assert_eq!(h.state().session.instance().bend_range(), 2);

    spin(&mut h, "Bend range", 12.0);
    assert_eq!(h.state().session.instance().bend_range(), 12);
    assert_eq!(
        take(&mut h),
        vec![ShellRequest::BendRange(12), ShellRequest::InstanceEdited]
    );
    spin(&mut h, "Bend range", 200.0);
    assert_eq!(
        h.state().session.instance().bend_range(),
        96,
        "the field stops at 96"
    );
    take(&mut h);

    // MPE: the lower zone starts with every member channel; the count moves; the zone moves with its count; off.
    open(&mut h);
    h.get_by_label("Lower").click();
    h.run_steps(3);
    let lower = MpeZones {
        lower: 15,
        upper: 0,
    };
    assert_eq!(h.state().session.instance().mpe(), lower);
    assert_eq!(
        take(&mut h),
        vec![ShellRequest::Mpe(lower), ShellRequest::InstanceEdited]
    );
    open(&mut h);
    spin(&mut h, "Member channels", 8.0);
    assert_eq!(
        h.state().session.instance().mpe(),
        MpeZones { lower: 8, upper: 0 }
    );
    open(&mut h);
    h.get_by_label("Upper").click();
    h.run_steps(3);
    assert_eq!(
        h.state().session.instance().mpe(),
        MpeZones { lower: 0, upper: 8 }
    );
    open(&mut h);
    h.get_by_label("Off").click();
    h.run_steps(3);
    assert_eq!(h.state().session.instance().mpe(), MpeZones::OFF);
    assert!(take(&mut h).contains(&ShellRequest::InstanceEdited));

    // Saved as lanes PB and MPE defined it: the `enth` field's `midi` object.
    let text = h.state().session.instance().to_json();
    assert!(text.contains(r#""midi":{"bend_range":96"#), "{text}");
    // Not an undo step: the patch's history did not move.
    assert!(!h.state().session.history().can_undo());
    assert!(!h.state().session.history().is_dirty());
}

#[test]
fn a_both_zones_state_shows_both_and_picking_a_zone_replaces_them() {
    let mut h = harness(common::patches::p1_default(), true);
    h.state_mut()
        .session
        .set_mpe(MpeZones { lower: 7, upper: 7 });
    h.run_steps(2);
    take(&mut h);
    open(&mut h);
    assert!(h.query_by_label_contains("Both zones").is_some());
    h.get_by_label("Upper").click();
    h.run_steps(3);
    assert_eq!(
        h.state().session.instance().mpe(),
        MpeZones {
            lower: 0,
            upper: 15
        }
    );
}
