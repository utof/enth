//! Lane FXC (review 2's F8 and F9): what may reach the patch while the editor runs.
//!
//! - **F8.** The 13 hidden module kinds never reach a Recreate round, a duel or a lesson: a preset holding one is
//!   refused wherever the editor is restricted (Recreate mode before a round too), and the session refuses it on its
//!   own while a round or a lesson is live, whichever way it comes (`enth-session`'s `tests/game.rs` and
//!   `tests/learn.rs` hold the session's half: preset loads, host state loads, edits).
//! - **F9.** Whatever the editor holds for a patch belongs to that patch: a drag, its held `pad` edits, a value or a
//!   name being typed, a source being dragged, a file being read. When the patch is replaced meanwhile (a host state
//!   load between two frames, an editor preset load), none of it reaches the new patch.
//!
//! The harness runs `Editor::frame` over a real `Session` the way the plugin does, minus the lock.
#![allow(
    clippy::disallowed_methods,
    reason = "a test: it writes the sound file it drops"
)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::accesskit::Role;
use egui::{Key, Pos2, Rect, UiBuilder, Vec2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use enth_patch::asset::Asset;
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Op, ParamAddr, Patch};
use enth_session::{MemStore, PresetKey, Session};
use enth_ui::Theme;
use enth_ui::editor::Editor;
use enth_ui::editor::browser::PresetIntent;
use enth_ui::editor::cards::{Intent, ids};
use enth_ui::editor::sounds::{SoundReader, Target, Ticket, area_label};

mod common;

fn id(s: &str) -> ModuleId {
    ModuleId::new(s).unwrap()
}

fn addr(s: &str) -> ParamAddr {
    s.parse().unwrap()
}

fn value(patch: &Patch, a: &str) -> f32 {
    patch.value(&addr(a)).unwrap()
}

/// `patch` with `values` set and another name: the patch a host state load brings.
fn other(patch: &Patch, values: &[(&str, f32)]) -> Patch {
    let mut p = patch.clone();
    "Other".clone_into(&mut p.meta.name);
    for &(a, v) in values {
        enth_patch::apply(
            &mut p,
            Op::SetParam {
                addr: addr(a),
                value: v,
            },
        )
        .unwrap();
    }
    p
}

/// The init patch with `module` of `kind` as its last generator, at its defaults.
fn with_generator(kind: ModuleKind, module: &str) -> Patch {
    let mut p = Patch::init();
    p.generators.push(ModuleInstance::new(id(module), kind));
    p
}

fn holds_hidden(patch: &Patch) -> bool {
    patch.modules().any(|(_, m)| m.kind.is_hidden())
}

// ---------------------------------------------------------------------------------------------------------------
// F8: a preset with a hidden kind
// ---------------------------------------------------------------------------------------------------------------

/// A user preset saved from a starter: the init patch with a `pad`.
fn choir() -> Patch {
    let mut p = with_generator(ModuleKind::Pad, "pad1");
    "Choir".clone_into(&mut p.meta.name);
    p
}

/// An editor whose store holds only the user preset `Mine/Choir` (no factory list, so ◀ ▶ step to it).
fn choir_editor() -> (Editor, PresetKey) {
    let mut store = MemStore::with_factory(Vec::new());
    store.put_user("Mine/Choir", &choir().to_json());
    let mut editor = Editor::new(&Theme::dark());
    editor.presets_mut().set_store(Box::new(store));
    (editor, PresetKey::user("Mine/Choir"))
}

/// The browser's message is an error naming the hidden kind.
fn refused_with_pad(editor: &Editor) {
    let m = editor.presets().message().expect("a message");
    assert!(m.error, "{m:?}");
    let hint = m.hint.as_deref().unwrap_or_default();
    assert!(hint.contains("pad"), "the hint names the kind: {m:?}");
}

/// Recreate mode before a round (the editor's own state: the session holds no round yet) and a lesson the editor
/// shows restrict the browser (lane UIA): a preset with a hidden kind is refused there like a starter, by every way
/// the browser loads one (a click, ▶ held, ◀ ▶).
#[test]
fn f8_a_restricted_browser_refuses_a_user_preset_with_a_hidden_kind() {
    let (mut editor, key) = choir_editor();
    editor.presets_mut().set_restricted(true);
    let mut session = Session::new(Patch::init());
    let before = session.patch().to_json();
    for intent in [
        PresetIntent::Load {
            key: key.clone(),
            close: false,
        },
        PresetIntent::Audition(key.clone()),
        PresetIntent::Step(1),
    ] {
        editor.apply(&mut session, vec![Intent::Preset(intent.clone())], true);
        refused_with_pad(&editor);
        assert_eq!(session.patch().to_json(), before, "{intent:?}");
    }
    // Out of Recreate mode, it loads.
    editor.presets_mut().set_restricted(false);
    editor.apply(
        &mut session,
        vec![Intent::Preset(PresetIntent::Load { key, close: false })],
        false,
    );
    assert!(holds_hidden(session.patch()));
}

/// The session refuses it on its own while a round is live, so an editor that does not know of the round (or any
/// other caller) cannot bypass it; the browser shows the session's reason.
#[test]
fn f8_the_session_refuses_it_during_a_round_whatever_the_editor_knows() {
    use enth_challenge::{PhraseId, SpecPreset, TargetFingerprint};
    use enth_session::game::{
        Challenge, EditorView, GameEdit, GameRequest, JobResult, Phase, Prepared, RoundSource,
    };
    let (mut editor, key) = choir_editor();
    let mut session = Session::new(Patch::init());
    let spec = SpecPreset::by_id(2).unwrap().spec(1, 42);
    session.game_tick(0, EditorView::Opened);
    session.game_start(RoundSource::Settings(spec)).unwrap();
    let prepare = session
        .drain_game_requests()
        .find_map(|r| match r {
            GameRequest::Run(job) => Some(job),
            _ => None,
        })
        .unwrap();
    let start = Patch::init();
    let target = other(&start, &[("osc1.level", 50.0)]);
    let print = TargetFingerprint(enth_patch::canon::exact_hash(&target).0);
    session
        .game_job_done(
            prepare.id,
            JobResult::Prepared(Box::new(Prepared::new(
                Challenge::recreate(spec, PhraseId(1)),
                start,
                target,
                vec![addr("osc1.level")],
                print,
                None,
            ))),
        )
        .unwrap();
    assert_eq!(session.round().unwrap().phase, Phase::Playing);
    let before = session.save(None);
    for intent in [
        PresetIntent::Load {
            key: key.clone(),
            close: false,
        },
        PresetIntent::Step(1),
    ] {
        editor.apply(&mut session, vec![Intent::Preset(intent)], true);
        refused_with_pad(&editor);
        assert_eq!(session.save(None), before);
    }
    assert_eq!(
        session.status().last_error.map(|e| e.code()),
        Some("experimental_refused"),
        "and the status line reads it"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// F9: nothing held for one patch reaches another
// ---------------------------------------------------------------------------------------------------------------

struct App {
    theme: Theme,
    editor: Editor,
    session: Session,
}

fn editor_with(editor: Editor, patch: Patch) -> Harness<'static, App> {
    let theme = Theme::dark();
    let app = App {
        editor,
        theme: theme.clone(),
        session: Session::new(patch),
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
                app.editor
                    .frame(&mut root, &app.theme, &mut app.session, down);
                app.session.drain_requests();
            },
            app,
        );
    h.run_steps(3);
    h
}

fn editor(patch: Patch) -> Harness<'static, App> {
    editor_with(Editor::new(&Theme::dark()), patch)
}

/// Where the control of `a` is drawn.
fn control_at(h: &Harness<'_, App>, a: &str) -> Rect {
    h.ctx
        .read_response(ids::param(&addr(a)))
        .unwrap_or_else(|| panic!("{a} is drawn"))
        .interact_rect
}

/// The host loads `patch` between two frames (REAPER's Undo, the apply action, a project reload). Returns the patch
/// as the session holds it.
fn host_load(h: &mut Harness<'_, App>, patch: &Patch) -> String {
    let report = h.state_mut().session.load_patch(&patch.to_json());
    assert!(report.errors.is_empty(), "{report:?}");
    h.state().session.patch().to_json()
}

/// The session still holds `loaded` exactly, with no undo step written into it and no gesture open.
fn untouched(h: &Harness<'_, App>, loaded: &str, what: &str) {
    let s = &h.state().session;
    assert_eq!(
        s.patch().to_json(),
        loaded,
        "{what}: the loaded patch, as loaded"
    );
    assert!(!s.history().can_undo(), "{what}: no step written into it");
    assert!(!s.status().gesture_open, "{what}: the gesture closed");
}

/// Presses on `a`'s control and moves by `step` a frame for three frames, lets the host load `b`, moves on for three
/// more frames with the button still down, and releases. Returns the value of `a` in the session before the load and
/// the loaded patch.
fn drag_across_load(h: &mut Harness<'_, App>, a: &str, step: Vec2, b: &Patch) -> (f32, String) {
    let from = control_at(h, a).center();
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for i in 1..=3 {
        h.hover_at(from + step * i as f32);
        h.step();
    }
    let before = value(h.state().session.patch(), a);
    let loaded = host_load(h, b);
    for i in 4..=6 {
        h.hover_at(from + step * i as f32);
        h.step();
    }
    h.drop_at(from + step * 6.0);
    h.run_steps(3);
    (before, loaded)
}

#[test]
fn f9_a_knob_drag_ends_when_the_host_loads_another_patch() {
    let a = common::patches::p1_default();
    let b = other(&a, &[("filter1.cutoff", 3000.0)]);
    let mut h = editor(a.clone());
    let (during, loaded) = drag_across_load(&mut h, "filter1.cutoff", vec2(0.0, 4.0), &b);
    assert_ne!(
        during,
        value(&a, "filter1.cutoff"),
        "the drag moved the knob"
    );
    untouched(&h, &loaded, "knob");
}

#[test]
fn f9_a_table_cell_drag_ends_when_the_host_loads_another_patch() {
    let a = with_generator(ModuleKind::Partials, "partials1");
    let b = other(&a, &[("partials1.l1", -20.0)]);
    let mut h = editor(a.clone());
    let (during, loaded) = drag_across_load(&mut h, "partials1.l1", vec2(0.0, 4.0), &b);
    assert_ne!(during, value(&a, "partials1.l1"), "the drag moved the cell");
    untouched(&h, &loaded, "table cell");
}

/// A struck sound, 0.5 s at 44.1 kHz, of a fixed pseudo-random sequence.
fn hit() -> Asset {
    let rate = 44_100;
    let mut x: u32 = 0x1234_5678;
    let samples = (0..rate / 2)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from(x >> 8) / f64::from(1u32 << 24) * 2.0 - 1.0;
            let decay = 1.0 - f64::from(i) / f64::from(rate / 2);
            (noise * decay * 20_000.0) as i16
        })
        .collect();
    Asset::from_pcm(rate, samples).unwrap()
}

/// The init patch with `attack1` playing [`hit`] from 60 ms.
fn attack_with_sound() -> Patch {
    let mut p = with_generator(ModuleKind::Attack, "attack1");
    let asset = hit();
    let asset_id = asset.id();
    enth_patch::apply_all(
        &mut p,
        &[
            Op::SetAsset {
                id: asset_id,
                asset: Some(Arc::new(asset)),
            },
            Op::UseAsset {
                module: id("attack1"),
                asset: Some(asset_id),
            },
            Op::SetParam {
                addr: addr("attack1.start"),
                value: 60.0,
            },
        ],
    )
    .unwrap();
    p
}

#[test]
fn f9_a_marker_drag_ends_when_the_host_loads_another_patch() {
    let a = attack_with_sound();
    let b = other(&a, &[("attack1.start", 100.0)]);
    let mut h = editor(a.clone());
    let (during, loaded) = drag_across_load(&mut h, "attack1.start", vec2(8.0, 0.0), &b);
    assert_ne!(
        during,
        value(&a, "attack1.start"),
        "the drag moved the marker"
    );
    untouched(&h, &loaded, "marker");
}

/// The review's case: a `pad` stroke's structural edits are held until the release (lane UIB); the host loads a
/// patch with a `pad1` of its own meanwhile.
#[test]
fn f9_a_held_pad_stroke_is_dropped_when_the_host_loads_another_patch() {
    let a = with_generator(ModuleKind::Pad, "pad1");
    let b = other(&a, &[("pad1.a4", -40.0)]);
    let mut h = editor(a.clone());
    let (during, loaded) = drag_across_load(&mut h, "pad1.a4", vec2(0.0, -2.0), &b);
    assert_eq!(during, value(&a, "pad1.a4"), "held until the release");
    untouched(&h, &loaded, "pad stroke");
}

/// An editor preset load in the middle of a held stroke ends the stroke first: its held edits land in the patch they
/// were made on, as its own undo step, before the load's.
#[test]
fn f9_an_editor_preset_load_ends_a_held_stroke_first() {
    let a = with_generator(ModuleKind::Pad, "pad1");
    let b = other(&a, &[("pad1.a4", -40.0)]);
    let mut store = MemStore::with_factory(Vec::new());
    store.put_user("Mine/Other", &b.to_json());
    let mut ed = Editor::new(&Theme::dark());
    ed.presets_mut().set_store(Box::new(store));
    let mut h = editor_with(ed, a.clone());
    let from = control_at(&h, "pad1.a4").center();
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    for i in 1..=3 {
        h.hover_at(from + vec2(0.0, -2.0 * i as f32));
        h.step();
    }
    let app = h.state_mut();
    app.editor.apply(
        &mut app.session,
        vec![Intent::Preset(PresetIntent::Load {
            key: PresetKey::user("Mine/Other"),
            close: false,
        })],
        true,
    );
    let loaded = app.session.patch().to_json();
    for i in 4..=6 {
        h.hover_at(from + vec2(0.0, -2.0 * i as f32));
        h.step();
    }
    h.drop_at(from + vec2(0.0, -12.0));
    h.run_steps(3);
    let app = h.state_mut();
    assert_eq!(
        app.session.patch().to_json(),
        loaded,
        "the preset, as loaded"
    );
    assert!(!app.session.status().gesture_open);
    assert!(app.session.undo().unwrap(), "the load's step");
    let stroked = app.session.patch().clone();
    assert_ne!(
        value(&stroked, "pad1.a4"),
        value(&a, "pad1.a4"),
        "the stroke landed in the patch it was made on"
    );
    assert!(app.session.undo().unwrap(), "the stroke's step");
    assert_eq!(app.session.patch().to_json(), a.to_json());
}

/// Right-clicks `at` and clicks the menu item `item`.
fn menu(h: &mut Harness<'_, App>, at: Pos2, item: &str) {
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

#[test]
fn f9_a_value_being_typed_is_dropped_when_the_host_loads_another_patch() {
    let a = common::patches::p1_default();
    let b = other(&a, &[("filter1.cutoff", 3000.0)]);
    let mut h = editor(a);
    let at = control_at(&h, "filter1.cutoff").center();
    menu(&mut h, at, "Type value…");
    h.get_by_label("Cutoff value").type_text("500");
    h.step();
    let loaded = host_load(&mut h, &b);
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
    untouched(&h, &loaded, "typed value");
    assert!(
        h.query_by_label("Cutoff value").is_none(),
        "the field closed"
    );
}

#[test]
fn f9_a_name_being_typed_is_dropped_when_the_host_loads_another_patch() {
    let a = Patch::init();
    let b = other(&a, &[("osc1.level", 50.0)]);
    let mut h = editor(a);
    h.get_by_label("Osc 1 menu").click();
    h.run_steps(2);
    h.get_by_label("Rename…").click();
    h.run_steps(3);
    h.get_by_label("Osc 1 name").type_text("Body");
    h.step();
    let loaded = host_load(&mut h, &b);
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
    untouched(&h, &loaded, "typed name");
    assert!(h.query_by_label("Osc 1 name").is_none(), "the field closed");
}

#[test]
fn f9_a_source_drag_ends_when_the_host_loads_another_patch() {
    let a = common::patches::p1_default();
    let b = other(&a, &[("filter1.cutoff", 3000.0)]);
    let mut h = editor(a);
    let from = h
        .get_by_role_and_label(Role::Button, "Env 2")
        .rect()
        .center();
    let to = control_at(&h, "osc1.level").center();
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for i in 1..=4 {
        h.hover_at(from + (to - from) * i as f32 / 8.0);
        h.step();
    }
    let loaded = host_load(&mut h, &b);
    for i in 5..=8 {
        h.hover_at(from + (to - from) * i as f32 / 8.0);
        h.step();
    }
    h.step();
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    untouched(&h, &loaded, "source drag");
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

/// Holds the jobs until the test lets them run.
#[derive(Default)]
struct Later {
    jobs: Vec<(Ticket, enth_import::Job)>,
    release: Arc<AtomicBool>,
}

impl SoundReader for Later {
    fn start(&mut self, ticket: Ticket, job: enth_import::Job) {
        self.jobs.push((ticket, job));
    }

    fn finished(&mut self) -> Vec<(Ticket, Result<enth_import::Read, enth_import::ImportError>)> {
        if !self.release.load(Ordering::Acquire) {
            return Vec::new();
        }
        std::mem::take(&mut self.jobs)
            .into_iter()
            .map(|(t, job)| (t, enth_import::run(&job, &|| false)))
            .collect()
    }
}

/// A 16-bit mono WAV of a short decaying burst at 48 kHz.
fn write_wav(path: &Path) {
    let rate: u32 = 48_000;
    let mut x: u32 = 12345;
    let samples: Vec<i16> = (0..4800)
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from((x >> 16) as u16 as i16) / 32768.0;
            (noise * (-f64::from(i) / 800.0).exp() * 24_000.0) as i16
        })
        .collect();
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + samples.len() * 2);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in &samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// A file dropped on `attack1` is read on the shell's thread; the host loads another patch with an `attack1` before
/// the result comes: the result is not stored in it.
#[test]
fn f9_a_file_read_for_one_patch_is_not_stored_in_another() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fxc-guards");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("click.wav");
    write_wav(&wav);
    let a = with_generator(ModuleKind::Attack, "attack1");
    let b = other(&a, &[("osc1.level", 50.0)]);
    let mut h = editor(a);
    let later = Later::default();
    let release = Arc::clone(&later.release);
    h.state_mut()
        .editor
        .sounds_mut()
        .set_reader(Box::new(later));
    h.run_steps(2);
    let at = h
        .get_by_label(&area_label("Attack 1", Target::Sound))
        .rect()
        .center();
    h.hover_at(at);
    h.step();
    h.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some(wav.clone()),
        ..Default::default()
    });
    h.step();
    h.input_mut().hovered_files.clear();
    h.input_mut().dropped_files.push(Arc::new(Dropped(wav)));
    h.run_steps(3);
    assert!(h.state().editor.sounds().busy(), "reading");
    let loaded = host_load(&mut h, &b);
    release.store(true, Ordering::Release);
    h.run_steps(4);
    untouched(&h, &loaded, "file drop");
}
