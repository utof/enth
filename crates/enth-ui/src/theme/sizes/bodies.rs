//! **Owner: lane UIB.** Size tokens for the purpose-made card bodies (`editor/cards/bodies`): the harmonic bar
//! editor of `spectrum` and `pad`, the partial and mode table of `partials` and `modal`, and lane UIC's waveform of
//! `attack` and `grain` (component tier). A lane
//! adds its tokens here and nowhere else (docs/design-system.md, "Token files"). Every field has a serde default (the
//! dark theme's value), so older theme files still load.
//!
//! A dense layout (lane EDS) draws the same bodies with its own sizes: the `dense_*` tokens below, which the bodies
//! read when their card is dense (the knobs and title row follow `Theme::dense` as every card's do).

use serde::{Deserialize, Serialize};

/// The purpose-made card bodies (lane UIB).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BodiesSizes {
    /// A bar graph's height: profile A, profile B and the result of the morph in the harmonic editor.
    pub bars_height: f32,
    /// The same in a dense card.
    pub dense_bars_height: f32,
    /// The narrowest bar graph: 24 bars of 5 px and the gap between them. Narrower, the graphs wrap to rows of fewer.
    pub bars_min_width: f32,
    /// The space between two bars of a graph.
    pub bar_gap: f32,
    /// The band at a graph's bottom where a press or a paint means off (the list syntax's `off`, −60 dB).
    pub off_band: f32,
    /// One row of the partial table (a cell's value in `text.value`, with a hairline above and below).
    pub row_height: f32,
    /// The same in a dense card.
    pub dense_row_height: f32,
    /// The table's first column: the partial's or mode's number.
    pub index_width: f32,
    /// A table column of values (ratio, level, decay): the widest value it shows ("−14.5 dB", "800 ms") and a gap.
    pub column_width: f32,
    /// The same in a dense card, whose values are one text step smaller.
    pub dense_column_width: f32,
    /// The plot of the partials (lines at their ratios, as tall as their levels).
    pub plot_height: f32,
    /// The same in a dense card.
    pub dense_plot_height: f32,
    /// The plot's width beside the table in a strip (in a lane card it takes the card's width).
    pub plot_width: f32,
    /// The sound of an `attack` or a `grain` (lane UIC's waveform), under its line: three marker lanes high.
    pub wave_height: f32,
    /// The same in a dense card.
    pub dense_wave_height: f32,
    /// The width a marker on the sound is grabbed by, centred on its line.
    pub marker_grab: f32,
    /// A marker's flag: the filled bar on its line in its lane.
    pub marker_flag: f32,
}

impl BodiesSizes {
    /// The dark theme's sizes.
    pub(super) fn dark() -> Self {
        Self {
            bars_height: 72.0,
            dense_bars_height: 56.0,
            bars_min_width: 168.0,
            bar_gap: 2.0,
            off_band: 4.0,
            row_height: 18.0,
            dense_row_height: 16.0,
            index_width: 16.0,
            column_width: 62.0,
            dense_column_width: 58.0,
            plot_height: 56.0,
            dense_plot_height: 40.0,
            plot_width: 160.0,
            wave_height: 72.0,
            dense_wave_height: 56.0,
            marker_grab: 10.0,
            marker_flag: 4.0,
        }
    }
}

impl Default for BodiesSizes {
    /// The dark theme's sizes, so theme files written before a token still load.
    fn default() -> Self {
        Self::dark()
    }
}
