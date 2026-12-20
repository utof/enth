//! The click and drop points of the REAPER scenario `starter-sound` (`xtask/reaper/starter_sound.lua`, lane HRN): a
//! starter from the browser's Starters tab, the "Experimental modules" switch, an `attack` from the Experimental
//! submenu, and a sound file dropped on its card. The scenario clicks offsets into the plugin's 1200 × 800 window with
//! real X events and drops the file with an XDND source; this test makes the same clicks and the same drop, at the same
//! points, on the real editor and session, and asserts each lands on the control it is meant for. A layout change fails
//! here first: update `POINTS` and the scenario together.
#![allow(
    clippy::disallowed_methods,
    reason = "a test: it writes the sound file it drops"
)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Modifiers, Pos2, UiBuilder};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use enth_patch::{ModuleKind, Patch};
use enth_session::Session;
#[cfg(feature = "recreate")]
use enth_session::game::GameEdit;
use enth_ui::Theme;
use enth_ui::editor::Editor;
use enth_ui::editor::experimental;
use enth_ui::editor::sounds::{SoundReader, Target, Ticket, area_label};

/// The scenario's points, offsets into the plugin's window, in the order it uses them. Keep in step with
/// `xtask/reaper/starter_sound.lua`.
const POINTS: [(&str, (f32, f32)); 8] = [
    ("browse", (347.0, 28.0)),
    ("starters_tab", (194.0, 80.0)),
    ("starter_row", (200.0, 192.0)),
    ("close_browser", (347.0, 28.0)),
    ("add", (707.0, 28.0)),
    ("switch", (761.0, 673.0)),
    ("experimental", (761.0, 673.0)),
    ("attack", (913.0, 312.0)),
];
/// Where the file is dropped: the new `attack` card's sound.
const DROP: (f32, f32) = (373.0, 387.0);
/// The starter the scenario loads.
const STARTER: &str = "Choir Pad";

fn point(name: &str) -> Pos2 {
    let (_, (x, y)) = POINTS
        .iter()
        .find(|(n, _)| *n == name)
        .expect("a scenario point");
    egui::pos2(*x, *y)
}

/// Runs each read at once, on the test's thread (the plugin's reader runs the same code on its own).
#[derive(Default)]
struct ReadNow {
    done: Vec<(Ticket, Result<enth_import::Read, enth_import::ImportError>)>,
}

impl SoundReader for ReadNow {
    fn start(&mut self, ticket: Ticket, job: enth_import::Job) {
        self.done.push((ticket, enth_import::run(&job, &|| false)));
    }

    fn finished(&mut self) -> Vec<(Ticket, Result<enth_import::Read, enth_import::ImportError>)> {
        std::mem::take(&mut self.done)
    }
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("the editor never reads the bytes".to_owned())
    }
}

struct App {
    theme: Theme,
    editor: Editor,
    session: Session,
}

/// The whole editor at the plugin's default window over the init patch (a new instance), as the plugin draws it.
fn editor() -> Harness<'static, App> {
    let theme = Theme::dark();
    let mut editor = Editor::new(&theme);
    editor.sounds_mut().set_reader(Box::new(ReadNow::default()));
    editor
        .presets_mut()
        .set_store(Box::new(enth_session::presets::MemStore::default()));
    let app = App {
        editor,
        theme: theme.clone(),
        session: Session::new(Patch::init()),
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
                app.session.pump();
                #[cfg(feature = "recreate")]
                app.editor.set_round(app.session.round());
                app.editor
                    .frame(&mut root, &app.theme, &mut app.session, down);
                #[cfg(feature = "recreate")]
                app.editor.apply_game(&mut app.session, &mut || 0);
                app.session.drain_requests();
            },
            app,
        );
    h.run_steps(2);
    h
}

/// A press and a release at `pos`, as `xinput.py click` sends them.
fn click_at(h: &mut Harness<'_, App>, pos: Pos2) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run_steps(3);
}

/// Every control labelled `label` and its rect, for a message.
fn rects(h: &Harness<'_, App>, label: &str) -> Vec<String> {
    h.query_all_by_label(label)
        .map(|n| format!("{:?} {:?}", n.accesskit_node().role(), n.rect()))
        .collect()
}

/// Asserts that `name`'s point is on a control labelled `label`.
fn on(h: &Harness<'_, App>, name: &str, label: &str) {
    let p = point(name);
    assert!(
        h.query_all_by_label(label).any(|n| n.rect().contains(p)),
        "{name} {p:?} is not on {label:?} (at {:?}): update POINTS and xtask/reaper/starter_sound.lua",
        rects(h, label)
    );
}

/// A short mono WAV (48 kHz, 16-bit): a decaying 440 Hz tone, 0.2 s.
fn write_wav(path: &Path) {
    let rate = 48_000_u32;
    let samples: Vec<i16> = (0..9600)
        .map(|i| {
            let t = f64::from(i) / f64::from(rate);
            let env = (1.0 - t / 0.2).max(0.0);
            (env * 0.5 * (std::f64::consts::TAU * 440.0 * t).sin() * 32767.0) as i16
        })
        .collect();
    let data_len = u32::try_from(samples.len() * 2).unwrap();
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, wav).unwrap();
}

/// A file drag, as egui-baseview hands an X11 drag to egui (fork patches 11 and 14, `tests/sounds.rs`): the pointer
/// and the hovered file come in one frame, then the drop at the same point.
fn drop_at(h: &mut Harness<'_, App>, at: Pos2, path: &Path) {
    h.event(egui::Event::PointerGone);
    h.step();
    let input = h.input_mut();
    input.events.push(egui::Event::PointerMoved(at));
    input.hovered_files.push(egui::HoveredFile {
        path: Some(path.to_path_buf()),
        ..Default::default()
    });
    h.step();
    let input = h.input_mut();
    input.hovered_files.clear();
    input
        .dropped_files
        .push(Arc::new(Dropped(path.to_path_buf())));
    h.run_steps(3);
}

#[test]
fn reaper_points_hit_their_controls() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("starter-sound-points");
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("hit.wav");
    write_wav(&wav);
    let mut h = editor();

    on(&h, "browse", "Browse");
    click_at(&mut h, point("browse"));
    on(&h, "starters_tab", "Starters");
    click_at(&mut h, point("starters_tab"));
    on(&h, "starter_row", STARTER);
    click_at(&mut h, point("starter_row"));
    assert_eq!(h.state().session.patch().meta.name, STARTER);
    on(&h, "close_browser", "Browse");
    click_at(&mut h, point("close_browser"));

    on(&h, "add", "+ Add");
    click_at(&mut h, point("add"));
    on(&h, "switch", experimental::SWITCH);
    click_at(&mut h, point("switch"));
    assert!(h.state().session.instance().ui.experimental);
    assert!(
        h.query_all_by_label(experimental::HEADING).next().is_none(),
        "the switch closes the menu"
    );

    click_at(&mut h, point("add"));
    on(&h, "experimental", experimental::HEADING);
    click_at(&mut h, point("experimental"));
    let attack = ModuleKind::Attack.spec().name;
    on(&h, "attack", attack);
    click_at(&mut h, point("attack"));
    let kinds: Vec<ModuleKind> = h
        .state()
        .session
        .patch()
        .generators
        .iter()
        .map(|g| g.kind)
        .collect();
    assert_eq!(kinds, [ModuleKind::Pad, ModuleKind::Attack]);

    let area = area_label("Attack 1", Target::Sound);
    let drop = egui::pos2(DROP.0, DROP.1);
    assert!(
        h.query_all_by_label(&area).any(|n| n.rect().contains(drop)),
        "DROP {drop:?} is not on {area:?} (at {:?}): update DROP and xtask/reaper/starter_sound.lua",
        rects(&h, &area)
    );
    drop_at(&mut h, drop, &wav);
    let patch = h.state().session.patch();
    let attack1 = enth_patch::ModuleId::new("attack1").unwrap();
    assert!(
        patch.assets.uses.contains_key(&attack1),
        "the dropped sound is attack1's: {:?}",
        patch.assets
    );
    assert!(
        h.state()
            .session
            .save_instance()
            .contains(r#""experimental":true"#)
    );
}
