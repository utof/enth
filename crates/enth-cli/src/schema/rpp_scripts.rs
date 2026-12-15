//! `enth rpp scripts` (`enth.rpp-scripts/1`): the REAPER scripts written into a folder.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `enth.rpp-scripts/1`: the folder the five scripts were written to and what happened to each.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RppScriptsOut {
    /// `enth.rpp-scripts/1`.
    pub schema: String,
    /// The folder (`--to`).
    pub dir: String,
    /// The five files, actions first.
    pub files: Vec<ScriptFileOut>,
    /// The three files to load in REAPER as actions (names, in `dir`).
    pub actions: Vec<String>,
    /// How to load each action, one line per step.
    pub steps: Vec<String>,
    /// What to do next.
    pub hint: String,
}

/// One script file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScriptFileOut {
    /// The file name.
    pub name: String,
    /// `action` (load it in REAPER) or `helper` (the actions load it from their own folder).
    pub role: String,
    /// The SHA-256 of the file's bytes (hex), as now in `dir`.
    pub sha256: String,
    /// `written` (new), `kept` (already identical) or `replaced` (it differed; `--force`).
    pub status: String,
}
