//! **Owner: lane SKE** (`enth ear list|start|check`, freeze point F2e), then **EV4** (the rest of the command and the
//! agent tracks, additive). Pre-declared by lane S0e (R4).
//!
//! `enth ear` (docs/ear.md, "The session and the Ear view"; docs/agent-cli.md, "Ear games on the command line"): the
//! plugin's ear games on the command line, on the same functions, so an agent can take them too (paid agent runs only
//! with the owner's OK). Like `enth lesson` it is stateless: a set is `enth-music`'s `EarSpec` (game, generator, level,
//! seed, count), the questions are the frozen generators' (`enth_challenge::ear::question`), and the scorer judges
//! with no render. No network code.
//!
//! - `enth ear list` names the games this build has (`enth.ear-list/1`): the id, the short name, the levels, what a
//!   question is answered with, and whether this command plays it (every choice game; Dial it in is a Recreate round,
//!   Tap back waits for lane TAP).
//! - `enth ear start --game G [--level N] [--seed S] [--count N] [--out DIR] [--rate HZ]` (or `--code CODE`) prints a
//!   set's questions (`enth.ear/1`): each question's clips and options, **never its key or its skill**. `--out` writes
//!   every clip as a 32-bit float WAV, level-matched as the plugin plays it
//!   (`enth_challenge::ear::question::level_match`), for `enth describe`: a command line cannot play them.
//! - `enth ear check ... --answers 0,2,-,1` judges one answer per question, an option's index from 0 or `-` for none
//!   (`enth.ear-check/1`): the game's scorer (`ear/1`) through `EarSet::judge`, each question's key and skill, the
//!   percentage and the pass mark.
//!
//! Lane EV4 (the rest of the command, additive):
//!
//! - `--first N` on `start` and `check`: the set's questions from item `N` of its keyed streams
//!   (`question::questions_at`), which is how a burst on one skill is played. The outputs carry `first` when it is
//!   not 0.
//! - `enth ear find --game G --skill K [--level N] [--seed S] [--from I] [--count N]` (`enth.ear-find/1`): the first
//!   item at or after `--from` whose question trains the skill (`enth_challenge::ear::find_item`), the burst's
//!   `--first`. It names one item's skill, which names its answer: the burst that follows is practice.
//! - `--answers` takes an option's **label** as well as its index (`Semitones,Mode,-`), compared without case. A
//!   number is always an index (Ear check's options are labelled `1` to `3`, so they are answered by index).
//! - `enth ear drill --game G [--seed S] [--items N] [--start-level N] [--answers ...] [--out DIR]`
//!   (`enth.ear-drill/1`): one game on `enth-learn`'s 3-down/1-up staircase (`Drill::replay`), stateless like the
//!   rest: a drill is its spec and its answer log, so each call gives the answers so far and gets them judged, the
//!   level now, and the open question (or, after the last, the summary with the threshold in levels).
//!
//! Lane EAR (2026-12-19, EV4 meeting lane EUF): **a drill is the plugin's drill.** Its levels are
//! `enth_challenge::ear::drill_levels` and its questions `question::drill_questions_at`, as the plugin's Ear view
//! plays them, so an Ear check drill climbs the 8 rungs of its cutoff staircase instead of its set's one level; and it
//! stops at the last level answered by a choice (Frequency finder's level 11 is answered on a slider, which has no
//! option to name here, so its drill tops out at level 10).
//!
//! **A set's keys are computable by anyone who holds its spec**, and `check` prints them: this is practice, never
//! proof.

use std::path::{Path, PathBuf};

use enth_challenge::Challenge;
use enth_challenge::ear::code::EarChallengeCode;
use enth_challenge::ear::params;
use enth_challenge::ear::question::{self, EarSet, level_match};
use enth_challenge::ear::scorers::{self, Detail, EarAnswer, EarKey};
use enth_challenge::model::{EarSpec, SCORING_SAMPLE_RATE};
use enth_learn::drill::{Answer, Drill, DrillSpec};
use enth_learn::review::{BURST_ITEMS, Skill};
use enth_music::ear::Game;

use super::{Reply, Res};
use crate::error::{self, CliError};
use crate::patchio;
use crate::schema::{
    EarCheckOut, EarClipOut, EarDrillItemOut, EarDrillOut, EarDrillQuestionOut, EarDrillSummaryOut,
    EarFindOut, EarGameOut, EarItemOut, EarListOut, EarPickOut, EarQuestionOut, EarSpecOut,
    EarStartOut, ids,
};

/// `enth ear`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct Args {
    #[command(subcommand)]
    pub cmd: Sub,
}

/// Which set: a game, a level, a seed and a count, or the ear-challenge code that names all four.
#[derive(Clone, Debug, PartialEq, Eq, clap::Args)]
pub struct SetArgs {
    /// The game: its id or its short name (`enth ear list`): `spot`, `interval`, ...
    #[arg(long, value_name = "GAME", required_unless_present = "code")]
    pub game: Option<String>,
    /// The level, 1 = the easiest (`enth ear list` shows how many a game has).
    #[arg(long, value_name = "N", default_value_t = 1, conflicts_with = "code")]
    pub level: u8,
    /// The seed: the same seed gives the same questions on every machine.
    #[arg(long, value_name = "S", default_value_t = 1, conflicts_with = "code")]
    pub seed: u64,
    /// How many questions, 1 to 64.
    #[arg(long, value_name = "N", default_value_t = 10, conflicts_with = "code")]
    pub count: u8,
    /// An ear-challenge code instead of the four above (what `enth ear start` prints as `code`).
    #[arg(long, value_name = "CODE", conflicts_with = "game")]
    pub code: Option<String>,
    /// Start at this item of the set's questions instead of item 0: a burst's start (`enth ear find`).
    #[arg(long, value_name = "N", default_value_t = 0)]
    pub first: u32,
}

/// `enth ear`'s subcommands.
#[derive(Clone, Debug, PartialEq, Eq, clap::Subcommand)]
pub enum Sub {
    /// The ear games this build has, their levels, and which this command plays.
    List,
    /// A set's questions: what to listen to and the options, without the keys.
    Start {
        #[command(flatten)]
        set: SetArgs,
        /// Write every clip here as a WAV (`q01-a.wav`, ...), level-matched, for `enth describe`.
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// The sample rate of the clips written.
        #[arg(long, value_name = "HZ", default_value_t = SCORING_SAMPLE_RATE, requires = "out")]
        rate: u32,
    },
    /// Judge your answers to a set: the keys, what was right, the percentage.
    Check {
        #[command(flatten)]
        set: SetArgs,
        /// One answer per question, comma-separated: an option's index from 0 or its label, or `-` for none.
        #[arg(
            long,
            value_name = "A,B,...",
            required = true,
            allow_hyphen_values = true
        )]
        answers: String,
    },
    /// Where the next burst on one skill starts: the item to give `start` and `check` as `--first`.
    Find {
        /// The game: its id or its short name (`enth ear list`).
        #[arg(long, value_name = "GAME")]
        game: String,
        /// The level, 1 = the easiest.
        #[arg(long, value_name = "N", default_value_t = 1)]
        level: u8,
        /// The seed of the set the burst is taken from.
        #[arg(long, value_name = "S", default_value_t = 1)]
        seed: u64,
        /// The skill, as `enth ear check` prints it: `svf.cutoff`, `ear.interval.P5`.
        #[arg(long, value_name = "SKILL")]
        skill: String,
        /// Search from this item on.
        #[arg(long, value_name = "N", default_value_t = 0)]
        from: u32,
        /// How many questions the burst has (a burst that moves a Review box has 5).
        #[arg(long, value_name = "N", default_value_t = BURST_ITEMS)]
        count: u8,
    },
    /// A drill: one game on a 3-down/1-up staircase. Give the answers so far; get them judged and the next question.
    Drill {
        /// The game: its id or its short name (`enth ear list`).
        #[arg(long, value_name = "GAME")]
        game: String,
        /// The seed: the same seed and answers give the same drill on every machine.
        #[arg(long, value_name = "S", default_value_t = 1)]
        seed: u64,
        /// How many questions the drill asks, 1 to 64.
        #[arg(long, value_name = "N", default_value_t = 40)]
        items: u8,
        /// The level the staircase starts at.
        #[arg(long, value_name = "N", default_value_t = 1)]
        start_level: u8,
        /// The answers so far, in order, comma-separated: an option's index from 0 or its label, or `-` for none.
        #[arg(long, value_name = "A,B,...", allow_hyphen_values = true)]
        answers: Option<String>,
        /// Write the open question's clips here as WAVs (`d01-a.wav`, ...), level-matched, for `enth describe`.
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// The sample rate of the clips written.
        #[arg(long, value_name = "HZ", default_value_t = SCORING_SAMPLE_RATE, requires = "out")]
        rate: u32,
    },
}

/// Run `enth ear`.
pub fn run(args: &Args) -> Res {
    match &args.cmd {
        Sub::List => Ok(list()),
        Sub::Start { set, out, rate } => start(set, out.as_deref(), *rate),
        Sub::Check { set, answers } => check(set, answers),
        Sub::Find {
            game,
            level,
            seed,
            skill,
            from,
            count,
        } => find(game, *level, *seed, skill, *from, *count),
        Sub::Drill {
            game,
            seed,
            items,
            start_level,
            answers,
            out,
            rate,
        } => drill(
            game,
            *seed,
            *items,
            *start_level,
            answers.as_deref(),
            out.as_deref(),
            *rate,
        ),
    }
}

/// The parameter games' short names and titles (ids 1 to 3; `enth-music` names the music games).
const PARAM_GAMES: [(u8, &str, &str); 3] = [
    (params::SPOT_THE_CHANGE, "spot", "Spot the change"),
    (params::DIAL_IT_IN, "dial", "Dial it in"),
    (params::EAR_CHECK, "check", "Ear check"),
];

fn games() -> Vec<EarGameOut> {
    let mut games: Vec<EarGameOut> = PARAM_GAMES
        .iter()
        .map(|&(id, key, title)| {
            let dial = id == params::DIAL_IT_IN;
            EarGameOut {
                id,
                key: key.to_owned(),
                title: title.to_owned(),
                generator: params::PARAMS_GENERATOR,
                levels: params::top_level(id),
                answer: if dial { "patch" } else { "choice" }.to_owned(),
                playable: !dial,
                note: dial.then(|| {
                    "a Recreate round on one knob: play it in the plugin (its rounds are draw challenges)"
                        .to_owned()
                }),
            }
        })
        .collect();
    games.extend(Game::ALL.iter().map(|g| {
        let taps = g.answer_kind(1) == enth_music::ear::AnswerKind::Taps;
        let slider =
            (1..=g.max_level()).find(|l| g.answer_kind(*l) == enth_music::ear::AnswerKind::Value);
        EarGameOut {
            id: g.id(),
            key: g.key().to_owned(),
            title: g.title().to_owned(),
            generator: enth_music::ear::LATEST_GENERATOR,
            levels: g.max_level(),
            answer: if taps { "taps" } else { "choice" }.to_owned(),
            playable: !taps,
            note: if taps {
                Some("answered by tapping, which this build does not have yet".to_owned())
            } else {
                slider.map(|l| {
                    format!(
                        "from level {l} it is answered on a slider: play those levels in the plugin"
                    )
                })
            },
        }
    }));
    games
}

fn list() -> Reply {
    Reply::new(&EarListOut {
        schema: ids::EAR_LIST.to_owned(),
        games: games(),
    })
}

fn spec_out(spec: &EarSpec) -> EarSpecOut {
    EarSpecOut {
        game: spec.game,
        generator: spec.generator,
        level: spec.level,
        seed: spec.seed,
        count: spec.count,
    }
}

/// The set the arguments name, and its game's row.
fn resolve(set: &SetArgs) -> Result<(EarSpec, EarGameOut), CliError> {
    let games = games();
    let spec = if let Some(code) = &set.code {
        *EarChallengeCode::decode(code)
            .map_err(|e| {
                error::invalid(
                    e.code(),
                    format!("--code {}: {e}", code.trim()),
                    "give the `code` an `enth ear start` printed, or name the set with --game, --level, --seed and --count",
                )
            })?
            .spec()
    } else {
        let game = named(&games, set.game.as_deref().unwrap_or_default())?;
        EarSpec {
            game: game.id,
            generator: game.generator,
            level: set.level,
            seed: set.seed,
            count: set.count,
        }
    };
    let game = games
        .into_iter()
        .find(|g| g.id == spec.game)
        .ok_or_else(|| {
            error::invalid(
                "code_too_new",
                format!("game {} is not in this build", spec.game),
                "update enth",
            )
        })?;
    playable(&game)?;
    Ok((spec, game))
}

/// The game `--game` names: its short name or its id.
fn named<'a>(games: &'a [EarGameOut], name: &str) -> Result<&'a EarGameOut, CliError> {
    let name = name.trim();
    let wanted = name.to_ascii_lowercase();
    games
        .iter()
        .find(|g| g.key == wanted || g.id.to_string() == wanted)
        .ok_or_else(|| {
            let names: Vec<&str> = games.iter().map(|g| g.key.as_str()).collect();
            error::usage(
                "unknown_game",
                format!("--game {name}: no such ear game"),
                format!(
                    "one of {} (or its id); `enth ear list` shows them",
                    names.join(", ")
                ),
            )
        })
}

fn playable(game: &EarGameOut) -> Result<(), CliError> {
    if game.playable {
        return Ok(());
    }
    Err(error::invalid(
        "not_playable_here",
        format!(
            "`enth ear` does not play {}: {}",
            game.title,
            game.note.as_deref().unwrap_or_default()
        ),
        "`enth ear list` shows the games it plays",
    ))
}

/// A set's questions from item `first` on, and the scoring that judges them.
struct Prepared {
    questions: Vec<question::EarQuestion>,
    scoring: enth_challenge::model::ScoringSpec,
}

/// The set's questions and how they are judged (`Challenge::ear`, then `prepare`: the checks every ear challenge gets).
fn prepare(spec: EarSpec, first: u32, game: &EarGameOut) -> Result<Prepared, CliError> {
    let refused = |e: &enth_challenge::model::ChallengeError| {
        error::invalid(
            e.code(),
            format!("{} cannot be played like this: {e}", game.title),
            format!(
                "{} (levels 1 to {}, a count of 1 to 64, a seed below 2^53)",
                e.hint(),
                game.levels
            ),
        )
    };
    let challenge = Challenge::ear(spec).map_err(|e| refused(&e))?;
    let set: EarSet = question::prepare(&challenge).map_err(|e| refused(&e))?;
    // A level answered on a slider (Frequency finder's last; lane EUF) has no option to name on a command line.
    if set.questions().iter().any(|q| q.slider.is_some()) {
        return Err(error::invalid(
            "not_playable_here",
            format!(
                "`enth ear` does not play level {} of {}: it is answered on a slider",
                spec.level, game.title
            ),
            "play that level in the plugin, or pick a lower level: its answers are choices",
        ));
    }
    let questions = if first == 0 {
        set.questions().to_vec()
    } else {
        question::questions_at(&spec, first).map_err(|e| {
            error::invalid(
                e.code(),
                format!("--first {first}: {e}"),
                "give a smaller --first (`enth ear find` prints one)",
            )
        })?
    };
    Ok(Prepared {
        questions,
        scoring: set.scoring().clone(),
    })
}

fn set_flags(spec: &EarSpec, first: u32, key: &str) -> String {
    let first = if first == 0 {
        String::new()
    } else {
        format!(" --first {first}")
    };
    format!(
        "--game {key} --level {} --seed {} --count {}{first}",
        spec.level, spec.seed, spec.count
    )
}

/// What a question's clips are called: the plugin's panel says the same.
fn clip_labels(game: u8, clips: usize) -> Vec<String> {
    match clips {
        1 => vec!["Play".to_owned()],
        2 if game == params::SPOT_THE_CHANGE => vec!["A".to_owned(), "B".to_owned()],
        n => (1..=n).map(|i| i.to_string()).collect(),
    }
}

fn write_clip(path: &Path, out: &enth_render::RenderOutput) -> Result<(), CliError> {
    let shown = patchio::show(path);
    let fail = |e: hound::Error| {
        error::failed(
            "write_failed",
            format!("cannot write {shown}: {e}"),
            "check that the directory exists and is writable",
        )
        .in_file(shown.clone())
    };
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: out.sample_rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(fail)?;
    for (l, r) in out.left.iter().zip(&out.right) {
        w.write_sample(*l).map_err(fail)?;
        w.write_sample(*r).map_err(fail)?;
    }
    w.finalize().map_err(fail)
}

fn check_out_dir(out: Option<&Path>, rate: u32) -> Result<(), CliError> {
    let Some(dir) = out else {
        return Ok(());
    };
    if !(8_000..=192_000).contains(&rate) {
        return Err(error::usage(
            "bad_rate",
            format!("--rate {rate}: a sample rate is 8000 to 192000 Hz"),
            "leave --rate out for 48000",
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| error::write_failed(&patchio::show(dir), &e))
}

/// A question's clips by label; with `out`, each rendered at `rate`, level-matched and written as `<stem>-<label>.wav`.
fn clips_out(
    q: &question::EarQuestion,
    game: u8,
    out: Option<&Path>,
    rate: u32,
    stem: &str,
) -> Result<Vec<EarClipOut>, CliError> {
    let labels = clip_labels(game, q.clips.len());
    let mut clips = Vec::with_capacity(labels.len());
    for (clip, label) in q.clips.iter().zip(labels) {
        let (file, seconds) = match out {
            Some(dir) => {
                let mut audio = clip.render_at(rate).map_err(|e| {
                    error::failed(
                        e.code(),
                        format!("question {stem} cannot be rendered: {e}"),
                        "report it with the game, the level and the seed",
                    )
                })?;
                level_match(&mut audio);
                let path = dir.join(format!("{stem}-{}.wav", label.to_ascii_lowercase()));
                write_clip(&path, &audio)?;
                let seconds = audio.frames() as f64 / f64::from(rate);
                (Some(patchio::show(&path)), Some(seconds))
            }
            None => (None, None),
        };
        clips.push(EarClipOut {
            label,
            file,
            seconds,
        });
    }
    Ok(clips)
}

fn start(set: &SetArgs, out: Option<&Path>, rate: u32) -> Res {
    let (spec, game) = resolve(set)?;
    let prepared = prepare(spec, set.first, &game)?;
    check_out_dir(out, rate)?;
    let mut questions = Vec::with_capacity(prepared.questions.len());
    for q in &prepared.questions {
        questions.push(EarQuestionOut {
            item: q.index,
            clips: clips_out(q, spec.game, out, rate, &format!("q{:02}", q.index + 1))?,
            options: q.options.iter().map(|o| o.label.clone()).collect(),
        });
    }
    let flags = set_flags(&spec, set.first, &game.key);
    let listen = if out.is_some() {
        "listen with `enth describe <clip.wav>`"
    } else {
        "add --out DIR to get the clips as WAVs"
    };
    Ok(Reply::new(&EarStartOut {
        schema: ids::EAR.to_owned(),
        title: game.title,
        spec: spec_out(&spec),
        first: set.first,
        code: EarChallengeCode::new(spec).map(|c| c.encode()),
        sample_rate: out.map(|_| rate),
        questions,
        next: format!(
            "{listen}; then `enth ear check {flags} --answers ...`: one option index (from 0) or label per question, `-` for none"
        ),
    }))
}

/// One answer: `-` for none, an option's index from 0, or its label (without case). A number is always an index.
fn parse_answer(
    part: &str,
    q: &question::EarQuestion,
    number: u32,
) -> Result<Option<EarAnswer>, CliError> {
    let part = part.trim();
    if part == "-" {
        return Ok(None);
    }
    let by_index = part
        .parse::<u8>()
        .ok()
        .filter(|i| usize::from(*i) < q.options.len());
    let by_label = || {
        if part.is_empty() || part.parse::<u64>().is_ok() {
            return None;
        }
        q.options
            .iter()
            .position(|o| o.label.eq_ignore_ascii_case(part))
            .and_then(|i| u8::try_from(i).ok())
    };
    by_index
        .or_else(by_label)
        .map(|i| Some(EarAnswer::Choice(i)))
        .ok_or_else(|| {
            let labels: Vec<&str> = q.options.iter().map(|o| o.label.as_str()).collect();
            error::usage(
                "bad_answers",
                format!(
                    "--answers: `{part}` is not an option of question {number} (it has options 0 to {}: {})",
                    q.options.len() - 1,
                    labels.join(", ")
                ),
                "an answer is the index of an option, from 0, or its label, as `enth ear start` lists them; `-` for none",
            )
        })
}

/// `--answers`: one per question, an index into that question's options, its label, or `-`.
fn parse_answers(
    text: &str,
    questions: &[question::EarQuestion],
) -> Result<Vec<Option<EarAnswer>>, CliError> {
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != questions.len() {
        return Err(error::usage(
            "bad_answers",
            format!(
                "--answers has {} answers and the set has {} questions",
                parts.len(),
                questions.len()
            ),
            "give one answer per question, comma-separated; `-` for a question you leave out",
        ));
    }
    parts
        .iter()
        .zip(questions)
        .map(|(part, q)| parse_answer(part, q, u32::from(q.index)))
        .collect()
}

fn pick(q: &question::EarQuestion, index: u8) -> EarPickOut {
    EarPickOut {
        index,
        label: q
            .options
            .get(usize::from(index))
            .map(|o| o.label.clone())
            .unwrap_or_default(),
    }
}

fn key_index(q: &question::EarQuestion) -> u8 {
    match &q.key {
        EarKey::Choice { index, .. } => *index,
        _ => 0,
    }
}

fn check(set: &SetArgs, answers: &str) -> Res {
    let (spec, game) = resolve(set)?;
    let prepared = prepare(spec, set.first, &game)?;
    let given = parse_answers(answers, &prepared.questions)?;
    let keys: Vec<EarKey> = prepared.questions.iter().map(|q| q.key.clone()).collect();
    let score = scorers::judge_set(&prepared.scoring, &keys, &given).map_err(|e| {
        error::invalid(
            e.code(),
            format!("the answers cannot be judged: {e}"),
            e.hint(),
        )
    })?;
    let items = prepared
        .questions
        .iter()
        .zip(&score.items)
        .map(|(q, judged)| {
            let key = key_index(q);
            let answer = match judged.detail {
                Detail::Choice { answer, .. } => Some(pick(q, answer)),
                _ => None,
            };
            EarItemOut {
                item: q.index,
                answer,
                key: pick(q, key),
                right: judged.right,
                skill: q.skill.clone(),
                steps: q.steps,
            }
        })
        .collect();
    Ok(Reply::new(&EarCheckOut {
        schema: ids::EAR_CHECK.to_owned(),
        title: game.title,
        spec: spec_out(&spec),
        first: set.first,
        scorer: score.scorer.to_string(),
        items,
        right: score.right,
        percent: score.percent,
        pass_mark: prepared.scoring.pass_mark,
        passed: score.passed,
        next: format!(
            "another set: `enth ear start --game {} --level {} --seed {}` (a new seed gives new questions)",
            game.key,
            spec.level,
            spec.seed + 1
        ),
    }))
}

fn find(name: &str, level: u8, seed: u64, skill: &str, from: u32, count: u8) -> Res {
    let games = games();
    let game = named(&games, name)?.clone();
    playable(&game)?;
    let spec = EarSpec {
        game: game.id,
        generator: game.generator,
        level,
        seed,
        count,
    };
    // The same checks a set gets, so a bad level or count is refused as `start` refuses it.
    prepare(spec, 0, &game)?;
    let skill = skill.trim();
    let first = enth_challenge::ear::find_item(&spec, skill, from).ok_or_else(|| {
        error::invalid(
            "no_such_item",
            format!(
                "no question of {} at level {level} from item {from} on trains `{skill}`",
                game.title
            ),
            "a skill is spelled as `enth ear check` prints it (`svf.cutoff`, `ear.interval.P5`); another level may have it",
        )
    })?;
    // The burst must be playable from there (a parameter game numbers its items by a byte).
    prepare(spec, first, &game)?;
    let flags = set_flags(&spec, first, &game.key);
    Ok(Reply::new(&EarFindOut {
        schema: ids::EAR_FIND.to_owned(),
        title: game.title,
        spec: spec_out(&spec),
        skill: skill.to_owned(),
        from,
        first,
        next: format!(
            "play the burst: `enth ear start {flags}`, then `enth ear check {flags} --answers ...`; the next burst on this skill: --from {}",
            first.saturating_add(u32::from(count))
        ),
    }))
}

/// How many levels a drill of `game` climbs (lane EAR): the plugin's drill (`enth_challenge::ear::drill_levels`: Ear
/// check on the rungs of its cutoff staircase, any other game on its ladder), up to the last level answered by a
/// choice. A slider level (Frequency finder's 11, lane EUF) has no option to name on a command line.
fn drill_levels(game: &EarGameOut) -> u8 {
    let top = enth_challenge::ear::drill_levels(game.id);
    match Game::from_id(game.id) {
        Some(music) => (1..=top)
            .take_while(|l| music.answer_kind(*l) == enth_music::ear::AnswerKind::Choice)
            .last()
            .unwrap_or(0),
        None => top,
    }
}

fn drill(
    name: &str,
    seed: u64,
    items: u8,
    start_level: u8,
    answers: Option<&str>,
    out: Option<&Path>,
    rate: u32,
) -> Res {
    let games = games();
    let game = named(&games, name)?.clone();
    playable(&game)?;
    let levels = drill_levels(&game);
    let spec = DrillSpec::new(game.id, levels, items, seed)
        .starting_at(start_level)
        .with_generator(game.generator);
    let mut drill = Drill::new(spec).map_err(|e| {
        error::usage(
            "bad_drill",
            format!("{} cannot be drilled like this: {e}", game.title),
            format!("--items is 1 to 64, --start-level 1 to {levels}, --seed below 2^53"),
        )
    })?;
    check_out_dir(out, rate)?;
    // The open question of the drill: one question of a one-question set (`Item::plan`, the mapping the plugin uses).
    let open = |drill: &Drill| -> Result<Option<(u32, u8, question::EarQuestion)>, CliError> {
        let Some(item) = drill.next_item() else {
            return Ok(None);
        };
        let (spec, first) = item.plan();
        let mut qs = question::drill_questions_at(&spec, first).map_err(|e| {
            error::invalid(
                e.code(),
                format!("{} cannot be drilled like this: {e}", game.title),
                e.hint(),
            )
        })?;
        Ok(qs.pop().map(|q| (item.index, item.level, q)))
    };
    let parts: Vec<&str> = match answers.map(str::trim) {
        None | Some("") => Vec::new(),
        Some(text) => text.split(',').collect(),
    };
    if parts.len() > usize::from(items) {
        return Err(error::usage(
            "bad_answers",
            format!(
                "--answers has {} answers and the drill has {items} questions",
                parts.len()
            ),
            "give the answers so far, in order, comma-separated; `-` for a question you leave out",
        ));
    }
    let mut answered = Vec::with_capacity(parts.len());
    for part in parts {
        let Some((index, level, q)) = open(&drill)? else {
            break;
        };
        let given = parse_answer(part, &q, index)?;
        let key = key_index(&q);
        let answer = match given {
            Some(EarAnswer::Choice(i)) => Some(i),
            _ => None,
        };
        let right = answer == Some(key);
        let skill = q.skill.as_deref().and_then(Skill::parse);
        drill
            .answer(Answer::new(index, skill, right))
            .map_err(|e| {
                error::failed(
                    "bad_drill",
                    format!("the drill refused answer {index}: {e}"),
                    "report it with the game, the seed and the answers",
                )
            })?;
        answered.push(EarDrillItemOut {
            item: index,
            level,
            answer: answer.map(|i| pick(&q, i)),
            key: pick(&q, key),
            right,
            skill: q.skill.clone(),
        });
    }
    let question = match open(&drill)? {
        Some((index, level, q)) => Some(EarDrillQuestionOut {
            item: index,
            level,
            clips: clips_out(&q, game.id, out, rate, &format!("d{:02}", index + 1))?,
            options: q.options.iter().map(|o| o.label.clone()).collect(),
        }),
        None => None,
    };
    let sum = drill.summary();
    let done = drill.is_done();
    let flags = format!(
        "--game {} --seed {seed} --items {items} --start-level {start_level}",
        game.key
    );
    let next = if done {
        format!(
            "the drill is done; the next one starts at level {}: `enth ear drill --game {} --seed {} --items {items} --start-level {}`",
            sum.end_level,
            game.key,
            seed + 1,
            sum.end_level
        )
    } else {
        let listen = if out.is_some() {
            "listen with `enth describe <clip.wav>`"
        } else {
            "add --out DIR to get the open question's clips as WAVs"
        };
        format!(
            "{listen}; then `enth ear drill {flags} --answers ...` with every answer so far and this question's: an option index (from 0) or label, `-` for none"
        )
    };
    Ok(Reply::new(&EarDrillOut {
        schema: ids::EAR_DRILL.to_owned(),
        title: game.title.clone(),
        game: game.id,
        generator: game.generator,
        seed,
        items,
        levels,
        start_level,
        right: sum.right,
        level: drill.level(),
        done,
        question,
        summary: done.then(|| EarDrillSummaryOut {
            end_level: sum.end_level,
            peak_level: sum.peak_level,
            reversals: sum.reversals,
            threshold: sum.threshold,
            percent: sum.success_pct(),
        }),
        sample_rate: out.filter(|_| !done).map(|_| rate),
        answered,
        next,
    }))
}
