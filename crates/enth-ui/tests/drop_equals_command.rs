//! A sound file dropped on an `attack` or a `grain` card stores what `enth asset add PATCH FILE --to MODULE` writes
//! (lane TST, F7 of the 2026-12-15 test review): through the real editor and session, with egui's dropped-file input as
//! a host hands it over, on the start patch the command's test uses, and compared with the files the command wrote
//! (`crates/enth-cli/tests/data/editor-drop/`; `enth-cli`'s `tests/asset_drop.rs` runs the command on every build and
//! checks it still writes them). Before, `tests/sounds.rs` compared a drop with its own call of `enth_import`'s shared
//! read and store, and only the asset id tied it to the command. The engine stamp is set aside on both sides.
//!
//! The click is synthesised here and written to Cargo's scratch folder (no recording is committed). The reader is
//! synchronous ([`ReadNow`]): the plugin's runs the same `enth_import::run` on its own thread.
#![allow(
    clippy::disallowed_methods,
    reason = "a test: it writes the sound file it drops and reads the command's files"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Pos2, UiBuilder};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use enth_patch::Patch;
use enth_session::Session;
#[cfg(feature = "recreate")]
use enth_session::game::GameEdit;
use enth_ui::Theme;
use enth_ui::editor::Editor;
use enth_ui::editor::sounds::{SoundReader, Target, Ticket, area_label};

/// The cards a sound is dropped on, by title, and the module each one is.
const CARDS: [(&str, &str); 2] = [("Attack 1", "attack1"), ("Grain 1", "grain1")];

/// Runs each job at once, on the test's thread.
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

/// A file dropped on the window, as an integration hands it to egui (only its path is read).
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

/// The click `enth-cli`'s `tests/asset_drop.rs` adds with the command: a decaying burst of a fixed pseudo-random
/// sequence (an LCG), 4,800 frames, written as a 16-bit mono WAV at 48 kHz.
fn write_click(path: &Path) {
    let mut x: u32 = 12345;
    let len = 4800;
    let samples: Vec<i16> = (0..len)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from((x >> 16) as u16 as i16) / 32768.0;
            let decay = (-f64::from(i) / (f64::from(len) / 6.0)).exp();
            (noise * decay * 24_000.0) as i16
        })
        .collect();
    let rate: u32 = 48_000;
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + samples.len() * 2);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// The command's files.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../enth-cli/tests/data/editor-drop")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The text with its engine stamp (the value of the first `"engine"` key) replaced by `(engine)`.
fn unstamped(text: &str) -> String {
    let key = "\"engine\": \"";
    let Some(at) = text.find(key) else {
        return text.to_owned();
    };
    let start = at + key.len();
    let end = start + text[start..].find('"').unwrap_or(0);
    format!("{}(engine){}", &text[..start], &text[end..])
}

/// The editor and a session on a patch, as the plugin draws them, with a reader.
struct App {
    theme: Theme,
    editor: Editor,
    session: Session,
}

fn editor(patch: Patch) -> Harness<'static, App> {
    let theme = Theme::dark();
    let mut editor = Editor::new(&theme);
    editor.sounds_mut().set_reader(Box::new(ReadNow::default()));
    let app = App {
        editor,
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
                #[cfg(feature = "recreate")]
                app.editor.set_round(app.session.round());
                app.editor
                    .frame(&mut root, &app.theme, &mut app.session, down);
                #[cfg(feature = "recreate")]
                app.editor.apply_game(&mut app.session, &mut || 0);
                app.session.drain_requests();
            },
            app,
        )
}

/// Hovers `at` with `path` dragged over the window, then drops it there, as egui-baseview hands a drop over.
fn drop_at(h: &mut Harness<'_, App>, at: Pos2, path: &Path) {
    h.hover_at(at);
    h.step();
    h.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some(path.to_path_buf()),
        ..Default::default()
    });
    h.step();
    h.input_mut().hovered_files.clear();
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(path.to_path_buf())));
    h.run_steps(3);
}

#[test]
fn a_drop_stores_what_enth_asset_add_writes() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tst-drop-equals-command");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("click.wav");
    write_click(&wav);
    let start = enth_patch::file::load(&read(&fixtures().join("start.patch.json")))
        .unwrap()
        .patch;
    for (title, module) in CARDS {
        let mut h = editor(start.clone());
        h.run_steps(3);
        let at = h
            .get_by_label(&area_label(title, Target::Sound))
            .rect()
            .center();
        drop_at(&mut h, at, &wav);
        let dropped = h.state().session.patch().to_json_pretty() + "\n";
        let written = read(&fixtures().join(format!("{module}.patch.json")));
        assert!(
            unstamped(&dropped) == unstamped(&written),
            "a drop on {title} does not store what `enth asset add start.patch.json click.wav --to {module}` writes \
             (crates/enth-cli/tests/data/editor-drop/{module}.patch.json)\n--- the editor's patch\n{dropped}"
        );
    }
}
