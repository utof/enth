//! **Owner: lane SKE** (freeze point F2e), then **EV4** (additive). The output types of `enth ear list`
//! (`enth.ear-list/1`), `enth ear start` (`enth.ear/1`) and `enth ear check` (`enth.ear-check/1`). A started set never
//! prints a key or a skill (the skill names the answer); a checked one prints both.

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
    /// The options: an answer is the index of one, from 0.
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
