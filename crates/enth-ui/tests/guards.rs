//! Lane FXC (review 2's F8): what may reach the patch while the editor runs.
//!
//! - **F8.** The 13 hidden module kinds never reach a Recreate round, a duel or a lesson: a preset holding one is
//!   refused wherever the editor is restricted (Recreate mode before a round too), and the session refuses it on its
//!   own while a round or a lesson is live, whichever way it comes (`enth-session`'s `tests/game.rs` and
//!   `tests/learn.rs` hold the session's half: preset loads, host state loads, edits).

use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Op, ParamAddr, Patch};
use enth_session::{MemStore, PresetKey, Session};
use enth_ui::Theme;
use enth_ui::editor::Editor;
use enth_ui::editor::browser::PresetIntent;
use enth_ui::editor::cards::Intent;

fn id(s: &str) -> ModuleId {
    ModuleId::new(s).unwrap()
}

fn addr(s: &str) -> ParamAddr {
    s.parse().unwrap()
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
