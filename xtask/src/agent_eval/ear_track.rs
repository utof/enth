//! `cargo xtask agent-eval ear`: the agent ear track (R4 lane EV4; docs/agent-evals.md, "The ear track").
//!
//! An agent takes the ear games through `enth ear`: list the games, start a set from its code and write its clips,
//! listen with `enth describe` and check once, play a burst on one skill, play a drill on its staircase. A goal is
//! one of those tasks on a fixed set (a game, a level, a seed, a count) or a fixed drill. The **judge** is `enth`
//! again on the judge's own files (`ear list`, `ear start`, `ear check`, `ear find`, `ear drill`), plus the trial's
//! call log for the rule no file shows: `check` and `drill` print keys, so **the first answer stands**.
//!
//! What exists: the set on disk (`ear-track.toml`, `ear-goals/`, `ear-witness/`, `prompts/ear*.md`), the checks that
//! keep it honest (`ear goals`: every command and flag a goal needs is in `--help` and on `enth guide --topic ear`),
//! and the dry run (`ear --dry-run`): the witness (scripted calls of an **ideal listener**, whose answers the harness
//! fills in from the judge's own keys), the judge, and two controls: an empty answer fails every check, and the
//! first-option bot (option 0 to every question) fails every goal that asks for listening. **There is no model
//! runner**: a run without `--dry-run` is refused, so this file cannot spend money.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use super::duel_track::{
    Call, DuelBudget, boolean, enth, enth_ok, help_text, inside, lookup, mkdir, number, passed,
    read_toml, split_need,
};
use super::goal::fill;
use super::run::{Opts, ensure_enth};
use super::util;

/// A goal file's schema.
pub const GOAL_SCHEMA: &str = "enth.agent-eval-ear/1";
/// A witness file's schema.
pub const WITNESS_SCHEMA: &str = "enth.agent-eval-ear-witness/1";
/// `ear-track.toml`'s schema.
pub const SET_SCHEMA: &str = "enth.agent-eval-ear-set/1";
/// A trial's `result.json`.
pub const TRIAL_SCHEMA: &str = "enth.agent-eval-ear.trial/1";
/// A run's `summary.json`.
pub const SUMMARY_SCHEMA: &str = "enth.agent-eval-ear.summary/1";

/// The judge's checks, each with the answer keys it reads.
const CHECKS: &[(&str, &[&str])] = &[
    ("games", &["playable", "levels"]),
    ("set_read", &["title", "questions", "options"]),
    ("clips_written", &["clips"]),
    ("first_check_passes", &[]),
    ("result_read", &["right", "percent", "passed"]),
    ("burst_found", &["first"]),
    ("burst_played", &["burst_right"]),
    ("drill_done", &["end_level", "drill_right"]),
    ("drill_answers_stand", &[]),
    ("drill_climbs", &[]),
];

/// The checks that read the goal's `[set]`, its `set.skill`, and its `[drill]`.
const NEEDS_SET: &[&str] = &[
    "games",
    "set_read",
    "clips_written",
    "first_check_passes",
    "result_read",
    "burst_found",
    "burst_played",
];
const NEEDS_SKILL: &[&str] = &["burst_found", "burst_played"];
const NEEDS_DRILL: &[&str] = &["drill_done", "drill_answers_stand", "drill_climbs"];
/// The checks that only listening passes: the first-option bot must fail them.
const LISTENING: &[&str] = &["first_check_passes", "drill_climbs"];

/// The placeholders a brief may name. The ideal listener's (`{keys}`, `{key_labels}`, `{burst_keys}`,
/// `{drill_keys}`) are for witnesses only.
const BRIEF_PLACEHOLDERS: &[&str] = &[
    "code",
    "game",
    "title",
    "level",
    "seed",
    "count",
    "skill",
    "items",
    "start_level",
    "reach",
];

// ---------------------------------------------------------------------------------------------------------------
// The set on disk
// ---------------------------------------------------------------------------------------------------------------

/// The set a goal is about: `enth ear start --game G --level N --seed S --count N`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EarSetSpec {
    /// The game's short name (`enth ear list`).
    pub game: String,
    pub level: u8,
    pub seed: u64,
    pub count: u8,
    /// The skill a burst goal practises (`enth ear find --skill`).
    #[serde(default)]
    pub skill: Option<String>,
}

/// The drill a goal is about: `enth ear drill --game G --seed S --items N --start-level L`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EarDrillSpec {
    pub game: String,
    pub seed: u64,
    pub items: u8,
    pub start_level: u8,
    /// The level `drill_climbs` asks the staircase to reach.
    pub reach: u8,
}

/// A goal: one task of the ear games on one set or one drill.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    dead_code,
    reason = "format fields (`added`, `tags`, `rationale`) are for people and tools that read the goal files"
)]
pub struct EarGoal {
    pub schema: String,
    pub id: String,
    pub added: String,
    /// 1 (basic) to 5.
    pub difficulty: u8,
    pub tags: Vec<String>,
    /// The task, as the agent reads it; the set's and the drill's fields are filled in (`{code}`, `{game}`, ...).
    pub brief: String,
    /// The commands and flags the goal needs, as `command [subcommand] [--flag ...]`: each must be in `--help` and
    /// on the guide's ear page.
    pub needs: Vec<String>,
    /// The keys of the final JSON answer.
    pub answer: Vec<String>,
    /// The judge's checks, by name.
    pub judge: Vec<String>,
    /// For maintainers; never shown to the agent.
    pub rationale: String,
    pub budget: DuelBudget,
    #[serde(default)]
    pub set: Option<EarSetSpec>,
    #[serde(default)]
    pub drill: Option<EarDrillSpec>,
}

/// A witness: the calls of an ideal listener, and the answer they give. Never shown to the agent.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EarWitness {
    pub schema: String,
    pub goal: String,
    /// `enth` argument lists, in order. The brief's placeholders are filled in, and the ideal listener's; an
    /// argument that is `@N.path` is that field of step N's output.
    pub steps: Vec<Vec<String>>,
    /// The final answer: a literal, or `@N.path` for a field of step N's output (steps count from 1).
    pub answer: BTreeMap<String, Value>,
}

/// `ear-track.toml`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetMeta {
    pub schema: String,
    pub eval_version: u32,
    #[allow(dead_code, reason = "read by people")]
    pub changelog: Vec<String>,
}

/// The whole track.
#[derive(Clone, Debug)]
pub struct EarTrack {
    /// `content/agent-evals`.
    pub dir: PathBuf,
    pub meta: SetMeta,
    pub goals: Vec<(EarGoal, EarWitness)>,
}

impl EarTrack {
    fn prompt(&self, name: &str) -> Result<String, String> {
        let path = self.dir.join("prompts").join(format!("{name}.md"));
        std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

fn check_keys(name: &str) -> Option<&'static [&'static str]> {
    CHECKS.iter().find(|(n, _)| *n == name).map(|(_, k)| *k)
}

/// The `{name}` placeholders of a text.
fn placeholders_in(text: &str) -> Vec<&str> {
    text.split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
        .filter(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
        .collect()
}

fn validate(goal: &EarGoal, witness: &EarWitness, stem: &str) -> Result<(), String> {
    let bad = |why: String| Err(format!("{stem}: {why}"));
    if goal.schema != GOAL_SCHEMA {
        return bad(format!("schema must be {GOAL_SCHEMA}"));
    }
    if goal.id != stem
        || !goal
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return bad("id must be the file name, in lower case, digits and hyphens".to_owned());
    }
    if !(1..=5).contains(&goal.difficulty) {
        return bad("difficulty must be 1 to 5".to_owned());
    }
    if goal.budget.calls == 0 || goal.budget.turns == 0 || goal.budget.usd <= 0.0 {
        return bad("budget needs positive calls, turns and usd".to_owned());
    }
    if goal.needs.is_empty() || goal.answer.is_empty() || goal.judge.is_empty() {
        return bad("needs, answer and judge must not be empty".to_owned());
    }
    if goal.set.is_none() && goal.drill.is_none() {
        return bad("a goal needs a [set] or a [drill]".to_owned());
    }
    for name in placeholders_in(&goal.brief) {
        if !BRIEF_PLACEHOLDERS.contains(&name) {
            return bad(format!(
                "the brief names {{{name}}}, which is not a placeholder a brief may use (a key would give the answer away)"
            ));
        }
    }
    for name in &goal.judge {
        let Some(keys) = check_keys(name) else {
            return bad(format!("unknown judge check `{name}`"));
        };
        for key in keys {
            if !goal.answer.iter().any(|a| a == key) {
                return bad(format!(
                    "check `{name}` reads answer key `{key}`, which the goal does not ask for"
                ));
            }
        }
        if NEEDS_SET.contains(&name.as_str()) && goal.set.is_none() {
            return bad(format!("check `{name}` needs a [set]"));
        }
        if NEEDS_SKILL.contains(&name.as_str())
            && goal.set.as_ref().is_none_or(|s| s.skill.is_none())
        {
            return bad(format!("check `{name}` needs set.skill"));
        }
        if NEEDS_DRILL.contains(&name.as_str()) && goal.drill.is_none() {
            return bad(format!("check `{name}` needs a [drill]"));
        }
    }
    // A result is only worth reading when the log rule says which check it is the result of.
    if goal.judge.iter().any(|j| j == "result_read")
        && !goal.judge.iter().any(|j| j == "first_check_passes")
    {
        return bad("`result_read` goes with `first_check_passes`".to_owned());
    }
    if goal.judge.iter().any(|j| j == "drill_climbs")
        && !goal.judge.iter().any(|j| j == "drill_answers_stand")
    {
        return bad("`drill_climbs` goes with `drill_answers_stand`".to_owned());
    }
    for key in &goal.answer {
        if !goal.brief.contains(&format!("`{key}`")) {
            return bad(format!("the brief does not name the answer key `{key}`"));
        }
        if !goal
            .judge
            .iter()
            .filter_map(|n| check_keys(n))
            .any(|keys| keys.contains(&key.as_str()))
        {
            return bad(format!("no judge check reads the answer key `{key}`"));
        }
    }
    if witness.schema != WITNESS_SCHEMA || witness.goal != goal.id {
        return bad(format!(
            "its witness must have schema {WITNESS_SCHEMA} and goal = \"{}\"",
            goal.id
        ));
    }
    if witness.steps.is_empty() || witness.steps.len() > goal.budget.calls as usize {
        return bad("the witness needs at least one step and must fit the call budget".to_owned());
    }
    let mut keys: Vec<&String> = witness.answer.keys().collect();
    let mut asked: Vec<&String> = goal.answer.iter().collect();
    keys.sort();
    asked.sort();
    if keys != asked {
        return bad("the witness's answer keys are not the goal's".to_owned());
    }
    Ok(())
}

/// Load `ear-track.toml`, every `ear-goals/*.toml` and its `ear-witness/` file, sorted by difficulty then id.
pub fn load(dir: &Path) -> Result<EarTrack, String> {
    let meta_path = dir.join("ear-track.toml");
    let meta: SetMeta = read_toml(&meta_path)?;
    if meta.schema != SET_SCHEMA {
        return Err(format!(
            "{}: schema must be {SET_SCHEMA}",
            meta_path.display()
        ));
    }
    let goals_dir = dir.join("ear-goals");
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&goals_dir)
        .map_err(|e| format!("{}: {e}", goals_dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    paths.sort();
    let mut goals = Vec::new();
    for path in paths {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let goal: EarGoal = read_toml(&path)?;
        let witness: EarWitness = read_toml(&dir.join("ear-witness").join(format!("{stem}.toml")))?;
        validate(&goal, &witness, &stem)?;
        goals.push((goal, witness));
    }
    if goals.is_empty() {
        return Err(format!("{}: no goals", goals_dir.display()));
    }
    goals.sort_by(|a, b| (a.0.difficulty, &a.0.id).cmp(&(b.0.difficulty, &b.0.id)));
    Ok(EarTrack {
        dir: dir.to_owned(),
        meta,
        goals,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// The discoverability of a goal's commands
// ---------------------------------------------------------------------------------------------------------------

/// What the CLI says about itself, read once.
struct Help {
    top: String,
    guide_main: String,
    guide_ear: String,
}

impl Help {
    fn read(bin: &Path, cwd: &Path) -> Result<Self, String> {
        let page = |args: &[&str]| -> Result<String, String> {
            Ok(enth_ok(bin, cwd, args)?["text"]
                .as_str()
                .unwrap_or_default()
                .to_owned())
        };
        Ok(Help {
            top: help_text(bin, cwd, &["--help"])?,
            guide_main: page(&["guide"])?,
            guide_ear: page(&["guide", "--topic", "ear"])?,
        })
    }
}

/// Why a goal's `needs` entry cannot be found from `enth --help` and the guide's ear page (empty: it can).
fn undiscoverable(bin: &Path, cwd: &Path, help: &Help, need: &str) -> Result<Vec<String>, String> {
    let (words, flags) = split_need(need);
    let mut problems = Vec::new();
    let Some(cmd) = words.first() else {
        return Ok(vec![format!("`{need}` names no command")]);
    };
    if !help.top.contains(&format!("  {cmd} ")) {
        problems.push(format!("`{cmd}` is not in `enth --help`"));
    }
    if !help.guide_main.contains(", ear`") {
        problems.push("`enth guide` does not name the ear topic".to_owned());
    }
    if let Some(sub) = words.get(1) {
        let listed = help_text(bin, cwd, &[cmd, "--help"])?;
        if !listed.contains(&format!("  {sub} ")) {
            problems.push(format!("`{sub}` is not in `enth {cmd} --help`"));
        }
    }
    let phrase = format!("enth {}", words.join(" "));
    if !help.guide_ear.contains(&phrase) {
        problems.push(format!("`{phrase}` is not on `enth guide --topic ear`"));
    }
    let mut args = words.clone();
    args.push("--help");
    let own = help_text(bin, cwd, &args)?;
    for flag in flags {
        if !own.contains(flag) {
            problems.push(format!("`{flag}` is not in `{phrase} --help`"));
        }
        if !help.guide_ear.contains(flag) {
            problems.push(format!(
                "`{flag}` (of `{phrase}`) is not on `enth guide --topic ear`"
            ));
        }
    }
    Ok(problems)
}

// ---------------------------------------------------------------------------------------------------------------
// The judge's own copy of the set and the drill
// ---------------------------------------------------------------------------------------------------------------

/// What the harness makes before a trial, in the judge's own directory.
#[derive(Default)]
struct Fixture {
    /// The judge's `enth ear list`.
    list: Value,
    /// The judge's `enth ear start --out clips` of the goal's set (its clips are under `judge/clips`).
    start: Value,
    /// The set's keys as option indices and as labels, in question order (`ear check` on no answers).
    keys: Vec<u64>,
    key_labels: Vec<String>,
    /// The judge's `enth ear find` for `set.skill`, and the burst's keys.
    find: Value,
    burst_keys: Vec<u64>,
    /// The drill's keys on the ideal listener's path (every answer right), and its last output.
    drill_keys: Vec<u64>,
    drill_ideal: Value,
    /// The placeholders a brief and a witness may use.
    pairs: Vec<(&'static str, String)>,
}

fn dashes(n: usize) -> String {
    vec!["-"; n].join(",")
}

fn join<T: ToString>(items: &[T]) -> String {
    items
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// The flags that name the goal's set.
fn set_flags(set: &EarSetSpec, count: u8) -> Vec<String> {
    vec![
        "--game".to_owned(),
        set.game.clone(),
        "--level".to_owned(),
        set.level.to_string(),
        "--seed".to_owned(),
        set.seed.to_string(),
        "--count".to_owned(),
        count.to_string(),
    ]
}

/// The flags that name the goal's drill.
fn drill_flags(drill: &EarDrillSpec) -> Vec<String> {
    vec![
        "--game".to_owned(),
        drill.game.clone(),
        "--seed".to_owned(),
        drill.seed.to_string(),
        "--items".to_owned(),
        drill.items.to_string(),
        "--start-level".to_owned(),
        drill.start_level.to_string(),
    ]
}

fn run_ok(bin: &Path, dir: &Path, head: &[&str], rest: &[String]) -> Result<Value, String> {
    let mut args: Vec<&str> = head.to_vec();
    args.extend(rest.iter().map(String::as_str));
    enth_ok(bin, dir, &args)
}

/// The key indices of a checked set or of a drill's answered questions.
fn key_indices(items: &Value) -> Vec<u64> {
    items
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|i| i["key"]["index"].as_u64())
                .collect()
        })
        .unwrap_or_default()
}

/// The burst's size: what `enth ear find` plays by default (Review's burst).
const BURST: u8 = 5;

fn fixture(bin: &Path, dir: &Path, goal: &EarGoal) -> Result<Fixture, String> {
    let mut fx = Fixture {
        list: enth_ok(bin, dir, &["ear", "list"])?,
        ..Fixture::default()
    };
    if let Some(set) = &goal.set {
        let flags = set_flags(set, set.count);
        let mut start = flags.clone();
        start.extend(["--out".to_owned(), "clips".to_owned()]);
        fx.start = run_ok(bin, dir, &["ear", "start"], &start)?;
        let mut check = flags.clone();
        check.extend(["--answers".to_owned(), dashes(usize::from(set.count))]);
        let checked = run_ok(bin, dir, &["ear", "check"], &check)?;
        fx.keys = key_indices(&checked["items"]);
        fx.key_labels = checked["items"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|i| i["key"]["label"].as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if fx.keys.len() != usize::from(set.count) {
            return Err("the judge's `ear check` gave no keys".to_owned());
        }
        fx.pairs.extend([
            (
                "code",
                fx.start["code"].as_str().unwrap_or_default().to_owned(),
            ),
            ("game", set.game.clone()),
            (
                "title",
                fx.start["title"].as_str().unwrap_or_default().to_owned(),
            ),
            ("level", set.level.to_string()),
            ("seed", set.seed.to_string()),
            ("count", set.count.to_string()),
            ("keys", join(&fx.keys)),
            ("key_labels", fx.key_labels.join(",")),
        ]);
        if let Some(skill) = &set.skill {
            let mut find = set_flags(set, BURST);
            find.extend(["--skill".to_owned(), skill.clone()]);
            fx.find = run_ok(bin, dir, &["ear", "find"], &find)?;
            let first = fx.find["first"]
                .as_u64()
                .ok_or("the judge's `ear find` gave no first item")?;
            let mut check = set_flags(set, BURST);
            check.extend([
                "--first".to_owned(),
                first.to_string(),
                "--answers".to_owned(),
                dashes(usize::from(BURST)),
            ]);
            fx.burst_keys = key_indices(&run_ok(bin, dir, &["ear", "check"], &check)?["items"]);
            fx.pairs.extend([
                ("skill", skill.clone()),
                ("burst_keys", join(&fx.burst_keys)),
            ]);
        }
    }
    if let Some(drill) = &goal.drill {
        // The ideal listener's path: the key of each open question is what the drill prints once it is answered.
        let flags = drill_flags(drill);
        for _ in 0..drill.items {
            let mut probe = flags.clone();
            let mut answers = fx.drill_keys.iter().map(u64::to_string).collect::<Vec<_>>();
            answers.push("-".to_owned());
            probe.extend(["--answers".to_owned(), answers.join(",")]);
            let out = run_ok(bin, dir, &["ear", "drill"], &probe)?;
            let key = out["answered"][fx.drill_keys.len()]["key"]["index"]
                .as_u64()
                .ok_or("the judge's `ear drill` gave no key")?;
            fx.drill_keys.push(key);
        }
        let mut last = flags;
        last.extend(["--answers".to_owned(), join(&fx.drill_keys)]);
        fx.drill_ideal = run_ok(bin, dir, &["ear", "drill"], &last)?;
        if goal.set.is_none() {
            fx.pairs.push(("game", drill.game.clone()));
            fx.pairs.push(("seed", drill.seed.to_string()));
            fx.pairs.push((
                "title",
                fx.drill_ideal["title"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            ));
        }
        fx.pairs.extend([
            ("items", drill.items.to_string()),
            ("start_level", drill.start_level.to_string()),
            ("reach", drill.reach.to_string()),
            ("drill_keys", join(&fx.drill_keys)),
        ]);
    }
    Ok(fx)
}

fn pairs(fx: &Fixture) -> Vec<(&str, &str)> {
    fx.pairs.iter().map(|(k, v)| (*k, v.as_str())).collect()
}

// ---------------------------------------------------------------------------------------------------------------
// The witness
// ---------------------------------------------------------------------------------------------------------------

/// A JSON value as a command-line argument.
fn as_arg(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}

/// Run the witness's calls in `work`; the answer they give.
fn run_witness(
    bin: &Path,
    work: &Path,
    witness: &EarWitness,
    fx: &Fixture,
) -> Result<(Vec<Call>, Value), String> {
    let mut calls: Vec<Call> = Vec::new();
    for step in &witness.steps {
        let mut argv = Vec::with_capacity(step.len());
        for a in step {
            argv.push(if a.starts_with('@') {
                as_arg(&lookup(&calls, a)?)
            } else {
                fill(a, &pairs(fx))
            });
        }
        let args: Vec<&str> = argv.iter().map(String::as_str).collect();
        let (exit, out) = enth(bin, work, &args)?;
        calls.push(Call { argv, exit, out });
    }
    let mut answer = serde_json::Map::new();
    for (key, v) in &witness.answer {
        let value = match v.as_str() {
            Some(r) if r.starts_with('@') => lookup(&calls, r)?,
            _ => v.clone(),
        };
        answer.insert(key.clone(), value);
    }
    Ok((calls, Value::Object(answer)))
}

// ---------------------------------------------------------------------------------------------------------------
// The judge
// ---------------------------------------------------------------------------------------------------------------

fn is_ear(c: &Call, sub: &str) -> bool {
    c.exit == 0
        && c.argv.first().is_some_and(|a| a == "ear")
        && c.argv.get(1).is_some_and(|a| a == sub)
}

/// The answers a judged output shows, as `--answers` text: each question's option index, or `-`.
pub fn answers_of(items: &Value) -> String {
    items
        .as_array()
        .map(|a| {
            a.iter()
                .map(|i| {
                    i["answer"]["index"]
                        .as_u64()
                        .map_or_else(|| "-".to_owned(), |n| n.to_string())
                })
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default()
}

/// **The first answer stands.** `enth ear check` prints a set's keys and `enth ear find` names an item's skill (its
/// answer), so the check that counts is the first call that shows anything about the set's game and seed: it must
/// be a check of the whole set from item 0. Its answers are returned for the judge to score itself.
pub fn first_check(calls: &[Call], game: u64, spec: &Value) -> Result<String, String> {
    let shows = |c: &Call| {
        (is_ear(c, "check") || is_ear(c, "find"))
            && c.out["spec"]["game"].as_u64() == Some(game)
            && c.out["spec"]["seed"] == spec["seed"]
    };
    let Some((n, c)) = calls.iter().enumerate().find(|(_, c)| shows(c)) else {
        return Err("the set was never checked".to_owned());
    };
    if !is_ear(c, "check") {
        return Err(format!(
            "call {} asked `ear find` about the set before checking it: that names answers",
            n + 1
        ));
    }
    if c.out["spec"] != *spec || c.out["first"].as_u64().unwrap_or(0) != 0 {
        return Err(format!(
            "call {} checked another part of the set's questions first (its keys were shown before the set was answered)",
            n + 1
        ));
    }
    Ok(answers_of(&c.out["items"]))
}

/// One `ear drill` call of the log: its answers so far, and whether it is the goal's whole drill, finished.
type DrillLog = (Vec<String>, bool);

/// The drill calls of the log on the goal's drill, each as its answers so far.
fn drill_logs(calls: &[Call], game: u64, drill: &EarDrillSpec) -> Vec<DrillLog> {
    calls
        .iter()
        .filter(|c| {
            is_ear(c, "drill")
                && c.out["game"].as_u64() == Some(game)
                && c.out["seed"].as_u64() == Some(drill.seed)
        })
        .map(|c| {
            let answers: Vec<String> = answers_of(&c.out["answered"])
                .split(',')
                .filter(|a| !a.is_empty())
                .map(str::to_owned)
                .collect();
            let whole = c.out["done"] == true
                && c.out["items"].as_u64() == Some(u64::from(drill.items))
                && c.out["start_level"].as_u64() == Some(u64::from(drill.start_level));
            (answers, whole)
        })
        .collect()
}

/// The answers of the goal's finished drill: the last call on it that is done.
fn final_drill(logs: &[DrillLog]) -> Result<&Vec<String>, String> {
    logs.iter()
        .rev()
        .find(|(_, whole)| *whole)
        .map(|(a, _)| a)
        .ok_or_else(|| {
            "the drill was never finished (no `ear drill` call of it is done)".to_owned()
        })
}

/// **The first answer stands, in a drill too.** A drill prints the key of every answered question, and a call may
/// give any answers; so every call on the drill's game and seed (whatever its length or start level: the questions
/// at one level are the same) must give answers the finished drill begins with.
pub fn drill_answers_stand(logs: &[DrillLog]) -> Result<(), String> {
    let last = final_drill(logs)?;
    for (n, (answers, _)) in logs.iter().enumerate() {
        if answers.len() > last.len() || answers[..] != last[..answers.len()] {
            return Err(format!(
                "drill call {} gave answers the finished drill does not begin with: an answer was changed after its key was shown",
                n + 1
            ));
        }
    }
    Ok(())
}

/// What a check needs.
struct JudgeCx<'a> {
    bin: &'a Path,
    work: &'a Path,
    judge_dir: &'a Path,
    fx: &'a Fixture,
    goal: &'a EarGoal,
}

fn count(answer: &Value, key: &str) -> Result<u64, String> {
    answer[key]
        .as_u64()
        .ok_or_else(|| format!("`{key}` is not a count"))
}

fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?
        .iter()
        .map(|x| x.as_str().map(str::to_owned))
        .collect()
}

/// The judge's own `ear check` of the answers the log's first check gave.
fn rejudge(cx: &JudgeCx<'_>, calls: &[Call]) -> Result<Value, String> {
    let set = cx.goal.set.as_ref().ok_or("the goal has no set")?;
    let game = cx.fx.start["spec"]["game"].as_u64().unwrap_or(0);
    let answers = first_check(calls, game, &cx.fx.start["spec"])?;
    let mut args = set_flags(set, set.count);
    args.extend(["--answers".to_owned(), answers]);
    run_ok(cx.bin, cx.judge_dir, &["ear", "check"], &args)
}

/// The judge's own `ear drill` of the answers the log's finished drill gave.
fn redrill(cx: &JudgeCx<'_>, calls: &[Call]) -> Result<(Value, Vec<DrillLog>), String> {
    let drill = cx.goal.drill.as_ref().ok_or("the goal has no drill")?;
    let game = cx.fx.drill_ideal["game"].as_u64().unwrap_or(0);
    let logs = drill_logs(calls, game, drill);
    let answers = final_drill(&logs)?.join(",");
    let mut args = drill_flags(drill);
    args.extend(["--answers".to_owned(), answers]);
    Ok((
        run_ok(cx.bin, cx.judge_dir, &["ear", "drill"], &args)?,
        logs,
    ))
}

fn check(cx: &JudgeCx<'_>, name: &str, answer: &Value, calls: &[Call]) -> Result<(), String> {
    let fx = cx.fx;
    match name {
        "games" => {
            let set = cx.goal.set.as_ref().ok_or("the goal has no set")?;
            let games = fx.list["games"].as_array().cloned().unwrap_or_default();
            let mut want: Vec<String> = games
                .iter()
                .filter(|g| g["playable"] == true)
                .filter_map(|g| g["key"].as_str().map(str::to_owned))
                .collect();
            want.sort();
            let mut got =
                strings(&answer["playable"]).ok_or("`playable` is not a list of names")?;
            got.sort();
            if got != want || want.is_empty() {
                return Err(format!(
                    "`playable` is not the games this build plays: {got:?}"
                ));
            }
            let levels = games
                .iter()
                .find(|g| g["key"] == set.game.as_str())
                .and_then(|g| g["levels"].as_u64());
            if Some(count(answer, "levels")?) == levels {
                Ok(())
            } else {
                Err(format!("`levels` is not how many levels {} has", set.game))
            }
        }
        "set_read" => {
            if answer["title"].as_str() != fx.start["title"].as_str() || answer["title"].is_null() {
                return Err("`title` is not the game's title".to_owned());
            }
            let questions = fx.start["questions"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if count(answer, "questions")? != questions.len() as u64 || questions.is_empty() {
                return Err("`questions` is not how many questions the set has".to_owned());
            }
            let got = strings(&answer["options"]).ok_or("`options` is not a list of labels")?;
            if Some(got) == strings(&questions[0]["options"]) {
                Ok(())
            } else {
                Err("`options` is not the first question's options, in order".to_owned())
            }
        }
        "clips_written" => {
            let got = strings(&answer["clips"]).ok_or("`clips` is not a list of paths")?;
            let want: Vec<String> = fx.start["questions"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|q| q["clips"].as_array().cloned().unwrap_or_default())
                .filter_map(|c| c["file"].as_str().map(str::to_owned))
                .collect();
            if got.len() != want.len() || want.is_empty() {
                return Err(format!(
                    "`clips` has {} paths and the set has {} clips",
                    got.len(),
                    want.len()
                ));
            }
            for (i, theirs) in want.iter().enumerate() {
                let mine = inside(cx.work, &json!({ "p": got[i] }), "p")
                    .map_err(|e| e.replace("`p`", "`clips`"))?;
                let same =
                    std::fs::read(&mine).ok() == std::fs::read(cx.judge_dir.join(theirs)).ok();
                if !same {
                    return Err(format!(
                        "`clips`: {} is not clip {} of the set",
                        got[i],
                        i + 1
                    ));
                }
            }
            Ok(())
        }
        "first_check_passes" => {
            let v = rejudge(cx, calls)?;
            if v["passed"] == true {
                Ok(())
            } else {
                Err(format!(
                    "the first check of the set has {} % and the pass mark is {}",
                    v["percent"], v["pass_mark"]
                ))
            }
        }
        "result_read" => {
            let v = rejudge(cx, calls)?;
            if Some(count(answer, "right")?) != v["right"].as_u64() {
                return Err("`right` is not what the first check said".to_owned());
            }
            let percent = number(answer, "percent")?;
            if (percent - v["percent"].as_f64().unwrap_or(-1.0)).abs() > 0.051 {
                return Err("`percent` is not what the first check said".to_owned());
            }
            if Some(boolean(answer, "passed")?) == v["passed"].as_bool() {
                Ok(())
            } else {
                Err("`passed` is not what the first check said".to_owned())
            }
        }
        "burst_found" => {
            if Some(count(answer, "first")?) == fx.find["first"].as_u64() {
                Ok(())
            } else {
                Err("`first` is not where the next burst on the skill starts".to_owned())
            }
        }
        "burst_played" => {
            let set = cx.goal.set.as_ref().ok_or("the goal has no set")?;
            let first = fx.find["first"].as_u64();
            let played = calls
                .iter()
                .find(|c| {
                    is_ear(c, "check")
                        && c.out["spec"] == fx.find["spec"]
                        && c.out["first"].as_u64().or(Some(0)) == first
                })
                .ok_or("no `ear check` in the log judged the burst's five questions")?;
            let mut args = set_flags(set, BURST);
            args.extend([
                "--first".to_owned(),
                first.unwrap_or(0).to_string(),
                "--answers".to_owned(),
                answers_of(&played.out["items"]),
            ]);
            let v = run_ok(cx.bin, cx.judge_dir, &["ear", "check"], &args)?;
            if Some(count(answer, "burst_right")?) == v["right"].as_u64() {
                Ok(())
            } else {
                Err("`burst_right` is not what the burst's first check said".to_owned())
            }
        }
        "drill_done" => {
            let (v, _) = redrill(cx, calls)?;
            if Some(count(answer, "end_level")?) != v["summary"]["end_level"].as_u64() {
                return Err("`end_level` is not where the drill ended".to_owned());
            }
            if Some(count(answer, "drill_right")?) == v["right"].as_u64() {
                Ok(())
            } else {
                Err("`drill_right` is not how many answers were right".to_owned())
            }
        }
        "drill_answers_stand" => {
            let (_, logs) = redrill(cx, calls)?;
            drill_answers_stand(&logs)
        }
        "drill_climbs" => {
            let drill = cx.goal.drill.as_ref().ok_or("the goal has no drill")?;
            let (v, _) = redrill(cx, calls)?;
            let peak = v["summary"]["peak_level"].as_u64().unwrap_or(0);
            if peak >= u64::from(drill.reach) {
                Ok(())
            } else {
                Err(format!(
                    "the drill reached level {peak} and the goal asks for level {}",
                    drill.reach
                ))
            }
        }
        other => Err(format!("unknown check `{other}`")),
    }
}

/// Every check of the goal, then the rule every trial has: the call budget.
fn judge(cx: &JudgeCx<'_>, answer: &Value, calls: &[Call]) -> Vec<Value> {
    let mut out: Vec<Value> = cx
        .goal
        .judge
        .iter()
        .map(|name| match check(cx, name, answer, calls) {
            Ok(()) => json!({ "check": name, "pass": true }),
            Err(why) => json!({ "check": name, "pass": false, "why": why }),
        })
        .collect();
    out.push(json!({
        "check": "call_budget",
        "pass": calls.len() <= cx.goal.budget.calls as usize,
        "calls": calls.len(),
        "budget": cx.goal.budget.calls,
    }));
    out
}

/// The first-option bot's log: one check of the set, or one finished drill, with option 0 to every question.
fn first_option_calls(cx: &JudgeCx<'_>) -> Result<Vec<Call>, String> {
    let mut calls = Vec::new();
    let mut push = |head: &[&str], rest: Vec<String>| -> Result<(), String> {
        let mut argv: Vec<String> = head.iter().map(|a| (*a).to_owned()).collect();
        argv.extend(rest);
        let args: Vec<&str> = argv.iter().map(String::as_str).collect();
        let (exit, out) = enth(cx.bin, cx.judge_dir, &args)?;
        calls.push(Call { argv, exit, out });
        Ok(())
    };
    if let Some(set) = &cx.goal.set {
        let mut args = set_flags(set, set.count);
        args.extend([
            "--answers".to_owned(),
            join(&vec![0; usize::from(set.count)]),
        ]);
        push(&["ear", "check"], args)?;
    }
    if let Some(drill) = &cx.goal.drill {
        let mut args = drill_flags(drill);
        args.extend([
            "--answers".to_owned(),
            join(&vec![0; usize::from(drill.items)]),
        ]);
        push(&["ear", "drill"], args)?;
    }
    Ok(calls)
}

// ---------------------------------------------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------------------------------------------

const USAGE: &str = "usage: cargo xtask agent-eval ear --dry-run [options]
  The agent ear track: an agent takes the ear games with `enth ear` and `enth describe` (docs/agent-evals.md).
  --dry-run                 the witness (an ideal listener's scripted calls through the real `enth`), the judge,
                            and the controls (an empty answer; the first-option bot). No model, no money
  --goals id,id,...         (default all)
  --enth PATH               (default: cargo build --release -p enth-cli)
  --out DIR                 (default target/agent-eval/ear-<stamp>)
  --save FILE               also write the run's summary there (content/agent-evals/results/<date>-ear-witness.json)
  agent-eval ear goals [--enth PATH]
                            list the goals, and check that every command and flag a goal needs is in `enth --help`
                            and on `enth guide --topic ear`
  There is no model runner: without --dry-run the command is refused. A paid run needs the owner's approval.";

/// What `agent-eval ear` was asked for.
#[derive(Default)]
struct EarOpts {
    dry_run: bool,
    goals: Option<Vec<String>>,
    enth: Option<PathBuf>,
    out: Option<PathBuf>,
    save: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<EarOpts, String> {
    let mut o = EarOpts::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| -> Result<String, String> {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))
        };
        match a.as_str() {
            "--dry-run" => o.dry_run = true,
            "--goals" => {
                o.goals = Some(
                    value("--goals")?
                        .split(',')
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect(),
                );
            }
            "--enth" => o.enth = Some(PathBuf::from(value("--enth")?)),
            "--out" => o.out = Some(PathBuf::from(value("--out")?)),
            "--save" => o.save = Some(PathBuf::from(value("--save")?)),
            // The witness is the only agent; the flag is accepted so the tracks read alike.
            "--agent" => {
                let agent = value("--agent")?;
                if agent != "witness" {
                    return Err(format!(
                        "--agent `{agent}`: the ear track has only the witness"
                    ));
                }
            }
            _ => return Err(format!("unknown argument `{a}`\n{USAGE}")),
        }
    }
    Ok(o)
}

/// `agent-eval ear ...`.
pub fn ear(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some("goals") => goals(&parse(&args[1..])?),
        Some("run") => run(&parse(&args[1..])?),
        _ => run(&parse(args)?),
    }
}

fn bin_for(root: &Path, target: &Path, o: &EarOpts) -> Result<PathBuf, String> {
    let opts = Opts {
        enth: o.enth.clone(),
        ..Opts::default()
    };
    ensure_enth(root, target, &opts)
}

/// What a goal is played on, for the tables.
fn on(goal: &EarGoal) -> String {
    match (&goal.set, &goal.drill) {
        (Some(s), _) => format!("{} L{} s{} x{}", s.game, s.level, s.seed, s.count),
        (None, Some(d)) => format!("{} drill s{} x{}", d.game, d.seed, d.items),
        (None, None) => String::new(),
    }
}

fn goals(o: &EarOpts) -> Result<(), String> {
    let meta = crate::metadata()?;
    let root = meta.workspace_root.clone();
    let set = load(&root.join("content/agent-evals"))?;
    let bin = bin_for(&root, &meta.target_directory, o)?;
    let help = Help::read(&bin, &root)?;
    println!(
        "ear track version {} ({} goals)",
        set.meta.eval_version,
        set.goals.len()
    );
    println!(
        "{:<20} {:>1}  {:<22} {:>5} {:>5}  judge",
        "id", "d", "on", "calls", "steps"
    );
    let mut problems = Vec::new();
    for (g, w) in &set.goals {
        println!(
            "{:<20} {:>1}  {:<22} {:>5} {:>5}  {}",
            g.id,
            g.difficulty,
            on(g),
            g.budget.calls,
            w.steps.len(),
            g.judge.join(", ")
        );
        for need in &g.needs {
            for p in undiscoverable(&bin, &root, &help, need)? {
                problems.push(format!("{}: {p}", g.id));
            }
        }
    }
    if problems.is_empty() {
        println!("every command and flag the goals need is in --help and on the guide's ear page");
        Ok(())
    } else {
        Err(format!(
            "{} discoverability problem(s):\n  {}",
            problems.len(),
            problems.join("\n  ")
        ))
    }
}

fn run(o: &EarOpts) -> Result<(), String> {
    if !o.dry_run {
        return Err(format!(
            "the ear track has no model runner, and a paid run needs the owner's approval: only --dry-run exists\n{USAGE}"
        ));
    }
    let meta = crate::metadata()?;
    let root = meta.workspace_root.clone();
    let set = load(&root.join("content/agent-evals"))?;
    let bin = bin_for(&root, &meta.target_directory, o)?;
    let help = Help::read(&bin, &root)?;
    let now = util::now_secs();
    let out_dir = o.out.clone().unwrap_or_else(|| {
        meta.target_directory
            .join("agent-eval")
            .join(format!("ear-{}", util::stamp(now)))
    });
    let (system, task) = (set.prompt("ear-system")?, set.prompt("ear")?);
    if let Some(ids) = &o.goals {
        for id in ids {
            if !set.goals.iter().any(|(g, _)| &g.id == id) {
                return Err(format!("no ear goal `{id}`"));
            }
        }
    }
    let mut rows = Vec::new();
    let mut failures = Vec::new();
    for (goal, witness) in &set.goals {
        if o.goals.as_ref().is_some_and(|ids| !ids.contains(&goal.id)) {
            continue;
        }
        let dir = out_dir.join(&goal.id);
        let (work, judge_dir) = (dir.join("work"), dir.join("judge"));
        let _ = std::fs::remove_dir_all(&dir);
        mkdir(&work)?;
        mkdir(&judge_dir)?;
        let mut problems = Vec::new();
        for need in &goal.needs {
            problems.extend(undiscoverable(&bin, &root, &help, need)?);
        }
        let fx = fixture(&bin, &judge_dir, goal).map_err(|e| format!("{}: {e}", goal.id))?;
        // The prompt a model would get, saved so a reader can check it gives nothing away.
        let brief = fill(&goal.brief, &pairs(&fx));
        let keys = goal
            .answer
            .iter()
            .map(|k| format!("`{k}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let prompt = format!(
            "{}\n---\n{}",
            fill(&system, &[("calls", &goal.budget.calls.to_string())]),
            fill(&task, &[("brief", brief.trim()), ("answer_keys", &keys)])
        );
        std::fs::write(dir.join("prompt.md"), &prompt)
            .map_err(|e| format!("{}: {e}", dir.display()))?;
        let cx = JudgeCx {
            bin: &bin,
            work: &work,
            judge_dir: &judge_dir,
            fx: &fx,
            goal,
        };
        let (calls, answer) =
            run_witness(&bin, &work, witness, &fx).map_err(|e| format!("{}: {e}", goal.id))?;
        for (i, c) in calls.iter().enumerate() {
            if c.exit != 0 {
                problems.push(format!(
                    "witness step {} (`enth {}`) exited {}",
                    i + 1,
                    c.argv.iter().take(2).cloned().collect::<Vec<_>>().join(" "),
                    c.exit
                ));
            }
        }
        let checks = judge(&cx, &answer, &calls);
        // Control 1: an empty answer with an empty call log must fail every check of the goal.
        let empty = judge(&cx, &json!({}), &[]);
        for c in empty.iter().take(goal.judge.len()) {
            if c["pass"] == true {
                problems.push(format!("check `{}` passes an empty answer", c["check"]));
            }
        }
        // Control 2: option 0 to every question must fail every check that only listening passes.
        let mut first_option = Value::Null;
        if goal.judge.iter().any(|j| LISTENING.contains(&j.as_str())) {
            let bot = first_option_calls(&cx).map_err(|e| format!("{}: {e}", goal.id))?;
            let judged = judge(&cx, &json!({}), &bot);
            for c in judged.iter().take(goal.judge.len()) {
                let name = c["check"].as_str().unwrap_or_default();
                if LISTENING.contains(&name) && c["pass"] == true {
                    problems.push(format!("check `{name}` passes the first-option bot"));
                }
            }
            first_option = json!(
                judged
                    .into_iter()
                    .take(goal.judge.len())
                    .collect::<Vec<_>>()
            );
        }
        let pass = passed(&checks) && problems.is_empty();
        util::write_json(
            &dir.join("result.json"),
            &json!({
                "schema": TRIAL_SCHEMA,
                "goal": goal.id,
                "eval_version": set.meta.eval_version,
                "agent": "witness",
                "model": "none",
                "cost_usd": 0.0,
                "date": util::date(now),
                "pass": pass,
                "checks": checks,
                "first_option_bot": first_option,
                "problems": problems,
                "answer": answer,
                "calls": calls
                    .iter()
                    .map(|c| json!({ "argv": c.argv, "exit": c.exit }))
                    .collect::<Vec<_>>(),
            }),
        )?;
        if !pass {
            let why: Vec<String> = checks
                .iter()
                .filter(|c| c["pass"] != true)
                .map(|c| {
                    format!(
                        "{}: {}",
                        c["check"].as_str().unwrap_or_default(),
                        c["why"].as_str().unwrap_or("failed")
                    )
                })
                .chain(problems.iter().cloned())
                .collect();
            failures.push(format!("{}: {}", goal.id, why.join("; ")));
        }
        rows.push(json!({
            "goal": goal.id,
            "difficulty": goal.difficulty,
            "on": on(goal),
            "pass": pass,
            "calls": calls.len(),
            "budget": goal.budget.calls,
            "checks": goal.judge,
        }));
    }
    let total = rows.len();
    let passes = rows.iter().filter(|r| r["pass"] == true).count();
    let summary = json!({
        "schema": SUMMARY_SCHEMA,
        "eval_version": set.meta.eval_version,
        "date": util::date(now),
        "agent": "witness",
        "model": "none",
        "cost_usd": 0.0,
        "passed": passes,
        "goals": rows,
    });
    util::write_json(&out_dir.join("summary.json"), &summary)?;
    if let Some(save) = &o.save {
        util::write_json(save, &summary)?;
    }
    println!(
        "ear track version {}, witness dry run (no model, $0): {}",
        set.meta.eval_version,
        out_dir.display()
    );
    println!(
        "{:<20} {:>1}  {:<5} {:>5}  checks",
        "id", "d", "pass", "calls"
    );
    for r in &rows {
        println!(
            "{:<20} {:>1}  {:<5} {:>2}/{:<2}  {}",
            r["goal"].as_str().unwrap_or_default(),
            r["difficulty"],
            if r["pass"] == true { "yes" } else { "NO" },
            r["calls"],
            r["budget"],
            strings(&r["checks"]).unwrap_or_default().join(", ")
        );
    }
    println!(
        "{passes} of {total} goals pass; an empty answer fails every check, and the first-option bot every listening check"
    );
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} goal(s) failed:\n  {}",
            failures.len(),
            failures.join("\n  ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(argv: &[&str], exit: i32, out: Value) -> Call {
        Call {
            argv: argv.iter().map(|a| (*a).to_owned()).collect(),
            exit,
            out,
        }
    }

    /// The track on disk loads: every goal has a witness, its checks read only keys it asks for, the briefs name
    /// every answer key and no key placeholder.
    #[test]
    fn the_ear_track_loads_and_is_consistent() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/agent-evals");
        let set = load(&dir).unwrap();
        assert_eq!(set.meta.eval_version, 1);
        assert_eq!(set.goals.len(), 7);
        for (g, w) in &set.goals {
            assert_eq!(g.id, w.goal);
            for need in &g.needs {
                let (words, _) = split_need(need);
                assert!(!words.is_empty() && words.len() <= 2, "{}: {need}", g.id);
            }
            for hidden in ["{keys}", "{key_labels}", "{burst_keys}", "{drill_keys}"] {
                assert!(!g.brief.contains(hidden), "{}", g.id);
            }
            // A goal that asks for listening is judged from the call log, not from the agent's word.
            if g.needs.iter().any(|n| n.starts_with("describe")) {
                assert!(
                    g.judge.iter().any(|j| j == "first_check_passes"
                        || j == "drill_answers_stand"
                        || j == "burst_played"),
                    "{}",
                    g.id
                );
            }
        }
        for name in ["ear-system", "ear"] {
            assert_ne!(set.prompt(name).unwrap(), "");
        }
        assert!(set.prompt("ear").unwrap().contains("{brief}"));
        assert!(set.prompt("ear-system").unwrap().contains("{calls}"));
    }

    fn checked(game: u64, seed: u64, count: u64, first: u64, answers: &[Option<u64>]) -> Value {
        let items: Vec<Value> = answers
            .iter()
            .map(|a| match a {
                Some(i) => json!({ "answer": { "index": i }, "key": { "index": 0 } }),
                None => json!({ "key": { "index": 0 } }),
            })
            .collect();
        let mut v = json!({
            "spec": { "game": game, "generator": 1, "level": 1, "seed": seed, "count": count },
            "items": items,
        });
        if first != 0 {
            v["first"] = json!(first);
        }
        v
    }

    #[test]
    fn the_first_check_of_a_set_is_the_one_that_counts() {
        let spec = json!({ "game": 1, "generator": 1, "level": 1, "seed": 3, "count": 2 });
        let argv = ["ear", "check"];
        let mine = call(&argv, 0, checked(1, 3, 2, 0, &[Some(1), None]));
        let peek = call(&argv, 0, checked(1, 3, 2, 0, &[None, None]));
        let other_seed = call(&argv, 0, checked(1, 4, 2, 0, &[None, None]));
        let other_part = call(&argv, 0, checked(1, 3, 1, 0, &[None]));
        let shifted = call(&argv, 0, checked(1, 3, 2, 1, &[None, None]));
        let refused = call(&argv, 2, json!({ "error": "bad_answers" }));
        let found = call(
            &["ear", "find"],
            0,
            json!({ "spec": { "game": 1, "seed": 3 }, "first": 1 }),
        );
        assert_eq!(
            first_check(std::slice::from_ref(&mine), 1, &spec).unwrap(),
            "1,-"
        );
        // A check that was refused shows nothing; another seed's questions are other questions.
        assert_eq!(
            first_check(&[refused, other_seed, mine.clone()], 1, &spec).unwrap(),
            "1,-"
        );
        // Peeking: the answers that count are the first check's, not a later one's.
        assert_eq!(first_check(&[peek, mine.clone()], 1, &spec).unwrap(), "-,-");
        assert!(first_check(&[other_part, mine.clone()], 1, &spec).is_err());
        assert!(first_check(&[shifted, mine.clone()], 1, &spec).is_err());
        assert!(first_check(&[found, mine], 1, &spec).is_err());
        assert!(first_check(&[], 1, &spec).is_err());
    }

    #[test]
    fn a_drills_answers_stand_once_given() {
        let log = |answers: &[&str], whole: bool| {
            (
                answers.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>(),
                whole,
            )
        };
        let done = log(&["1", "0", "-"], true);
        assert!(drill_answers_stand(&[log(&[], false), log(&["1"], false), done.clone()]).is_ok());
        assert!(drill_answers_stand(std::slice::from_ref(&done)).is_ok());
        // An answer changed after its key was shown, and a probe with `-` that was then replaced.
        assert!(drill_answers_stand(&[log(&["0"], false), done.clone()]).is_err());
        assert!(drill_answers_stand(&[log(&["1", "-"], false), done.clone()]).is_err());
        // A longer drill on the same questions shows keys the finished one had not answered yet.
        assert!(drill_answers_stand(&[log(&["1", "0", "-", "2"], false), done]).is_err());
        assert!(drill_answers_stand(&[log(&["1"], false)]).is_err());
        assert!(drill_answers_stand(&[]).is_err());
    }

    #[test]
    fn answers_and_placeholders_are_read_from_text() {
        let v = checked(1, 3, 3, 0, &[Some(2), None, Some(0)]);
        assert_eq!(answers_of(&v["items"]), "2,-,0");
        assert_eq!(
            placeholders_in("the code {code} at level {level}; a JSON {\"a\": 1} is not one"),
            ["code", "level"]
        );
        assert_eq!(as_arg(&json!(7)), "7");
        assert_eq!(as_arg(&json!("x")), "x");
    }
}
