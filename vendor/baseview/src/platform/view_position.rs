//! enth fork (patch 15): one conversion, on macOS, from a point AppKit gives in a window's base
//! coordinate system to the position baseview reports, for cursor moves
//! (`NSEvent::locationInWindow`) and file drags (`NSDraggingInfo::draggingLocation`) alike.
//!
//! Apple documents both points in the same space: `locationInWindow` is "the event location in the
//! base coordinate system of the associated window", and `draggingLocation` "the current location
//! of the mouse pointer in the base coordinate system of the destination object's window" (points,
//! origin at the window's bottom left, y up). Upstream converted the cursor's point into the view
//! (`convertPoint:fromView:nil`, which AppKit computes from the view's frame in the window and the
//! view being flipped) but sent the drag's point as it came, so a drag was reported mirrored about
//! the window's height and off by the view's offset in the window. A drag now goes through the
//! cursor's conversion ([`drag_position`] calls [`cursor_position`]).
//!
//! The view-space step stays AppKit's ([`WindowToView`]); what is ours is the order of the steps
//! and the scale, which compile on every platform so that the tests below run on Linux, against a
//! model of AppKit's conversion.

use crate::dpi::{LogicalPosition, PhysicalPosition};

/// A point in a window's base coordinate system: points, origin at the window's bottom left, y up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WindowPoint {
    pub(crate) x: f64,
    pub(crate) y: f64,
}

/// Converts a [`WindowPoint`] into the view's own coordinate system (points from the view's bounds
/// origin; baseview's view is flipped, so from its top left, y down). On macOS:
/// `NSView::convertPoint_fromView(point, None)`.
pub(crate) trait WindowToView {
    fn window_to_view(&self, point: WindowPoint) -> LogicalPosition<f64>;
}

/// A cursor move's position, from `NSEvent::locationInWindow`: the point in the view's coordinates
/// times the window's scale factor, so physical pixels from the view's top left (the space of every
/// other platform's cursor and drag positions). The scale is the one the window handler was last
/// given (`WindowSharedState::scale_factor`), which egui-baseview divides by again.
pub(crate) fn cursor_position(
    view: &impl WindowToView, location_in_window: WindowPoint, scale_factor: f64,
) -> PhysicalPosition<f64> {
    view.window_to_view(location_in_window).to_physical(scale_factor)
}

/// A drag's position, from `NSDraggingInfo::draggingLocation`: exactly a cursor move's at that
/// point. AppKit always passes the dragging info; without one (`None`) the position is the view's
/// top left, as X11 reports a drop that came before any position.
pub(crate) fn drag_position(
    view: &impl WindowToView, dragging_location: Option<WindowPoint>, scale_factor: f64,
) -> PhysicalPosition<f64> {
    match dragging_location {
        Some(point) => cursor_position(view, point, scale_factor),
        None => PhysicalPosition::new(0.0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AppKit's `convertPoint:fromView:nil` for a view whose superviews are neither scaled nor
    /// rotated and whose bounds start at zero (baseview's view in a host's window, or as a
    /// standalone window's content view): the view's frame in the window's base coordinates (origin
    /// and height), and whether the view is flipped. The window's own height does not enter: base
    /// coordinates already start at the window's bottom.
    struct ModelView {
        origin_x: f64,
        origin_y: f64,
        height: f64,
        flipped: bool,
    }

    impl WindowToView for ModelView {
        fn window_to_view(&self, point: WindowPoint) -> LogicalPosition<f64> {
            let x = point.x - self.origin_x;
            let y = if self.flipped {
                self.origin_y + self.height - point.y
            } else {
                point.y - self.origin_y
            };
            LogicalPosition::new(x, y)
        }
    }

    /// baseview's view (flipped: its class answers `isFlipped` with YES) 400 x 300 points at (20,
    /// 50) in a host's window: its top left is at (20, 350) in the window's base coordinates.
    fn plugin_view() -> ModelView {
        ModelView { origin_x: 20.0, origin_y: 50.0, height: 300.0, flipped: true }
    }

    /// The same view as a standalone window's content view: its frame is the window's content rect.
    fn standalone_view() -> ModelView {
        ModelView { origin_x: 0.0, origin_y: 0.0, height: 300.0, flipped: true }
    }

    /// Upstream's `mouse_moved`, written out: `convertPoint:fromView:nil`, then the state's scale
    /// factor.
    fn cursor_moved_upstream(
        view: &ModelView, point: WindowPoint, scale: f64,
    ) -> PhysicalPosition<f64> {
        let point = view.window_to_view(point);
        LogicalPosition { x: point.x, y: point.y }.to_physical(scale)
    }

    /// Upstream's drag position, written out: `draggingLocation()` as it came, times the backing
    /// scale factor.
    fn dragged_upstream(point: WindowPoint, scale: f64) -> PhysicalPosition<f64> {
        LogicalPosition::new(point.x, point.y).to_physical(scale)
    }

    fn at(x: f64, y: f64) -> WindowPoint {
        WindowPoint { x, y }
    }

    /// A drag at a point reports what upstream's cursor move at that point reported (so cursor
    /// moves are unchanged), at scale 1 and 2, in a host's window and standalone, over the view's
    /// corners, its centre and a point outside.
    #[test]
    fn a_drag_lands_where_a_cursor_move_at_the_same_point_does() {
        let points =
            [at(20.0, 350.0), at(420.0, 50.0), at(220.0, 200.0), at(120.0, 250.0), at(5.0, 590.0)];
        for view in [plugin_view(), standalone_view()] {
            for scale in [1.0, 2.0] {
                for point in points {
                    let upstream = cursor_moved_upstream(&view, point, scale);
                    assert_eq!(
                        cursor_position(&view, point, scale),
                        upstream,
                        "{point:?} at {scale}"
                    );
                    assert_eq!(
                        drag_position(&view, Some(point), scale),
                        upstream,
                        "{point:?} at {scale}"
                    );
                }
            }
        }
    }

    /// Known numbers: physical pixels from the view's top left.
    #[test]
    fn the_position_is_physical_pixels_from_the_views_top_left() {
        let view = plugin_view();
        assert_eq!(
            drag_position(&view, Some(at(20.0, 350.0)), 1.0),
            PhysicalPosition::new(0.0, 0.0)
        );
        assert_eq!(
            drag_position(&view, Some(at(420.0, 50.0)), 1.0),
            PhysicalPosition::new(400.0, 300.0)
        );
        assert_eq!(
            drag_position(&view, Some(at(120.0, 250.0)), 1.0),
            PhysicalPosition::new(100.0, 100.0)
        );
        assert_eq!(
            drag_position(&view, Some(at(120.0, 250.0)), 2.0),
            PhysicalPosition::new(200.0, 200.0)
        );
        let view = standalone_view();
        assert_eq!(
            drag_position(&view, Some(at(0.0, 300.0)), 2.0),
            PhysicalPosition::new(0.0, 0.0)
        );
        assert_eq!(
            drag_position(&view, Some(at(100.0, 100.0)), 2.0),
            PhysicalPosition::new(200.0, 400.0)
        );
        assert_eq!(drag_position(&view, None, 2.0), PhysicalPosition::new(0.0, 0.0));
    }

    /// The negative control: upstream's drag position was the window's base point scaled, not the
    /// view's, so it was mirrored about the view's height and off by the view's offset in the
    /// window.
    #[test]
    fn upstreams_drag_position_was_mirrored_and_offset() {
        // At the plugin view's top left: upstream said (20, 350), a cursor move (0, 0).
        let view = plugin_view();
        let point = at(20.0, 350.0);
        assert_eq!(dragged_upstream(point, 1.0), PhysicalPosition::new(20.0, 350.0));
        assert_eq!(drag_position(&view, Some(point), 1.0), PhysicalPosition::new(0.0, 0.0));
        // Standalone, x agreed and y was mirrored about the view's height.
        let view = standalone_view();
        let point = at(100.0, 100.0);
        let old = dragged_upstream(point, 2.0);
        let new = drag_position(&view, Some(point), 2.0);
        assert_eq!(old.x, new.x);
        assert_eq!(old.y, 2.0 * 300.0 - new.y);
        assert_ne!(old, new);
    }

    /// An unflipped view would count y up from its bottom: flipping is the view's (AppKit's
    /// conversion), and the model follows Apple's description of both kinds (`NSView.isFlipped`).
    #[test]
    fn an_unflipped_view_counts_up_from_its_bottom() {
        let view = ModelView { origin_x: 20.0, origin_y: 50.0, height: 300.0, flipped: false };
        assert_eq!(cursor_position(&view, at(20.0, 50.0), 1.0), PhysicalPosition::new(0.0, 0.0));
        assert_eq!(cursor_position(&view, at(20.0, 350.0), 1.0), PhysicalPosition::new(0.0, 300.0));
    }
}
