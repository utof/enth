//! The Ear header hook and lane SKE's minimal Ear panel (F2e; lane EUI builds the view): with the `ear` feature on, the
//! header draws one **Ear** button when the shell says the ear games are available, and draws exactly as before when it
//! does not; the click toggles the panel. kittest drives every control by its accessibility label over a real
//! `Session`, the way the plugin's glue does each frame (`Editor::set_ear`, the frame, `Editor::apply_ear`); the game
//! worker is played by the test between frames with the real generators (`enth_challenge::ear::question`).
//!
//! What is checked: a whole run of Spot the change and of Interval stacks by label (start, play, answer, the answer
//! shown, next, done, close); the key is on screen only after the answer; a clip plays only on a click; the level
//! stepper; the Ear and Create columns are exclusive; an idle panel asks for no frames; and the REAPER `ear`
//! scenario's click points hit their controls.
#![cfg(feature = "ear")]

mod common;

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use enth_ui::Theme;
use enth_ui::editor::cards::{Intent, Intents};
use enth_ui::editor::ear::HeaderEar;
use enth_ui::editor::regions::{Header, HeaderView};

/// The header band alone, over a view, and the intents its frames pushed.
struct App {
    theme: Theme,
    view: HeaderView,
    out: Intents,
}

fn harness(view: HeaderView) -> Harness<'static, App> {
    let theme = Theme::dark();
    let app = App {
        theme: theme.clone(),
        view,
        out: Intents::default(),
    };
    Harness::builder()
        .with_size(vec2(theme.size.window.default.x, theme.size.bar.header))
        .with_pixels_per_point(1.0)
        .with_context_setup(move |ctx| theme.apply(ctx))
        .build_ui_state(
            |ui, app: &mut App| {
                let rect = ui.max_rect();
                Header::new(&app.theme, &app.view).show(ui, rect, &mut app.out);
            },
            app,
        )
}

#[test]
fn the_header_has_no_ear_entry_until_the_shell_says_the_games_are_available() {
    let mut h = harness(HeaderView::default());
    h.run();
    assert!(h.query_by_label("Ear").is_none());
    assert!(h.state().out.is_empty());
}

#[test]
fn a_click_on_the_ear_entry_toggles_the_panel() {
    let view = HeaderView {
        ear: HeaderEar { available: true },
        ..HeaderView::default()
    };
    let mut h = harness(view);
    h.run();
    h.get_by_label("Ear").click();
    h.run();
    assert_eq!(
        h.state().out.as_slice(),
        [Intent::Ear(enth_ui::editor::ear::EarIntent::Toggle)]
    );
}

mod panel {
    use std::time::Duration;

    use egui::{UiBuilder, ViewportId};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use enth_challenge::ear::question::questions_at;
    use enth_challenge::ear::scorers::EarKey;
    use enth_session::Session;
    use enth_session::ear::{EarEdit, EarExample, EarPhase, EarPost, EarQuestion, EarRequest};
    use enth_session::game::EditorView;
    use enth_ui::Theme;
    use enth_ui::editor::Editor;
    use enth_ui::editor::ear::{EarGame, ShellEar};

    /// The editor, its session, and what the shell would do between frames.
    struct App {
        theme: Theme,
        editor: Editor,
        session: Session,
        now: u64,
        /// The shell plays ear games (calls `set_ear` every frame), as the plugin with its `ear` feature does.
        ears: bool,
        said: Option<String>,
        /// The clips the frames asked the shell to play (question, clip), in order, and the stops.
        plays: Vec<(u32, usize)>,
        stops: u32,
    }

    fn games() -> Vec<EarGame> {
        vec![
            EarGame {
                id: 1,
                generator: 1,
                title: "Spot the change".to_owned(),
                levels: 7,
                items: 3,
            },
            EarGame {
                id: 5,
                generator: 1,
                title: "Interval stacks".to_owned(),
                levels: 10,
                items: 3,
            },
        ]
    }

    fn app(ears: bool) -> App {
        let theme = Theme::dark();
        #[allow(unused_mut, reason = "set up only with the learn feature")]
        let mut editor = Editor::new(&theme);
        // As the plugin's glue does at every open (`Glue::set_lessons`): a library with a pack, so the header has its
        // **Learn** entry where the plugin's has it (the REAPER scenario's Ear point counts on it).
        #[cfg(feature = "learn")]
        {
            let mut store = enth_learn::store::MemStore::new();
            store.insert(
                enth_learn::store::Origin::Bundled,
                "example.enthpack",
                enth_learn::store::PackSource::Archive(
                    include_bytes!("../../enth-plugin/packs/example.enthpack").to_vec(),
                ),
            );
            editor.set_library(
                &enth_learn::store::load_library(&mut store),
                enth_learn::Progress::new(),
            );
        }
        App {
            editor,
            theme,
            session: Session::new(super::common::patches::p1_default()),
            now: 0,
            ears,
            said: None,
            plays: Vec::new(),
            stops: 0,
        }
    }

    /// The shell's prepare job, synchronously: the real generators, one button per clip.
    fn prepare(plan: &enth_session::ear::EarPlan) -> EarPost {
        let questions = questions_at(&plan.spec, plan.first).unwrap();
        EarPost::Ready {
            questions: questions
                .iter()
                .map(|q| {
                    let EarKey::Choice { index, .. } = &q.key else {
                        panic!("a choice game")
                    };
                    let clips: Vec<&str> = if q.clips.len() == 1 {
                        vec!["Play"]
                    } else {
                        vec!["A", "B"]
                    };
                    EarQuestion::choice(
                        q.skill.clone().unwrap_or_default(),
                        q.options.iter().map(|o| o.label.clone()).collect(),
                        *index,
                    )
                    .with_examples(clips.into_iter().map(EarExample::open).collect())
                })
                .collect(),
        }
    }

    fn harness(app: App) -> Harness<'static, App> {
        let theme = app.theme.clone();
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
                    app.now += 16;
                    app.session.game_tick(app.now, EditorView::Visible);
                    // As the plugin's glue does: with a round view the header draws the Recreate bar, which is where
                    // the REAPER scenario finds the header's entries.
                    #[cfg(feature = "recreate")]
                    app.editor
                        .set_round(enth_session::game::GameEdit::round(&app.session));
                    if app.ears {
                        app.editor.set_ear(
                            EarEdit::ear(&app.session),
                            ShellEar {
                                games: games(),
                                said: app.said.clone(),
                            },
                        );
                    }
                    app.editor
                        .frame(&mut root, &app.theme, &mut app.session, down);
                    if app.ears {
                        app.editor.apply_ear(&mut app.session, app.now, 42);
                    }
                    app.session.drain_requests().for_each(drop);
                    // The worker, between frames.
                    let requests: Vec<EarRequest> = app.session.drain_ear_requests().collect();
                    for request in requests {
                        match request {
                            EarRequest::Prepare(job) => {
                                let _ = app.session.ear_post(job.id, prepare(&job.plan));
                            }
                            EarRequest::Play { item, example, .. } => {
                                app.plays.push((item, example));
                            }
                            EarRequest::Stop => app.stops += 1,
                            _ => {}
                        }
                    }
                },
                app,
            )
    }

    fn click(h: &mut Harness<'_, App>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(3);
    }

    fn enabled(h: &Harness<'_, App>, label: &str) -> bool {
        !h.get_by_label(label).accesskit_node().is_disabled()
    }

    /// The open question's options and, once answered, its key.
    fn question(h: &Harness<'_, App>) -> (Vec<String>, Option<u8>) {
        let q = h.state().session.ear().unwrap().question.unwrap();
        let key = q.key.map(|k| match k {
            enth_session::ear::EarKey::Choice(i) => i,
            _ => panic!("a choice key"),
        });
        (q.options, key)
    }

    #[test]
    fn nothing_changes_until_a_shell_says_the_ear_games_are_available() {
        let mut h = harness(app(false));
        h.run_steps(3);
        assert!(h.query_by_label("Ear").is_none());
        assert!(h.query_by_label("Close ear panel").is_none());
    }

    #[test]
    fn ear_opens_the_panel_and_the_cross_closes_it() {
        let mut h = harness(app(true));
        h.run_steps(3);
        assert!(h.query_by_label("Close ear panel").is_none());
        click(&mut h, "Ear");
        assert!(h.state().editor.ear().panel_open());
        for label in ["Start Spot the change", "Start Interval stacks", "Level 1"] {
            assert!(h.query_by_label(label).is_some(), "{label}");
        }
        assert!(!enabled(&h, "Easier level"));
        click(&mut h, "Close ear panel");
        assert!(!h.state().editor.ear().panel_open());
        assert!(h.query_by_label("Start Spot the change").is_none());
    }

    /// A whole run by label: `clips` are the clip buttons' names.
    fn play_a_run(start: &str, clips: &[&str]) {
        let mut h = harness(app(true));
        h.run_steps(3);
        click(&mut h, "Ear");
        click(&mut h, start);
        h.run_steps(3);
        assert_eq!(h.state().session.ear().unwrap().phase, EarPhase::Asking);
        assert!(
            h.state().plays.is_empty(),
            "nothing plays unless a button is pressed"
        );
        let mut right = 0;
        for item in 0..3u32 {
            assert!(
                h.query_by_label(&format!("Question {} of 3, level 1", item + 1))
                    .is_some(),
                "question {item}"
            );
            let (options, key) = question(&h);
            assert_eq!(key, None, "the key is hidden while the question is open");
            assert!(h.query_by_label("Next question").is_none());
            for (i, clip) in clips.iter().enumerate() {
                click(&mut h, clip);
                assert_eq!(h.state().plays.last(), Some(&(item, i)));
            }
            click(&mut h, "Stop playing");
            // Answer with the first option.
            click(&mut h, &format!("Answer {}", options[0]));
            let (_, key) = question(&h);
            let key = key.expect("the key opens with the answer");
            right += u32::from(key == 0);
            let glyph = if key == 0 { "✓" } else { "~" };
            let said = format!("{glyph} It was {}", options[usize::from(key)]);
            assert!(h.query_by_label(&said).is_some(), "{said}");
            for option in &options {
                assert!(
                    !enabled(&h, &format!("Answer {option}")),
                    "the first answer stands"
                );
            }
            // The replay stays open after the answer.
            click(&mut h, clips[0]);
            assert_eq!(h.state().plays.last(), Some(&(item, 0)));
            click(&mut h, "Next question");
        }
        let done = format!("Done: {right} of 3 right");
        assert!(h.query_by_label(&done).is_some(), "{done}");
        assert_eq!(h.state().session.ear().unwrap().phase, EarPhase::Done);
        assert_eq!(
            h.state().stops,
            3 + 3,
            "a Stop click and each Next stop the clip"
        );
        click(&mut h, "Close game");
        assert!(h.state().session.ear().is_none());
        assert!(h.query_by_label(start).is_some(), "the game list is back");
    }

    #[test]
    fn spot_the_change_plays_by_label() {
        play_a_run("Start Spot the change", &["Play A", "Play B"]);
    }

    #[test]
    fn interval_stacks_plays_by_label() {
        play_a_run("Start Interval stacks", &["Play clip"]);
    }

    #[test]
    fn the_level_stepper_sets_the_level_a_run_starts_at() {
        let mut h = harness(app(true));
        h.run_steps(3);
        click(&mut h, "Ear");
        for _ in 0..8 {
            click(&mut h, "Harder level");
        }
        assert!(h.query_by_label("Level 9").is_some());
        // Spot the change has seven levels: a level above the last starts at the last.
        click(&mut h, "Start Spot the change");
        assert_eq!(h.state().session.ear().unwrap().plan.spec.level, 7);
        click(&mut h, "Close game");
        click(&mut h, "Start Interval stacks");
        let plan = h.state().session.ear().unwrap().plan;
        assert_eq!(
            (plan.spec.game, plan.spec.level, plan.spec.count),
            (5, 9, 3)
        );
        assert_eq!(plan.spec.seed, 42, "the shell's seed");
    }

    #[test]
    fn what_the_shell_said_is_on_the_panel() {
        let mut a = app(true);
        a.said = Some("End your round first".to_owned());
        let mut h = harness(a);
        h.run_steps(3);
        click(&mut h, "Ear");
        assert!(h.query_by_label("✗ End your round first").is_some());
    }

    /// **0 idle frames**: the panel open on the game list, on a question, on an answer and at the end asks for no
    /// repaint once input stops.
    #[test]
    fn an_idle_ear_panel_asks_for_no_frames() {
        let mut h = harness(app(true));
        h.run_steps(3);
        click(&mut h, "Ear");
        let idle = |h: &mut Harness<'_, App>, what: &str| {
            h.key_press(egui::Key::Escape);
            h.run_steps(10);
            for n in 0..4 {
                h.step();
                let delay = h.output().viewport_output[&ViewportId::ROOT].repaint_delay;
                assert_eq!(
                    delay,
                    Duration::MAX,
                    "{what}: frame {n} asked for a repaint"
                );
            }
        };
        idle(&mut h, "the game list");
        click(&mut h, "Start Interval stacks");
        idle(&mut h, "an open question");
        click(&mut h, "Play clip");
        idle(&mut h, "a clip playing");
        for _ in 0..3 {
            let (options, _) = question(&h);
            click(&mut h, &format!("Answer {}", options[0]));
            idle(&mut h, "an answered question");
            click(&mut h, "Next question");
        }
        idle(&mut h, "a finished run");
    }

    /// The Ear and Create columns are exclusive: the one that opens closes the other.
    #[cfg(feature = "create")]
    #[test]
    fn the_ear_and_create_columns_are_exclusive() {
        let mut h = harness(app(true));
        h.state_mut().editor.set_create(None);
        h.run_steps(3);
        // The test's frame does not call `set_create`, so say so once more each time the state is read.
        click(&mut h, "Create");
        assert!(h.state().editor.create().panel_open());
        click(&mut h, "Ear");
        assert!(h.state().editor.ear().panel_open());
        assert!(!h.state().editor.create().panel_open());
        click(&mut h, "Create");
        assert!(h.state().editor.create().panel_open());
        assert!(!h.state().editor.ear().panel_open());
    }

    /// The REAPER `ear` scenario clicks these points (offsets into the plugin's window at 1200 x 800, layout "lanes"):
    /// `xtask/reaper/ear.lua`'s `POINTS` must change with them.
    #[test]
    fn reaper_points_hit_their_ear_controls() {
        const EAR: (f32, f32) = (490.0, 28.0);
        const EAR_BESIDE_CREATE: (f32, f32) = (429.0, 28.0);
        const SPOT: (f32, f32) = (900.0, 132.0);
        const STACKS: (f32, f32) = (900.0, 160.0);
        const HARDER: (f32, f32) = (946.0, 104.0);
        const CLOSE_GAME: (f32, f32) = (1140.0, 104.0);
        const PLAY_FIRST: (f32, f32) = (875.0, 132.0);
        const PLAY_B: (f32, f32) = (925.0, 132.0);
        const STOP_TWO: (f32, f32) = (980.0, 132.0);
        const OPTION_FIRST: (f32, f32) = (872.0, 160.0);
        const NEXT: (f32, f32) = (880.0, 205.0);
        let mut wrong = Vec::new();
        let mut hits = |h: &Harness<'_, App>, label: &str, (x, y): (f32, f32)| {
            let rect = h.get_by_label(label).rect();
            if !rect.contains(egui::pos2(x, y)) {
                wrong.push(format!("{label} is at {rect:?}, not under ({x}, {y})"));
            }
        };
        // With the Create entry in the header too (a bundle built with `create`), Ear sits further left.
        #[cfg(feature = "create")]
        {
            let mut h = harness(app(true));
            h.state_mut().editor.set_create(None);
            h.run_steps(3);
            hits(&h, "Ear", EAR_BESIDE_CREATE);
            // At 1200 px the header's right-hand row now reaches the preset entries: Ear's left part lies under
            // **Save** (reported to lanes EUI and INT4). The point is in the part that is Ear's alone.
            let save = h.get_by_label("Save").rect();
            assert!(!save.contains(egui::pos2(EAR_BESIDE_CREATE.0, EAR_BESIDE_CREATE.1)));
        }
        let mut h = harness(app(true));
        h.run_steps(3);
        assert!(h.query_by_label("Learn").is_some() && h.query_by_label("Recreate").is_some());
        hits(&h, "Ear", EAR);
        click(&mut h, "Ear");
        hits(&h, "Start Spot the change", SPOT);
        hits(&h, "Start Interval stacks", STACKS);
        hits(&h, "Harder level", HARDER);
        // Interval stacks: one clip, the options in a row.
        click(&mut h, "Start Interval stacks");
        hits(&h, "Close game", CLOSE_GAME);
        hits(&h, "Play clip", PLAY_FIRST);
        let (options, _) = question(&h);
        hits(&h, &format!("Answer {}", options[0]), OPTION_FIRST);
        click(&mut h, &format!("Answer {}", options[0]));
        hits(&h, "Next question", NEXT);
        click(&mut h, "Close game");
        // Spot the change: A and B, then Stop; the first option and Next where Interval stacks has them.
        click(&mut h, "Start Spot the change");
        hits(&h, "Play A", PLAY_FIRST);
        hits(&h, "Play B", PLAY_B);
        hits(&h, "Stop playing", STOP_TWO);
        let (options, _) = question(&h);
        hits(&h, &format!("Answer {}", options[0]), OPTION_FIRST);
        click(&mut h, &format!("Answer {}", options[0]));
        hits(&h, "Next question", NEXT);
        assert!(
            wrong.is_empty(),
            "update ear.lua's POINTS and these:\n{}",
            wrong.join("\n")
        );
    }
}
