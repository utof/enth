//! The Ear header hook and the Ear view (lane EUI; lane SKE's skeleton first): with the `ear` feature on, the header
//! draws one **Ear** button when the shell says the ear games are available, and draws exactly as before when it does
//! not; the click toggles the column. kittest drives every control by its accessibility label over a real `Session`,
//! the way the plugin's glue does each frame (`Editor::set_ear`, the frame, `Editor::apply_ear`,
//! `Editor::take_ear_records`); the game worker and the progress file are played by the test between frames, with the
//! real generators (`enth_challenge::ear::question`) and the real `enth_learn::Progress`.
//!
//! What is checked (the EUI row's acceptance, docs/phase-4.md):
//!
//! - **each round type by label:** label choice (Spot the change, Interval stacks), odd one out (Ear check), clip
//!   choice, the slider estimate, Match it; the key is on screen only after the answer; a clip plays only on a click;
//! - **the replay with the answer:** the words about the sound and the replay-only clips open with the answer;
//! - **a workout to its end:** "Done for today", the drills and the workout's end recorded, then **One more**;
//! - **thresholds per skill, the practised-days calendar, the warm-up after a break**;
//! - **the overflow report at 1200 x 800** in every state, and **0 idle frames**;
//! - the Ear and Create columns are exclusive, and the REAPER `ear` scenario's click points hit their controls.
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
    use std::sync::Arc;
    use std::time::Duration;

    use egui::{UiBuilder, ViewportId};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use enth_challenge::ear::question::questions_at;
    use enth_challenge::ear::scorers::EarKey;
    use enth_learn::Progress;
    use enth_learn::drill::{Answer, Drill, DrillSpec, Ladder, Unit};
    use enth_learn::review::{Day, Skill};
    use enth_session::Session;
    use enth_session::ear::{
        EarEdit, EarExample, EarPhase, EarPlan, EarPost, EarQuestion, EarRequest, EarSlider,
        ValueKey, ValueScale,
    };
    use enth_session::game::EditorView;
    use enth_ui::Theme;
    use enth_ui::editor::Editor;
    use enth_ui::editor::ear::progress::{WARM_UP, calendar_text, threshold_lines};
    use enth_ui::editor::ear::{EarGame, EarLadder, EarMatch, EarRecord, ShellEar};

    const TODAY: Day = 20_500;

    /// The editor, its session, and what the shell would do between frames.
    struct App {
        theme: Theme,
        editor: Editor,
        session: Session,
        now: u64,
        /// The shell plays ear games (calls `set_ear` every frame), as the plugin with its `ear` feature does.
        ears: bool,
        said: Option<String>,
        games: Vec<EarGame>,
        /// The progress file, as the shell holds it: the view's records are applied to it.
        progress: Arc<Progress>,
        today: Day,
        matched: Option<EarMatch>,
        /// The shell's confusable pairs (lane EUF).
        confusable: Vec<(String, String)>,
        /// What the view left for the shell, in order.
        records: Vec<EarRecord>,
        /// Questions the worker posts instead of the generators' (a round type no generator asks yet).
        post: Option<fn(&EarPlan) -> EarPost>,
        /// The clips the frames asked the shell to play (question, clip), in order, and the stops.
        plays: Vec<(u32, usize)>,
        stops: u32,
    }

    fn game(id: u8, title: &str, levels: u8, items: u8) -> EarGame {
        EarGame {
            id,
            generator: 1,
            title: title.to_owned(),
            levels,
            items,
            ..EarGame::default()
        }
    }

    fn games() -> Vec<EarGame> {
        vec![
            game(1, "Spot the change", 7, 3),
            game(5, "Interval stacks", 10, 3),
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
            games: games(),
            progress: Arc::new(Progress::new()),
            today: TODAY,
            matched: None,
            confusable: Vec::new(),
            records: Vec::new(),
            post: None,
            plays: Vec::new(),
            stops: 0,
        }
    }

    /// The shell's prepare job, synchronously: the real generators, one button per clip, named as the plugin names
    /// them ("Play"; A and B for Spot the change; 1 to 3 for Ear check).
    fn prepare(plan: &EarPlan) -> EarPost {
        let questions = questions_at(&plan.spec, plan.first).unwrap();
        EarPost::Ready {
            questions: questions
                .iter()
                .map(|q| {
                    let clips: Vec<String> = match q.clips.len() {
                        1 => vec!["Play".to_owned()],
                        2 => vec!["A".to_owned(), "B".to_owned()],
                        n => (1..=n).map(|i| i.to_string()).collect(),
                    };
                    let skill = q.skill.clone().unwrap_or_default();
                    // As the plugin's `session_question`: a choice, or the generator's own slider and value key.
                    let asked = match (&q.key, &q.slider) {
                        (EarKey::Choice { index, .. }, _) => EarQuestion::choice(
                            skill,
                            q.options.iter().map(|o| o.label.clone()).collect(),
                            *index,
                        ),
                        (EarKey::Value(key), Some(s)) => EarQuestion::value(
                            skill,
                            EarSlider::new(s.name.clone(), s.unit.clone(), s.min, s.max, s.log),
                            *key,
                        ),
                        _ => panic!("a choice or a value game"),
                    };
                    asked
                        .with_examples(clips.into_iter().map(EarExample::open).collect())
                        .about(q.about.clone())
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
                                games: app.games.clone(),
                                said: app.said.clone(),
                                progress: Arc::clone(&app.progress),
                                today: app.today,
                                matched: app.matched.clone(),
                                confusable: app.confusable.clone(),
                            },
                        );
                    }
                    app.editor
                        .frame(&mut root, &app.theme, &mut app.session, down);
                    if app.ears {
                        app.editor.apply_ear(&mut app.session, app.now, 42);
                        // The shell's side of the records: the progress file, and a Match-it round.
                        for record in app.editor.take_ear_records() {
                            match &record {
                                EarRecord::Drill(summary) => {
                                    let mut p = (*app.progress).clone();
                                    p.observe_drill(summary, app.today);
                                    app.progress = Arc::new(p);
                                }
                                EarRecord::WorkoutDone => {
                                    let mut p = (*app.progress).clone();
                                    p.finish_workout(app.today);
                                    app.progress = Arc::new(p);
                                }
                                EarRecord::Match { .. } => {
                                    app.matched = Some(EarMatch {
                                        control: "Filter Cutoff".to_owned(),
                                        skill: "svf.cutoff".to_owned(),
                                        result: None,
                                        about: String::new(),
                                    });
                                }
                                EarRecord::MatchEnd => app.matched = None,
                            }
                            app.records.push(record);
                        }
                    }
                    app.session.drain_requests().for_each(drop);
                    // The worker, between frames.
                    let requests: Vec<EarRequest> = app.session.drain_ear_requests().collect();
                    for request in requests {
                        match request {
                            EarRequest::Prepare(job) => {
                                let post = app
                                    .post
                                    .map_or_else(|| prepare(&job.plan), |f| f(&job.plan));
                                let _ = app.session.ear_post(job.id, post);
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

    fn shown(h: &Harness<'_, App>, label: &str) -> bool {
        h.query_by_label(label).is_some()
    }

    /// The open question's options and, once answered, its choice key.
    fn question(h: &Harness<'_, App>) -> (Vec<String>, Option<u8>) {
        let q = h.state().session.ear().unwrap().question.unwrap();
        let key = q.key.map(|k| match k {
            enth_session::ear::EarKey::Choice(i) => i,
            _ => panic!("a choice key"),
        });
        (q.options, key)
    }

    /// The drills the view left for the shell: (game, items, right).
    fn drills(h: &Harness<'_, App>) -> Vec<(u8, u32, u32)> {
        h.state()
            .records
            .iter()
            .filter_map(|r| match r {
                EarRecord::Drill(s) => Some((s.game, s.items, s.right)),
                _ => None,
            })
            .collect()
    }

    fn opened(a: App) -> Harness<'static, App> {
        let mut h = harness(a);
        h.run_steps(3);
        click(&mut h, "Ear");
        h
    }

    #[test]
    fn nothing_changes_until_a_shell_says_the_ear_games_are_available() {
        let mut h = harness(app(false));
        h.run_steps(3);
        assert!(!shown(&h, "Ear"));
        assert!(!shown(&h, "Close ear panel"));
    }

    #[test]
    fn ear_opens_the_panel_and_the_cross_closes_it() {
        let mut h = harness(app(true));
        h.run_steps(3);
        assert!(!shown(&h, "Close ear panel"));
        click(&mut h, "Ear");
        assert!(h.state().editor.ear().panel_open());
        for label in [
            "Start Spot the change",
            "Start Interval stacks",
            "Practice page",
            "Progress page",
        ] {
            assert!(shown(&h, label), "{label}");
        }
        // No skill in the catalogue: no workout, and nothing to offer as one more.
        assert!(!shown(&h, "Start workout"));
        assert!(!enabled(&h, "One more game"));
        click(&mut h, "Close ear panel");
        assert!(!h.state().editor.ear().panel_open());
        assert!(!shown(&h, "Start Spot the change"));
    }

    /// **Label choice**, a whole game by label: `clips` are the clip buttons' names.
    fn play_a_game(start: &str, id: u8, clips: &[&str]) {
        let mut h = opened(app(true));
        click(&mut h, start);
        h.run_steps(3);
        assert_eq!(h.state().session.ear().unwrap().phase, EarPhase::Asking);
        assert!(
            h.state().plays.is_empty(),
            "nothing plays unless a button is pressed"
        );
        let mut right = 0;
        for item in 0..3u32 {
            // Three right answers in a row raise the level only after the third: the game stays on level 1.
            let status = format!("Question {} of 3, level 1", item + 1);
            assert!(shown(&h, &status), "{status}");
            let (options, key) = question(&h);
            assert_eq!(key, None, "the key is hidden while the question is open");
            assert!(!enabled(&h, "Next question"), "Next waits for the answer");
            for (i, clip) in clips.iter().enumerate() {
                click(&mut h, clip);
                assert_eq!(h.state().plays.last(), Some(&(0, i)));
            }
            click(&mut h, "Stop playing");
            // Answer with the first option.
            click(&mut h, &format!("Answer {}", options[0]));
            let (_, key) = question(&h);
            let key = key.expect("the key opens with the answer");
            right += u32::from(key == 0);
            let glyph = if key == 0 { "✓" } else { "~" };
            let said = format!("{glyph} It was {}", options[usize::from(key)]);
            assert!(shown(&h, &said), "{said}");
            for option in &options {
                assert!(
                    !enabled(&h, &format!("Answer {option}")),
                    "the first answer stands"
                );
            }
            // The replay: the question's clips stay open after the answer.
            let before = h.state().plays.len();
            click(&mut h, clips[0]);
            assert_eq!(h.state().plays.len(), before + 1);
            click(&mut h, "Next question");
        }
        let done = format!("Done: {right} of 3 right");
        assert!(shown(&h, &done), "{done}");
        assert!(h.state().session.ear().is_none(), "the last run is closed");
        assert_eq!(drills(&h), [(id, 3, right)], "one drill for the shell");
        assert!(h.state().stops >= 3, "each Stop click reached the shell");
        assert!(
            h.state().progress.drills.practised(TODAY),
            "the day joins the calendar"
        );
        click(&mut h, "Back to games");
        assert!(shown(&h, start), "the game list is back");
    }

    #[test]
    fn spot_the_change_plays_by_label() {
        play_a_game("Start Spot the change", 1, &["Play A", "Play B"]);
    }

    #[test]
    fn interval_stacks_plays_by_label() {
        play_a_game("Start Interval stacks", 5, &["Play clip"]);
    }

    /// **Odd one out** (Ear check, the real generator): the options are the three clips, so each has its own row
    /// with a play button and a pick.
    #[test]
    fn ear_check_is_an_odd_one_out_by_label() {
        let mut a = app(true);
        a.games = vec![game(3, "Ear check", 7, 2)];
        let mut h = opened(a);
        click(&mut h, "Start Ear check");
        assert!(shown(&h, "Which one is different?"));
        for n in 1..=3 {
            click(&mut h, &format!("Play {n}"));
            assert_eq!(h.state().plays.last(), Some(&(0, n - 1)));
        }
        click(&mut h, "Answer 2");
        let (_, key) = question(&h);
        let said = format!("It was {}", key.unwrap() + 1);
        assert!(
            shown(&h, &format!("✓ {said}")) || shown(&h, &format!("~ {said}")),
            "{said}"
        );
        assert!(!enabled(&h, "Answer 1"));
        click(&mut h, "Next question");
        assert!(shown(&h, "Question 2 of 2, level 1"));
    }

    /// Four clips to pick from, the third right, with a replay-only clip and words about the sound.
    fn four_clips(_: &EarPlan) -> EarPost {
        let labels = ["1", "2", "3", "4"];
        let mut examples: Vec<EarExample> = labels.into_iter().map(EarExample::open).collect();
        examples.push(EarExample::replay("the pattern"));
        EarPost::Ready {
            questions: vec![
                EarQuestion::choice("ear.rhythm.sync1", labels.map(str::to_owned).to_vec(), 2)
                    .with_examples(examples)
                    .about("The third clip had the off-beat hit"),
            ],
        }
    }

    /// **Clip choice**, and **the replay with the answer**: the replay-only clip and the words about the sound are
    /// not on screen until the question is answered.
    #[test]
    fn a_clip_choice_plays_by_label_and_its_replay_opens_with_the_answer() {
        let mut a = app(true);
        a.games = vec![game(7, "Rhythm pattern", 5, 2)];
        a.post = Some(four_clips);
        let mut h = opened(a);
        click(&mut h, "Start Rhythm pattern");
        assert!(shown(&h, "Which clip is it?"));
        assert!(!shown(&h, "Play the pattern"), "hidden while open");
        assert!(!shown(&h, "The third clip had the off-beat hit"));
        click(&mut h, "Play 4");
        assert_eq!(h.state().plays.last(), Some(&(0, 3)));
        click(&mut h, "Answer 1");
        assert!(shown(&h, "~ It was 3"), "a near mark, never a cross");
        assert!(shown(&h, "The third clip had the off-beat hit"));
        click(&mut h, "Play the pattern");
        assert_eq!(h.state().plays.last(), Some(&(0, 4)), "the replay clip");
        click(&mut h, "Play 3");
        assert_eq!(h.state().plays.last(), Some(&(0, 2)), "and the clips again");
    }

    fn a_cutoff(_: &EarPlan) -> EarPost {
        EarPost::Ready {
            questions: vec![
                EarQuestion::value(
                    "svf.cutoff",
                    EarSlider::new("Cutoff", "Hz", 100.0, 10_000.0, true),
                    ValueKey::new(ValueScale::Octaves, 2000.0, 500),
                )
                .with_examples(vec![EarExample::open("Play")]),
            ],
        }
    }

    /// **Slider estimate**: the slider by label, Submit, and the value in its unit beside the estimate.
    #[test]
    fn a_slider_estimate_plays_by_label() {
        let mut a = app(true);
        a.games = vec![game(4, "Frequency finder", 5, 2)];
        a.post = Some(a_cutoff);
        let mut h = opened(a);
        click(&mut h, "Start Frequency finder");
        assert!(shown(&h, "Where is Cutoff?"));
        click(&mut h, "Play clip");
        assert_eq!(h.state().plays.last(), Some(&(0, 0)));
        h.get_by_label("Your estimate of Cutoff")
            .set_value_accesskit(2500.0);
        h.run_steps(3);
        click(&mut h, "Submit estimate");
        let q = h.state().session.ear().unwrap().question.unwrap();
        assert_eq!(q.correct, Some(true), "2,500 Hz is within half an octave");
        assert_eq!(q.chosen.and_then(|a| a.as_value()), Some(2500.0));
        assert!(shown(&h, "✓ It was 2000 Hz; the estimate was 2500 Hz"));
        assert!(!enabled(&h, "Submit estimate"), "the first answer stands");
        click(&mut h, "Next question");
        // The second question starts from the middle of the range again: an octave and more away.
        click(&mut h, "Submit estimate");
        assert!(shown(&h, "~ It was 2000 Hz; the estimate was 1000 Hz"));
        click(&mut h, "Next question");
        assert_eq!(drills(&h), [(4, 2, 1)]);
    }

    /// **Match it** (Dial it in): the view asks the shell for a Recreate round, shows what to turn, and takes the
    /// round's result when the shell reports it.
    #[test]
    fn match_it_plays_by_label() {
        let mut a = app(true);
        a.games = vec![EarGame {
            matches: true,
            ..game(2, "Dial it in", 6, 2)
        }];
        let mut h = opened(a);
        click(&mut h, "Start Dial it in");
        assert!(matches!(
            h.state().records.as_slice(),
            [EarRecord::Match { spec, .. }] if spec.game == 2 && spec.count == 1
        ));
        assert!(h.state().session.ear().is_none(), "no session run");
        let turn =
            "Turn Filter Cutoff until your sound matches the target, then Submit in the bar above.";
        assert!(shown(&h, turn));
        assert!(!enabled(&h, "Next question"), "nothing submitted yet");
        for (result, said) in [
            (true, "✓ Matched. 0.4 JND from the target"),
            (false, "~ Not matched yet. 0.4 JND from the target"),
        ] {
            let m = h.state_mut().matched.as_mut().unwrap();
            m.result = Some(result);
            m.about = "0.4 JND from the target".to_owned();
            h.run_steps(3);
            assert!(shown(&h, said), "{said}");
            click(&mut h, "Next question");
        }
        assert!(shown(&h, "Done: 1 of 2 right"));
        assert_eq!(drills(&h), [(2, 2, 1)]);
        assert!(h.state().records.contains(&EarRecord::MatchEnd));
        assert!(h.state().matched.is_none(), "the shell's round is ended");
    }

    /// Games with skills, so the composer has something due: a workout of both.
    fn skilled() -> Vec<EarGame> {
        vec![
            EarGame {
                skills: vec!["svf.cutoff".to_owned(), "adsr.decay".to_owned()],
                ..game(1, "Spot the change", 7, 16)
            },
            EarGame {
                skills: vec!["ear.interval.P5".to_owned(), "ear.interval.P8".to_owned()],
                ..game(5, "Interval stacks", 10, 20)
            },
        ]
    }

    /// Answer the open question with its first option and move on, until no question is asked. Returns how many
    /// were answered.
    fn play_to_the_end(h: &mut Harness<'_, App>) -> u32 {
        let mut answered = 0;
        while let Some(view) = h.state().session.ear() {
            assert_eq!(view.phase, EarPhase::Asking, "question {answered}");
            let (options, _) = question(h);
            click(h, &format!("Answer {}", options[0]));
            click(h, "Next question");
            answered += 1;
            assert!(answered < 200, "a workout ends");
        }
        answered
    }

    /// **A workout to its end**: the composer's games in order, "Done for today", each drill and the workout's end
    /// left for the shell, and then only **One more**.
    #[test]
    fn a_workout_plays_to_done_for_today() {
        let mut a = app(true);
        a.games = skilled();
        let mut h = opened(a);
        let workout = h.state().editor.ear().workout().unwrap().clone();
        assert!(!workout.done_for_today && workout.segments.len() >= 2);
        let items: u32 = workout.items();
        let games = workout.segments.len();
        assert!(
            shown(
                &h,
                &format!(
                    "Today's workout: {games} games, {items} questions ({})",
                    workout
                        .segments
                        .iter()
                        .map(|s| s.title.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            ),
            "the workout's line"
        );
        click(&mut h, "Start workout");
        let first = &workout.segments[0];
        assert!(shown(
            &h,
            &format!("{}, game 1 of {games} of the workout", first.title)
        ));
        let answered = play_to_the_end(&mut h);
        assert_eq!(answered, items, "every item of every game was asked");
        assert!(shown(&h, "Done for today"));
        let played = drills(&h);
        assert_eq!(
            played.iter().map(|d| (d.0, d.1)).collect::<Vec<_>>(),
            workout
                .segments
                .iter()
                .map(|s| (s.game, u32::from(s.items)))
                .collect::<Vec<_>>(),
            "one drill per game, in order"
        );
        let right: u32 = played.iter().map(|d| d.2).sum();
        assert!(shown(&h, &format!("Done: {right} of {items} right")));
        assert_eq!(h.state().records.last(), Some(&EarRecord::WorkoutDone));
        assert_eq!(h.state().progress.drills.workout_day, TODAY);
        assert!(
            !h.state().progress.review.is_empty(),
            "the bursts moved Review's boxes"
        );
        // Home again: done for today, and one more is optional.
        click(&mut h, "Back to games");
        assert!(shown(&h, "Done for today") && !shown(&h, "Start workout"));
        click(&mut h, "One more game");
        assert!(h.state().session.ear().is_some(), "one more game started");
        let more = play_to_the_end(&mut h);
        assert!(more > 0);
        assert_eq!(drills(&h).len(), games + 1);
        assert_eq!(
            h.state()
                .records
                .iter()
                .filter(|r| **r == EarRecord::WorkoutDone)
                .count(),
            1,
            "one more is not a second workout"
        );
    }

    /// A game closed half-way keeps its answers, and a workout closed half-way is not done for today.
    #[test]
    fn closing_a_game_records_what_was_answered() {
        let mut a = app(true);
        a.games = skilled();
        let mut h = opened(a);
        click(&mut h, "Start workout");
        for _ in 0..2 {
            let (options, _) = question(&h);
            click(&mut h, &format!("Answer {}", options[0]));
            click(&mut h, "Next question");
        }
        click(&mut h, "Close game");
        assert!(h.state().session.ear().is_none());
        let played = drills(&h);
        assert_eq!((played.len(), played[0].1), (1, 2));
        assert!(!h.state().records.contains(&EarRecord::WorkoutDone));
        assert!(shown(&h, "Start workout"), "the workout is still there");
    }

    /// A progress file with two days of a measured cutoff threshold, and Spot the change last played `ago` days
    /// before today at level 3.
    fn practised(ago: u32) -> Progress {
        let skill = Skill::parse("svf.cutoff").unwrap();
        let ladder =
            Ladder::new(Unit::Semitones, vec![12.0, 7.0, 4.0, 2.0, 1.0, 0.5, 0.25]).unwrap();
        let mut p = Progress::new();
        for (day, wrong_every) in [(TODAY - ago - 9, 5), (TODAY - ago, 4)] {
            let mut drill = Drill::new(DrillSpec::new(1, 7, 40, 7).starting_at(3)).unwrap();
            while let Some(item) = drill.next_item() {
                let correct = item.index % wrong_every != 0;
                drill
                    .answer(Answer::new(item.index, Some(skill.clone()), correct))
                    .unwrap();
            }
            let summary = drill.summary().measuring(skill.clone(), &ladder);
            assert!(summary.measured.is_some(), "40 answers turn often enough");
            p.observe_drill(&summary, day);
        }
        p
    }

    /// **Thresholds per skill and the practised-days calendar**: the Progress page prints the progress file's
    /// measures in their unit, each game's level and the days practised, with no count of days missed.
    #[test]
    fn the_progress_page_shows_thresholds_levels_and_the_calendar() {
        let mut a = app(true);
        a.progress = Arc::new(practised(0));
        let mut h = opened(a);
        click(&mut h, "Progress page");
        let drills = h.state().progress.drills.clone();
        let lines = threshold_lines(&drills);
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].starts_with("Filter Cutoff: ") && lines[0].contains(" semitones, from "),
            "{lines:?}"
        );
        assert!(shown(&h, &lines[0]), "{lines:?}");
        let level = drills.game(1);
        let text = format!(
            "Spot the change: level {} of 7, highest {}",
            level.level, level.best
        );
        assert!(shown(&h, &text), "{text}");
        assert_eq!(
            calendar_text(&drills, TODAY),
            "Practised on 2 of the last 30 days"
        );
        assert!(shown(&h, "Practised on 2 of the last 30 days"));
        assert!(shown(&h, "Practised days calendar"));
        // An empty file says so, in the same places.
        let mut h = opened(app(true));
        click(&mut h, "Progress page");
        assert!(shown(&h, "No game played yet."));
        assert!(shown(&h, "Practised on 0 of the last 30 days"));
        click(&mut h, "Practice page");
        assert!(shown(&h, "Start Spot the change"));
    }

    /// **The warm-up after a break**: a game last played more than a week ago starts one level below where its
    /// staircase ended, and the view says so without counting the days.
    #[test]
    fn a_game_after_a_break_starts_one_level_easier_and_says_so() {
        for (ago, warm) in [(2, false), (9, true)] {
            let mut a = app(true);
            let progress = practised(ago);
            let ended = progress.drills.game(1).level;
            assert!(ended > 1);
            a.progress = Arc::new(progress);
            let mut h = opened(a);
            click(&mut h, "Start Spot the change");
            let level = h.state().session.ear().unwrap().plan.spec.level;
            assert_eq!(level, if warm { ended - 1 } else { ended }, "{ago} days");
            assert_eq!(shown(&h, WARM_UP), warm, "{ago} days");
            assert!(shown(&h, &format!("Question 1 of 3, level {level}")));
        }
    }

    #[test]
    fn what_the_shell_said_is_on_the_panel() {
        let mut a = app(true);
        a.said = Some("End your round first".to_owned());
        let h = opened(a);
        assert!(shown(&h, "✗ End your round first"));
    }

    /// The states the overflow and idle checks visit, by name.
    fn visit(mut check: impl FnMut(&mut Harness<'_, App>, &str)) {
        // Home with a workout, the Progress page, a label question, its answer, the end.
        let mut a = app(true);
        a.games = skilled();
        a.progress = Arc::new(practised(9));
        let mut h = opened(a);
        check(&mut h, "home with a workout");
        click(&mut h, "Progress page");
        check(&mut h, "the progress page");
        click(&mut h, "Practice page");
        // The top level asks the most options.
        let mut a = app(true);
        a.progress = Arc::new(practised(0));
        let mut h = opened(a);
        click(&mut h, "Start Interval stacks");
        check(&mut h, "an open question");
        click(&mut h, "Play clip");
        check(&mut h, "a clip playing");
        for _ in 0..3 {
            let (options, _) = question(&h);
            click(&mut h, &format!("Answer {}", options[0]));
            check(&mut h, "an answered question");
            click(&mut h, "Next question");
        }
        check(&mut h, "the end of a game");
        // The other rounds.
        for (id, title, post, name) in [
            (3, "Ear check", None, "an odd one out"),
            (
                7,
                "Rhythm pattern",
                Some(four_clips as fn(&EarPlan) -> EarPost),
                "a clip choice",
            ),
            (
                4,
                "Frequency finder",
                Some(a_cutoff as fn(&EarPlan) -> EarPost),
                "a slider estimate",
            ),
        ] {
            let mut a = app(true);
            a.games = vec![game(id, title, 5, 2)];
            a.post = post;
            let mut h = opened(a);
            click(&mut h, &format!("Start {title}"));
            check(&mut h, name);
        }
        let mut a = app(true);
        a.games = vec![EarGame {
            matches: true,
            ..game(2, "Dial it in", 6, 2)
        }];
        let mut h = opened(a);
        click(&mut h, "Start Dial it in");
        check(&mut h, "match it");
    }

    /// **0 idle frames**: the column asks for no repaint once input stops, in every state.
    #[test]
    fn an_idle_ear_panel_asks_for_no_frames() {
        visit(|h, what| {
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
        });
    }

    /// **The overflow report at 1200 x 800** (`Editor::report()`, the window's default size): the Ear column never
    /// scrolls, in any state. Printed, so the gate's log carries the report.
    #[test]
    fn the_ear_column_fits_at_1200_by_800() {
        let mut report = Vec::new();
        visit(|h, what| {
            let size = h.state().theme.size.window.default;
            assert_eq!((size.x, size.y), (1200.0, 800.0));
            let over: Vec<_> = h
                .state()
                .editor
                .report()
                .overflow
                .iter()
                .filter(|(part, _)| *part == "ear")
                .copied()
                .collect();
            report.push(format!("{what}: ear overflow {over:?}"));
            assert!(
                over.is_empty(),
                "{what}: the Ear column overflows by {over:?}"
            );
        });
        println!("Ear column overflow at 1200 x 800:\n{}", report.join("\n"));
    }

    /// One skill, two labels; the right one is "a" except on every fourth seed, so answering "a" turns the staircase.
    fn one_skill(plan: &EarPlan) -> EarPost {
        let key = u8::from(plan.spec.seed.is_multiple_of(4));
        EarPost::Ready {
            questions: vec![
                EarQuestion::choice("osc.detune", vec!["a".to_owned(), "b".to_owned()], key)
                    .with_examples(vec![EarExample::open("Play")]),
            ],
        }
    }

    /// A game that stays on one skill records a threshold, in the unit of the ladder the shell handed over.
    #[test]
    fn a_one_skill_game_records_its_threshold_in_the_games_unit() {
        let mut a = app(true);
        a.games = vec![EarGame {
            ladder: Some(EarLadder {
                unit: Unit::Cents,
                milli: vec![50_000, 25_000, 12_000, 6_000, 3_000],
            }),
            ..game(5, "Detune check", 5, 40)
        }];
        a.post = Some(one_skill);
        let mut h = opened(a);
        click(&mut h, "Start Detune check");
        let mut n = 0;
        while let Some(view) = h.state().session.ear() {
            assert_eq!(view.phase, EarPhase::Asking);
            click(&mut h, "Answer a");
            click(&mut h, "Next question");
            n += 1;
            assert!(n <= 40);
        }
        assert_eq!(n, 40);
        let measured = h
            .state()
            .records
            .iter()
            .find_map(|r| match r {
                EarRecord::Drill(s) => s.measured.clone(),
                _ => None,
            })
            .expect("40 answers on one skill give a threshold");
        assert_eq!(measured.skill.as_str(), "osc.detune");
        assert_eq!(measured.point.unit, Unit::Cents);
        assert!((3.0..=50.0).contains(&measured.point.value()));
        // And the Progress page prints it in cents.
        click(&mut h, "Back to games");
        click(&mut h, "Progress page");
        let lines = threshold_lines(&h.state().progress.drills);
        assert!(lines[0].ends_with(" cents"), "{lines:?}");
        assert!(shown(&h, &lines[0]));
    }

    // -----------------------------------------------------------------------------------------------------------
    // Lane EUF: the six open items, each driven through the view
    // -----------------------------------------------------------------------------------------------------------

    /// The generators' own slider level: Frequency finder's level 11, whatever level the drill asks.
    fn the_slider_level(plan: &EarPlan) -> EarPost {
        let mut spec = plan.spec;
        spec.level = *enth_music::ladder::bands::SLIDER_LEVELS.start();
        prepare(&EarPlan::new(spec).starting_at(plan.first))
    }

    /// **Item 1.** A generator asks a value question: Frequency finder's slider level is a Slider-estimate round, asked
    /// in Hz on a log slider, judged by the generator's own key, with the generator's words in the replay.
    #[test]
    fn frequency_finders_slider_level_is_a_slider_round() {
        let mut a = app(true);
        a.games = vec![game(4, "Frequency finder", 11, 1)];
        a.post = Some(the_slider_level);
        let mut h = opened(a);
        click(&mut h, "Start Frequency finder");
        assert!(shown(&h, "Where is the band?"));
        let view = h.state().session.ear().unwrap();
        let q = view.question.clone().unwrap();
        let slider = q.slider.clone().expect("a slider question");
        assert!(slider.log && slider.unit == "Hz");
        assert!(
            q.options.is_empty() && q.key.is_none(),
            "no option, key hidden"
        );
        // The key, from the generator the shell asked.
        let mut spec = view.plan.spec;
        spec.level = *enth_music::ladder::bands::SLIDER_LEVELS.start();
        let made = questions_at(&spec, view.plan.first).unwrap().remove(0);
        let EarKey::Value(key) = made.key else {
            panic!("a value key")
        };
        assert!(!made.about.is_empty(), "the generator says what it was");
        click(&mut h, "Play clip");
        // A third of an octave above the band: inside the half-octave window.
        let near = key.target() * 1.26;
        h.get_by_label("Your estimate of the band")
            .set_value_accesskit(f64::from(near));
        h.run_steps(3);
        click(&mut h, "Submit estimate");
        let q = h.state().session.ear().unwrap().question.unwrap();
        assert_eq!(q.correct, Some(true));
        assert!(shown(&h, &made.about), "{}", made.about);
        click(&mut h, "Next question");
        assert_eq!(drills(&h), [(4, 1, 1)]);
    }

    /// **Item 4.** The words about the sound are the generators', in physical units, for a parameter game and for a
    /// music game: the replay shows them once the question is answered and never before.
    #[test]
    fn the_replay_says_what_the_sound_was_in_physical_units() {
        for (start, id, title, unit) in [
            ("Start Spot the change", 1, "Spot the change", None),
            (
                "Start Interval stacks",
                5,
                "Interval stacks",
                Some("semitone"),
            ),
        ] {
            let mut a = app(true);
            a.games = vec![game(id, title, 7, 1)];
            let mut h = opened(a);
            click(&mut h, start);
            let view = h.state().session.ear().unwrap();
            let made = questions_at(&view.plan.spec, view.plan.first)
                .unwrap()
                .remove(0);
            assert!(!made.about.is_empty(), "{title} has words");
            assert!(!made.about.contains("of its steps"), "{}", made.about);
            if let Some(unit) = unit {
                assert!(made.about.contains(unit), "{}", made.about);
            }
            assert!(!shown(&h, &made.about), "hidden while the question is open");
            let (options, _) = question(&h);
            click(&mut h, &format!("Answer {}", options[0]));
            assert!(shown(&h, &made.about), "{}", made.about);
        }
    }

    /// **Item 5.** Note naming is listed opt-in, under its own line with the honest copy, and is never in a workout.
    #[test]
    fn note_naming_is_listed_opt_in_with_its_copy_and_never_in_a_workout() {
        use enth_ui::editor::ear::panel::OPT_IN;
        let copy = enth_music::ladder::facts::NOTE_NAMING_COPY;
        let mut a = app(true);
        a.games = skilled();
        a.games.push(EarGame {
            opt_in: true,
            note: copy.to_owned(),
            skills: vec!["ear.pitch.C".to_owned()],
            ..game(9, "Note naming", 3, 2)
        });
        let mut h = opened(a);
        assert!(shown(&h, OPT_IN));
        assert!(shown(&h, copy));
        let workout = h.state().editor.ear().workout().unwrap().clone();
        assert_ne!(workout.segments.len(), 0, "{workout:?}");
        assert!(workout.segments.iter().all(|s| s.game != 9), "{workout:?}");
        // The opt-in games come after the others, so the rows above them stay where they were.
        let y = |label: &str| h.get_by_label(label).rect().min.y;
        assert!(y("Start Note naming") > y("Start Interval stacks"));
        assert!(y(OPT_IN) > y("Start Interval stacks"));
        click(&mut h, "Start Note naming");
        assert_eq!(h.state().session.ear().unwrap().plan.spec.game, 9);
    }

    /// Review F5 (lane EAR): an opt-in game is never in a workout because it is opt-in, whatever its id (note
    /// naming's id 9 is also left out by the composer itself, so the test above cannot tell the two apart).
    #[test]
    fn an_opt_in_game_is_never_in_a_workout_whatever_its_id() {
        let mut a = app(true);
        a.games = skilled();
        a.games[1].opt_in = true; // Interval stacks, id 5
        let h = opened(a);
        let workout = h.state().editor.ear().workout().unwrap().clone();
        assert_ne!(workout.segments.len(), 0, "{workout:?}");
        assert!(workout.segments.iter().all(|s| s.game != 5), "{workout:?}");
    }

    /// **Item 6.** The shell's confusable pairs reach the composer: m3 and M3 are met alone before they mix.
    #[test]
    fn confusable_skills_from_the_shell_are_met_alone_first() {
        let intervals = || {
            vec![EarGame {
                skills: vec!["ear.interval.m3".to_owned(), "ear.interval.M3".to_owned()],
                ..game(5, "Interval stacks", 10, 20)
            }]
        };
        let focus = |confusable: Vec<(String, String)>| {
            let mut a = app(true);
            a.games = intervals();
            a.confusable = confusable;
            let h = opened(a);
            h.state().editor.ear().workout().unwrap().segments[0]
                .focus
                .len()
        };
        assert_eq!(focus(Vec::new()), 2, "with no pair they mix at once");
        let pair = ("ear.interval.m3".to_owned(), "ear.interval.M3".to_owned());
        assert_eq!(focus(vec![pair]), 1, "a pair is met alone first");
    }

    /// **Item 3.** A game whose levels mean something physical says its threshold in that unit on the end page, even
    /// when its questions span skills (the per-skill measure needs one skill; the line does not).
    #[test]
    fn the_end_page_says_the_threshold_in_the_games_unit() {
        fn two_skills(plan: &EarPlan) -> EarPost {
            let key = u8::from(plan.spec.seed.is_multiple_of(4));
            let skill = if plan.spec.seed.is_multiple_of(2) {
                "ear.interval.m3"
            } else {
                "ear.interval.P5"
            };
            EarPost::Ready {
                questions: vec![
                    EarQuestion::choice(skill, vec!["a".to_owned(), "b".to_owned()], key)
                        .with_examples(vec![EarExample::open("Play")]),
                ],
            }
        }
        let mut a = app(true);
        a.games = vec![EarGame {
            ladder: Some(EarLadder {
                unit: Unit::Semitones,
                milli: vec![7000, 5000, 3000, 2000, 1000],
            }),
            ..game(5, "Interval stacks", 5, 40)
        }];
        a.post = Some(two_skills);
        let mut h = opened(a);
        click(&mut h, "Start Interval stacks");
        while h.state().session.ear().is_some() {
            click(&mut h, "Answer a");
            click(&mut h, "Next question");
        }
        let summary = h
            .state()
            .records
            .iter()
            .find_map(|r| match r {
                EarRecord::Drill(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap();
        let level = summary.threshold.expect("40 answers turn the track");
        let ladder = Ladder::new(Unit::Semitones, vec![7.0, 5.0, 3.0, 2.0, 1.0]).unwrap();
        let said = format!("threshold about {:.1} semitones", ladder.value_at(level));
        let line = format!(
            "Interval stacks: {} of 40 right, level {} to {}, {said}",
            summary.right, summary.start_level, summary.end_level
        );
        assert!(shown(&h, &line), "{line}");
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
        const SPOT: (f32, f32) = (900.0, 194.0);
        const STACKS: (f32, f32) = (900.0, 222.0);
        const CLOSE_GAME: (f32, f32) = (1140.0, 132.0);
        const PLAY_FIRST: (f32, f32) = (875.0, 194.0);
        const PLAY_B: (f32, f32) = (925.0, 194.0);
        const STOP_TWO: (f32, f32) = (980.0, 194.0);
        const OPTION_FIRST: (f32, f32) = (872.0, 222.0);
        const NEXT: (f32, f32) = (880.0, 250.0);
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
        assert!(shown(&h, "Learn") && shown(&h, "Recreate"));
        hits(&h, "Ear", EAR);
        click(&mut h, "Ear");
        hits(&h, "Start Spot the change", SPOT);
        hits(&h, "Start Interval stacks", STACKS);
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
