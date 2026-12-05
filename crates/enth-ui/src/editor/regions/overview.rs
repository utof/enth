//! The modulation overview (lane ED1 places it; ED2 grows it): the source tiles, whose ⊕ handles drag-to-modulate
//! starts from, beside the matrix of routes. A wide region puts the tiles on the left, in one row if the matrix still
//! gets its natural width beside them (else in half the region), and the matrix in the rest; a tall one stacks them.
//! The matrix is the sources × targets grid when the grid fits its panel, else the compact route list (lane ED2), so
//! layout 1 at 1200 × 800 shows every route of the P1 default without scrolling. Each part scrolls on its own when
//! it doesn't fit, and [`OverviewOutput`] says by how much.

use egui::{Rect, Response, Ui, Vec2, pos2, vec2};
use enth_patch::ModSource;

use super::{Matrix, MatrixView, RouteList, SourceTiles, SourceView};
use crate::Theme;
use crate::editor::cards::Intents;

/// The overview region.
pub struct Overview<'a> {
    theme: &'a Theme,
    sources: &'a [SourceView],
    matrix: &'a MatrixView,
}

/// What the overview drew.
pub struct OverviewOutput {
    /// Each source's ⊕ handle (drag-to-modulate sets its payload from `drag_started`, lane ED2).
    pub handles: Vec<(ModSource, Response)>,
    /// How far the tiles reach past their panel, per axis (zero when they fit).
    pub tiles_overflow: Vec2,
    /// How far the matrix reaches past its panel, per axis (zero when it fits).
    pub matrix_overflow: Vec2,
}

impl<'a> Overview<'a> {
    pub fn new(theme: &'a Theme, sources: &'a [SourceView], matrix: &'a MatrixView) -> Self {
        Self {
            theme,
            sources,
            matrix,
        }
    }

    /// Draws into `rect`.
    pub fn show(self, ui: &mut Ui, rect: Rect, out: &mut Intents) -> OverviewOutput {
        let t = self.theme;
        let caption = ui.ctx().fonts_mut(|f| f.row_height(&t.text.label)) + t.space.tight;
        let pad = 2.0 * t.space.gap;
        let tile = vec2(t.size.tile.width, t.size.tile.height);
        let count = self.sources.len().max(1) as f32;
        let tiles_row = count * tile.x + (count - 1.0) * t.space.tight + pad;
        let m = &t.size.matrix;
        let matrix_size = if self.matrix.targets.is_empty() {
            vec2(m.target_width, m.row_height)
        } else {
            vec2(
                m.target_width + m.cell_width * self.matrix.sources.len() as f32,
                m.row_height * (self.matrix.targets.len() + 1) as f32,
            )
        } + vec2(pad, pad + caption);
        // Rows of tiles a panel this wide holds, and the height they need.
        let tiles_height = |width: f32| {
            let per_row = ((width - pad + t.space.tight) / (tile.x + t.space.tight))
                .floor()
                .max(1.0);
            let rows = (count / per_row).ceil();
            rows * tile.y + (rows - 1.0) * t.space.tight + pad + caption
        };
        // Side by side: the tiles take one row if the matrix still gets its width beside them, else at most half.
        let side = {
            let matrix_width = matrix_size.x.min(rect.width() * 0.5);
            let width = tiles_row
                .min(rect.width() - matrix_width - t.space.gap)
                .max(tile.x + pad);
            let split = rect.left() + width;
            (
                Rect::from_min_max(rect.min, pos2(split, rect.bottom())),
                Rect::from_min_max(pos2(split + t.space.gap, rect.top()), rect.max),
            )
        };
        // Stacked: the tiles over the matrix.
        let stacked = {
            let split = rect.top() + tiles_height(rect.width()).min(rect.height() * 0.5);
            (
                Rect::from_min_max(rect.min, pos2(rect.right(), split)),
                Rect::from_min_max(pos2(rect.left(), split + t.space.gap), rect.max),
            )
        };
        // A wide region puts them side by side, a tall one stacks them. A wide region too narrow to show every tile
        // beside the routes (the overview beside a column, lane UIL: about 400 × 250, where the tiles' half held two
        // to a row and the last one scrolled out of sight) stacks them too when the tiles are then whole: they are the
        // drag sources, so they come before the route list, which keeps its caption and two rows at least and scrolls.
        // The same when the tiles would leave the routes less than one column of the list beside them.
        let tiles_fit = |tiles: &Rect| {
            tile.x + pad <= tiles.width() + 0.5
                && tiles_height(tiles.width()) <= tiles.height() + 0.5
        };
        // The narrowest the routes' side reads at: one column of the route list (and the "No routes yet" line).
        let routes_least = t.size.modulation.route_min_width + pad;
        let tiles_first = {
            let least = caption + pad + 2.0 * m.row_height;
            let split =
                rect.top() + tiles_height(rect.width()).min(rect.height() - least - t.space.gap);
            (
                Rect::from_min_max(rect.min, pos2(rect.right(), split)),
                Rect::from_min_max(pos2(rect.left(), split + t.space.gap), rect.max),
            )
        };
        let (tiles_rect, matrix_rect) = if rect.width() < rect.height() {
            stacked
        } else if (!tiles_fit(&side.0) || side.1.width() < routes_least)
            && tiles_fit(&tiles_first.0)
        {
            tiles_first
        } else {
            side
        };
        let handles = SourceTiles::new(t, self.sources).show(ui, tiles_rect, out);
        let tiles_needed = vec2(tile.x + pad, tiles_height(tiles_rect.width()));
        let tiles_overflow = (tiles_needed - tiles_rect.size()).max(Vec2::ZERO);
        let matrix_overflow = if matrix_rect.width() > 0.0 && matrix_rect.height() > 0.0 {
            let grid_overflow = (matrix_size - matrix_rect.size()).max(Vec2::ZERO);
            if grid_overflow == Vec2::ZERO || self.matrix.targets.is_empty() {
                Matrix::new(t, self.matrix).show(ui, matrix_rect, out);
                grid_overflow
            } else {
                // The grid does not fit: the same routes as a compact list (lane ED2).
                let needed = RouteList::needed(t, self.matrix, matrix_rect.width(), caption);
                RouteList::new(t, self.matrix).show(ui, matrix_rect, out);
                (needed - matrix_rect.size()).max(Vec2::ZERO)
            }
        } else {
            matrix_size
        };
        OverviewOutput {
            handles,
            tiles_overflow,
            matrix_overflow,
        }
    }
}
