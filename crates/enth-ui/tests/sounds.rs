//! Sound files dropped on cards (lane UIC, `editor::sounds`): through the real editor and session, with egui's input
//! frame by frame as egui-baseview hands a drag over on X11, Windows and macOS (fork patches 11, 14 and 15: the hovered
//! files, and the pointer at the drag's position; [`enter`], [`drag_to`], [`release`], [`leave`]). The areas under a
//! hovering file light up and the status line says what a drop does; a drop on an `attack` or a `grain` stores the
//! sound as `enth asset add PATCH FILE --to <module>` stores it (the same patch bytes), in one undo step; a second drop
//! replaces it; "Remove sound" takes it away; the errors are the CLI's lines; a lesson's lock refuses a drop; a drop
//! elsewhere does nothing. A window that gives no position (the dev window: eframe's egui-winit forwards none) has its
//! own test, the fallback's.
//! The sounds are synthesised here and written to Cargo's scratch folder (no recording is committed). The reader is
//! synchronous ([`ReadNow`]): the plugin's runs the same `enth_import::run` on its own thread.
#![allow(
    clippy::disallowed_methods,
    reason = "a test: it writes the sound files it drops"
)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{Pos2, UiBuilder};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use enth_import::asset::Provenance;
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Patch};
use enth_session::Session;
#[cfg(feature = "recreate")]
use enth_session::game::GameEdit;
use enth_ui::Theme;
use enth_ui::editor::Editor;
use enth_ui::editor::overlay::{Emphasis, Overlay, ParamOverlay};
use enth_ui::editor::sounds::{SoundReader, Target, Ticket, area_label};

/// Runs each job at once, on the test's thread (the plugin's reader runs the same code on its own).
#[derive(Default)]
pub struct ReadNow {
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

/// A 16-bit mono WAV of `samples` at `rate`.
fn write_wav(path: &Path, rate: u32, samples: &[i16]) {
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

/// A synthesised click: a decaying burst of a fixed pseudo-random sequence (an LCG), `len` frames: the same sound
/// `enth-cli/tests/asset.rs` stores with the CLI for the byte comparison.
pub fn click(len: usize) -> Vec<i16> {
    let mut x: u32 = 12345;
    (0..len)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from((x >> 16) as u16 as i16) / 32768.0;
            let decay = (-(i as f64) / (len as f64 / 6.0)).exp();
            (noise * decay * 24_000.0) as i16
        })
        .collect()
}

/// A tone of `hz` with eight harmonics falling 6 dB each, `secs` long.
fn tone(rate: u32, secs: f64, hz: f64) -> Vec<i16> {
    let n = (secs * f64::from(rate)) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            let s: f64 = (1..=8)
                .map(|k| 0.5f64.powi(k - 1) * (std::f64::consts::TAU * hz * f64::from(k) * t).sin())
                .sum();
            (s * 0.4 * 32767.0) as i16
        })
        .collect()
}

/// A scratch folder of this test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("uic-sounds")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn id(s: &str) -> ModuleId {
    ModuleId::new(s).unwrap()
}

/// The init patch with an `attack1` and a `grain1`.
fn patch() -> Patch {
    let mut p = Patch::init();
    p.generators
        .push(ModuleInstance::new(id("attack1"), ModuleKind::Attack));
    p.generators
        .push(ModuleInstance::new(id("grain1"), ModuleKind::Grain));
    p
}

/// The editor and a session on a patch, as the plugin draws them, with a reader.
pub struct App {
    pub theme: Theme,
    pub editor: Editor,
    pub session: Session,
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
                // The plugin's glue around a frame: the round in, the challenge bar's intents out (no round is
                // played here; it shows the bar's Recreate button).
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

// A file drag, frame by frame, as egui-baseview hands an X11 or a Windows drag to egui (fork patches 11 and 14): what
// one baseview drag event gives egui lands in one frame, as in the plugin's window. During an OS drag the window gets
// no cursor moves, so the pointer egui knows is the drag's.

/// The drag of `path` enters the window at `at`: the pointer, which had left the window for the file's source, and the
/// hovered file come in one frame.
fn enter(h: &mut Harness<'_, App>, at: Pos2, path: &Path) {
    h.event(egui::Event::PointerGone);
    h.step();
    let input = h.input_mut();
    input.events.push(egui::Event::PointerMoved(at));
    input.hovered_files.push(egui::HoveredFile {
        path: Some(path.to_path_buf()),
        ..Default::default()
    });
    h.step();
}

/// The drag moves to `at`: a pointer move; the hovered files stay.
fn drag_to(h: &mut Harness<'_, App>, at: Pos2) {
    h.input_mut().events.push(egui::Event::PointerMoved(at));
    h.step();
}

/// The drag is dropped where it is: the dropped file comes and the hovered ones go, and the pointer stays at the drop
/// point (the drop's position is the last move's, so no new move comes with it).
fn release(h: &mut Harness<'_, App>, path: &Path) {
    let input = h.input_mut();
    input.hovered_files.clear();
    input
        .dropped_files
        .push(Arc::new(Dropped(path.to_path_buf())));
    h.run_steps(3);
}

/// The drag leaves the window, or is cancelled: the pointer goes, and the hovered files with it.
fn leave(h: &mut Harness<'_, App>) {
    let input = h.input_mut();
    input.events.push(egui::Event::PointerGone);
    input.hovered_files.clear();
    h.step();
}

/// `path` dragged onto `at` from outside the window and dropped there.
fn drop_at(h: &mut Harness<'_, App>, at: Pos2, path: &Path) {
    enter(h, at, path);
    release(h, path);
}

/// The middle of the drop area of `title`'s `target`.
fn area(h: &Harness<'_, App>, title: &str, target: Target) -> Pos2 {
    h.get_by_label(&area_label(title, target)).rect().center()
}

/// What `enth asset add PATCH FILE --to MODULE` writes for `patch` (before the CLI stamps the engine version): the
/// shared code's read and store, its ops applied.
fn cli_store(patch: &Patch, path: &Path, module: &str) -> Patch {
    let shown = path.display().to_string();
    let sound = enth_import::asset::read(path, &shown, 0.0, None, &|| false).unwrap();
    let stored =
        enth_import::asset::store(patch, sound, Provenance::default(), Some(&id(module))).unwrap();
    let mut p = patch.clone();
    enth_patch::apply_all(&mut p, &stored.ops).unwrap();
    p
}

/// The id of the click [`click`]`(4800)` at 48 kHz: the same as `enth-cli/tests/asset.rs` pins for the CLI's store.
pub const CLICK_ID: &str = "e8d68ebfbc20111aefaa8464fe8ed32adebdf24b1665d56d294bf54634f6249c";

#[test]
fn a_drop_on_an_attack_stores_the_sound_as_the_cli_does_in_one_undo_step() {
    let dir = scratch("store");
    let wav = dir.join("click.wav");
    write_wav(&wav, 48_000, &click(4800));
    let start = patch();
    let mut h = editor(start.clone());
    h.run_steps(3);
    let at = area(&h, "Attack 1", Target::Sound);
    drop_at(&mut h, at, &wav);
    let session = &h.state().session;
    let id_hex = session
        .patch()
        .assets
        .uses
        .get(&id("attack1"))
        .expect("attack1 plays the sound")
        .to_hex();
    assert_eq!(id_hex, CLICK_ID);
    // The same bytes as the CLI's store.
    let cli = cli_store(&start, &wav, "attack1");
    assert_eq!(session.patch().to_json_pretty(), cli.to_json_pretty());
    // One undo step takes it away.
    let history = session.history();
    assert!(history.can_undo());
    h.state_mut().session.undo().unwrap();
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        start.to_json_pretty()
    );
    assert!(!h.state().session.history().can_undo());
}

/// Holds the jobs until the test lets them run: the card meanwhile says it is reading.
#[derive(Default)]
struct Later {
    jobs: Vec<(Ticket, enth_import::Job)>,
    release: Arc<std::sync::atomic::AtomicBool>,
}

impl SoundReader for Later {
    fn start(&mut self, ticket: Ticket, job: enth_import::Job) {
        self.jobs.push((ticket, job));
    }

    fn finished(&mut self) -> Vec<(Ticket, Result<enth_import::Read, enth_import::ImportError>)> {
        if !self.release.load(std::sync::atomic::Ordering::Acquire) {
            return Vec::new();
        }
        std::mem::take(&mut self.jobs)
            .into_iter()
            .map(|(t, job)| (t, enth_import::run(&job, &|| false)))
            .collect()
    }
}

#[test]
fn the_card_says_reading_until_the_result_comes_and_a_drop_on_a_grain_stores_it_there() {
    let dir = scratch("reading");
    let wav = dir.join("tone.wav");
    write_wav(&wav, 44_100, &tone(44_100, 0.5, 220.0));
    let start = patch();
    let mut h = editor(start.clone());
    let later = Later::default();
    let release = Arc::clone(&later.release);
    h.state_mut()
        .editor
        .sounds_mut()
        .set_reader(Box::new(later));
    h.run_steps(3);
    let at = area(&h, "Grain 1", Target::Sound);
    drop_at(&mut h, at, &wav);
    let state = h.state().editor.sounds().file_state(&id("grain1")).unwrap();
    assert_eq!(state.reading, vec![("tone.wav".to_owned(), Target::Sound)]);
    assert!(h.state().editor.sounds().busy());
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        start.to_json_pretty()
    );
    // The card says so.
    h.hover_at(at);
    h.run_steps(2);
    release.store(true, std::sync::atomic::Ordering::Release);
    h.run_steps(3);
    assert!(!h.state().editor.sounds().busy());
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        cli_store(&start, &wav, "grain1").to_json_pretty()
    );
}

#[test]
fn a_second_drop_replaces_the_sound_and_remove_sound_takes_it_away_each_one_undo_step() {
    let dir = scratch("replace");
    let first = dir.join("click.wav");
    let second = dir.join("tone.wav");
    write_wav(&first, 48_000, &click(4800));
    write_wav(&second, 48_000, &tone(48_000, 0.4, 330.0));
    let start = patch();
    let mut h = editor(start.clone());
    h.run_steps(3);
    let at = area(&h, "Attack 1", Target::Sound);
    drop_at(&mut h, at, &first);
    let after_first = h.state().session.patch().clone();
    let first_id = *after_first.assets.uses.get(&id("attack1")).unwrap();
    drop_at(&mut h, at, &second);
    let p = h.state().session.patch().clone();
    let second_id = *p.assets.uses.get(&id("attack1")).unwrap();
    assert_ne!(first_id, second_id);
    // The old entry left the patch (no other module played it): one entry, the new one.
    assert_eq!(p.assets.entries.len(), 1);
    assert!(p.assets.get(&second_id).is_some());
    assert_eq!(
        p.assets.get(&second_id).unwrap().name.as_deref(),
        Some("tone.wav")
    );
    // One undo step puts the first sound back.
    h.state_mut().session.undo().unwrap();
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        after_first.to_json_pretty()
    );
    h.state_mut().session.redo().unwrap();
    h.run_steps(2);
    // "Remove sound" in the card's menu: the module plays none and the entry leaves; one undo step brings it back.
    h.get_by_label("Attack 1 menu").click();
    h.run_steps(2);
    h.get_by_label("Remove sound").click();
    h.run_steps(3);
    let removed = h.state().session.patch().clone();
    assert!(removed.assets.is_empty(), "{:?}", removed.assets);
    assert_eq!(removed.to_json_pretty(), start.to_json_pretty());
    h.state_mut().session.undo().unwrap();
    assert_eq!(
        h.state().session.patch().assets.uses.get(&id("attack1")),
        Some(&second_id)
    );
    // A module without a sound has no "Remove sound".
    h.run_steps(2);
    h.get_by_label("Grain 1 menu").click();
    h.run_steps(2);
    assert!(h.query_by_label("Remove sound").is_none());
}

/// The CLI's message for a file, as `enth asset add` words it (the file named by its name).
fn cli_error(path: &Path) -> String {
    let job = enth_import::Job::Asset {
        path: path.to_path_buf(),
    };
    enth_import::run(&job, &|| false).unwrap_err().message
}

#[test]
fn an_unreadable_a_too_long_and_an_unsupported_file_say_the_clis_line_on_the_card() {
    let dir = scratch("errors");
    let long = dir.join("long.wav");
    write_wav(&long, 48_000, &tone(48_000, 3.0, 220.0));
    let broken = dir.join("broken.wav");
    std::fs::write(&broken, b"RIFF\x04\x00\x00\x00WAVE").unwrap();
    let text = dir.join("notes.txt");
    std::fs::write(&text, "not a sound").unwrap();
    let start = patch();
    let mut h = editor(start.clone());
    h.run_steps(3);
    let at = area(&h, "Attack 1", Target::Sound);
    for (path, code_words) in [
        (&long, "an asset holds at most 131072"),
        (&broken, "does not decode"),
        (&text, "neither a patch nor a sound file"),
    ] {
        drop_at(&mut h, at, path);
        let state = h
            .state()
            .editor
            .sounds()
            .file_state(&id("attack1"))
            .unwrap();
        let (line, hint) = state.error.expect("an error line");
        assert_eq!(line, cli_error(path));
        assert!(line.contains(code_words), "{line}");
        assert_ne!(hint, "");
        assert!(!line.contains('\n'), "one line: {line}");
        assert_eq!(
            h.state().session.patch().to_json_pretty(),
            start.to_json_pretty()
        );
    }
    // A click on the line clears it.
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
    assert_eq!(
        h.state()
            .editor
            .sounds()
            .file_state(&id("attack1"))
            .unwrap()
            .error,
        None
    );
}

/// A lesson step that locks `attack1` as a whole (the Learn view lays the same over the cards).
struct LockAttack;

impl Overlay for LockAttack {
    fn param(&self, _addr: &enth_patch::ParamAddr) -> ParamOverlay {
        ParamOverlay::default()
    }

    fn module(&self, _id: &ModuleId) -> Emphasis {
        Emphasis::Normal
    }

    fn module_locked(&self, id: &ModuleId) -> bool {
        id.as_str() == "attack1"
    }
}

#[test]
fn a_drop_on_a_locked_card_is_refused_and_a_drop_elsewhere_does_nothing() {
    let dir = scratch("refused");
    let wav = dir.join("click.wav");
    write_wav(&wav, 48_000, &click(4800));
    let start = patch();
    let mut h = editor(start.clone());
    h.state_mut().editor.set_overlay(Box::new(LockAttack));
    h.run_steps(3);
    let at = area(&h, "Attack 1", Target::Sound);
    drop_at(&mut h, at, &wav);
    let state = h
        .state()
        .editor
        .sounds()
        .file_state(&id("attack1"))
        .unwrap();
    assert!(state.reading.is_empty(), "nothing was read");
    assert_eq!(
        state.error.map(|e| e.0).as_deref(),
        Some("Locked in this lesson step")
    );
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        start.to_json_pretty()
    );
    // The unlocked grain still takes one; a drop on the header (no drop area) does nothing.
    let header = h.get_by_label("Undo").rect().center();
    drop_at(&mut h, header, &wav);
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        start.to_json_pretty()
    );
    assert!(!h.state().editor.sounds().busy());
    let grain = area(&h, "Grain 1", Target::Sound);
    drop_at(&mut h, grain, &wav);
    assert!(
        h.state()
            .session
            .patch()
            .assets
            .uses
            .contains_key(&id("grain1"))
    );
}

/// Recreate mode is one of the places the editor is `restricted` (a round, a duel and a live lesson are the others:
/// the same flag the Add menu and the browser use). A drop there is refused before anything is read; back in the
/// Synth editor the same drop stores the sound.
#[cfg(feature = "recreate")]
#[test]
fn a_drop_in_recreate_mode_is_refused_and_taken_again_after_it() {
    let dir = scratch("recreate");
    let wav = dir.join("click.wav");
    write_wav(&wav, 48_000, &click(4800));
    let start = patch();
    let mut h = editor(start.clone());
    h.run_steps(3);
    h.get_by_label("Recreate").click();
    h.run_steps(3);
    assert!(h.state().editor.presets().restricted(), "Recreate mode");
    let at = area(&h, "Attack 1", Target::Sound);
    drop_at(&mut h, at, &wav);
    let state = h
        .state()
        .editor
        .sounds()
        .file_state(&id("attack1"))
        .unwrap();
    assert!(state.reading.is_empty(), "nothing was read");
    assert_eq!(
        state.error.map(|e| e.0).as_deref(),
        Some("No sounds are dropped in Recreate or a lesson")
    );
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        start.to_json_pretty()
    );
    assert!(!h.state().session.history().can_undo());
    // Out of Recreate mode, the same drop stores it.
    h.get_by_label("Leave Recreate").click();
    h.run_steps(3);
    assert!(!h.state().editor.presets().restricted());
    let at = area(&h, "Attack 1", Target::Sound);
    drop_at(&mut h, at, &wav);
    assert!(
        h.state()
            .session
            .patch()
            .assets
            .uses
            .contains_key(&id("attack1"))
    );
}

/// The normal path (X11 and Windows, fork patch 14): while a file hovers, the drop area under it is lit and the status
/// line says what a drop there does, following the drag from card to card; it lands on the card under the pointer when
/// released, and a drag that leaves the window leaves nothing lit and drops nothing.
#[test]
fn a_hovering_file_lights_the_area_under_it_and_lands_where_it_is_released() {
    let dir = scratch("follow");
    let wav = dir.join("click.wav");
    write_wav(&wav, 48_000, &click(4800));
    let start = patch();
    let mut h = editor(start.clone());
    h.run_steps(3);
    let attack = area(&h, "Attack 1", Target::Sound);
    let grain = area(&h, "Grain 1", Target::Sound);
    let header = h.get_by_label("Undo").rect().center();
    let says = |h: &Harness<'_, App>, card: &str| {
        let line = status(h);
        line.contains("Drop to store this sound") && line.contains(card)
    };
    enter(&mut h, attack, &wav);
    assert!(says(&h, "Attack 1"), "{}", status(&h));
    drag_to(&mut h, grain);
    assert!(says(&h, "Grain 1"), "{}", status(&h));
    // Over the header no area takes the file: the status line is the header's.
    drag_to(&mut h, header);
    assert!(!status(&h).contains("Drop to"), "{}", status(&h));
    drag_to(&mut h, grain);
    assert!(says(&h, "Grain 1"), "{}", status(&h));
    release(&mut h, &wav);
    let uses = &h.state().session.patch().assets.uses;
    assert!(uses.contains_key(&id("grain1")), "the grain took it");
    assert!(!uses.contains_key(&id("attack1")), "the attack did not");
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        cli_store(&start, &wav, "grain1").to_json_pretty()
    );
    h.state_mut().session.undo().unwrap();
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        start.to_json_pretty()
    );
    // A drag that enters over the attack and leaves the window: nothing lit, nothing read, nothing dropped.
    enter(&mut h, attack, &wav);
    assert!(says(&h, "Attack 1"), "{}", status(&h));
    leave(&mut h);
    h.run_steps(3);
    assert!(!status(&h).contains("Drop to"), "{}", status(&h));
    assert!(!h.state().editor.sounds().busy());
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        start.to_json_pretty()
    );
}

/// The fallback, for a window that hands over a drop with no position (the dev window: eframe's egui-winit forwards
/// none): the drop waits for the pointer's first position, then is let go.
#[test]
fn a_drop_without_a_pointer_position_waits_for_one_then_is_let_go() {
    let dir = scratch("no_position");
    let wav = dir.join("click.wav");
    write_wav(&wav, 48_000, &click(4800));
    let start = patch();
    let mut h = editor(start.clone());
    h.run_steps(3);
    let at = area(&h, "Attack 1", Target::Sound);
    // The pointer left the window for the file's source, and the drag's events say nothing of where it is.
    h.event(egui::Event::PointerGone);
    h.step();
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(wav.clone())));
    h.run_steps(3);
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        start.to_json_pretty()
    );
    // The host's enter event after the drop gives the pointer: the card under it takes the file.
    h.hover_at(at);
    h.run_steps(3);
    assert!(
        h.state()
            .session
            .patch()
            .assets
            .uses
            .contains_key(&id("attack1"))
    );
    // A drop whose position never comes is let go after half a second.
    h.event(egui::Event::PointerGone);
    h.step();
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(wav.clone())));
    h.run_steps(40);
    h.hover_at(area(&h, "Grain 1", Target::Sound));
    h.run_steps(3);
    assert!(
        !h.state()
            .session
            .patch()
            .assets
            .uses
            .contains_key(&id("grain1"))
    );
}

/// The init patch with a `spectrum1`, a `pad1` and a `partials1` (fills, lane UIC).
fn fill_patch() -> Patch {
    let mut p = Patch::init();
    for (s, kind) in [
        ("spectrum1", ModuleKind::Spectrum),
        ("pad1", ModuleKind::Pad),
        ("partials1", ModuleKind::Partials),
    ] {
        p.generators.push(ModuleInstance::new(id(s), kind));
    }
    p
}

/// The status line's text.
fn status(h: &Harness<'_, App>) -> String {
    h.query_by_label_contains("Status: ")
        .and_then(|n| n.accesskit_node().label())
        .unwrap_or_default()
}

fn values(patch: &Patch, module: &str, prefix: char, n: usize) -> Vec<f32> {
    (1..=n)
        .map(|k| {
            patch
                .value(&format!("{module}.{prefix}{k}").parse().unwrap())
                .unwrap()
        })
        .collect()
}

/// What `enth spectrum FILE` measures (enth-cli's `tests/spectrum_snapshot.rs` checks it prints these lists).
fn cli_read(job: &enth_import::Job) -> enth_import::Read {
    enth_import::run(job, &|| false).unwrap()
}

#[test]
fn a_drop_on_profile_a_or_b_sets_its_24_levels_as_enth_spectrum_does_in_one_undo_step() {
    use enth_patch::spectra::{self, Which};
    let dir = scratch("profiles");
    let wav = dir.join("tone.wav");
    write_wav(&wav, 48_000, &tone(48_000, 1.0, 220.0));
    let enth_import::Read::Harmonics { list, .. } = cli_read(&enth_import::Job::Harmonics {
        path: wav.clone(),
        start_s: 0.0,
    }) else {
        panic!("harmonics")
    };
    for (title, module, b) in [("Spectrum 1", "spectrum1", false), ("Pad 1", "pad1", true)] {
        let start = fill_patch();
        let mut h = editor(start.clone());
        h.run_steps(3);
        let at = area(&h, title, Target::Profile(b));
        drop_at(&mut h, at, &wav);
        let which = if b { Which::B } else { Which::A };
        let want = spectra::parse(which, &serde_json::Value::String(list.clone())).unwrap();
        let patch = h.state().session.patch().clone();
        let (set, other) = if b { ('b', 'a') } else { ('a', 'b') };
        assert_eq!(values(&patch, module, set, 24), want.to_vec(), "{module}");
        assert_eq!(
            values(&patch, module, other, 24),
            values(&start, module, other, 24),
            "{module}: the other profile stays"
        );
        assert_ne!(
            values(&patch, module, set, 24),
            values(&start, module, set, 24)
        );
        // The status line names the file, the moment and the fundamental.
        let said = status(&h);
        assert!(said.contains("Measured tone.wav at 0.00 s"), "{said}");
        assert!(said.contains("220.0 Hz, A3"), "{said}");
        // One undo step restores the profile.
        let app = h.state_mut();
        assert!(app.session.undo().unwrap());
        assert!(
            enth_patch::canon::identical(&start, app.session.patch()),
            "{module}"
        );
        assert!(!app.session.history().can_undo(), "{module}: one step");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_drop_on_a_partial_table_sets_its_ratios_levels_and_decays_in_one_undo_step() {
    use enth_patch::catalogue::{PARTIALS, PartialField};
    use enth_patch::partial_lists;
    let dir = scratch("bank");
    let wav = dir.join("glass.wav");
    // A struck glass: four inharmonic partials ringing down over 1.5 s.
    let rate = 48_000;
    let samples: Vec<i16> = (0..rate * 3 / 2)
        .map(|i| {
            let t = f64::from(i) / f64::from(rate);
            let s: f64 = [(1.0, 1.0), (2.32, 0.6), (4.25, 0.4), (6.63, 0.2)]
                .iter()
                .map(|(r, a)| a * (std::f64::consts::TAU * 523.25 * r * t).sin())
                .sum();
            (s * 0.3 * (-t / 0.6).exp() * 32767.0) as i16
        })
        .collect();
    write_wav(&wav, rate, &samples);
    let enth_import::Read::Bank {
        ratios,
        levels,
        decays,
        ..
    } = cli_read(&enth_import::Job::Bank {
        path: wav.clone(),
        start_s: 0.0,
    })
    else {
        panic!("a bank")
    };
    let decays = decays.expect("the second window read the decays");
    let start = fill_patch();
    let mut h = editor(start.clone());
    h.run_steps(3);
    let at = area(&h, "Partials 1", Target::Bank);
    drop_at(&mut h, at, &wav);
    let patch = h.state().session.patch().clone();
    for (field, prefix, list) in [
        (PartialField::Ratio, 'r', &ratios),
        (PartialField::Level, 'l', &levels),
        (PartialField::Decay, 'd', &decays),
    ] {
        let want = partial_lists::parse(field, &serde_json::Value::String(list.clone())).unwrap();
        assert_eq!(
            values(&patch, "partials1", prefix, PARTIALS),
            want.to_vec(),
            "{prefix}"
        );
    }
    assert!(
        status(&h).contains("Measured glass.wav at 0.00 s"),
        "{}",
        status(&h)
    );
    let app = h.state_mut();
    assert!(app.session.undo().unwrap());
    assert!(enth_patch::canon::identical(&start, app.session.patch()));
    assert!(!app.session.history().can_undo(), "one step");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_profile_that_cannot_be_measured_says_the_clis_line_on_its_card_and_changes_nothing() {
    let dir = scratch("silent");
    let wav = dir.join("silence.wav");
    write_wav(&wav, 48_000, &vec![0; 48_000]);
    let cli = enth_import::run(
        &enth_import::Job::Harmonics {
            path: wav.clone(),
            start_s: 0.0,
        },
        &|| false,
    )
    .unwrap_err();
    let start = fill_patch();
    let mut h = editor(start.clone());
    h.run_steps(3);
    let at = area(&h, "Spectrum 1", Target::Profile(true));
    drop_at(&mut h, at, &wav);
    let state = h
        .state()
        .editor
        .sounds()
        .file_state(&id("spectrum1"))
        .unwrap();
    assert_eq!(
        state.error.as_ref().map(|e| e.0.as_str()),
        Some(cli.message.as_str())
    );
    assert_eq!(state.error_on, Some(Target::Profile(true)));
    // The line is on the card.
    assert!(h.query_by_label(&cli.message).is_some(), "{}", cli.message);
    assert!(enth_patch::canon::identical(
        &start,
        h.state().session.patch()
    ));
    let _ = std::fs::remove_dir_all(dir);
}

// ---------------------------------------------------------------------------------------------------------------
// Review 6 (lane FXD): results that arrive late
// ---------------------------------------------------------------------------------------------------------------

/// Hands the editor a reader that holds its jobs ([`Later`]); the switch lets them run.
fn hold(h: &mut Harness<'_, App>) -> Arc<std::sync::atomic::AtomicBool> {
    let later = Later::default();
    let release = Arc::clone(&later.release);
    h.state_mut()
        .editor
        .sounds_mut()
        .set_reader(Box::new(later));
    release
}

/// Review 6, F1 (closed by lane FXC's patch generation): the window closes while a file is read, the host loads
/// another patch with the same module, and the window opens again before the result comes. The result is not stored
/// in the loaded patch, and writes no undo step there.
#[test]
fn f1_a_file_read_across_a_closed_window_and_a_host_load_is_not_stored_in_the_loaded_patch() {
    let dir = scratch("fxd-f1-closed");
    let wav = dir.join("click.wav");
    write_wav(&wav, 48_000, &click(4800));
    let mut h = editor(patch());
    let release = hold(&mut h);
    h.run_steps(3);
    let at = area(&h, "Attack 1", Target::Sound);
    drop_at(&mut h, at, &wav);
    assert!(h.state().editor.sounds().busy(), "reading");
    let mut other = patch();
    "Other".clone_into(&mut other.meta.name);
    let app = h.state_mut();
    app.editor.close();
    let report = app.session.load_patch(&other.to_json());
    assert!(report.errors.is_empty(), "{report:?}");
    let loaded = app.session.patch().to_json();
    app.editor.open(&app.session, &app.theme);
    release.store(true, std::sync::atomic::Ordering::Release);
    h.run_steps(4);
    let s = &h.state().session;
    assert_eq!(s.patch().to_json(), loaded, "the loaded patch, as loaded");
    assert!(!s.history().can_undo(), "no step written into it");
    assert!(!h.state().editor.sounds().busy());
    let _ = std::fs::remove_dir_all(dir);
}

/// Review 6, F1's last case: the card a file was dropped on is removed while the file is read, and a card of the same
/// kind is added, which takes the lowest free id: the removed card's. The result is not stored in the new card.
#[test]
fn f1_a_file_read_for_a_removed_card_is_not_stored_in_a_new_card_with_its_id() {
    use enth_patch::{Op, Position};
    let dir = scratch("fxd-f1-same-id");
    let wav = dir.join("click.wav");
    write_wav(&wav, 48_000, &click(4800));
    let mut h = editor(patch());
    let release = hold(&mut h);
    h.run_steps(3);
    let at = area(&h, "Attack 1", Target::Sound);
    drop_at(&mut h, at, &wav);
    assert!(h.state().editor.sounds().busy(), "reading");
    h.state_mut()
        .session
        .edit(vec![Op::RemoveModule { id: id("attack1") }], None)
        .unwrap();
    h.run_steps(2);
    let app = h.state_mut();
    let fresh = app.session.patch().free_id(ModuleKind::Attack);
    assert_eq!(fresh, id("attack1"), "the removed card's id comes back");
    app.session
        .edit(
            vec![Op::AddModule {
                at: Position {
                    section: ModuleKind::Attack.section(),
                    index: 0,
                },
                module: ModuleInstance::new(fresh, ModuleKind::Attack),
            }],
            None,
        )
        .unwrap();
    h.run_steps(2);
    let before = h.state().session.patch().to_json();
    release.store(true, std::sync::atomic::Ordering::Release);
    h.run_steps(4);
    assert_eq!(
        h.state().session.patch().to_json(),
        before,
        "the new attack1 has no sound"
    );
    assert!(!h.state().editor.sounds().busy());
    let _ = std::fs::remove_dir_all(dir);
}

/// A tone of `hz` with its odd harmonics only, at 1/k: another timbre than [`tone`]'s, so the two measure apart.
fn odd_tone(rate: u32, secs: f64, hz: f64) -> Vec<i16> {
    let n = (secs * f64::from(rate)) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(rate);
            let s: f64 = [1, 3, 5, 7, 9]
                .iter()
                .map(|&k| (std::f64::consts::TAU * hz * f64::from(k) * t).sin() / f64::from(k))
                .sum();
            (s * 0.5 * 32767.0) as i16
        })
        .collect()
}

/// Review 6, F4: a file dropped on profile A of a `spectrum`, then another on its profile B before the first is read.
/// Both are measured, each into its own profile.
#[test]
fn f4_files_dropped_on_profile_a_then_b_of_one_card_are_both_measured() {
    use enth_patch::spectra::{self, Which};
    let dir = scratch("fxd-f4");
    let first = dir.join("first.wav");
    let second = dir.join("second.wav");
    write_wav(&first, 48_000, &tone(48_000, 1.0, 220.0));
    write_wav(&second, 48_000, &odd_tone(48_000, 1.0, 330.0));
    let levels = |path: &Path, which: Which| {
        let enth_import::Read::Harmonics { list, .. } = cli_read(&enth_import::Job::Harmonics {
            path: path.to_path_buf(),
            start_s: 0.0,
        }) else {
            panic!("harmonics")
        };
        spectra::parse(which, &serde_json::Value::String(list))
            .unwrap()
            .to_vec()
    };
    let want_a = levels(&first, Which::A);
    let want_b = levels(&second, Which::B);
    assert_ne!(want_a, want_b, "the two files measure apart");
    let start = fill_patch();
    let mut h = editor(start.clone());
    let release = hold(&mut h);
    h.run_steps(3);
    let a = area(&h, "Spectrum 1", Target::Profile(false));
    drop_at(&mut h, a, &first);
    let b = area(&h, "Spectrum 1", Target::Profile(true));
    drop_at(&mut h, b, &second);
    assert!(h.state().editor.sounds().busy(), "reading");
    // The card says both, each over its own profile.
    let state = h
        .state()
        .editor
        .sounds()
        .file_state(&id("spectrum1"))
        .unwrap();
    assert_eq!(
        state.reading,
        vec![
            ("first.wav".to_owned(), Target::Profile(false)),
            ("second.wav".to_owned(), Target::Profile(true)),
        ]
    );
    for file in ["first.wav", "second.wav"] {
        let line = enth_ui::editor::sounds::reading_text(file);
        assert!(h.query_by_label(&line).is_some(), "{line}");
    }
    release.store(true, std::sync::atomic::Ordering::Release);
    h.run_steps(4);
    let patch = h.state().session.patch().clone();
    assert_eq!(values(&patch, "spectrum1", 'a', 24), want_a, "profile A");
    assert_eq!(values(&patch, "spectrum1", 'b', 24), want_b, "profile B");
    assert!(!h.state().editor.sounds().busy());
    let _ = std::fs::remove_dir_all(dir);
}

/// Review 6, below its bar: a card removed with a sound no other module plays took only the binding away, and the
/// entry stayed in the patch, counted against its cap with no way to remove it in the editor ("Remove sound" needs a
/// module that plays it). The card's Remove now takes such a sound out with it, in the same undo step; a sound another
/// module still plays stays.
#[test]
fn removing_a_card_takes_the_sound_only_it_played_out_of_the_patch_in_one_undo_step() {
    let dir = scratch("fxd-remove");
    let wav = dir.join("click.wav");
    write_wav(&wav, 48_000, &click(4800));
    // Two attacks alone in the generators' lane, so both cards are inside the window.
    let mut start = Patch::init();
    start.generators = vec![
        ModuleInstance::new(id("attack1"), ModuleKind::Attack),
        ModuleInstance::new(id("attack2"), ModuleKind::Attack),
    ];
    let mut h = editor(start);
    h.run_steps(3);
    // The same file on both attacks: one entry, two modules play it.
    let one = area(&h, "Attack 1", Target::Sound);
    drop_at(&mut h, one, &wav);
    let two = area(&h, "Attack 2", Target::Sound);
    drop_at(&mut h, two, &wav);
    let sound = *h
        .state()
        .session
        .patch()
        .assets
        .uses
        .get(&id("attack1"))
        .unwrap();
    assert_eq!(h.state().session.patch().assets.users(&sound).len(), 2);
    let remove = |h: &mut Harness<'_, App>, title: &str| {
        h.get_by_label(&format!("{title} menu")).click();
        h.run_steps(3);
        h.get_by_label("Remove").click();
        h.run_steps(3);
    };
    // Attack 1 goes: Attack 2 still plays the sound, which stays.
    remove(&mut h, "Attack 1");
    let p = h.state().session.patch().clone();
    assert!(p.find(&id("attack1")).is_none());
    assert_eq!(p.assets.entries.len(), 1, "attack2 plays it");
    assert!(status(&h).ends_with("Removed Attack 1"), "{}", status(&h));
    // Attack 2 goes: no module plays the sound, which leaves the patch with it.
    let before = p.clone();
    remove(&mut h, "Attack 2");
    let p = h.state().session.patch().clone();
    assert!(p.find(&id("attack2")).is_none());
    assert!(p.assets.is_empty(), "{:?}", p.assets);
    assert!(
        status(&h).ends_with("Removed Attack 2 and its sound"),
        "{}",
        status(&h)
    );
    // One undo puts the card and its sound back.
    h.state_mut().session.undo().unwrap();
    assert_eq!(
        h.state().session.patch().to_json_pretty(),
        before.to_json_pretty()
    );
    let _ = std::fs::remove_dir_all(dir);
}
