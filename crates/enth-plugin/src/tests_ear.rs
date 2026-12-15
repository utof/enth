//! The ear skeleton in the plugin's shell (lane SKE, F2e): the real game worker running the real ear jobs, the real
//! session and the audio thread's [`Player`], and the editor glue's two calls without the drawing.
//!
//! What is checked: Spot the change and Interval stacks each play a whole run (prepared on the worker, asked,
//! answered, judged, done); the clips are at the host's rate, level-matched, and never more than two questions' are
//! kept, and a host rate change renders the next clip at the new rate; a clip plays **from the top, once**, starts at its first frame only when the engine has faded out, and hands
//! the block back to the engine at its end; a replay starts at the top again; a stop fades out; a clip does not play
//! over a round's target; a game answered by taps and a level this build lacks fail with their codes; a cancelled
//! preparation leaves nothing behind, whichever of the worker and the cancel comes first; a closed run frees its
//! clips; the ear log records the states and every judged answer.

use std::time::{Duration, Instant};

use enth_challenge::ear::params::SPOT_THE_CHANGE;
use enth_engine::Event;
use enth_session::Session;
use enth_session::ear::{
    EarAnswer, EarEdit, EarKey, EarPhase, EarPlan, EarRequest, EarSpec, EarView,
};
use enth_session::game::{AbState, EditorView, Listen};

use crate::ear::{LOG_SCHEMA, SLOT_TAKEN, games};
use crate::game::{AB_FADE_MS, AbFrame, Game, Player};

const RATE: u32 = 44_100;

fn spec(game: u8, level: u8, count: u8) -> EarSpec {
    let generator = if game <= 3 {
        enth_challenge::ear::params::PARAMS_GENERATOR
    } else {
        enth_music::ear::LATEST_GENERATOR
    };
    EarSpec {
        game,
        generator,
        level,
        seed: 0x5EED,
        count,
    }
}

/// The shell around a session: what the plugin does on every drain and every frame.
struct Shell {
    game: Game,
    session: Session,
    player: Player,
    now: u64,
}

impl Shell {
    fn new() -> Shell {
        let game = Game::new();
        // No Learn folder (lane EUI): the Ear view reads the progress file every frame, and a test never reads or
        // writes the user's.
        game.set_lessons(std::sync::Arc::new(crate::learn::Lessons::new(None, None)));
        game.set_host_rate(RATE as f32);
        let mut player = Player::new(game.mailbox());
        player.activate(RATE as f32);
        Shell {
            game,
            session: Session::new(crate::init::patch()),
            player,
            now: 1000,
        }
    }

    /// The drain: the session's ear requests acted on, as `Shared::with_session` does after unlocking.
    fn drain(&mut self) {
        let requests: Vec<EarRequest> = self.session.drain_ear_requests().collect();
        self.game.ear.act(&self.game, requests);
    }

    /// Wait for the worker, then a frame's top: its posts go to the session.
    fn settle(&mut self) {
        let t0 = Instant::now();
        while !self.game.idle() {
            assert!(t0.elapsed() < Duration::from_secs(60), "the worker hangs");
            std::thread::sleep(Duration::from_millis(2));
        }
        self.now += 100;
        self.session.game_tick(self.now, EditorView::Visible);
        for (id, post) in self.game.ear.take_posts() {
            let _ = self.session.ear_post(id, post);
        }
    }

    fn start(&mut self, spec: EarSpec) -> EarView {
        self.session.ear_start(EarPlan::new(spec)).unwrap();
        self.drain();
        self.settle();
        self.view()
    }

    fn view(&self) -> EarView {
        self.session.ear().expect("a run")
    }

    fn play(&mut self, example: usize) {
        self.session.ear_play(example).unwrap();
        self.drain();
        self.settle();
    }

    /// One audio block of `frames` over an engine that outputs 0.25: the player's two calls.
    fn block(&mut self, frames: usize) -> (Vec<f32>, Vec<f32>) {
        let off = AbFrame {
            listen: Listen::Off,
            ready: false,
            target_gain: 1.0,
            mine_gain: 1.0,
        };
        let mut events: Vec<Event> = Vec::with_capacity(128);
        let mut left = vec![0.25f32; frames];
        let mut right = vec![0.25f32; frames];
        self.player.begin(off, frames, &mut events);
        self.player.mix(&mut left, &mut right);
        assert!(
            events.is_empty(),
            "an ear clip plays no note through the engine"
        );
        (left, right)
    }

    /// Audio blocks until the player holds set `set` (a clip that still sounds fades out first).
    fn until_set(&mut self, set: u32) {
        for _ in 0..64 {
            self.block(256);
            if self.player.current().is_some_and(|l| l.top() == set) {
                return;
            }
        }
        panic!("set {set} never reached the player");
    }

    /// The clip `example` of the set the player holds.
    fn clip(&self, example: usize) -> Vec<f32> {
        let l = self.player.current().expect("a loop");
        assert_eq!(l.sample_rate(), RATE, "rendered at the host's rate");
        l.example(example).expect("the clip").0.to_vec()
    }
}

fn fade() -> usize {
    (RATE as f32 * AB_FADE_MS / 1000.0) as usize
}

#[test]
fn the_panel_lists_the_choice_games_from_their_crates() {
    let games = games();
    let titles: Vec<&str> = games.iter().map(|g| g.title.as_str()).collect();
    // Lane EUI: every game answered by a choice, the two skeleton games first (the REAPER scenario's click points).
    assert_eq!(
        titles,
        [
            "Spot the change",
            "Interval stacks",
            "Ear check",
            "Frequency finder",
            "Chord quality",
            "Rhythm pattern",
            "Progressions"
        ]
    );
    assert!(games.iter().all(|g| !g.matches && g.skills.is_empty()));
    assert_eq!(games[0].id, SPOT_THE_CHANGE);
    assert_eq!(games[1].id, enth_music::ear::Game::IntervalStacks.id());
    for g in &games {
        assert!(g.levels >= 1 && g.items >= 1);
        // Every listed level prepares.
        for level in 1..=g.levels {
            enth_challenge::ear::validate(&EarSpec {
                game: g.id,
                generator: g.generator,
                level,
                seed: 1,
                count: g.items,
            })
            .unwrap();
        }
    }
}

/// A whole run of `game`, answering with the key every other time: every question is asked with its clips, judged at
/// once, and the run ends with the right count.
fn play_a_run(game: u8, level: u8, clips: usize) {
    let mut sh = Shell::new();
    let count = 6;
    let view = sh.start(spec(game, level, count));
    assert_eq!(view.phase, EarPhase::Asking, "{:?}", view.error);
    assert_eq!(view.count, u32::from(count));
    let mut right = 0;
    let mut opened = sh.now;
    for item in 0..u32::from(count) {
        let q = sh.view().question.expect("a question");
        assert_eq!(q.item, item);
        assert!((2..=12).contains(&q.options.len()));
        // The question's own clips, then the replay-only ones (lane EUI), which wait for the answer.
        let open = q.examples.iter().filter(|e| !e.after_answer).count();
        assert_eq!(open, clips);
        assert!(q.examples[..open].iter().all(|e| !e.after_answer));
        assert!(q.key.is_none(), "the key is hidden until the answer");
        assert_ne!(q.skill, "");
        // Play every clip: each is a fresh from-the-top set at the host's rate.
        for example in 0..clips {
            let before = sh.game.ear.newest_set();
            sh.play(example);
            assert_eq!(sh.game.ear.newest_set(), before + 1);
            sh.until_set(before + 1);
            let l = sh.player.current().expect("the set arrived");
            assert_eq!(l.example_count(), clips);
            assert_eq!(l.sample_rate(), RATE);
            assert!(sh.game.ear.kept_questions() <= 2);
        }
        // The key, found the way a player cannot: answer wrongly, read it, and count.
        let options = q.options.len() as u8;
        let pick = (item as u8) % options;
        let judged = sh
            .session
            .ear_answer(item, EarAnswer::Choice(pick), sh.now + 250)
            .unwrap();
        let EarKey::Choice(key) = judged.key else {
            panic!("a choice key")
        };
        assert_eq!(judged.correct, pick == key);
        right += u32::from(judged.correct);
        assert_eq!(
            judged.response_ms,
            sh.now + 250 - opened,
            "the shell's clock"
        );
        sh.drain();
        assert_eq!(sh.view().question.unwrap().key, Some(EarKey::Choice(key)));
        opened = sh.now + 300;
        sh.session.ear_next(opened).unwrap();
        sh.drain();
        sh.settle();
    }
    let done = sh.view();
    assert_eq!(done.phase, EarPhase::Done);
    assert_eq!((done.answered, done.correct), (u32::from(count), right));
}

#[test]
fn spot_the_change_plays_a_whole_run_with_a_and_b() {
    play_a_run(SPOT_THE_CHANGE, 1, 2);
    play_a_run(SPOT_THE_CHANGE, 7, 2);
}

#[test]
fn interval_stacks_plays_a_whole_run_with_one_clip() {
    play_a_run(enth_music::ear::Game::IntervalStacks.id(), 1, 1);
    play_a_run(enth_music::ear::Game::IntervalStacks.id(), 10, 1);
}

#[test]
fn a_clip_plays_from_the_top_once_and_gives_the_block_back() {
    let mut sh = Shell::new();
    sh.start(spec(SPOT_THE_CHANGE, 1, 2));
    sh.play(0);
    // The first block: the set arrives, the engine fades out, and the clip waits at its first frame.
    let (left, _) = sh.block(2048);
    let clip = sh.clip(0);
    let fade = fade();
    assert!(clip.len() > 8 * 2048, "a clip of some seconds");
    assert_eq!(
        left[0],
        0.25 * (1.0 - 1.0 / fade as f32),
        "the engine fades"
    );
    assert!(
        left[..fade - 1].iter().all(|x| x.abs() <= 0.25),
        "nothing of the clip sounds during the fade"
    );
    // From the frame the engine is gone, the block is the clip from its first frame, bit for bit.
    assert_eq!(&left[fade - 1..], &clip[..2048 - (fade - 1)]);
    let mut at = 2048 - (fade - 1);
    // To its end: every block is the clip, in order.
    while at + 2048 <= clip.len() {
        let (left, _) = sh.block(2048);
        assert_eq!(&left[..], &clip[at..at + 2048]);
        at += 2048;
    }
    // The block that holds the end: the clip's tail, then silence (not the top again).
    let (left, _) = sh.block(2048);
    let tail = clip.len() - at;
    assert_eq!(&left[..tail], &clip[at..]);
    assert!(left[tail..].iter().all(|&x| x == 0.0));
    // Then the engine comes back, and the block is the engine's again: played once.
    let (left, _) = sh.block(2048);
    assert_eq!(left[fade], 0.25);
    assert!(left[..fade].iter().all(|x| x.abs() <= 0.25));
    let (left, _) = sh.block(2048);
    assert!(left.iter().all(|&x| x == 0.25));
    assert!(sh.player.idle(), "nothing is left running");

    // A replay is a new set: from the top again.
    sh.play(0);
    let (left, _) = sh.block(2048);
    assert_eq!(&left[fade - 1..], &clip[..2048 - (fade - 1)]);
    // B while A sounds: A fades out before B's set takes its place, and B starts at its own first frame.
    sh.play(1);
    let (left, _) = sh.block(2048);
    assert_eq!(left[fade], 0.25, "A faded out, the engine is back");
    assert_eq!(
        sh.player.current().unwrap().top(),
        sh.game.ear.newest_set() - 1
    );
    let (left, _) = sh.block(2048);
    let b = sh.clip(1);
    assert_eq!(sh.player.current().unwrap().top(), sh.game.ear.newest_set());
    assert_eq!(&left[fade - 1..], &b[..2048 - (fade - 1)]);
    // Stop: it fades out and the engine is back.
    sh.session.ear_stop();
    sh.drain();
    let (left, _) = sh.block(2048);
    assert_eq!(left[fade], 0.25);
    sh.block(64);
    assert!(sh.player.idle());
}

#[test]
fn clips_are_level_matched_and_never_clip() {
    let mut sh = Shell::new();
    for (game, level) in [
        (SPOT_THE_CHANGE, 1),
        (SPOT_THE_CHANGE, 5),
        (enth_music::ear::Game::IntervalStacks.id(), 1),
        (enth_music::ear::Game::IntervalStacks.id(), 8),
    ] {
        let view = sh.start(spec(game, level, 3));
        let clips = view.question.unwrap().examples.len();
        // Answered first (lane EUI), so the replay-only clips play too: they are level-matched like the rest.
        sh.session
            .ear_answer(0, EarAnswer::Choice(0), sh.now + 10)
            .unwrap();
        sh.drain();
        assert!(clips >= 2, "a replay clip beside the question's own");
        for example in 0..clips {
            sh.play(example);
            sh.until_set(sh.game.ear.newest_set());
            let l = sh.player.current().unwrap();
            let (left, right) = l.example(example).unwrap();
            let peak = left.iter().chain(right).fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.0 && peak <= 1.0, "peak {peak}");
            let mid: Vec<f32> = left.iter().zip(right).map(|(a, b)| (a + b) / 2.0).collect();
            let lufs = enth_challenge::loudness::integrated_lufs(&mid, RATE).unwrap();
            let target = enth_challenge::loudness::SCORING_LUFS;
            // At the scorer's level, or under it where the cap on the peak held the gain back.
            assert!(
                (lufs - target).abs() < 0.5 || (lufs < target && peak > 0.999),
                "game {game} level {level} clip {example}: {lufs} LUFS, peak {peak}"
            );
        }
    }
}

#[test]
fn a_host_rate_change_renders_the_next_clip_at_the_new_rate() {
    let mut sh = Shell::new();
    sh.start(spec(SPOT_THE_CHANGE, 1, 2));
    sh.play(0);
    sh.until_set(sh.game.ear.newest_set());
    let at_44k = sh.player.current().unwrap().frames_of(0);
    assert_eq!(sh.player.current().unwrap().sample_rate(), RATE);
    // The host reactivates at 48 kHz mid-run: the next Play renders the question again at that rate.
    sh.game.set_host_rate(48_000.0);
    sh.player.activate(48_000.0);
    sh.play(0);
    sh.until_set(sh.game.ear.newest_set());
    let l = sh.player.current().unwrap();
    assert_eq!(l.sample_rate(), 48_000);
    let ratio = l.frames_of(0) as f64 / at_44k as f64;
    assert!((ratio - 48_000.0 / 44_100.0).abs() < 1e-3, "{ratio}");
    assert!(sh.game.ear.kept_questions() <= 2);
}

#[test]
fn a_clip_does_not_play_over_a_round() {
    let mut sh = Shell::new();
    sh.start(spec(SPOT_THE_CHANGE, 1, 2));
    sh.game.ab.store(&AbState {
        listen: Listen::Off,
        target_ready: true,
        target_gain_db: 0.0,
        mine_gain_db: 0.0,
    });
    let before = sh.game.ear.newest_set();
    sh.session.ear_play(0).unwrap();
    sh.drain();
    sh.settle();
    assert_eq!(sh.game.ear.newest_set(), before, "no set is published");
    let mut editor = enth_ui::editor::Editor::new(&enth_ui::Theme::dark());
    crate::ear::before_frame(&mut editor, &mut sh.session, &sh.game);
    assert_eq!(editor.ear().shell().said.as_deref(), Some(SLOT_TAKEN));
    // The session was told to stop (its one request), so nothing is left to stop.
    let stops: Vec<EarRequest> = sh.session.drain_ear_requests().collect();
    assert_eq!(stops, [EarRequest::Stop]);
    sh.session.ear_stop();
    assert_eq!(sh.session.drain_ear_requests().count(), 0);
}

#[test]
fn what_this_build_cannot_play_fails_with_its_code() {
    let mut sh = Shell::new();
    let taps = sh.start(spec(enth_music::ear::Game::TapBack.id(), 1, 2));
    assert_eq!(taps.phase, EarPhase::Failed);
    assert_eq!(taps.error.unwrap().code, "not_built_yet");
    let level = sh.start(spec(SPOT_THE_CHANGE, 15, 2));
    assert_eq!(level.phase, EarPhase::Failed);
    assert_eq!(level.error.unwrap().code, "code_too_new");
}

#[test]
fn a_cancelled_preparation_leaves_nothing_behind() {
    // Closed before the shell acted: Prepare then Cancel reach the shell together, and the worker may run the job
    // before or after the cancel is seen. Either way nothing of the run is kept and no post arrives.
    for _ in 0..20 {
        let mut sh = Shell::new();
        sh.session
            .ear_start(EarPlan::new(spec(SPOT_THE_CHANGE, 1, 4)))
            .unwrap();
        sh.session.ear_clear();
        sh.drain();
        sh.settle();
        assert!(sh.session.ear().is_none());
        assert_eq!(sh.game.ear.take_posts().len(), 0);
        assert_eq!(sh.game.ear.kept_questions(), 0);
    }
    // Closed after the worker finished and before its post was handed over: the store and the post go.
    let mut sh = Shell::new();
    sh.session
        .ear_start(EarPlan::new(spec(SPOT_THE_CHANGE, 1, 4)))
        .unwrap();
    sh.drain();
    let t0 = Instant::now();
    while !sh.game.idle() {
        assert!(t0.elapsed() < Duration::from_secs(60), "the worker hangs");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        sh.game.ear.kept_questions(),
        1,
        "the first question's clips"
    );
    sh.session.ear_clear();
    sh.drain();
    assert_eq!(sh.game.ear.take_posts().len(), 0);
    assert_eq!(sh.game.ear.kept_questions(), 0);
}

#[test]
fn a_closed_run_frees_its_clips_at_the_next_frame() {
    let mut sh = Shell::new();
    sh.start(spec(SPOT_THE_CHANGE, 1, 2));
    sh.play(0);
    assert_eq!(
        sh.game.ear.kept_questions(),
        2,
        "the open question and the next"
    );
    sh.session.ear_clear();
    sh.drain();
    let mut editor = enth_ui::editor::Editor::new(&enth_ui::Theme::dark());
    crate::ear::before_frame(&mut editor, &mut sh.session, &sh.game);
    assert_eq!(sh.game.ear.kept_questions(), 0);
}

/// Lane EUI: the glue plays the view's drill loop. A game picked on the panel is one-question runs of the session, one
/// per item; closing it writes the drill to the progress file (after unlocking), and the view gets the file back.
#[test]
fn the_glue_runs_a_drill_from_the_panels_intents_and_logs_it() {
    use enth_ui::editor::cards::Intent;
    use enth_ui::editor::ear::EarIntent;
    let dir = std::env::temp_dir().join(format!("enth-eui-log-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("ear.jsonl");
    let _ = std::fs::remove_file(&log);
    let mut sh = Shell::new();
    // The progress file of this test alone: never the user's.
    let progress = dir.join("progress.json");
    sh.game
        .set_lessons(std::sync::Arc::new(crate::learn::Lessons::new(
            None,
            Some(progress.clone()),
        )));
    sh.game.ear.set_log_path(Some(log.clone()));
    let mut editor = enth_ui::editor::Editor::new(&enth_ui::Theme::dark());
    let mut frame = |sh: &mut Shell, intents: Vec<EarIntent>| {
        sh.settle();
        crate::ear::before_frame(&mut editor, &mut sh.session, &sh.game);
        let intents = intents.into_iter().map(Intent::Ear).collect();
        editor.apply(&mut sh.session, intents, false);
        crate::ear::after_frame(&mut editor, &mut sh.session, &sh.game);
        sh.drain();
    };
    frame(&mut sh, vec![]);
    let stacks = enth_music::ear::Game::IntervalStacks.id();
    frame(&mut sh, vec![EarIntent::Start(stacks)]);
    frame(&mut sh, vec![]);
    let view = sh.view();
    assert_eq!(view.phase, EarPhase::Asking);
    // A game never played starts at level 1, and an item is a one-question run.
    assert_eq!((view.plan.spec.game, view.plan.spec.level), (stacks, 1));
    assert_eq!(view.count, 1);
    let first = view.id;
    frame(&mut sh, vec![EarIntent::Play(0)]);
    frame(&mut sh, vec![EarIntent::Answer(0)]);
    // The replay: the counterfactual clips open with the answer, and one renders and plays when asked.
    let q = sh.view().question.unwrap();
    let replay = q.examples.iter().position(|e| e.after_answer);
    let replay = replay.expect("what another option would have sounded like");
    assert!(q.examples[replay].label.ends_with(" instead"));
    let before = sh.game.ear.newest_set();
    frame(&mut sh, vec![EarIntent::Play(replay)]);
    sh.settle();
    sh.until_set(before + 1);
    let held = sh.player.current().expect("the set arrived");
    assert_eq!(
        held.example_count(),
        q.examples.len(),
        "every clip of the replay"
    );
    frame(&mut sh, vec![EarIntent::Next]);
    frame(&mut sh, vec![]);
    let second = sh.view();
    assert_ne!(second.id, first, "the next item is a run of its own");
    assert_eq!((second.phase, second.item), (EarPhase::Asking, Some(0)));
    frame(&mut sh, vec![EarIntent::Close]);
    frame(&mut sh, vec![]);
    assert!(sh.session.ear().is_none());
    // The drill reached the progress file, and the view was handed the file back.
    let saved = crate::learn::ProgressFile::new(Some(progress)).load();
    let game = saved.drills.game(stacks);
    assert_eq!((game.sessions, game.items), (1, 1));
    assert!(saved.drills.practised(crate::learn::today()));
    assert_eq!(editor.ear().shell().progress.drills.game(stacks).items, 1);
    let listed = &editor.ear().shell().games;
    assert!(
        listed
            .iter()
            .any(|g| g.id == stacks && !g.skills.is_empty()),
        "the games carry the skills their reached levels train"
    );
    let text = std::fs::read_to_string(&log).unwrap();
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(lines.iter().all(|l| l["schema"] == LOG_SCHEMA));
    let phases: Vec<&str> = lines
        .iter()
        .filter(|l| l["event"] == "state" && l["run"] == true)
        .map(|l| l["phase"].as_str().unwrap())
        .collect();
    assert_eq!(
        phases,
        ["preparing", "asking", "answered", "preparing", "asking"]
    );
    // The key is in the log only once the question is answered.
    let asking = lines.iter().find(|l| l["phase"] == "asking").unwrap();
    assert!(asking["key"].is_null());
    let answered = lines.iter().find(|l| l["phase"] == "answered").unwrap();
    assert!(answered["key"].is_u64());
    let results: Vec<&serde_json::Value> =
        lines.iter().filter(|l| l["event"] == "result").collect();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["game"], stacks);
    assert!(
        results[0]["skill"]
            .as_str()
            .unwrap()
            .starts_with("ear.interval.")
    );
    let drills: Vec<&serde_json::Value> = lines.iter().filter(|l| l["event"] == "drill").collect();
    assert_eq!(drills.len(), 1);
    assert_eq!(
        (&drills[0]["game"], &drills[0]["items"]),
        (&serde_json::json!(stacks), &serde_json::json!(1))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lane EUI: the skills a game offers the workout composer are those of the levels the learner has reached.
#[test]
fn the_games_offer_the_skills_of_the_levels_reached() {
    use enth_learn::drill::{Answer, Drill, DrillSpec};
    let fresh = crate::ear::games_for(&enth_learn::Progress::new());
    let stacks = enth_music::ear::Game::IntervalStacks.id();
    let at = |games: &[enth_ui::editor::ear::EarGame], id: u8| {
        games.iter().find(|g| g.id == id).unwrap().skills.clone()
    };
    let level1 = at(&fresh, stacks);
    assert!(!level1.is_empty() && level1.iter().all(|s| s.starts_with("ear.interval.")));
    assert!(
        at(&fresh, SPOT_THE_CHANGE)
            .iter()
            .all(|s| !s.starts_with("ear."))
    );
    for skills in fresh.iter().map(|g| &g.skills) {
        assert!(
            skills
                .iter()
                .all(|s| enth_learn::review::Skill::parse(s).is_some())
        );
    }
    // After a session that climbed, the higher levels' skills join.
    let mut drill = Drill::new(DrillSpec::new(stacks, 10, 30, 3)).unwrap();
    while let Some(item) = drill.next_item() {
        drill.answer(Answer::new(item.index, None, true)).unwrap();
    }
    let mut progress = enth_learn::Progress::new();
    progress.observe_drill(&drill.summary(), 20_000);
    assert!(progress.drills.game(stacks).level > 3);
    let climbed = at(&crate::ear::games_for(&progress), stacks);
    assert!(climbed.len() > level1.len(), "{climbed:?}");
    assert!(level1.iter().all(|s| climbed.contains(s)));
}
