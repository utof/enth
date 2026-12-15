//! The waveform body of `attack` and `grain` (lane UIC, `editor/cards/bodies/waveform.rs`): snapshots of each card
//! with a sound (layout 1's theme, the dense one, "More" open, a file hovering over it, no sound, its data missing), the
//! markers' edits through the real editor and session (a drag is one undo step, a typed value is one), the overlays (a
//! locked marker takes no drag, a hidden one is not drawn), every parameter drawn once, and the peaks computed once per
//! sound and width, not each frame.
//!
//! The sounds are synthesised here ([`hit`], [`texture`]); nothing recorded is committed.

mod common;

use std::sync::Arc;

use egui::{Pos2, Rect, Ui, UiBuilder, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::{Harness, SnapshotResults};
use enth_patch::asset::Asset;
use enth_patch::{ModuleId, ModuleInstance, ModuleKind, Op, ParamAddr, Patch};
use enth_session::Session;
use enth_ui::Theme;
use enth_ui::editor::Editor;
use enth_ui::editor::cards::view::{CardView, Note};
use enth_ui::editor::cards::{Card, Intent, Intents, bodies, ids};
use enth_ui::editor::overlay::Emphasis;
use enth_ui::editor::sounds::{FileState, SoundReader, Sounds, Target, Ticket, area_label};

/// The width layout 1 gives a generator strip at the default window (1200 × 800), as tests/bodies.rs draws it.
const STRIP_WIDTH: f32 = 728.0;

fn id(s: &str) -> ModuleId {
    ModuleId::new(s).unwrap()
}

fn addr(s: &str) -> ParamAddr {
    s.parse().unwrap()
}

/// A struck sound, 1.2 s at 44.1 kHz: a burst of a fixed pseudo-random sequence that dies in tens of ms over a 180 Hz
/// tone that dies in a few hundred.
fn hit() -> (u32, Vec<i16>) {
    let rate = 44_100;
    let mut x: u32 = 0x1234_5678;
    let samples = (0..(rate * 12 / 10))
        .map(|i| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from(x >> 8) / f64::from(1u32 << 24) * 2.0 - 1.0;
            let t = f64::from(i) / f64::from(rate);
            let tone = (std::f64::consts::TAU * 180.0 * t).sin();
            let s = 0.8 * (-t / 0.03).exp() * noise + 0.5 * (-t / 0.35).exp() * tone;
            (s * 32_767.0) as i16
        })
        .collect();
    (rate, samples)
}

/// A texture, 1.6 s at 48 kHz: a 330 Hz tone that swells and fades, with a 3 Hz tremolo.
fn texture() -> (u32, Vec<i16>) {
    let rate = 48_000;
    let n = rate * 16 / 10;
    let samples = (0..n)
        .map(|i| {
            let t = f64::from(i) / f64::from(rate);
            let swell = (std::f64::consts::PI * f64::from(i) / f64::from(n))
                .sin()
                .powi(2);
            let tremolo = 1.0 + 0.5 * (std::f64::consts::TAU * 3.0 * t).sin();
            let s = 0.6 * swell * tremolo / 1.5 * (std::f64::consts::TAU * 330.0 * t).sin();
            (s * 32_767.0) as i16
        })
        .collect();
    (rate, samples)
}

/// Sets `key` of `m` to `value`.
fn set(m: &mut ModuleInstance, key: &str, value: f32) {
    let i = m
        .kind
        .spec()
        .params
        .iter()
        .position(|s| s.key == key)
        .unwrap_or_else(|| panic!("{:?} has no {key}", m.kind));
    m.values[i] = value;
}

/// Gives `module` the sound `(rate, samples)`, named `name`, through the ops `enth asset add` applies.
fn give(patch: &mut Patch, module: &str, (rate, samples): (u32, Vec<i16>), name: &str) {
    let mut asset = Asset::from_pcm(rate, samples).unwrap();
    asset.name = Some(name.to_owned());
    let asset_id = asset.id();
    enth_patch::apply_all(
        patch,
        &[
            Op::SetAsset {
                id: asset_id,
                asset: Some(Arc::new(asset)),
            },
            Op::UseAsset {
                module: id(module),
                asset: Some(asset_id),
            },
        ],
    )
    .unwrap();
}

/// The init patch with `attack1` (start 60 ms, length 400 ms, fade 150 ms) and `grain1` (position 35 %, spread 12 %,
/// grains of 150 ms), each with its sound ([`hit`], [`texture`]) when `sounds`.
fn fixture(sounds: bool) -> Patch {
    let mut patch = Patch::init();
    let mut attack = ModuleInstance::new(id("attack1"), ModuleKind::Attack);
    for (key, value) in [("start", 60.0), ("length", 400.0), ("fade", 150.0)] {
        set(&mut attack, key, value);
    }
    let mut grain = ModuleInstance::new(id("grain1"), ModuleKind::Grain);
    for (key, value) in [
        ("position", 35.0),
        ("position_spread", 12.0),
        ("length", 150.0),
    ] {
        set(&mut grain, key, value);
    }
    patch.generators = vec![attack, grain];
    if sounds {
        give(&mut patch, "attack1", hit(), "hit.wav");
        give(&mut patch, "grain1", texture(), "texture.wav");
    }
    patch
}

fn module_view(patch: &Patch, module: &str) -> CardView {
    let (_, m) = patch.find(&id(module)).unwrap();
    CardView::module(patch, m)
}

fn value(patch: &Patch, a: &str) -> f32 {
    patch.value(&addr(a)).unwrap()
}

/// A reader that is there (so the cards are drop areas) and never runs: the snapshots drop nothing.
struct Idle;

impl SoundReader for Idle {
    fn start(&mut self, _: Ticket, _: enth_import::Job) {}

    fn finished(&mut self) -> Vec<(Ticket, Result<enth_import::Read, enth_import::ImportError>)> {
        Vec::new()
    }
}

/// One card drawn alone as a strip, as the editor draws it: its file state there, and egui's hovered files read each
/// frame (so a file hovering over it lights its drop area).
struct Alone {
    view: CardView,
    sounds: Sounds,
    hovered: Option<enth_ui::editor::cards::Hovered>,
}

fn alone(view: CardView) -> Harness<'static, Alone> {
    let t = Theme::dark();
    let t = if view.dense { t.dense() } else { t };
    let theme = t.clone();
    let mut sounds = Sounds::default();
    sounds.set_reader(Box::new(Idle));
    common::harness(
        &t,
        vec2(STRIP_WIDTH + 2.0 * t.space.gap, 600.0),
        move |ui: &mut Ui, state: &mut Alone| {
            state.sounds.begin_frame(ui.ctx());
            let mut view = state.view.clone();
            view.file = Some(FileState::default());
            egui::Frame::new()
                .fill(theme.color.surface.background)
                .inner_margin(theme.space.gap)
                .show(ui, |ui| {
                    let mut out = Intents::default();
                    ui.set_width(STRIP_WIDTH);
                    Card::new(&theme, &view).strip().show(ui, &mut out);
                    state.hovered = out.hovered;
                });
        },
        Alone {
            view,
            sounds,
            hovered: None,
        },
    )
}

/// Each card with its sound, in layout 1 and the dense layout, with "More" open, with a file hovering over it, without
/// a sound and with its data missing.
#[test]
fn waveform_snapshots() {
    let mut results = SnapshotResults::new();
    let patch = fixture(true);
    for module in ["attack1", "grain1"] {
        let kind = module.trim_end_matches('1');
        let view = module_view(&patch, module);
        let mut cases = vec![
            (format!("body_{kind}"), view.clone()),
            (format!("body_{kind}_more"), view.clone().with_more(true)),
        ];
        let mut dense = view.clone();
        dense.dense = true;
        cases.push((format!("body_{kind}_dense"), dense));
        for (name, view) in cases {
            let mut h = alone(view);
            h.run();
            h.fit_contents();
            h.snapshot(&name);
            results.extend_harness(&mut h);
        }
    }
    // A file hovering over the attack's sound: its drop area lit, the status line says what a drop does.
    let mut h = alone(module_view(&patch, "attack1"));
    h.run_steps(2);
    let at = h
        .get_by_label(&area_label("Attack 1", Target::Sound))
        .rect()
        .center();
    h.hover_at(at);
    h.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some("hit.wav".into()),
        ..Default::default()
    });
    h.run_steps(1);
    h.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some("hit.wav".into()),
        ..Default::default()
    });
    h.step();
    let hovered = h.state().hovered.clone().expect("a reading");
    assert_eq!(hovered.modulation, "Drop to store this sound");
    h.input_mut().hovered_files.push(egui::HoveredFile {
        path: Some("hit.wav".into()),
        ..Default::default()
    });
    h.fit_contents();
    h.snapshot("body_attack_drop");
    results.extend_harness(&mut h);
    // No sound: the note in its place, the markers' parameters as knobs. Data missing: the reference's note.
    let empty = fixture(false);
    let mut h = alone(module_view(&empty, "attack1"));
    h.run();
    h.fit_contents();
    h.snapshot("body_attack_no_sound");
    results.extend_harness(&mut h);
    let mut missing = patch.clone();
    let reference = Arc::new(patch.assets.of(&id("grain1")).unwrap().stripped());
    missing.assets.entries.insert(reference.id(), reference);
    let view = module_view(&missing, "grain1");
    assert_eq!(view.note, Some(Note::SoundMissing));
    let mut h = alone(view);
    h.run();
    h.fit_contents();
    h.snapshot("body_grain_missing");
    results.extend_harness(&mut h);
    results.unwrap();
}

/// The editor and a session on a patch, as the plugin draws them.
struct App {
    theme: Theme,
    editor: Editor,
    session: Session,
}

fn editor(patch: Patch) -> Harness<'static, App> {
    let theme = Theme::dark();
    let app = App {
        editor: Editor::new(&theme),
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
                app.editor
                    .frame(&mut root, &app.theme, &mut app.session, down);
                app.session.drain_requests();
            },
            app,
        )
}

/// Where the control of `a` is drawn.
fn control_at<S>(h: &Harness<'_, S>, a: &str) -> Rect {
    h.ctx
        .read_response(ids::param(&addr(a)))
        .unwrap_or_else(|| panic!("{a} is drawn"))
        .interact_rect
}

/// Presses at `from`, moves to `to` in `frames` equal steps (a frame each), releases there.
fn stroke<S>(h: &mut Harness<'_, S>, from: Pos2, to: Pos2, frames: usize) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for i in 1..=frames {
        h.hover_at(from + (to - from) * i as f32 / frames as f32);
        h.step();
    }
    h.drop_at(to);
    h.step();
    h.step();
}

/// Points per second of `module`'s sound in the editor: from two of its markers, `a` and `b`, `seconds` apart.
fn points_per_second(h: &Harness<'_, App>, a: &str, b: &str, seconds: f32) -> f32 {
    (control_at(h, b).center().x - control_at(h, a).center().x) / seconds
}

#[test]
fn dragging_an_attacks_markers_moves_its_start_length_and_fade_one_undo_step_each() {
    let patch = fixture(true);
    let mut h = editor(patch.clone());
    h.run_steps(3);
    // start 60 ms, length 400 ms (ends at 0.46 s), fade 150 ms (ends at 0.61 s), at the sound's own speed.
    let per_s = points_per_second(&h, "attack1.start", "attack1.length", 0.4);
    let per_s_fade = points_per_second(&h, "attack1.length", "attack1.fade", 0.15);
    assert!((per_s - per_s_fade).abs() < 2.0, "{per_s} {per_s_fade}");
    // The start, 40 points later: the point grabbed stays under the pointer.
    let start = control_at(&h, "attack1.start").center();
    stroke(&mut h, start, start + vec2(40.0, 0.0), 4);
    let moved = value(h.state().session.patch(), "attack1.start");
    let want = 60.0 + 40.0 / per_s * 1000.0;
    assert!((moved - want).abs() < 1000.0 / per_s, "{moved} {want}");
    // One drag, one undo step.
    assert!(h.state_mut().session.undo().unwrap());
    assert_eq!(value(h.state().session.patch(), "attack1.start"), 60.0);
    // The fade, shorter.
    h.run_steps(2);
    let fade = control_at(&h, "attack1.fade").center();
    stroke(&mut h, fade, fade - vec2(per_s * 0.1, 0.0), 3);
    let fade_ms = value(h.state().session.patch(), "attack1.fade");
    assert!((fade_ms - 50.0).abs() < 2.0 * 1000.0 / per_s, "{fade_ms}");
    // The length, to the sound's end: the whole sound (the range's top).
    let length = control_at(&h, "attack1.length").center();
    stroke(&mut h, length, length + vec2(STRIP_WIDTH, 0.0), 4);
    assert_eq!(
        value(h.state().session.patch(), "attack1.length").to_bits(),
        enth_patch::catalogue::ATTACK_WHOLE_MS.to_bits()
    );
    // Each drag was its own undo step.
    let app = h.state_mut();
    assert!(app.session.undo().unwrap());
    assert_eq!(value(app.session.patch(), "attack1.length"), 400.0);
    assert!(app.session.undo().unwrap());
    assert!(enth_patch::canon::identical(&patch, app.session.patch()));
}

#[test]
fn dragging_a_grains_markers_moves_its_position_spread_and_size() {
    let patch = fixture(true);
    let mut h = editor(patch.clone());
    h.run_steps(3);
    // The sound is 1.6 s; a grain 0.15 s; the starts spread over the 1.45 s between.
    let pos = control_at(&h, "grain1.position").center();
    let spread = control_at(&h, "grain1.position_spread").center();
    let per_percent = (spread.x - pos.x) / 12.0;
    assert!(
        per_percent > 0.0,
        "the spread's right edge is dragged at 35 %"
    );
    stroke(&mut h, pos, pos + vec2(per_percent * 10.0, 0.0), 4);
    let moved = value(h.state().session.patch(), "grain1.position");
    assert!((moved - 45.0).abs() < 1.0 / per_percent + 0.01, "{moved}");
    h.run_steps(2);
    // The spread's edge, out to 20 %.
    let spread = control_at(&h, "grain1.position_spread").center();
    stroke(&mut h, spread, spread + vec2(per_percent * 8.0, 0.0), 4);
    let wide = value(h.state().session.patch(), "grain1.position_spread");
    assert!((wide - 20.0).abs() < 1.0 / per_percent + 0.01, "{wide}");
    h.run_steps(2);
    // The size: the end of a grain at the position (now 45 %), 0.1 s of the sound later. The position is a share of
    // the sound less a grain, so the longer grain also starts earlier: its end, 0.45 · (1.6 − g) + g, lands under the
    // pointer for g = (end − 0.45 · 1.6) / 0.55.
    let size = control_at(&h, "grain1.length").center();
    let per_s = per_percent * 100.0 / 1.45;
    let moved = value(h.state().session.patch(), "grain1.position") / 100.0;
    let end = moved * 1.45 + 0.15 + 0.1;
    stroke(&mut h, size, size + vec2(per_s * 0.1, 0.0), 4);
    let ms = value(h.state().session.patch(), "grain1.length");
    let want = (end - moved * 1.6) / (1.0 - moved) * 1000.0;
    assert!((ms - want).abs() < 4.0 * 1000.0 / per_s, "{ms} {want}");
    // Three drags, three undo steps.
    let app = h.state_mut();
    for _ in 0..3 {
        assert!(app.session.undo().unwrap());
    }
    assert!(enth_patch::canon::identical(&patch, app.session.patch()));
}

#[test]
fn a_marker_takes_a_typed_value_and_reads_on_the_status_line() {
    let mut h = editor(fixture(true));
    h.run_steps(3);
    let fade = control_at(&h, "attack1.fade").center();
    h.hover_at(fade);
    h.run_steps(2);
    let status = h
        .query_by_label_contains("Status: ")
        .and_then(|n| n.accesskit_node().label())
        .unwrap_or_default();
    assert!(status.contains("Attack 1"), "{status}");
    assert!(
        status.contains("Fade") && status.contains("150 ms"),
        "{status}"
    );
    // A double-click opens "Type value…".
    h.hover_at(fade);
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: fade,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }
    h.run_steps(3);
    h.get_by_label("Fade value").type_text("1.5 s");
    h.step();
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(value(h.state().session.patch(), "attack1.fade"), 1500.0);
    assert!(h.state_mut().session.undo().unwrap());
    assert_eq!(value(h.state().session.patch(), "attack1.fade"), 150.0);
}

/// One card drawn alone from a patch it edits through the intents' ops, with an overlay applied to its view.
struct Bench {
    patch: Patch,
    module: ModuleId,
    tweak: fn(&mut CardView),
    log: Vec<Intent>,
}

fn bench(patch: Patch, module: &str, tweak: fn(&mut CardView)) -> Harness<'static, Bench> {
    let t = Theme::dark();
    let theme = t.clone();
    Harness::builder()
        .with_size(vec2(STRIP_WIDTH + 2.0 * t.space.gap, 600.0))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(move |ctx| theme.apply(ctx))
        .build_ui_state(
            move |ui, b: &mut Bench| {
                let (_, m) = b.patch.find(&b.module).unwrap();
                let mut view = CardView::module(&b.patch, m);
                (b.tweak)(&mut view);
                let mut out = Intents::default();
                ui.set_width(STRIP_WIDTH);
                Card::new(&t, &view).strip().show(ui, &mut out);
                for intent in out {
                    for op in intent.ops(&b.patch) {
                        enth_patch::apply(&mut b.patch, op).expect("an intent's op applies");
                    }
                    b.log.push(intent);
                }
            },
            Bench {
                patch,
                module: id(module),
                tweak,
                log: Vec::new(),
            },
        )
}

fn param_mut<'v>(view: &'v mut CardView, key: &str) -> &'v mut enth_ui::editor::cards::ParamView {
    view.params.iter_mut().find(|p| p.spec.key == key).unwrap()
}

#[test]
fn a_locked_marker_takes_no_drag_and_a_hidden_one_is_not_drawn() {
    let patch = fixture(true);
    let mut h = bench(patch.clone(), "attack1", |view| {
        param_mut(view, "start").locked = true;
        param_mut(view, "fade").emphasis = Emphasis::Hidden;
    });
    h.run_steps(2);
    assert!(
        h.ctx
            .read_response(ids::param(&addr("attack1.fade")))
            .is_none()
    );
    let start = control_at(&h, "attack1.start").center();
    stroke(&mut h, start, start + vec2(60.0, 0.0), 4);
    assert!(
        !h.state()
            .log
            .iter()
            .any(|i| matches!(i, Intent::Set { .. })),
        "{:?}",
        h.state().log
    );
    assert_eq!(value(&h.state().patch, "attack1.start"), 60.0);
    // The length beside it still moves.
    let length = control_at(&h, "attack1.length").center();
    stroke(&mut h, length, length - vec2(30.0, 0.0), 3);
    assert!(value(&h.state().patch, "attack1.length") < 400.0);
}

/// Every parameter of each card with "More" open is drawn once, as its own control: with a sound (the markers) and
/// without (they are knobs).
#[test]
fn every_parameter_is_drawn_once_with_a_sound_and_without() {
    for sounds in [true, false] {
        let patch = fixture(sounds);
        for module in ["attack1", "grain1"] {
            let view = module_view(&patch, module).with_more(true);
            assert!(bodies::of(view.kind).is_some());
            let mut h = bench(patch.clone(), module, |view| view.more_open = true);
            h.run_steps(2);
            let missing: Vec<String> = view
                .params
                .iter()
                .filter(|p| h.ctx.read_response(ids::param(&p.addr)).is_none())
                .map(|p| p.addr.to_string())
                .collect();
            assert!(
                missing.is_empty(),
                "{module} (sounds {sounds}): {missing:?}"
            );
        }
    }
}

/// The peaks are computed once per sound and width, and kept: frames after the first compute none.
#[test]
fn the_peaks_are_computed_once_not_each_frame() {
    let mut h = editor(fixture(true));
    h.run_steps(3);
    let first = bodies::peaks_computed(&h.ctx);
    assert_eq!(first, 2, "one per card");
    let start = control_at(&h, "attack1.start").center();
    stroke(&mut h, start, start + vec2(30.0, 0.0), 5);
    h.run_steps(10);
    assert_eq!(bodies::peaks_computed(&h.ctx), first, "the same sounds");
}

/// No sound: the note where the sound would be, and the status line says how to store one.
#[test]
fn a_card_without_a_sound_says_so_and_how_to_store_one() {
    let mut h = alone(module_view(&fixture(false), "grain1"));
    h.run_steps(2);
    let at = h
        .get_by_label(&area_label("Grain 1", Target::Sound))
        .rect()
        .center();
    h.hover_at(at);
    h.run_steps(2);
    let hovered = h.state().hovered.clone().expect("a reading");
    assert_eq!(hovered.value, "No sound stored");
    assert!(
        hovered.modulation.contains("drop a sound file here"),
        "{}",
        hovered.modulation
    );
    assert!(
        hovered.modulation.contains("enth asset add"),
        "{}",
        hovered.modulation
    );
}

/// The fills' drop areas (lane UIC): a file hovering over a `spectrum`'s profile B, and over a `partials` table.
#[test]
fn fill_drop_snapshots() {
    let mut results = SnapshotResults::new();
    for (name, module, kind, title, target) in [
        (
            "body_spectrum_drop",
            "spectrum1",
            ModuleKind::Spectrum,
            "Spectrum 1",
            Target::Profile(true),
        ),
        (
            "body_partials_drop",
            "partials1",
            ModuleKind::Partials,
            "Partials 1",
            Target::Bank,
        ),
    ] {
        let mut patch = Patch::init();
        patch.generators = vec![ModuleInstance::new(id(module), kind)];
        let mut h = alone(module_view(&patch, module));
        h.run_steps(2);
        let at = h.get_by_label(&area_label(title, target)).rect().center();
        h.hover_at(at);
        for _ in 0..2 {
            h.input_mut().hovered_files.push(egui::HoveredFile {
                path: Some("tone.wav".into()),
                ..Default::default()
            });
            h.step();
        }
        let hovered = h.state().hovered.clone().expect("a reading");
        assert!(hovered.modulation.starts_with("Drop to"), "{hovered:?}");
        h.input_mut().hovered_files.push(egui::HoveredFile {
            path: Some("tone.wav".into()),
            ..Default::default()
        });
        h.fit_contents();
        h.snapshot(name);
        results.extend_harness(&mut h);
    }
    results.unwrap();
}
