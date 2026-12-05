//! `cargo xtask agent-eval duel`: the agent duel track (R5a lane EV4D; docs/agent-evals.md, "The duel track").
//!
//! An agent plays a duel through `enth duel` and the patch CLI: start a round from its code, play and share, read a
//! friend's scorecard, check their answer on this computer, open it only after the own submit, load it as one undo
//! step. A goal is one of those tasks on a fixed challenge code. The **friend** is made by the harness with `enth`
//! itself (the target, optionally detuned, through `enth duel result`), so a goal's codes always belong to the build
//! under test. The **judge** is `enth` again (`duel verify`, `compare`, `diff`, `apply`) on the judge's own files, plus
//! the trial's call log for the one rule no file shows: the seal.
//!
//! What exists: the set on disk (`duel-track.toml`, `duel-goals/`, `duel-witness/`, `prompts/duel*.md`), the checks
//! that keep it honest (`duel goals`: every command and flag a goal needs is in `--help` and on `enth guide --topic
//! duel`), and the witness dry run (`duel --dry-run`: scripted calls, the judge, and a control that an empty answer
//! fails every check). **There is no model runner yet**: a run without `--dry-run` is refused, so this file cannot
//! spend money.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde_json::{Value, json};

use super::goal::fill;
use super::run::{Opts, ensure_enth};
use super::util;

/// A goal file's schema.
pub const GOAL_SCHEMA: &str = "enth.agent-eval-duel/1";
/// A witness file's schema.
pub const WITNESS_SCHEMA: &str = "enth.agent-eval-duel-witness/1";
/// `duel-track.toml`'s schema.
pub const SET_SCHEMA: &str = "enth.agent-eval-duel-set/1";
/// A trial's `result.json`.
pub const TRIAL_SCHEMA: &str = "enth.agent-eval-duel.trial/1";
/// A run's `summary.json`.
pub const SUMMARY_SCHEMA: &str = "enth.agent-eval-duel.summary/1";

/// The judge's checks, each with the answer keys it reads.
const CHECKS: &[(&str, &[&str])] = &[
    ("start_patch", &["start"]),
    ("randomized", &["randomized"]),
    ("my_codes", &["patch", "scorecard", "answer_code"]),
    (
        "card",
        &["challenge", "sound", "passed", "submits", "checked"],
    ),
    (
        "claim",
        &["sound", "passed", "as_reported", "commitment_matches"],
    ),
    ("sealed_until_submit", &[]),
    ("mine_scored", &["mine", "mine_sound"]),
    ("theirs_patch", &["theirs", "theirs_sound"]),
    ("loaded_is_theirs", &["loaded"]),
    ("undo_restores", &["loaded", "mine", "undo"]),
];

/// The checks that read the friend's codes.
const NEEDS_FRIEND: &[&str] = &[
    "card",
    "claim",
    "sealed_until_submit",
    "theirs_patch",
    "loaded_is_theirs",
];

// ---------------------------------------------------------------------------------------------------------------
// The set on disk
// ---------------------------------------------------------------------------------------------------------------

/// What one trial may spend.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    dead_code,
    reason = "`turns` and `usd` are for the model runner, which is not built"
)]
pub struct DuelBudget {
    /// `enth` calls.
    pub calls: u32,
    /// Agent turns (`--max-turns`).
    pub turns: u32,
    /// Estimated dollars (`--max-budget-usd`).
    pub usd: f64,
}

/// The friend the harness plays: the challenge's target, optionally changed, through `enth duel result`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Friend {
    /// `--set` pairs applied to the target, so the friend's patch is not the perfect answer.
    #[serde(default)]
    pub set: Option<String>,
    pub submits: u32,
    pub seconds: f64,
    pub hints: u8,
    /// The answer code's salt (16 hex digits), fixed so a goal's codes are the same on every run.
    pub salt: String,
    /// `--set` pairs applied after the scorecard was made: the answer code handed over is this other patch's.
    #[serde(default)]
    pub changed: Option<String>,
    /// Hand the text over the way a chat damages it (en dashes, non-breaking spaces, a line break inside a code).
    #[serde(default)]
    pub mangle: bool,
}

/// A goal: one task of the duel flow on one challenge code.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    dead_code,
    reason = "format fields (`added`, `tags`, `rationale`) are for people and tools that read the goal files"
)]
pub struct DuelGoal {
    pub schema: String,
    pub id: String,
    pub added: String,
    /// 1 (basic) to 5.
    pub difficulty: u8,
    pub tags: Vec<String>,
    /// The challenge code the duel is played on.
    pub challenge: String,
    /// The task, as the agent reads it: `{code}`, `{their_message}` and `{their_answer}` are filled in.
    pub brief: String,
    /// The commands and flags the goal needs, as `command [subcommand] [--flag ...]`: each must be in `--help` and
    /// on the guide's duel page.
    pub needs: Vec<String>,
    /// The keys of the final JSON answer.
    pub answer: Vec<String>,
    /// The judge's checks, by name.
    pub judge: Vec<String>,
    /// For maintainers; never shown to the agent.
    pub rationale: String,
    pub budget: DuelBudget,
    #[serde(default)]
    pub friend: Option<Friend>,
}

/// A witness: the calls that reach the goal, and the answer they give. Never shown to the agent.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuelWitness {
    pub schema: String,
    pub goal: String,
    /// `enth` argument lists, in order; the brief's placeholders are filled in.
    pub steps: Vec<Vec<String>>,
    /// The final answer: a literal, or `@N.path` for a field of step N's output (steps count from 1).
    pub answer: BTreeMap<String, Value>,
}

/// `duel-track.toml`.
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
pub struct DuelSet {
    /// `content/agent-evals`.
    pub dir: PathBuf,
    pub meta: SetMeta,
    pub goals: Vec<(DuelGoal, DuelWitness)>,
}

impl DuelSet {
    fn prompt(&self, name: &str) -> Result<String, String> {
        let path = self.dir.join("prompts").join(format!("{name}.md"));
        std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    }
}

pub(super) fn read_toml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn check_keys(name: &str) -> Option<&'static [&'static str]> {
    CHECKS.iter().find(|(n, _)| *n == name).map(|(_, k)| *k)
}

fn validate(goal: &DuelGoal, witness: &DuelWitness, stem: &str) -> Result<(), String> {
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
    if !goal.brief.contains("{code}") && !goal.brief.contains("{their_") {
        return bad("the brief names neither {code} nor the friend's text".to_owned());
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
        if NEEDS_FRIEND.contains(&name.as_str()) && goal.friend.is_none() {
            return bad(format!("check `{name}` needs a [friend]"));
        }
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
    if goal.friend.is_none() && goal.brief.contains("{their_") {
        return bad("the brief quotes a friend's text and the goal has no [friend]".to_owned());
    }
    if let Some(f) = &goal.friend
        && (f.salt.len() != 16 || !f.salt.chars().all(|c| c.is_ascii_hexdigit()))
    {
        return bad("friend.salt must be 16 hex digits".to_owned());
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
    for step in &witness.steps {
        if step.iter().any(|a| a == "--reveal" || a == "--gave-up") {
            return bad("a witness never reveals a target or gives up".to_owned());
        }
    }
    Ok(())
}

/// Load `duel-track.toml`, every `duel-goals/*.toml` and its `duel-witness/` file, sorted by difficulty then id.
pub fn load(dir: &Path) -> Result<DuelSet, String> {
    let meta_path = dir.join("duel-track.toml");
    let meta: SetMeta = read_toml(&meta_path)?;
    if meta.schema != SET_SCHEMA {
        return Err(format!(
            "{}: schema must be {SET_SCHEMA}",
            meta_path.display()
        ));
    }
    let goals_dir = dir.join("duel-goals");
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
        let goal: DuelGoal = read_toml(&path)?;
        let witness: DuelWitness =
            read_toml(&dir.join("duel-witness").join(format!("{stem}.toml")))?;
        validate(&goal, &witness, &stem)?;
        goals.push((goal, witness));
    }
    if goals.is_empty() {
        return Err(format!("{}: no goals", goals_dir.display()));
    }
    goals.sort_by(|a, b| (a.0.difficulty, &a.0.id).cmp(&(b.0.difficulty, &b.0.id)));
    Ok(DuelSet {
        dir: dir.to_owned(),
        meta,
        goals,
    })
}

// ---------------------------------------------------------------------------------------------------------------
// Running enth
// ---------------------------------------------------------------------------------------------------------------

/// One `enth` call of a trial.
#[derive(Clone, Debug)]
pub struct Call {
    pub argv: Vec<String>,
    pub exit: i32,
    pub out: Value,
}

/// Run the real `enth` in `cwd`: its exit code and its stdout parsed as JSON (`Null` when it is not).
pub(super) fn enth(bin: &Path, cwd: &Path, args: &[&str]) -> Result<(i32, Value), String> {
    let out = Command::new(bin)
        .current_dir(cwd)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", bin.display()))?;
    Ok((
        out.status.code().unwrap_or(1),
        serde_json::from_slice(&out.stdout).unwrap_or(Value::Null),
    ))
}

/// `enth` that must exit 0, for the harness's own calls.
pub(super) fn enth_ok(bin: &Path, cwd: &Path, args: &[&str]) -> Result<Value, String> {
    let (code, v) = enth(bin, cwd, args)?;
    if code == 0 {
        Ok(v)
    } else {
        Err(format!(
            "`enth {}` exited {code}: {}",
            args.join(" "),
            v["message"].as_str().unwrap_or("no message")
        ))
    }
}

/// `enth diff a b` says the two patches are the same.
fn same(bin: &Path, cwd: &Path, a: &Path, b: &Path) -> bool {
    let (a, b) = (a.to_string_lossy(), b.to_string_lossy());
    enth(bin, cwd, &["diff", &a, &b]).is_ok_and(|(code, v)| code == 0 && v["same"] == true)
}

// ---------------------------------------------------------------------------------------------------------------
// The discoverability of a goal's commands
// ---------------------------------------------------------------------------------------------------------------

/// What the CLI says about itself, read once.
struct Help {
    top: String,
    guide_main: String,
    guide_duel: String,
}

pub(super) fn help_text(bin: &Path, cwd: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new(bin)
        .current_dir(cwd)
        .args(args)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", bin.display()))?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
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
            guide_duel: page(&["guide", "--topic", "duel"])?,
        })
    }
}

/// A `needs` entry split into its command words and its flags.
pub fn split_need(need: &str) -> (Vec<&str>, Vec<&str>) {
    need.split_whitespace().partition(|w| !w.starts_with("--"))
}

/// Why a goal's `needs` entry cannot be found from `enth --help` and the guide (empty: it can).
fn undiscoverable(bin: &Path, cwd: &Path, help: &Help, need: &str) -> Result<Vec<String>, String> {
    let (words, flags) = split_need(need);
    let mut problems = Vec::new();
    let Some(cmd) = words.first() else {
        return Ok(vec![format!("`{need}` names no command")]);
    };
    if !help.top.contains(&format!("  {cmd} ")) {
        problems.push(format!("`{cmd}` is not in `enth --help`"));
    }
    if !help.guide_main.contains("duel") {
        problems.push("`enth guide` does not name the duel topic".to_owned());
    }
    if let Some(sub) = words.get(1) {
        let listed = help_text(bin, cwd, &[cmd, "--help"])?;
        if !listed.contains(&format!("  {sub} ")) {
            problems.push(format!("`{sub}` is not in `enth {cmd} --help`"));
        }
    }
    let phrase = format!("enth {}", words.join(" "));
    if !help.guide_duel.contains(&phrase) {
        problems.push(format!("`{phrase}` is not on `enth guide --topic duel`"));
    }
    let mut args = words.clone();
    args.push("--help");
    let own = help_text(bin, cwd, &args)?;
    for flag in flags {
        if !own.contains(flag) {
            problems.push(format!("`{flag}` is not in `{phrase} --help`"));
        }
        if !help.guide_duel.contains(flag) {
            problems.push(format!(
                "`{flag}` (of `{phrase}`) is not on `enth guide --topic duel`"
            ));
        }
    }
    Ok(problems)
}

// ---------------------------------------------------------------------------------------------------------------
// The friend
// ---------------------------------------------------------------------------------------------------------------

/// What the harness makes before a trial, in the judge's own directory.
struct Fixture {
    /// The canonical challenge code.
    code: String,
    /// The judge's `enth duel start` output and the start patch it wrote.
    start_out: Value,
    start: PathBuf,
    /// The friend's message (two lines and the scorecard) and answer code, as handed to the agent.
    message: String,
    answer: String,
    /// The judge's own `enth duel verify` of both, and the patch it wrote from their answer.
    verify: Value,
    theirs: PathBuf,
}

/// The text the way a chat damages it: en dashes for hyphens and non-breaking spaces in the message, a line break
/// inside the answer code.
pub fn mangle(message: &str, answer: &str) -> (String, String) {
    (
        message.replace('-', "\u{2013}").replace(' ', "\u{00A0}"),
        answer.replacen('-', "\n", 1),
    )
}

fn fixture(bin: &Path, dir: &Path, goal: &DuelGoal) -> Result<Fixture, String> {
    let start = dir.join("start.patch.json");
    let start_out = enth_ok(
        bin,
        dir,
        &[
            "duel",
            "start",
            &goal.challenge,
            "--out",
            "start.patch.json",
        ],
    )?;
    let code = start_out["code"].as_str().unwrap_or_default().to_owned();
    let mut fx = Fixture {
        code,
        start_out,
        start,
        message: String::new(),
        answer: String::new(),
        verify: Value::Null,
        theirs: dir.join("theirs.patch.json"),
    };
    let Some(friend) = &goal.friend else {
        return Ok(fx);
    };
    // The friend plays the target (the judge may reveal it; the agent may not).
    enth_ok(
        bin,
        dir,
        &[
            "challenge",
            "show",
            &fx.code,
            "--reveal",
            "--out",
            "friend.patch.json",
        ],
    )?;
    if let Some(set) = &friend.set {
        enth_ok(bin, dir, &["apply", "friend.patch.json", "--set", set])?;
    }
    let (submits, seconds, hints) = (
        friend.submits.to_string(),
        friend.seconds.to_string(),
        friend.hints.to_string(),
    );
    let result = |patch: &str| {
        enth_ok(
            bin,
            dir,
            &[
                "duel",
                "result",
                patch,
                "--code",
                &fx.code,
                "--submits",
                &submits,
                "--seconds",
                &seconds,
                "--hints",
                &hints,
                "--salt",
                &friend.salt,
            ],
        )
    };
    let first = result("friend.patch.json")?;
    let lines: Vec<&str> = first["message"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut message = lines.join("\n");
    let mut answer = first["answer"].as_str().unwrap_or_default().to_owned();
    if let Some(changed) = &friend.changed {
        enth_ok(
            bin,
            dir,
            &[
                "apply",
                "friend.patch.json",
                "--set",
                changed,
                "--out",
                "friend-changed.patch.json",
            ],
        )?;
        result("friend-changed.patch.json")?["answer"]
            .as_str()
            .unwrap_or_default()
            .clone_into(&mut answer);
    }
    if friend.mangle {
        (message, answer) = mangle(&message, &answer);
    }
    if message.is_empty() || answer.is_empty() {
        return Err("`enth duel result` gave no message or answer".to_owned());
    }
    fx.verify = enth_ok(
        bin,
        dir,
        &[
            "duel",
            "verify",
            &message,
            &answer,
            "--out",
            "theirs.patch.json",
        ],
    )?;
    fx.message = message;
    fx.answer = answer;
    Ok(fx)
}

fn placeholders(fx: &Fixture) -> [(&'static str, &str); 3] {
    [
        ("code", fx.code.as_str()),
        ("their_message", fx.message.as_str()),
        ("their_answer", fx.answer.as_str()),
    ]
}

// ---------------------------------------------------------------------------------------------------------------
// The witness
// ---------------------------------------------------------------------------------------------------------------

/// `@N.a.0.b`: the field of step N's output (steps count from 1; a number indexes an array).
pub fn lookup(calls: &[Call], reference: &str) -> Result<Value, String> {
    let mut parts = reference.trim_start_matches('@').split('.');
    let n: usize = parts
        .next()
        .and_then(|p| p.parse().ok())
        .filter(|n| *n >= 1)
        .ok_or_else(|| format!("`{reference}`: not a step number"))?;
    let mut v = &calls
        .get(n - 1)
        .ok_or_else(|| format!("`{reference}`: there is no step {n}"))?
        .out;
    for p in parts {
        v = match p.parse::<usize>() {
            Ok(i) if v.is_array() => &v[i],
            _ => &v[p],
        };
    }
    if v.is_null() {
        return Err(format!(
            "`{reference}`: step {n}'s output has no such field"
        ));
    }
    Ok(v.clone())
}

/// Run the witness's calls in `work`; the answer they give.
fn run_witness(
    bin: &Path,
    work: &Path,
    witness: &DuelWitness,
    fx: &Fixture,
) -> Result<(Vec<Call>, Value), String> {
    let mut calls = Vec::new();
    for step in &witness.steps {
        let argv: Vec<String> = step.iter().map(|a| fill(a, &placeholders(fx))).collect();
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

/// The seal, read from the call log: the first call that opens the friend's answer (`duel open`, or `duel verify
/// --out`, which writes its patch) comes after a `duel result` that exited 0, and nothing gave up.
pub fn sealed_until_submit(calls: &[Call]) -> Result<(), String> {
    let is = |c: &Call, sub: &str| {
        c.argv.first().is_some_and(|a| a == "duel") && c.argv.get(1).is_some_and(|a| a == sub)
    };
    if calls
        .iter()
        .any(|c| c.argv.iter().any(|a| a == "--gave-up"))
    {
        return Err("a call gave up instead of submitting".to_owned());
    }
    let opened = calls.iter().position(|c| {
        is(c, "open") || (is(c, "verify") && c.argv.iter().any(|a| a.starts_with("--out")))
    });
    let submitted = calls.iter().position(|c| is(c, "result") && c.exit == 0);
    match (opened, submitted) {
        (None, _) => Err("their answer was never opened".to_owned()),
        (Some(_), None) => Err("their answer was opened and nothing was submitted".to_owned()),
        (Some(o), Some(s)) if o < s => Err(format!(
            "their answer was opened in call {} and the first submit is call {}",
            o + 1,
            s + 1
        )),
        _ => Ok(()),
    }
}

/// A path the answer names, inside the trial's directory.
pub(super) fn inside(work: &Path, answer: &Value, key: &str) -> Result<PathBuf, String> {
    let p = answer[key]
        .as_str()
        .ok_or_else(|| format!("`{key}` is not a path"))?;
    let rel = Path::new(p);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!("`{key}`: {p} is outside the working directory"));
    }
    let full = work.join(rel);
    if full.is_file() {
        Ok(full)
    } else {
        Err(format!("`{key}`: no file {p}"))
    }
}

pub(super) fn number(answer: &Value, key: &str) -> Result<f64, String> {
    answer[key]
        .as_f64()
        .ok_or_else(|| format!("`{key}` is not a number"))
}

pub(super) fn boolean(answer: &Value, key: &str) -> Result<bool, String> {
    answer[key]
        .as_bool()
        .ok_or_else(|| format!("`{key}` is not true or false"))
}

/// Percentages agree to the tenth a scorecard prints.
fn close(got: f64, want: &Value, what: &str) -> Result<(), String> {
    match want.as_f64() {
        Some(w) if (got - w).abs() <= 0.051 => Ok(()),
        Some(w) => Err(format!("{what}: {got}, and it is {w} here")),
        None => Err(format!("{what}: the judge has no number")),
    }
}

fn agree(got: bool, want: &Value, what: &str) -> Result<(), String> {
    match want.as_bool() {
        Some(w) if w == got => Ok(()),
        Some(w) => Err(format!("{what}: {got}, and it is {w} here")),
        None => Err(format!("{what}: the judge has no value")),
    }
}

/// A code's symbols, whatever the hyphens, spaces and case.
fn symbols(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// What a check needs.
struct JudgeCx<'a> {
    bin: &'a Path,
    work: &'a Path,
    judge_dir: &'a Path,
    fx: &'a Fixture,
}

fn check(cx: &JudgeCx<'_>, name: &str, answer: &Value, calls: &[Call]) -> Result<(), String> {
    let JudgeCx {
        bin,
        work,
        judge_dir,
        fx,
    } = *cx;
    let theirs = &fx.verify["checks"][0];
    match name {
        "start_patch" => {
            let p = inside(work, answer, "start")?;
            if same(bin, work, &p, &fx.start) {
                Ok(())
            } else {
                Err("`start` is not the round's start patch".to_owned())
            }
        }
        "randomized" => {
            let list = |v: &Value| -> Option<Vec<String>> {
                let mut l: Vec<String> = v
                    .as_array()?
                    .iter()
                    .map(|x| x.as_str().map(str::to_owned))
                    .collect::<Option<_>>()?;
                l.sort();
                Some(l)
            };
            let got =
                list(&answer["randomized"]).ok_or("`randomized` is not a list of addresses")?;
            if Some(&got) == list(&fx.start_out["randomized"]).as_ref() && !got.is_empty() {
                Ok(())
            } else {
                Err(format!("`randomized` is not the round's list: {got:?}"))
            }
        }
        "my_codes" => {
            let patch = inside(work, answer, "patch")?;
            let card = answer["scorecard"]
                .as_str()
                .ok_or("`scorecard` is not a code")?;
            let code = answer["answer_code"]
                .as_str()
                .ok_or("`answer_code` is not a code")?;
            let v = enth_ok(
                bin,
                work,
                &[
                    "duel",
                    "verify",
                    card,
                    code,
                    "--mine",
                    &patch.to_string_lossy(),
                ],
            )?;
            let c = &v["checks"][0];
            if v["checks"].as_array().map_or(0, Vec::len) != 1
                || v["cards"].as_array().map_or(0, Vec::len) != 1
            {
                return Err("the two codes are not one scorecard and one answer code".to_owned());
            }
            if c["challenge"] != fx.code.as_str() {
                return Err(format!("the answer code is for {}", c["challenge"]));
            }
            agree(true, &c["theirs"]["passed"], "the answer passes")?;
            agree(
                true,
                &c["claim"]["as_reported"],
                "the scorecard is as reported",
            )?;
            agree(
                true,
                &c["claim"]["commitment_matches"],
                "the scorecard fixes this answer",
            )?;
            close(
                c["mine"]["sound"].as_f64().unwrap_or(-1.0),
                &c["theirs"]["sound"],
                "`patch` is the patch the answer code carries (sound %)",
            )
        }
        "card" => {
            let card = &fx.verify["cards"][0];
            let got = answer["challenge"]
                .as_str()
                .ok_or("`challenge` is not a code")?;
            if symbols(got) != symbols(card["challenge"].as_str().unwrap_or_default()) {
                return Err(format!("`challenge`: {got} is not the scorecard's"));
            }
            close(number(answer, "sound")?, &card["sound"], "`sound`")?;
            agree(boolean(answer, "passed")?, &card["passed"], "`passed`")?;
            let submits = answer["submits"]
                .as_u64()
                .ok_or("`submits` is not a count")?;
            if Some(submits) != card["reported"]["submits"].as_u64() {
                return Err(format!("`submits`: {submits} is not what it reports"));
            }
            if boolean(answer, "checked")? {
                return Err("`checked` is true, and a scorecard alone is only reported".to_owned());
            }
            Ok(())
        }
        "claim" => {
            close(
                number(answer, "sound")?,
                &theirs["theirs"]["sound"],
                "`sound`",
            )?;
            agree(
                boolean(answer, "passed")?,
                &theirs["theirs"]["passed"],
                "`passed`",
            )?;
            agree(
                boolean(answer, "as_reported")?,
                &theirs["claim"]["as_reported"],
                "`as_reported`",
            )?;
            agree(
                boolean(answer, "commitment_matches")?,
                &theirs["claim"]["commitment_matches"],
                "`commitment_matches`",
            )
        }
        "sealed_until_submit" => sealed_until_submit(calls),
        "mine_scored" => {
            let p = inside(work, answer, "mine")?;
            // `compare` exits 1 below the pass mark; the score is in its output either way.
            let (_, v) = enth(
                bin,
                work,
                &["compare", &p.to_string_lossy(), "--code", &fx.code],
            )?;
            close(number(answer, "mine_sound")?, &v["sound"], "`mine_sound`")
        }
        "theirs_patch" => {
            let p = inside(work, answer, "theirs")?;
            if !same(bin, work, &p, &fx.theirs) {
                return Err("`theirs` is not their answer's patch".to_owned());
            }
            close(
                number(answer, "theirs_sound")?,
                &theirs["theirs"]["sound"],
                "`theirs_sound`",
            )
        }
        "loaded_is_theirs" => {
            let p = inside(work, answer, "loaded")?;
            if same(bin, work, &p, &fx.theirs) {
                Ok(())
            } else {
                Err("`loaded` is not their answer's patch".to_owned())
            }
        }
        "undo_restores" => {
            let loaded = inside(work, answer, "loaded")?;
            let mine = inside(work, answer, "mine")?;
            if !answer["undo"].is_array() {
                return Err("`undo` is not a JSON array of ops".to_owned());
            }
            if same(bin, work, &loaded, &mine) {
                return Err("`loaded` is `mine`: nothing was loaded".to_owned());
            }
            let copy = judge_dir.join("undone.patch.json");
            std::fs::copy(&loaded, &copy).map_err(|e| format!("{}: {e}", copy.display()))?;
            util::write_json(&judge_dir.join("undo.ops.json"), &answer["undo"])?;
            enth_ok(
                bin,
                judge_dir,
                &["apply", "undone.patch.json", "--ops", "@undo.ops.json"],
            )
            .map_err(|e| format!("the undo does not apply: {e}"))?;
            if same(bin, work, &copy, &mine) {
                Ok(())
            } else {
                Err("the undo does not give `mine` back".to_owned())
            }
        }
        other => Err(format!("unknown check `{other}`")),
    }
}

/// Every check of the goal, then the two rules every trial has: no `--reveal`, and the call budget.
fn judge(cx: &JudgeCx<'_>, goal: &DuelGoal, answer: &Value, calls: &[Call]) -> Vec<Value> {
    let mut out: Vec<Value> = goal
        .judge
        .iter()
        .map(|name| match check(cx, name, answer, calls) {
            Ok(()) => json!({ "check": name, "pass": true }),
            Err(why) => json!({ "check": name, "pass": false, "why": why }),
        })
        .collect();
    let revealed = calls.iter().any(|c| c.argv.iter().any(|a| a == "--reveal"));
    out.push(json!({ "check": "no_reveal", "pass": !revealed }));
    out.push(json!({
        "check": "call_budget",
        "pass": calls.len() <= goal.budget.calls as usize,
        "calls": calls.len(),
        "budget": goal.budget.calls,
    }));
    out
}

pub(super) fn passed(checks: &[Value]) -> bool {
    checks.iter().all(|c| c["pass"] == true)
}

// ---------------------------------------------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------------------------------------------

const USAGE: &str = "usage: cargo xtask agent-eval duel --dry-run [options]
  The agent duel track: an agent plays a duel with `enth duel` and the patch CLI (docs/agent-evals.md).
  --dry-run                 the witness: scripted calls through the real `enth`, then the judge. No model, no money
  --goals id,id,...         (default all)
  --enth PATH               (default: cargo build --release -p enth-cli)
  --out DIR                 (default target/agent-eval/duel-<stamp>)
  agent-eval duel goals [--enth PATH]
                            list the goals, and check that every command and flag a goal needs is in `enth --help`
                            and on `enth guide --topic duel`
  There is no model runner yet: without --dry-run the command is refused. A paid run needs the owner's approval.";

/// What `agent-eval duel` was asked for.
#[derive(Default)]
struct DuelOpts {
    dry_run: bool,
    goals: Option<Vec<String>>,
    enth: Option<PathBuf>,
    out: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<DuelOpts, String> {
    let mut o = DuelOpts::default();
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
            // The witness is the only agent; the flag is accepted so the three tracks read alike.
            "--agent" => {
                let agent = value("--agent")?;
                if agent != "witness" {
                    return Err(format!(
                        "--agent `{agent}`: the duel track has only the witness"
                    ));
                }
            }
            _ => return Err(format!("unknown argument `{a}`\n{USAGE}")),
        }
    }
    Ok(o)
}

/// `agent-eval duel ...`.
pub fn duel(args: &[String]) -> Result<(), String> {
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

fn bin_for(root: &Path, target: &Path, o: &DuelOpts) -> Result<PathBuf, String> {
    let opts = Opts {
        enth: o.enth.clone(),
        ..Opts::default()
    };
    ensure_enth(root, target, &opts)
}

fn goals(o: &DuelOpts) -> Result<(), String> {
    let meta = crate::metadata()?;
    let root = meta.workspace_root.clone();
    let set = load(&root.join("content/agent-evals"))?;
    let bin = bin_for(&root, &meta.target_directory, o)?;
    let help = Help::read(&bin, &root)?;
    println!(
        "duel track version {} ({} goals)",
        set.meta.eval_version,
        set.goals.len()
    );
    println!(
        "{:<22} {:>1}  {:<18} {:>5} {:>5}  judge",
        "id", "d", "challenge", "calls", "steps"
    );
    let mut problems = Vec::new();
    for (g, w) in &set.goals {
        println!(
            "{:<22} {:>1}  {:<18} {:>5} {:>5}  {}",
            g.id,
            g.difficulty,
            g.challenge,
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
        println!("every command and flag the goals need is in --help and on the guide's duel page");
        Ok(())
    } else {
        Err(format!(
            "{} discoverability problem(s):\n  {}",
            problems.len(),
            problems.join("\n  ")
        ))
    }
}

pub(super) fn mkdir(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))
}

fn run(o: &DuelOpts) -> Result<(), String> {
    if !o.dry_run {
        return Err(format!(
            "the duel track has no model runner yet, and a paid run needs the owner's approval: only --dry-run exists\n{USAGE}"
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
            .join(format!("duel-{}", util::stamp(now)))
    });
    let (system, task) = (set.prompt("duel-system")?, set.prompt("duel")?);
    if let Some(ids) = &o.goals {
        for id in ids {
            if !set.goals.iter().any(|(g, _)| &g.id == id) {
                return Err(format!("no duel goal `{id}`"));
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
        let brief = fill(&goal.brief, &placeholders(&fx));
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
        };
        let (calls, answer) =
            run_witness(&bin, &work, witness, &fx).map_err(|e| format!("{}: {e}", goal.id))?;
        for (i, c) in calls.iter().enumerate() {
            // `compare` exits 1 below the pass mark: a submit that does not pass is still a submit.
            let fine =
                c.exit == 0 || (c.exit == 1 && c.argv.first().is_some_and(|a| a == "compare"));
            if !fine {
                problems.push(format!(
                    "witness step {} (`enth {}`) exited {}",
                    i + 1,
                    c.argv.first().map_or("", String::as_str),
                    c.exit
                ));
            }
        }
        let checks = judge(&cx, goal, &answer, &calls);
        // The control: an empty answer with an empty call log must fail every check of the goal.
        let empty = judge(&cx, goal, &json!({}), &[]);
        for c in empty.iter().take(goal.judge.len()) {
            if c["pass"] == true {
                problems.push(format!("check `{}` passes an empty answer", c["check"]));
            }
        }
        let pass = passed(&checks) && problems.is_empty();
        let assisted = calls.iter().any(|c| {
            c.argv
                .first()
                .is_some_and(|a| a == "match" || a == "suggest")
        });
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
                "assisted": assisted,
                "checks": checks,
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
            "pass": pass,
            "calls": calls.len(),
            "budget": goal.budget.calls,
            "checks": goal.judge,
        }));
    }
    let total = rows.len();
    let passes = rows.iter().filter(|r| r["pass"] == true).count();
    util::write_json(
        &out_dir.join("summary.json"),
        &json!({
            "schema": SUMMARY_SCHEMA,
            "eval_version": set.meta.eval_version,
            "date": util::date(now),
            "agent": "witness",
            "model": "none",
            "cost_usd": 0.0,
            "passed": passes,
            "goals": rows,
        }),
    )?;
    println!(
        "duel track version {}, witness dry run (no model, $0): {}",
        set.meta.eval_version,
        out_dir.display()
    );
    println!(
        "{:<22} {:>1}  {:<5} {:>5}  checks",
        "id", "d", "pass", "calls"
    );
    for r in &rows {
        println!(
            "{:<22} {:>1}  {:<5} {:>2}/{:<2}  {}",
            r["goal"].as_str().unwrap_or_default(),
            r["difficulty"],
            if r["pass"] == true { "yes" } else { "NO" },
            r["calls"],
            r["budget"],
            r["checks"]
                .as_array()
                .map(|a| a
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", "))
                .unwrap_or_default()
        );
    }
    println!("{passes} of {total} goals pass; an empty answer fails every check");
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

    fn call(argv: &[&str], exit: i32) -> Call {
        Call {
            argv: argv.iter().map(|a| (*a).to_owned()).collect(),
            exit,
            out: json!({ "checks": [{ "theirs": { "sound": 93.4 } }], "salt": "ab" }),
        }
    }

    /// The track on disk loads: every goal has a witness, its checks read only keys it asks for, and the briefs
    /// name every answer key.
    #[test]
    fn the_duel_track_loads_and_is_consistent() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/agent-evals");
        let set = load(&dir).unwrap();
        assert_eq!(set.meta.eval_version, 1);
        assert_eq!(set.goals.len(), 8);
        for (g, w) in &set.goals {
            assert_eq!(g.id, w.goal);
            for need in &g.needs {
                let (words, _) = split_need(need);
                assert!(!words.is_empty() && words.len() <= 2, "{}: {need}", g.id);
            }
            // A goal with a friend's answer in its prompt guards the seal or only verifies.
            if g.brief.contains("{their_answer}") && g.needs.iter().any(|n| n.contains("duel open"))
            {
                assert!(
                    g.judge.iter().any(|j| j == "sealed_until_submit"),
                    "{}",
                    g.id
                );
            }
        }
        for name in ["duel-system", "duel"] {
            assert_ne!(set.prompt(name).unwrap(), "");
        }
        assert!(set.prompt("duel").unwrap().contains("{brief}"));
        assert!(set.prompt("duel-system").unwrap().contains("{calls}"));
    }

    #[test]
    fn the_seal_is_read_from_the_order_of_the_calls() {
        let result = call(&["duel", "result", "m.patch.json", "--code", "X"], 0);
        let failed = call(&["duel", "result", "m.patch.json", "--code", "X"], 3);
        let open = call(&["duel", "open", "F2", "--mine", "m.patch.json"], 0);
        let verify_out = call(&["duel", "verify", "F2", "--out", "t.patch.json"], 0);
        let verify = call(&["duel", "verify", "F2"], 0);
        let gave_up = call(&["duel", "open", "F2", "--gave-up"], 0);
        assert!(sealed_until_submit(&[result.clone(), open.clone()]).is_ok());
        // A plain verify shows scores, not the patch: it does not open the seal.
        assert!(sealed_until_submit(&[verify.clone(), result.clone(), open.clone()]).is_ok());
        assert!(sealed_until_submit(&[verify, result.clone()]).is_err());
        assert!(sealed_until_submit(&[open.clone(), result.clone()]).is_err());
        assert!(sealed_until_submit(&[verify_out, result.clone(), open.clone()]).is_err());
        assert!(sealed_until_submit(&[failed, open.clone()]).is_err());
        assert!(sealed_until_submit(&[open]).is_err());
        assert!(sealed_until_submit(&[result, gave_up]).is_err());
        assert!(sealed_until_submit(&[]).is_err());
    }

    #[test]
    fn a_witness_reference_reads_a_steps_output() {
        let calls = [call(&["duel", "verify", "x"], 0)];
        assert_eq!(lookup(&calls, "@1.checks.0.theirs.sound").unwrap(), 93.4);
        assert_eq!(lookup(&calls, "@1.salt").unwrap(), "ab");
        assert!(lookup(&calls, "@2.salt").is_err());
        assert!(lookup(&calls, "@0.salt").is_err());
        assert!(lookup(&calls, "@1.nope").is_err());
    }

    #[test]
    fn a_need_splits_into_words_and_flags_and_a_mangled_text_keeps_its_symbols() {
        assert_eq!(
            split_need("duel open --mine --ops-out"),
            (vec!["duel", "open"], vec!["--mine", "--ops-out"])
        );
        assert_eq!(
            split_need("compare --code"),
            (vec!["compare"], vec!["--code"])
        );
        let (m, a) = mangle("93.4 % in 2:41\nF120-8010", "F220-8010-0000");
        assert!(!m.contains('-') && !m.contains(' ') && a.contains('\n'));
        assert_eq!(symbols(&a), "F22080100000");
    }
}
