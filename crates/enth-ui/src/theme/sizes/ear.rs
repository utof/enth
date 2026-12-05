//! **Owner: lane EUI.** Size tokens for the Ear view: the Ear column, its round types, the replay, the thresholds and the
//! practised-days calendar (component tier). Pre-declared empty by lane S0e (R4); lane SKE added the minimal panel's one (F2e): the lane adds its tokens here and
//! nowhere else (docs/design-system.md, "Token files"). Every field gets a serde default (the dark theme's value), so
//! older theme files still load.

use serde::{Deserialize, Serialize};

/// The Ear view: the column, the round types, the replay, thresholds and the calendar (lane EUI).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EarSizes {
    /// The width of the Ear column at the window's right edge, under the layout's top row (lane SKE's minimal panel,
    /// F2e), as the Create panel's and the duel card's: the layout's other regions take the rest while it is open.
    pub pane: f32,
    /// The width of a slider estimate's slider (lane EUI).
    pub slider: f32,
    /// The side of one day's cell in the practised-days calendar (lane EUI).
    pub day: f32,
}

impl EarSizes {
    /// The dark theme's sizes.
    pub(super) fn dark() -> Self {
        Self {
            pane: 340.0,
            slider: 200.0,
            day: 14.0,
        }
    }
}

impl Default for EarSizes {
    /// The dark theme's sizes, so theme files written before a token still load.
    fn default() -> Self {
        Self::dark()
    }
}
