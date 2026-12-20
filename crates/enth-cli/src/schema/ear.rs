//! **Owner: lane SKE** (freeze point F2e), then **EV4** (additive). The output types of `enth ear list`
//! (`enth.ear-list/1`), `enth ear start` (`enth.ear/1`) and `enth ear check` (`enth.ear-check/1`). A started set never
//! prints a key or a skill (the skill names the answer); a checked one prints both. Lane EV4 added `first` to the two
//! set outputs (absent at 0, so a set from its first item prints what it printed before), `enth ear find`
//! (`enth.ear-find/1`) and `enth ear drill` (`enth.ear-drill/1`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `enth.ear-list/1`: the ear games this build has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarListOut {
    /// `enth.ear-list/1`.
    pub schema: String,
    /// The games, in id order.
    pub games: Vec<EarGameOut>,
}

/// One ear game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarGameOut {
    /// The id (`--game 5`).
    pub id: u8,
    /// The short name (`--game interval`).
    pub key: String,
    /// The title.
    pub title: String,
    /// The generator version this build plays for it.
    pub generator: u8,
    /// How many levels its ladder has (`--level 1` to this).
    pub levels: u8,
    /// What a question is answered with: `choice`, `taps` or `patch`.
    pub answer: String,
    /// Whether `enth ear start` and `check` play it (a choice game).
    pub playable: bool,
    /// Why not, when it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[allow(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The set a command played: `enth-music`'s `EarSpec`, the same five integers everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarSpecOut {
    /// The game's id.
    pub game: u8,
    /// The generator version.
    pub generator: u8,
    /// The level, 1 = the easiest.
    pub level: u8,
    /// The seed (below 2^53).
    pub seed: u64,
    /// How many questions.
    pub count: u8,
}

/// `enth.ear/1`: a set's questions, without their keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarStartOut {
    /// `enth.ear/1`.
    pub schema: String,
    /// The game's title.
    pub title: String,
    /// The set.
    pub spec: EarSpecOut,
    /// The item of the set's keyed streams its first question is (`--first`, a burst's start); absent at 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub first: u32,
    /// The set as an ear-challenge code (`--code`), when its seed fits one (below 2^40).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The sample rate of the clips written (`--out`), else absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// The questions, in order.
    pub questions: Vec<EarQuestionOut>,
    /// What to do next.
    pub next: String,
}

/// One question: what to listen to and what to pick from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarQuestionOut {
    /// Its number in the set, from 0.
    pub item: u8,
    /// The clips, in the order they are played.
    pub clips: Vec<EarClipOut>,
    /// The options: an answer is the index of one, from 0, or its label.
    pub options: Vec<String>,
}

/// One clip of a question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarClipOut {
    /// What it is called: `A` and `B` (Spot the change), `1` to `3` (Ear check), `Play`.
    pub label: String,
    /// The WAV written for it (`--out`), level-matched as the plugin plays it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Its length in seconds, when it was rendered (`--out`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
}

/// `enth.ear-check/1`: a set's answers judged by the game's scorer, with the keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarCheckOut {
    /// `enth.ear-check/1`.
    pub schema: String,
    /// The game's title.
    pub title: String,
    /// The set.
    pub spec: EarSpecOut,
    /// The item of the set's keyed streams its first question is (`--first`, a burst's start); absent at 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub first: u32,
    /// The scorer that judged it (`ear/1`).
    pub scorer: String,
    /// Each question, in order.
    pub items: Vec<EarItemOut>,
    /// How many are right.
    pub right: u16,
    /// The share of right answers, 0 to 100.
    pub percent: f64,
    /// The percentage a set passes at.
    pub pass_mark: u8,
    /// Whether the percentage reaches it.
    pub passed: bool,
    /// What to do next.
    pub next: String,
}

/// One judged question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarItemOut {
    /// Its number in the set, from 0.
    pub item: u8,
    /// The option answered (its index and its label); absent when none was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<EarPickOut>,
    /// The right option.
    pub key: EarPickOut,
    /// Whether the answer is the key.
    pub right: bool,
    /// The Review skill the question trains (`svf.cutoff`, `ear.interval.p5`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
    /// For a parameter game, how far the moved control moved, in its parameter steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<f64>,
}

/// An option of a question.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarPickOut {
    /// Its index, from 0.
    pub index: u8,
    /// Its label.
    pub label: String,
}

/// `enth.ear-find/1`: where the next burst on a skill starts in a set's keyed streams.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarFindOut {
    /// `enth.ear-find/1`.
    pub schema: String,
    /// The game's title.
    pub title: String,
    /// The set the burst is played as: the game, level and seed asked for, and the burst's count.
    pub spec: EarSpecOut,
    /// The skill searched for.
    pub skill: String,
    /// Where the search started.
    pub from: u32,
    /// The first item at or after `from` whose question trains the skill: the burst's `--first`.
    pub first: u32,
    /// What to do next.
    pub next: String,
}

/// `enth.ear-drill/1`: a drill (one game on a 3-down/1-up staircase) after the answers given so far.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarDrillOut {
    /// `enth.ear-drill/1`.
    pub schema: String,
    /// The game's title.
    pub title: String,
    /// The game's id.
    pub game: u8,
    /// The generator version.
    pub generator: u8,
    /// The drill's seed.
    pub seed: u64,
    /// How many questions the drill asks.
    pub items: u8,
    /// How many levels the drill climbs: the plugin's drill's (Ear check: its cutoff staircase's rungs), up to the
    /// last level answered by a choice.
    pub levels: u8,
    /// The level the staircase started at.
    pub start_level: u8,
    /// The questions answered so far, judged, with their keys.
    pub answered: Vec<EarDrillItemOut>,
    /// How many of them are right.
    pub right: u32,
    /// The staircase's level now: the open question's, or where the drill ended.
    pub level: u8,
    /// Whether every question is answered.
    pub done: bool,
    /// The open question, without its key; absent when the drill is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<EarDrillQuestionOut>,
    /// The drill in numbers; present when it is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<EarDrillSummaryOut>,
    /// The sample rate of the clips written (`--out`), else absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<u32>,
    /// What to do next.
    pub next: String,
}

/// One answered question of a drill.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarDrillItemOut {
    /// Its number in the drill, from 0.
    pub item: u32,
    /// The level it was asked at.
    pub level: u8,
    /// The option answered; absent when none was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<EarPickOut>,
    /// The right option.
    pub key: EarPickOut,
    /// Whether the answer is the key.
    pub right: bool,
    /// The Review skill the question trains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
}

/// A drill's open question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarDrillQuestionOut {
    /// Its number in the drill, from 0.
    pub item: u32,
    /// The level it is asked at.
    pub level: u8,
    /// The clips, in the order they are played.
    pub clips: Vec<EarClipOut>,
    /// The options: an answer is the index of one, from 0, or its label.
    pub options: Vec<String>,
}

/// A finished drill in numbers (`enth-learn`'s drill summary).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EarDrillSummaryOut {
    /// The level the staircase ended at: where the game's next drill starts.
    pub end_level: u8,
    /// The hardest level it reached.
    pub peak_level: u8,
    /// How many times the track turned.
    pub reversals: u16,
    /// The threshold in levels (the mean of the last reversals), when the track turned often enough; else absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
    /// The share of right answers, 0 to 100 (a staircase holds it near 79).
    pub percent: u32,
}
