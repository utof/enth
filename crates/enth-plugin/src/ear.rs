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
//! **As built (lane SKE, F2e).** Every game whose answer is a choice prepares and plays; the panel listed the two the
//! skeleton walks, Spot the change and Interval stacks, and lists every game but Tap back since ([`games`]).
//!
//! | Request ([`Ear::act`], after unlocking) | What the shell does |
//! | --- | --- |
//! | `Prepare` | a task on the game worker: `enth_challenge::ear::question::drill_questions_at` (the frozen generators; an Ear check drill on its staircase, lane EUF), the first question's clips rendered at the host's rate, then [`EarPost::Ready`] (or `Failed`, with the generator's own code) to a queue the GUI thread hands to the session at the top of a frame |
//! | `Play` | a fresh set id; [`EarShared::play`](crate::game::EarShared::play) names it and the clip; a task publishes the question's clips as a from-the-top set ([`TargetLoop::from_the_top`]) and renders the next question's clips ahead. Refused, and stopped in the session, while a round's target or a lesson's examples hold the slot |
//! | `Stop` | [`EarShared::stop`](crate::game::EarShared::stop): the clip fades out |
//! | `Cancel` | the queued preparation is skipped |
//! | `Result` | a line in the ear log. The drill player's loop runs in the Ear view (lane EUI, `enth-ui`'s `editor/ear/state.rs`): what it leaves, [`EarRecord`]s, is taken after the frame and written here, after unlocking |
//!
//! **The drill loop's shell side (lane EUI).** The view plays `enth-learn`'s drills, one one-question run per item, and
//! the shell does the I/O: before a frame it hands over the progress file as it last read it, today's day and the
//! games with the skills each can drill **at the levels the learner has reached** ([`games_for`]); after a frame it
//! takes the view's records, and [`Ear::act`] writes them (`ProgressFile::observe_drill`, `finish_workout`: re-read,
//! merge, a temporary file, a rename) and reads the file back. **The replay's clips** are the counterfactuals
//! (`spot_option_draw`, `enth_music::ladder::with_answer`): what each other option would have sounded like, listed as
//! `EarExample::replay` clips and rendered only when one is first played. Tap back is not wired and not listed.
//!
//! **The view's open items (lane EUF; docs/ear.md, "The Ear view's open items, as built").** Dial it in is listed and
//! runs: the view's `EarRecord::Match` starts a constrained Recreate round in the session
//! (`Session::ear_match_start`, `apply_matches`), `matched` reports it, `MatchEnd` ends it with the player's patch
//! back. Each game carries what its levels mean in a physical unit ([`ladder_of`], from the ladders' own definitions),
//! an Ear check drill plays the cutoff's staircase (`drill_questions_at`), a value question is asked on the
//! generator's slider, the words about the sound are the generators', note naming is listed opt-in with its copy, and
//! the confusable skill pairs go to the view ([`confusable`]).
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

use enth_challenge::ear::question::{
    Clip, EarQuestion as Question, dial_round, drill_questions_at, level_match,
};
use enth_challenge::ear::scorers::EarKey as Key;
use enth_challenge::model::SCORING_SAMPLE_RATE;
use enth_render::RenderOutput;
use enth_session::Session;
use enth_session::ear::{
    EarEdit, EarExample, EarPhase, EarPlan, EarPost, EarPrepare, EarQuestion, EarRequest,
    EarResult, EarRunId, EarView,
};
use enth_ui::editor::Editor;
use enth_ui::editor::ear::{EarGame, EarLadder, EarMatch, EarRecord, ShellEar};
use parking_lot::Mutex;

use crate::game::{Game, TargetLoop, WorkerTask};

/// The ear log's schema (the `ENTH_EAR_LOG` test seam).
pub const LOG_SCHEMA: &str = "enth.ear-log/1";

/// What the panel hears when a clip cannot play because the Target slot is taken.
pub const SLOT_TAKEN: &str =
    "End your round or lesson step first: its sound plays where an ear clip would";

/// The games the Ear view lists, read from the crates that make them: the id, the family's generator, the title, the
/// ladder's height in this build, a session's length (docs/ear.md, "The games") and **what a level means in a physical
/// unit** where the game has one (lane EUF: [`ladder_of`], from the ladders' own definitions). Spot the change and
/// Interval stacks come first (the REAPER `ear` scenario clicks them by position). Dial it in is a Match-it game (a
/// constrained Recreate round the session runs, `apply_matches`); note naming is listed opt-in with its honest copy and is never in
/// a workout; Tap back (lane TAP) is not listed. No skills: [`games_for`] adds them for a learner.
pub fn games() -> Vec<EarGame> {
    use enth_challenge::ear::params;
    use enth_music::ear::Game as Music;
    let param = |id: u8, title: &str, items: u8| EarGame {
        id,
        generator: params::PARAMS_GENERATOR,
        title: title.to_owned(),
        levels: enth_challenge::ear::drill_levels(id),
        items,
        ladder: ladder_of(id),
        ..EarGame::default()
    };
    let music = |game: Music, items: u8| EarGame {
        id: game.id(),
        generator: enth_music::ear::LATEST_GENERATOR,
        title: game.title().to_owned(),
        levels: game.max_level(),
        items,
        ladder: ladder_of(game.id()),
        ..EarGame::default()
    };
    vec![
        param(params::SPOT_THE_CHANGE, "Spot the change", 16),
        music(Music::IntervalStacks, 20),
        param(params::EAR_CHECK, "Ear check", 40),
        music(Music::FrequencyFinder, 15),
        music(Music::ChordQuality, 15),
        music(Music::RhythmPattern, 10),
        music(Music::Progressions, 10),
        EarGame {
            matches: true,
            ..param(params::DIAL_IT_IN, "Dial it in", 8)
        },
        EarGame {
            opt_in: true,
            note: enth_music::ladder::facts::NOTE_NAMING_COPY.to_owned(),
            ..music(Music::NoteNaming, 20)
        },
    ]
}

/// What the levels of game `id` mean in a physical unit, from the ladders' own definitions (one source of truth: no
/// table here). Ear check: the cutoff staircase its drill plays, in semitones
/// (`enth_challenge::ear::ladder::check_staircase`). Interval stacks and note naming: semitones between the closest
/// options; Frequency finder: octaves (`enth_music::ladder::facts::physical`). `None` for a game with no one physical
/// axis (Spot the change and Dial it in mix controls; chords, rhythm and progressions have none): its thresholds stay
/// in levels.
pub fn ladder_of(id: u8) -> Option<EarLadder> {
    use enth_learn::drill::Unit;
    use enth_music::ladder::facts::{Axis, physical};
    if id == enth_challenge::ear::params::EAR_CHECK {
        let stairs = enth_challenge::ear::ladder::check_staircase();
        let unit = match stairs.unit {
            "st" => Unit::Semitones,
            "ct" => Unit::Cents,
            "%" => Unit::Percent,
            "x" => Unit::Ratio,
            _ => return None,
        };
        return Some(EarLadder {
            unit,
            milli: stairs
                .sizes
                .iter()
                .map(|s| (f64::from(*s) * 1000.0).round() as u32)
                .collect(),
        });
    }
    let (axis, milli) = physical(enth_music::ear::Game::from_id(id)?)?;
    Some(EarLadder {
        unit: match axis {
            Axis::Semitones => Unit::Semitones,
            Axis::Octaves => Unit::Octaves,
        },
        milli,
    })
}

/// The pairs of skills that are easily confused (docs/ear.md, "The drill player"), from the crates that own them:
/// minor against major intervals (`enth-music`), attack against decay and room against decay (`enth-challenge`). The
/// view hands them to the workout composer, which mixes two of a pair only once each was met alone.
pub fn confusable() -> Vec<(String, String)> {
    let mut pairs = enth_music::ladder::facts::confusable_skills();
    pairs.extend(enth_challenge::ear::ladder::confusable_skills());
    pairs
}

/// How many items of a level are read for their skills ([`games_for`]).
const SKILL_SAMPLE: u8 = 16;

/// [`games`] with the skills each game can drill for the learner of `progress`: the skills its questions train **at
/// the levels the learner has reached** (level 1 for a game never played), read off the generators' own questions, so
/// the workout composer never asks for a skill the learner has not met and a ladder that grows needs no table here.
pub fn games_for(progress: &enth_learn::Progress) -> Vec<EarGame> {
    let mut games = games();
    for game in &mut games {
        let reached = progress
            .drills
            .game(game.id)
            .level
            .clamp(1, game.levels.max(1));
        let mut skills = std::collections::BTreeSet::new();
        for level in 1..=reached {
            let spec = enth_challenge::model::EarSpec {
                game: game.id,
                generator: game.generator,
                level,
                seed: 1,
                count: SKILL_SAMPLE,
            };
            if game.matches {
                // A Match-it game has no questions: its rounds' own knobs name its skills.
                skills.extend(
                    (0..SKILL_SAMPLE)
                        .filter_map(|i| dial_round(&spec, i).ok().and_then(|r| r.skill)),
                );
            } else if let Ok(questions) = drill_questions_at(&spec, 0) {
                skills.extend(questions.into_iter().filter_map(|q| q.skill));
            }
        }
        game.skills = skills.into_iter().collect();
    }
    games
}

/// A run's questions on the worker's side: what to render, and the clips rendered so far.
struct Store {
    run: EarRunId,
    questions: Vec<Question>,
    /// Each question's replay-only clips (the counterfactuals), after its own: rendered when one is first played.
    replays: Vec<Vec<Clip>>,
    /// The rate the kept clips were rendered at.
    rate: u32,
    /// Rendered and level-matched clips by question: the open one and the next, never more.
    clips: BTreeMap<u32, Vec<RenderOutput>>,
}

impl Store {
    /// The clips of question `item` at `rate`, rendered now unless they are kept. A rate change drops what is kept.
    ///
    /// `replay` asks for the question's replay-only clips too (lane EUI): they are rendered the first time one is
    /// played and kept after the question's own, in the order the session lists them.
    fn clips_at(
        &mut self,
        item: u32,
        rate: u32,
        replay: bool,
    ) -> Result<Vec<RenderOutput>, String> {
        if self.rate != rate {
            self.clips.clear();
            self.rate = rate;
        }
        let question = self
            .questions
            .get(item as usize)
            .ok_or_else(|| format!("the run has no question {item}"))?;
        let own = question.clips.len();
        let extra = self
            .replays
            .get(item as usize)
            .map_or(&[][..], Vec::as_slice);
        let mut outs = match self.clips.get(&item) {
            Some(kept) => kept.clone(),
            None => render_question(question, rate)?,
        };
        if replay && outs.len() < own + extra.len() {
            outs.truncate(own);
            outs.extend(render_clips(extra, rate)?);
        }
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

/// A Match-it round (Dial it in) the shell started for the view: the round's words, from the challenge's own draw.
#[derive(Clone, Debug)]
struct Matching {
    control: String,
    skill: String,
    about: String,
}

/// The ear shell, in [`crate::game::Game`]: the run's questions and clips, the worker's posts, the ear log. Shared by
/// the threads that drain the session (interior mutability, short `parking_lot` locks, never the session's).
pub struct Ear {
    inner: Arc<Inner>,
    /// The id of the newest from-the-top set (never 0 once one is published).
    sets: AtomicU32,
    /// What the shell last said, for the panel.
    said: Mutex<Option<String>>,
    /// The progress file as last read, with the write count it was read at and the games it gives ([`Ear::offer`]).
    #[allow(
        clippy::type_complexity,
        reason = "one cached triple: the write count, the progress, the games"
    )]
    progress: Mutex<Option<(u64, Arc<enth_learn::Progress>, Vec<EarGame>)>>,
    /// What the Ear view left for the progress file, until [`Ear::act`] writes it after unlocking.
    records: Mutex<Vec<EarRecord>>,
    /// The Match-it round the session runs for the view (lane EUF): what to turn and what to say once submitted.
    matching: Mutex<Option<Matching>>,
    /// [`confusable`], built once (lane EAR, review F7): it reads the parameter generator's base patch, too much to
    /// rebuild every frame under the session lock.
    confusable: std::sync::OnceLock<Vec<(String, String)>>,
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
            progress: Mutex::new(None),
            records: Mutex::new(Vec::new()),
            matching: Mutex::new(None),
            confusable: std::sync::OnceLock::new(),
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
        self.write_records(game);
    }

    /// The Ear view's records ([`after_frame`] took them under the session lock), written to the per-user progress
    /// file here, after unlocking: a finished drill, the workout's end. Then the file is read back for the view. A
    /// write that fails is said on the panel; the game goes on.
    fn write_records(&self, game: &Game) {
        let records = std::mem::take(&mut *self.records.lock());
        if records.is_empty() {
            return;
        }
        let lessons = game.lessons();
        let file = lessons.progress();
        let today = crate::learn::today();
        for record in records {
            let written = match &record {
                EarRecord::Drill(summary) => {
                    self.log_line(&serde_json::json!({
                        "schema": LOG_SCHEMA,
                        "event": "drill",
                        "game": summary.game,
                        "items": summary.items,
                        "right": summary.right,
                        "start_level": summary.start_level,
                        "end_level": summary.end_level,
                    }));
                    file.observe_drill(summary, today)
                }
                EarRecord::WorkoutDone => {
                    self.log_line(
                        &serde_json::json!({ "schema": LOG_SCHEMA, "event": "workout_done" }),
                    );
                    file.finish_workout(today)
                }
                // A Match-it round is started and ended under the session lock ([`after_frame`]): nothing to write.
                _ => Ok(()),
            };
            if let Err(e) = written {
                *self.said.lock() = Some(format!("Progress could not be saved: {e}"));
            }
        }
        *self.progress.lock() = None;
    }

    /// The progress file and the games with the learner's skills, read when first asked and after every write of
    /// this process's (any instance's: `progress_writes`), so the view's workout follows the file.
    fn offer(&self, game: &Game) -> (Arc<enth_learn::Progress>, Vec<EarGame>) {
        let writes = crate::learn::progress_writes();
        let mut kept = self.progress.lock();
        if let Some((seen, progress, games)) = kept.as_ref()
            && *seen == writes
        {
            return (Arc::clone(progress), games.clone());
        }
        let progress = Arc::new(game.lessons().progress().load());
        let games = games_for(&progress);
        *kept = Some((writes, Arc::clone(&progress), games.clone()));
        (progress, games)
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
            let own = store
                .questions
                .get(item as usize)
                .map_or(0, |q| q.clips.len());
            let outs = match store.clips_at(item, rate, usize::from(example) >= own) {
                Ok(outs) => outs,
                Err(e) => {
                    *inner.failed.lock() = Some(e);
                    return None;
                }
            };
            // The next question's clips, ahead of its first Play (a failure there is said when it is played).
            let _ = store.clips_at(item + 1, rate, false);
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
    let questions = drill_questions_at(&plan.spec, plan.first).map_err(|e| {
        failure(
            e.code(),
            e.to_string(),
            "this build cannot play that game at that level: pick another, or update enth",
        )
    })?;
    let mut asked = Vec::with_capacity(questions.len());
    let mut replays = Vec::with_capacity(questions.len());
    for (k, q) in questions.iter().enumerate() {
        let (labels, clips) = replay_clips(plan, k as u32, q);
        asked.push(session_question(plan.spec.game, q, labels)?);
        replays.push(clips);
    }
    let mut store = Store {
        run: id,
        questions,
        replays,
        rate,
        clips: BTreeMap::new(),
    };
    store.clips_at(0, rate, false).map_err(|e| {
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
///
/// Lane EUI: `replays` are the labels of the replay-only clips ([`replay_clips`]), listed after the question's own.
/// Lane EUF: **a value question** (Frequency finder's slider level) is asked on the generator's own slider and judged
/// by its own key, and **the words about the sound** are the generator's (`Question::about`: "Cutoff went down 16
/// semitones, from 2kHz to 794Hz", "A minor third, 3 semitones, rising"): the shell passes them on unchanged.
fn session_question(game: u8, q: &Question, replays: Vec<String>) -> Result<EarQuestion, EarPost> {
    let labels: Vec<String> = match q.clips.len() {
        1 => vec!["Play".to_owned()],
        2 if game == enth_challenge::ear::params::SPOT_THE_CHANGE => {
            vec!["A".to_owned(), "B".to_owned()]
        }
        n => (1..=n).map(|i| i.to_string()).collect(),
    };
    let examples = labels
        .into_iter()
        .map(EarExample::open)
        .chain(replays.into_iter().map(EarExample::replay))
        .collect();
    let skill = q.skill.clone().unwrap_or_default();
    let asked = match (&q.key, &q.slider) {
        (Key::Choice { index, .. }, _) => EarQuestion::choice(
            skill,
            q.options.iter().map(|o| o.label.clone()).collect(),
            *index,
        ),
        (Key::Value(key), Some(slider)) => EarQuestion::value(
            skill,
            enth_session::ear::EarSlider::new(
                slider.name.clone(),
                slider.unit.clone(),
                slider.min,
                slider.max,
                slider.log,
            ),
            *key,
        ),
        _ => {
            return Err(failure(
                "not_built_yet",
                "this game is answered by tapping, which this build does not have yet",
                "pick another game",
            ));
        }
    };
    Ok(asked.with_examples(examples).about(q.about.clone()))
}

/// The replay-only clips of question `k` of `plan` (lane EUI; docs/ear.md, "Workouts": A, B and the answer): **what
/// each other option would have sounded like**, everything else held, with their button labels. Spot the change: B
/// with that option's control moved instead (`spot_option_draw`); a music game: the question as if that option were
/// right (`enth_music::ladder::with_answer`). Ear check has none (its options are the clips). At most what the
/// examples slot holds beside the question's own clips; a counterfactual that cannot be built is left out.
fn replay_clips(plan: &EarPlan, k: u32, q: &Question) -> (Vec<String>, Vec<Clip>) {
    use enth_challenge::ear::params;
    let none = (Vec::new(), Vec::new());
    let Key::Choice { index: key, .. } = &q.key else {
        return none;
    };
    let room = enth_session::ear::MAX_EXAMPLES.saturating_sub(q.clips.len());
    let spec = &plan.spec;
    let item = plan.first + k;
    let mut out = none;
    for (option, shown) in q.options.iter().enumerate() {
        if option == usize::from(*key) || out.0.len() >= room {
            continue;
        }
        let clip = match spec.game {
            params::SPOT_THE_CHANGE => u8::try_from(item)
                .ok()
                .zip(u8::try_from(option).ok())
                .and_then(|(i, o)| params::spot_option_draw(spec, i, o).ok())
                .and_then(|draw| draw.draw(&params::base(), params::phrase()).ok())
                .map(|drawn| Clip::Patch {
                    patch: Box::new(drawn.patch),
                    phrase: params::PARAMS_PHRASE,
                }),
            params::EAR_CHECK | params::DIAL_IT_IN => None,
            game => enth_music::ear::Game::from_id(game).and_then(|g| {
                let asked = enth_music::ear::question(g, spec.level, spec.seed, item).ok()?;
                let other =
                    enth_music::ladder::with_answer::with_answer(g, spec.level, &asked, option)?;
                let mut clips = enth_challenge::ear::question::music_question(0, &other)
                    .ok()?
                    .clips;
                (clips.len() == 1).then(|| clips.remove(0))
            }),
        };
        if let Some(clip) = clip {
            out.0.push(format!("{} instead", shown.label));
            out.1.push(clip);
        }
    }
    out
}

/// A question's clips at `rate`, each level-matched.
fn render_question(question: &Question, rate: u32) -> Result<Vec<RenderOutput>, String> {
    render_clips(&question.clips, rate)
}

/// `clips` at `rate`, each level-matched.
fn render_clips(clips: &[Clip], rate: u32) -> Result<Vec<RenderOutput>, String> {
    clips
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
    let (progress, games) = ear.offer(game);
    let matched = matched(ear, session);
    editor.set_ear(
        view,
        ShellEar {
            games,
            said: ear.said.lock().clone(),
            progress,
            today: crate::learn::today(),
            matched,
            confusable: ear.confusable.get_or_init(confusable).clone(),
        },
    );
}

/// The Match-it round as the view reads it: the knob to turn, and once the round's first submit is scored, whether it
/// passed and where the target's knob was. **A Reveal before any submit is a wrong answer** (lane EAR, review F1), with
/// the same words, so Next moves on instead of waiting for a submit the round no longer takes. A round the player
/// ended by hand (the Recreate bar's End menu) is gone from the session, and so from here: the view then waits, and
/// Close leaves the game.
fn matched(ear: &Ear, session: &Session) -> Option<EarMatch> {
    use enth_session::game::{GameEdit as _, Phase};
    let mut held = ear.matching.lock();
    if !session.ear_match_live() {
        *held = None;
        return None;
    }
    let m = held.as_ref()?;
    let round = session.round();
    let result = round.as_ref().and_then(|r| {
        r.first
            .as_ref()
            .map(|s| s.score.passed)
            .or((r.phase == Phase::Revealed).then_some(false))
    });
    Some(EarMatch {
        control: m.control.clone(),
        skill: m.skill.clone(),
        result,
        about: if result.is_some() {
            m.about.clone()
        } else {
            String::new()
        },
    })
}

/// The view's Match-it records, applied under the session lock: [`EarRecord::Match`] starts round `index` of
/// `params::dial_it_in(&spec, index)` as a Recreate round of the ear games' own origin (the worker prepares it as it
/// does any challenge), [`EarRecord::MatchEnd`] ends it and brings the player's patch back. A refused start (a lesson
/// or a round of the player's own is live) is said on the panel. The other records are returned for the progress file.
fn apply_matches(ear: &Ear, session: &mut Session, records: Vec<EarRecord>) -> Vec<EarRecord> {
    let mut rest = Vec::with_capacity(records.len());
    for record in records {
        match record {
            EarRecord::Match { spec, index } => {
                let started = u8::try_from(index)
                    .map_err(|_| "a Match-it set has at most 256 rounds".to_owned())
                    .and_then(|i| dial_round(&spec, i).map_err(|e| e.to_string()))
                    .and_then(|round| {
                        let held = Matching {
                            control: round.control,
                            skill: round.skill.unwrap_or_default(),
                            about: round.about,
                        };
                        session
                            .ear_match_start(round.challenge)
                            .map(|()| held)
                            .map_err(|e| format!("{e}: {}", e.hint()))
                    });
                match started {
                    Ok(held) => {
                        ear.log_line(&serde_json::json!({
                            "schema": LOG_SCHEMA,
                            "event": "match",
                            "game": spec.game,
                            "level": spec.level,
                            "index": index,
                            "control": held.control,
                        }));
                        *ear.matching.lock() = Some(held);
                    }
                    Err(why) => {
                        *ear.matching.lock() = None;
                        *ear.said.lock() = Some(format!("Dial it in could not start: {why}"));
                    }
                }
            }
            EarRecord::MatchEnd => {
                session.ear_match_end();
                *ear.matching.lock() = None;
            }
            other => rest.push(other),
        }
    }
    rest
}

/// After a frame, under the session lock: the Ear panel's intents applied to the session's ear, with the shell's clock
/// and a fresh seed for a run that starts. The requests they raise are acted on after unlocking ([`Ear::act`]).
pub fn after_frame(editor: &mut Editor, session: &mut Session, game: &Game) {
    editor.apply_ear(session, crate::game::now_ms(), crate::game::fresh_seed());
    // What the view leaves for the progress file (lane EUI): written after unlocking ([`Ear::act`]).
    let records = apply_matches(&game.ear, session, editor.take_ear_records());
    if !records.is_empty() {
        game.ear.records.lock().extend(records);
    }
    game.ear.log_state(EarEdit::ear(session).as_ref());
}
