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
//! **A set's keys are computable by anyone who holds its spec**, and `check` prints them: this is practice, never
//! proof.

use std::path::{Path, PathBuf};

use enth_challenge::Challenge;
use enth_challenge::ear::code::EarChallengeCode;
use enth_challenge::ear::params;
use enth_challenge::ear::question::{self, EarSet, level_match};
use enth_challenge::ear::scorers::{Detail, EarAnswer, EarKey};
use enth_challenge::model::{EarSpec, SCORING_SAMPLE_RATE};
use enth_music::ear::Game;

use super::{Reply, Res};
use crate::error::{self, CliError};
use crate::patchio;
use crate::schema::{
    EarCheckOut, EarClipOut, EarGameOut, EarItemOut, EarListOut, EarPickOut, EarQuestionOut,
    EarSpecOut, EarStartOut, ids,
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
        /// One answer per question, comma-separated: an option's index from 0, or `-` for none.
        #[arg(long, value_name = "A,B,...", required = true)]
        answers: String,
    },
}

/// Run `enth ear`.
pub fn run(args: &Args) -> Res {
    match &args.cmd {
        Sub::List => Ok(list()),
        Sub::Start { set, out, rate } => start(set, out.as_deref(), *rate),
        Sub::Check { set, answers } => check(set, answers),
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
        let name = set.game.as_deref().unwrap_or_default().trim();
        let wanted = name.to_ascii_lowercase();
        let game = games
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
            })?;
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
    if !game.playable {
        return Err(error::invalid(
            "not_playable_here",
            format!(
                "`enth ear` does not play {}: {}",
                game.title,
                game.note.as_deref().unwrap_or_default()
            ),
            "`enth ear list` shows the games it plays",
        ));
    }
    Ok((spec, game))
}

/// The set's questions and how they are judged (`Challenge::ear`, then `prepare`: the checks every ear challenge gets).
fn prepare(spec: EarSpec, game: &EarGameOut) -> Result<EarSet, CliError> {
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
    let set = question::prepare(&challenge).map_err(|e| refused(&e))?;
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
    Ok(set)
}

fn set_flags(spec: &EarSpec, key: &str) -> String {
    format!(
        "--game {key} --level {} --seed {} --count {}",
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

fn start(set: &SetArgs, out: Option<&Path>, rate: u32) -> Res {
    let (spec, game) = resolve(set)?;
    let prepared = prepare(spec, &game)?;
    if let Some(dir) = out {
        if !(8_000..=192_000).contains(&rate) {
            return Err(error::usage(
                "bad_rate",
                format!("--rate {rate}: a sample rate is 8000 to 192000 Hz"),
                "leave --rate out for 48000",
            ));
        }
        std::fs::create_dir_all(dir).map_err(|e| error::write_failed(&patchio::show(dir), &e))?;
    }
    let mut questions = Vec::with_capacity(prepared.questions().len());
    for q in prepared.questions() {
        let labels = clip_labels(spec.game, q.clips.len());
        let mut clips = Vec::with_capacity(labels.len());
        for (clip, label) in q.clips.iter().zip(labels) {
            let (file, seconds) = match out {
                Some(dir) => {
                    let mut audio = clip.render_at(rate).map_err(|e| {
                        error::failed(
                            e.code(),
                            format!("question {} cannot be rendered: {e}", q.index),
                            "report it with the game, the level and the seed",
                        )
                    })?;
                    level_match(&mut audio);
                    let path = dir.join(format!(
                        "q{:02}-{}.wav",
                        q.index + 1,
                        label.to_ascii_lowercase()
                    ));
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
        questions.push(EarQuestionOut {
            item: q.index,
            clips,
            options: q.options.iter().map(|o| o.label.clone()).collect(),
        });
    }
    let flags = set_flags(&spec, &game.key);
    let listen = if out.is_some() {
        "listen with `enth describe <clip.wav>`"
    } else {
        "add --out DIR to get the clips as WAVs"
    };
    Ok(Reply::new(&EarStartOut {
        schema: ids::EAR.to_owned(),
        title: game.title,
        spec: spec_out(&spec),
        code: EarChallengeCode::new(spec).map(|c| c.encode()),
        sample_rate: out.map(|_| rate),
        questions,
        next: format!(
            "{listen}; then `enth ear check {flags} --answers ...`: one option index (from 0) per question, `-` for none"
        ),
    }))
}

/// `--answers`: one per question, an index into that question's options or `-`.
fn parse_answers(text: &str, set: &EarSet) -> Result<Vec<Option<EarAnswer>>, CliError> {
    let parts: Vec<&str> = text.split(',').map(str::trim).collect();
    let questions = set.questions();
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
        .map(|(part, q)| {
            if *part == "-" {
                return Ok(None);
            }
            part.parse::<u8>()
                .ok()
                .filter(|i| usize::from(*i) < q.options.len())
                .map(|i| Some(EarAnswer::Choice(i)))
                .ok_or_else(|| {
                    error::usage(
                        "bad_answers",
                        format!(
                            "--answers: `{part}` is not an option of question {} (it has options 0 to {})",
                            q.index,
                            q.options.len() - 1
                        ),
                        "an answer is the index of an option, from 0, as `enth ear start` lists them; `-` for none",
                    )
                })
        })
        .collect()
}

fn check(set: &SetArgs, answers: &str) -> Res {
    let (spec, game) = resolve(set)?;
    let prepared = prepare(spec, &game)?;
    let given = parse_answers(answers, &prepared)?;
    let score = prepared.judge(&given).map_err(|e| {
        error::invalid(
            e.code(),
            format!("the answers cannot be judged: {e}"),
            e.hint(),
        )
    })?;
    let pick = |q: &question::EarQuestion, index: u8| EarPickOut {
        index,
        label: q
            .options
            .get(usize::from(index))
            .map(|o| o.label.clone())
            .unwrap_or_default(),
    };
    let items = prepared
        .questions()
        .iter()
        .zip(&score.items)
        .map(|(q, judged)| {
            let key = match &q.key {
                EarKey::Choice { index, .. } => *index,
                _ => 0,
            };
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
        scorer: score.scorer.to_string(),
        items,
        right: score.right,
        percent: score.percent,
        pass_mark: prepared.scoring().pass_mark,
        passed: score.passed,
        next: format!(
            "another set: `enth ear start --game {} --level {} --seed {}` (a new seed gives new questions)",
            game.key,
            spec.level,
            spec.seed + 1
        ),
    }))
}
