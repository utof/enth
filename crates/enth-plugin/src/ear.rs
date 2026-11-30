//! **Owner: lane SKE** (the Ear skeleton, freeze point F2e; feature `ear`), then **TAP** (the tap path, additively).
//! Pre-declared by lane S0e (R4/R5, freeze point F0e); written by lane SKE.
//!
//! The plugin's side of the ear games (docs/ear.md, "Rendering and playback" and "Rhythm input"; docs/plugin.md gets its
//! Ear section from SKE). Shells translate and hold no product rules: the questions are `enth-music`'s generator and
//! `enth-challenge`'s `ear`, the state machine is `enth-session`'s `ear`, the drill player and the workout composer are
//! `enth-learn`'s, and this file is the one place that runs the jobs, plays the examples and touches the disk for them:
//!
//! - **Ear jobs run on the game worker** ([`game`](crate::game)), never on a thread of their own and never on the audio
//!   thread: a set of about 10 questions renders in about 0.3 s (one render is 15 to 30 ms), and the results are posted
//!   back the way a Recreate round's are. No engine change.
//! - **Examples play through the Target slot** (at most 8 position-locked loops, an `AtomicPtr` mailbox, never freed on
//!   the audio thread), rendered **at the host's sample rate**, with one additive flag in `game.rs`'s `TargetLoop`:
//!   **"play from the top"**, so a stimulus restarts from its beginning. No host transport: stimuli carry their own tempo
//!   and count-in. SKE checks that every REAPER setup runs effects with the transport stopped (Target ▶ already relies
//!   on it).
//! - **Progress** (thresholds per skill and the practised days) goes to the per-user progress file's `drills` field,
//!   written the way the Review boxes are (re-read, merge, write a temporary file, rename).
//! - **The tap path** is lane TAP's: editor taps stamped on arrival (fork patch 12, lane FK4) first, and a host-MIDI ring
//!   on the audio thread only with the owner's OK. **Nothing here touches the audio thread** until then.
//!
//! **As built (lane SKE, F2e).** Every game whose answer is a choice prepares and plays; the panel lists the two the
//! skeleton walks, Spot the change and Interval stacks ([`games`]).
//!
//! | Request ([`Ear::act`], after unlocking) | What the shell does |
//! | --- | --- |
//! | `Prepare` | a task on the game worker: `enth_challenge::ear::question::questions_at` (the frozen generators), the first question's clips rendered at the host's rate, then [`EarPost::Ready`] (or `Failed`, with the generator's own code) to a queue the GUI thread hands to the session at the top of a frame |
//! | `Play` | a fresh set id; [`EarShared::play`](crate::game::EarShared::play) names it and the clip; a task publishes the question's clips as a from-the-top set ([`TargetLoop::from_the_top`]) and renders the next question's clips ahead. Refused, and stopped in the session, while a round's target or a lesson's examples hold the slot |
//! | `Stop` | [`EarShared::stop`](crate::game::EarShared::stop): the clip fades out |
//! | `Cancel` | the queued preparation is skipped |
//! | `Result` | a line in the ear log. **Not yet the progress file:** the drill player's loop (the staircase, the bursts, `drills`) is wired with lane EUI's view |
//!
//! **Clips are rendered a question at a time**, the open one and the next (one render is 15 to 30 ms): the store never
//! holds more than two questions' audio, whatever the run's length, and a host rate change re-renders on the next
//! Play. **Each clip is level-matched** (`enth_challenge::ear::question::level_match`: the level `sound/1` compares
//! clips at, with the gain capped so no sample passes full scale); no game today makes level the cue.
//!
//! **The ear log** (`ENTH_EAR_LOG`, a file path, unset by default): when set, one JSON line (`enth.ear-log/1`) per
//! change of the run's state, per judged answer and per refusal: the REAPER `ear` scenario's and the tests' seam.
//!
//! The editor glue calls [`before_frame`] and [`after_frame`] around each frame (`editor.rs`'s `round_frame`): the
//! worker's posts go to the session, the Ear view gets its read model, and its intents are applied, as Create's are. Off by default: the plugin's `ear` feature
//! (it forwards `enth-ui/ear`) gates this module; the session's `ear`, Challenge v3 and the codes always compile, and an
//! ear session is not saved in the project.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use enth_challenge::ear::question::{Clip, EarQuestion as Question, level_match, questions_at};
use enth_challenge::ear::scorers::EarKey as Key;
use enth_challenge::model::SCORING_SAMPLE_RATE;
use enth_render::RenderOutput;
use enth_session::Session;
use enth_session::ear::{
    EarEdit, EarExample, EarPhase, EarPlan, EarPost, EarPrepare, EarQuestion, EarRequest,
    EarResult, EarRunId, EarView,
};
use enth_ui::editor::Editor;
use enth_ui::editor::ear::{EarGame, ShellEar};
use parking_lot::Mutex;

use crate::game::{Game, TargetLoop, WorkerTask};

/// The ear log's schema (the `ENTH_EAR_LOG` test seam).
pub const LOG_SCHEMA: &str = "enth.ear-log/1";

/// What the panel hears when a clip cannot play because the Target slot is taken.
pub const SLOT_TAKEN: &str =
    "End your round or lesson step first: its sound plays where an ear clip would";

/// The games the skeleton's panel lists (F2e: Spot the change and Interval stacks), read from the crates that make
/// them: the id, the family's generator, the title, the ladder's height in this build, and a run's length
/// (docs/ear.md, "The games": 16 and 20 items). Lane EUI's view takes its list from the workout composer's catalogue.
pub fn games() -> Vec<EarGame> {
    use enth_challenge::ear::params;
    let stacks = enth_music::ear::Game::IntervalStacks;
    vec![
        EarGame {
            id: params::SPOT_THE_CHANGE,
            generator: params::PARAMS_GENERATOR,
            title: "Spot the change".to_owned(),
            levels: params::top_level(params::SPOT_THE_CHANGE),
            items: 16,
        },
        EarGame {
            id: stacks.id(),
            generator: enth_music::ear::LATEST_GENERATOR,
            title: stacks.title().to_owned(),
            levels: stacks.max_level(),
            items: 20,
        },
    ]
}

/// A run's questions on the worker's side: what to render, and the clips rendered so far.
struct Store {
    run: EarRunId,
    questions: Vec<Question>,
    /// The rate the kept clips were rendered at.
    rate: u32,
    /// Rendered and level-matched clips by question: the open one and the next, never more.
    clips: BTreeMap<u32, Vec<RenderOutput>>,
}

impl Store {
    /// The clips of question `item` at `rate`, rendered now unless they are kept. A rate change drops what is kept.
    fn clips_at(&mut self, item: u32, rate: u32) -> Result<Vec<RenderOutput>, String> {
        if self.rate != rate {
            self.clips.clear();
            self.rate = rate;
        }
        if let Some(kept) = self.clips.get(&item) {
            return Ok(kept.clone());
        }
        let question = self
            .questions
            .get(item as usize)
            .ok_or_else(|| format!("the run has no question {item}"))?;
        let outs = render_question(question, rate)?;
        self.clips.insert(item, outs.clone());
        Ok(outs)
    }

    /// Keep only question `item`'s clips and the next one's.
    fn keep_from(&mut self, item: u32) {
        self.clips.retain(|k, _| *k == item || *k == item + 1);
    }
}

/// What the worker shares with the shell's side. Short locks; never the session's.
#[derive(Default)]
struct Inner {
    posts: Mutex<Vec<(EarRunId, EarPost)>>,
    /// The run whose preparation the session waits for (0: none): a cancelled job that has not run yet is skipped.
    wanted: AtomicU64,
    store: Mutex<Option<Store>>,
    /// What the worker could not do (a clip that failed to render), for the panel.
    failed: Mutex<Option<String>>,
}

/// The ear shell, in [`crate::game::Game`]: the run's questions and clips, the worker's posts, the ear log. Shared by
/// the threads that drain the session (interior mutability, short `parking_lot` locks, never the session's).
pub struct Ear {
    inner: Arc<Inner>,
    /// The id of the newest from-the-top set (never 0 once one is published).
    sets: AtomicU32,
    /// What the shell last said, for the panel.
    said: Mutex<Option<String>>,
    /// The games the panel lists ([`games`]), read once: the editor gets them every frame.
    games: Vec<EarGame>,
    /// The shell could not play a clip: the next frame stops it in the session.
    stop_play: AtomicBool,
    log: Mutex<Option<PathBuf>>,
    /// The last state line written, so only changes are logged.
    logged: Mutex<String>,
}

impl std::fmt::Debug for Ear {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ear").finish_non_exhaustive()
    }
}

impl Default for Ear {
    fn default() -> Self {
        Ear {
            inner: Arc::new(Inner::default()),
            sets: AtomicU32::new(0),
            said: Mutex::new(None),
            games: games(),
            stop_play: AtomicBool::new(false),
            log: Mutex::new(
                std::env::var_os("ENTH_EAR_LOG")
                    .filter(|p| !p.is_empty())
                    .map(PathBuf::from),
            ),
            logged: Mutex::new(String::new()),
        }
    }
}

impl Ear {
    /// Write the ear log to `path` instead of `ENTH_EAR_LOG` (tests).
    pub fn set_log_path(&self, path: Option<PathBuf>) {
        *self.log.lock() = path;
    }

    /// The worker's posts, oldest first, for `Session::ear_post` (the GUI thread).
    pub fn take_posts(&self) -> Vec<(EarRunId, EarPost)> {
        std::mem::take(&mut *self.inner.posts.lock())
    }

    /// The id of the newest from-the-top set published or asked for (tests; 0: none yet).
    pub fn newest_set(&self) -> u32 {
        self.sets.load(Ordering::Acquire)
    }

    /// How many questions' clips the store holds (tests: never more than two).
    pub fn kept_questions(&self) -> usize {
        self.inner
            .store
            .lock()
            .as_ref()
            .map_or(0, |s| s.clips.len())
    }

    /// Act on the session's ear requests, after unlocking (wherever the session is drained).
    pub fn act(&self, game: &Game, requests: Vec<EarRequest>) {
        for request in requests {
            match request {
                EarRequest::Prepare(job) => self.prepare(game, &job),
                EarRequest::Cancel(id) => self.cancel(id),
                EarRequest::Play { id, item, example } => self.play(game, id, item, example),
                EarRequest::Stop => game.ear_command().stop(),
                EarRequest::Result(result) => self.log_line(&result_line(&result)),
                _ => {}
            }
        }
    }

    /// A run closed before its questions arrived. Under the store's lock, as the worker's hand-over is: either the
    /// worker has not handed over yet and will not (it reads `wanted` under the same lock), or it has, and its store and
    /// its post are dropped here. Afterwards nothing of the run is kept and no post for it arrives.
    fn cancel(&self, id: EarRunId) {
        let mut store = self.inner.store.lock();
        let _ = self
            .inner
            .wanted
            .compare_exchange(id.0, 0, Ordering::AcqRel, Ordering::Acquire);
        if store.as_ref().is_some_and(|s| s.run == id) {
            *store = None;
        }
        self.inner.posts.lock().retain(|(run, _)| *run != id);
    }

    /// The questions of a run, on the worker: the generators, then the first question's clips at the host's rate.
    fn prepare(&self, game: &Game, job: &EarPrepare) {
        let (id, plan) = (job.id, job.plan);
        self.inner.wanted.store(id.0, Ordering::Release);
        *self.said.lock() = None;
        let inner = Arc::clone(&self.inner);
        game.run_task(WorkerTask(Box::new(move |_runner, rate| {
            if inner.wanted.load(Ordering::Acquire) != id.0 {
                return None;
            }
            let made = std::panic::catch_unwind(|| prepare_run(id, &plan, host_rate(rate)))
                .unwrap_or_else(|_| {
                    Err(failure(
                        "worker_panic",
                        "the questions failed on the game worker",
                        "see the crash folder, and report it with the game, the level and the seed",
                    ))
                });
            // The hand-over, under the store's lock: a run cancelled meanwhile leaves nothing behind ([`Ear::cancel`]).
            let mut slot = inner.store.lock();
            if inner.wanted.load(Ordering::Acquire) != id.0 {
                return None;
            }
            let post = match made {
                Ok((store, questions)) => {
                    *slot = Some(store);
                    EarPost::Ready { questions }
                }
                Err(post) => post,
            };
            inner.posts.lock().push((id, post));
            drop(slot);
            None
        })));
    }

    /// One clip from the top: name a fresh set for the audio thread, then publish it from the worker.
    fn play(&self, game: &Game, id: EarRunId, item: u32, example: usize) {
        if game.slot_taken() {
            self.refuse(game, SLOT_TAKEN);
            return;
        }
        let Ok(example) = u8::try_from(example) else {
            return;
        };
        *self.said.lock() = None;
        let set = self
            .sets
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
            .max(1);
        game.ear_command().play(set, example);
        let inner = Arc::clone(&self.inner);
        game.run_task(WorkerTask(Box::new(move |_runner, rate| {
            let rate = host_rate(rate);
            let mut store = inner.store.lock();
            let store = store.as_mut().filter(|s| s.run == id)?;
            store.keep_from(item);
            let outs = match store.clips_at(item, rate) {
                Ok(outs) => outs,
                Err(e) => {
                    *inner.failed.lock() = Some(e);
                    return None;
                }
            };
            // The next question's clips, ahead of its first Play (a failure there is said when it is played).
            let _ = store.clips_at(item + 1, rate);
            Some(Box::new(TargetLoop::examples(outs).from_the_top(set)))
        })));
    }

    fn refuse(&self, game: &Game, why: &str) {
        game.ear_command().stop();
        self.stop_play.store(true, Ordering::Release);
        *self.said.lock() = Some(why.to_owned());
        self.log_line(&serde_json::json!({ "schema": LOG_SCHEMA, "event": "said", "text": why }));
    }

    /// Append one line to the ear log, if there is one. Never under the session lock's critical path on the audio
    /// thread: the GUI or main thread writes it.
    fn log_line(&self, line: &serde_json::Value) {
        let Some(path) = self.log.lock().clone() else {
            return;
        };
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{line}");
        }
    }

    /// The run's state as a log line, written when it changed.
    fn log_state(&self, view: Option<&EarView>) {
        if self.log.lock().is_none() {
            return;
        }
        let line = state_line(view);
        let text = line.to_string();
        let mut logged = self.logged.lock();
        if *logged != text {
            self.log_line(&line);
            *logged = text;
        }
    }
}

/// The rate clips are rendered at: the host's, or the scored rate before the first activation.
fn host_rate(rate: u32) -> u32 {
    if rate == 0 { SCORING_SAMPLE_RATE } else { rate }
}

fn failure(code: &str, message: impl Into<String>, hint: impl Into<String>) -> EarPost {
    EarPost::Failed {
        code: code.to_owned(),
        message: message.into(),
        hint: hint.into(),
    }
}

/// A run's questions and its first question's clips. Pure but for the renders: the same plan gives the same
/// questions on every machine, and the same clips at one rate.
fn prepare_run(
    id: EarRunId,
    plan: &EarPlan,
    rate: u32,
) -> Result<(Store, Vec<EarQuestion>), EarPost> {
    let questions = questions_at(&plan.spec, plan.first).map_err(|e| {
        failure(
            e.code(),
            e.to_string(),
            "this build cannot play that game at that level: pick another, or update enth",
        )
    })?;
    let asked = questions
        .iter()
        .map(|q| session_question(plan.spec.game, q))
        .collect::<Result<Vec<_>, _>>()?;
    let mut store = Store {
        run: id,
        questions,
        rate,
        clips: BTreeMap::new(),
    };
    store.clips_at(0, rate).map_err(|e| {
        failure(
            "render_failed",
            e,
            "report it with the game, the level and the seed",
        )
    })?;
    Ok((store, asked))
}

/// A question as the session asks it: the generator's labels, its key and its skill, and one button per clip. Every
/// clip plays while the question is open (hearing B is the question); a tap answer is lane TAP's.
fn session_question(game: u8, q: &Question) -> Result<EarQuestion, EarPost> {
    let Key::Choice { index, .. } = &q.key else {
        return Err(failure(
            "not_built_yet",
            "this game is answered by tapping, which this build does not have yet",
            "pick another game",
        ));
    };
    let labels: Vec<String> = match q.clips.len() {
        1 => vec!["Play".to_owned()],
        2 if game == enth_challenge::ear::params::SPOT_THE_CHANGE => {
            vec!["A".to_owned(), "B".to_owned()]
        }
        n => (1..=n).map(|i| i.to_string()).collect(),
    };
    Ok(EarQuestion::choice(
        q.skill.clone().unwrap_or_default(),
        q.options.iter().map(|o| o.label.clone()).collect(),
        *index,
    )
    .with_examples(labels.into_iter().map(EarExample::open).collect()))
}

/// A question's clips at `rate`, each level-matched.
fn render_question(question: &Question, rate: u32) -> Result<Vec<RenderOutput>, String> {
    question
        .clips
        .iter()
        .map(|clip: &Clip| {
            let mut out = clip.render_at(rate).map_err(|e| e.to_string())?;
            level_match(&mut out);
            Ok(out)
        })
        .collect()
}

fn phase_name(phase: EarPhase) -> &'static str {
    match phase {
        EarPhase::Preparing => "preparing",
        EarPhase::Asking => "asking",
        EarPhase::Answered => "answered",
        EarPhase::Done => "done",
        EarPhase::Failed => "failed",
        _ => "other",
    }
}

/// The run's state as the log's line. The key is in it only once the question is answered (the session hides it
/// until then).
fn state_line(view: Option<&EarView>) -> serde_json::Value {
    let Some(v) = view else {
        return serde_json::json!({ "schema": LOG_SCHEMA, "event": "state", "run": false });
    };
    let q = v.question.as_ref();
    serde_json::json!({
        "schema": LOG_SCHEMA,
        "event": "state",
        "run": true,
        "id": v.id.0,
        "phase": phase_name(v.phase),
        "game": v.plan.spec.game,
        "level": v.plan.spec.level,
        "seed": v.plan.spec.seed,
        "count": v.count,
        "item": v.item,
        "options": q.map(|q| q.options.clone()),
        "clips": q.map(|q| q.examples.iter().map(|e| e.label.clone()).collect::<Vec<_>>()),
        "answered": v.answered,
        "correct": v.correct,
        "key": q.and_then(|q| q.key).map(|k| match k {
            enth_session::ear::EarKey::Choice(i) => i,
            _ => u8::MAX,
        }),
        "error": v.error.as_ref().map(|e| e.code.clone()),
    })
}

/// One judged answer as the log's line.
fn result_line(r: &EarResult) -> serde_json::Value {
    serde_json::json!({
        "schema": LOG_SCHEMA,
        "event": "result",
        "id": r.run.0,
        "item": r.item,
        "game": r.plan.spec.game,
        "level": r.plan.spec.level,
        "skill": r.skill,
        "correct": r.correct,
        "response_ms": r.response_ms,
    })
}

/// Before a frame, under the session lock: the worker's posts handed to the session (a stale one is refused,
/// harmlessly), a refused clip stopped, then the session's ear run and what the shell offers to the editor.
pub fn before_frame(editor: &mut Editor, session: &mut Session, game: &Game) {
    let ear = &game.ear;
    for (id, post) in ear.take_posts() {
        let _ = session.ear_post(id, post);
    }
    if ear.stop_play.swap(false, Ordering::AcqRel) {
        session.ear_stop();
    }
    if let Some(failed) = ear.inner.failed.lock().take() {
        session.ear_stop();
        *ear.said.lock() = Some(format!("That clip could not be rendered: {failed}"));
    }
    let view = EarEdit::ear(session);
    if view.is_none() {
        // No run: its questions and clips go (a closed run; a new one's arrive with its own post). Never waited for
        // under the session lock: while the worker renders a clip it holds the store, and a later frame frees it.
        if let Some(mut store) = ear.inner.store.try_lock() {
            store.take();
        }
    }
    ear.log_state(view.as_ref());
    editor.set_ear(
        view,
        ShellEar {
            games: ear.games.clone(),
            said: ear.said.lock().clone(),
        },
    );
}

/// After a frame, under the session lock: the Ear panel's intents applied to the session's ear, with the shell's clock
/// and a fresh seed for a run that starts. The requests they raise are acted on after unlocking ([`Ear::act`]).
pub fn after_frame(editor: &mut Editor, session: &mut Session, game: &Game) {
    editor.apply_ear(session, crate::game::now_ms(), crate::game::fresh_seed());
    game.ear.log_state(EarEdit::ear(session).as_ref());
}
