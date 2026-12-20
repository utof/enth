//! enth fork (patch 16): on Windows, from the point OLE gives a drop target (`IDropTarget`'s `pt`,
//! "the current cursor coordinates in screen coordinates") to the client pixels baseview reports
//! for a file drag (`DragEntered`, `DragMoved`, `DragDropped`), as upstream does since its PR #368
//! (baseview `master` `a6fd6fff`, after 0.4.2).
//!
//! baseview 0.4.1 handed OLE's point straight to `ScreenToClient`. In some hosts OLE's point is not
//! in the space `ScreenToClient` works in on the window's thread (upstream found it in Bitwig,
//! which runs plugins in processes of their own; in REAPER the plain call was right), so on a
//! display scaled above 100 % a drag was reported away from the pointer. For a DPI-aware window
//! (one whose scaling strategy does not assume 96 dpi) the point now goes to logical coordinates
//! before `ScreenToClient` and back to physical ones after it
//! (`PhysicalToLogicalPointForPerMonitorDPI` and `LogicalToPhysicalPointForPerMonitorDPI`, both
//! with no window, as upstream and ilmai's plugin-canvas call them). A window that assumes 96 dpi
//! (Ableton's "Auto-Scale Plug-In Window" makes one) keeps the plain `ScreenToClient`. Upstream
//! tested this form in Ableton (auto-scale on and off), Bitwig, Cubase, FL Studio, REAPER and an
//! unparented window; what the two conversions do with no window is not documented.
//!
//! One difference from upstream: where either conversion fails, the plain `ScreenToClient`
//! decides, as in 0.4.1, where upstream gives up and the drag keeps its last position. Wine fails
//! both for a null window (it looks the window up first: `get_window_rect` in
//! `dlls/win32u/sysparams.c`), and Windows plugins also run under Wine.
//!
//! The three calls stay Win32's ([`ScreenToClientSteps`]); what is ours is their order, the gate,
//! the fallback and the error path, which compile on every platform so that the tests below run on
//! Linux, against a model of Windows's coordinate spaces.

use crate::dpi::PhysicalPosition;

/// A Win32 `POINT`, in the space of the step that takes or returns it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Point {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

/// The three Win32 calls of the conversion. Win32 converts a point in place and returns `FALSE` on
/// failure, with the reason in the thread's last error; here each takes the point by value and
/// returns that error.
pub(crate) trait ScreenToClientSteps {
    type Error;

    /// `PhysicalToLogicalPointForPerMonitorDPI(NULL, &point)`.
    fn physical_to_logical(&self, point: Point) -> Result<Point, Self::Error>;

    /// `ScreenToClient(hwnd, &point)`: screen coordinates to the window's client coordinates (from
    /// the top left of its client area).
    fn screen_to_client(&self, point: Point) -> Result<Point, Self::Error>;

    /// `LogicalToPhysicalPointForPerMonitorDPI(NULL, &point)`.
    fn logical_to_physical(&self, point: Point) -> Result<Point, Self::Error>;
}

/// OLE's drag point (screen coordinates) in the window's client pixels, the space of a
/// `WM_MOUSEMOVE`'s position. A DPI-aware window takes the point through logical coordinates
/// (`physical_to_logical`, `screen_to_client`, `logical_to_physical`); a window that assumes
/// 96 dpi takes `screen_to_client` alone. A `screen_to_client` that fails ends the conversion with
/// its error.
///
/// Not upstream: where either conversion fails, `screen_to_client` alone decides, on the original
/// point, as in baseview 0.4.1 (upstream ends the conversion there, and the drop target keeps its
/// last position). Wine refuses both conversions for a null window, since it looks the window up
/// first, so under Wine upstream's form would never report a drag's position.
pub(crate) fn drag_point_to_client<S: ScreenToClientSteps>(
    steps: &S, screen: PhysicalPosition<i32>, dpi_aware: bool,
) -> Result<PhysicalPosition<i32>, S::Error> {
    let point = Point { x: screen.x, y: screen.y };
    if dpi_aware {
        if let Ok(logical) = steps.physical_to_logical(point) {
            let client = steps.screen_to_client(logical)?;
            if let Ok(physical) = steps.logical_to_physical(client) {
                return Ok(PhysicalPosition::new(physical.x, physical.y));
            }
        }
    }
    let client = steps.screen_to_client(point)?;
    Ok(PhysicalPosition::new(client.x, client.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Step {
        PhysicalToLogical,
        ScreenToClient,
        LogicalToPhysical,
    }

    /// A model of the three calls on the thread that runs a drop target's callbacks. Not Windows:
    /// its assumptions are written here so that a reader can check them against a host.
    ///
    /// - One monitor, its top left at the screen's origin, so a logical point is the physical one
    ///   divided by the thread's scale, rounded (as `MulDiv` rounds).
    /// - `thread_scale` is how many physical pixels one of the thread's coordinates spans: 1 on a
    ///   per-monitor-aware thread ("physical and logical coordinates are the same for this app",
    ///   Microsoft's tip under `LogicalToPhysicalPointForPerMonitorDPI`), the display's scale on a
    ///   thread that sees the screen at 96 dpi.
    /// - `ScreenToClient` works in the thread's coordinates: the point minus the client area's top
    ///   left in those coordinates.
    /// - With no window, the two conversions convert between physical pixels and the thread's
    ///   coordinates, or, with `conversions_refused`, fail as Wine's do: Wine looks the window up
    ///   first (`get_window_rect` in `NtUserPerMonitorDPIPhysicalToLogicalPoint` and
    ///   `NtUserLogicalToPerMonitorDPIPhysicalPoint`, `dlls/win32u/sysparams.c`), and a null handle
    ///   is no window.
    struct ModelThread {
        thread_scale: f64,
        /// The client area's top left, in physical screen pixels.
        client_origin: Point,
        /// The step that fails, if any.
        fails_at: Option<Step>,
        /// Both conversions fail (Wine with a null window).
        conversions_refused: bool,
        calls: RefCell<Vec<Step>>,
    }

    impl ModelThread {
        fn new(thread_scale: f64, client_origin: Point) -> Self {
            Self {
                thread_scale,
                client_origin,
                fails_at: None,
                conversions_refused: false,
                calls: RefCell::new(Vec::new()),
            }
        }

        fn call(&self, step: Step) -> Result<(), Step> {
            self.calls.borrow_mut().push(step);
            if self.fails_at == Some(step) {
                return Err(step);
            }
            if self.conversions_refused && step != Step::ScreenToClient {
                return Err(step);
            }
            Ok(())
        }

        fn calls(&self) -> Vec<Step> {
            self.calls.borrow().clone()
        }
    }

    fn scaled(value: i32, by: f64) -> i32 {
        (f64::from(value) * by).round() as i32
    }

    impl ScreenToClientSteps for ModelThread {
        type Error = Step;

        fn physical_to_logical(&self, point: Point) -> Result<Point, Step> {
            self.call(Step::PhysicalToLogical)?;
            let by = self.thread_scale.recip();
            Ok(Point { x: scaled(point.x, by), y: scaled(point.y, by) })
        }

        fn screen_to_client(&self, point: Point) -> Result<Point, Step> {
            self.call(Step::ScreenToClient)?;
            let by = self.thread_scale.recip();
            let origin_x = scaled(self.client_origin.x, by);
            let origin_y = scaled(self.client_origin.y, by);
            Ok(Point { x: point.x.saturating_sub(origin_x), y: point.y.saturating_sub(origin_y) })
        }

        fn logical_to_physical(&self, point: Point) -> Result<Point, Step> {
            self.call(Step::LogicalToPhysical)?;
            Ok(Point {
                x: scaled(point.x, self.thread_scale),
                y: scaled(point.y, self.thread_scale),
            })
        }
    }

    const ORIGIN: Point = Point { x: 300, y: 150 };

    fn at(x: i32, y: i32) -> PhysicalPosition<i32> {
        PhysicalPosition::new(x, y)
    }

    /// Where the pointer really is in the client area, in physical pixels.
    fn truth(model: &ModelThread, screen: PhysicalPosition<i32>) -> PhysicalPosition<i32> {
        at(
            screen.x.saturating_sub(model.client_origin.x),
            screen.y.saturating_sub(model.client_origin.y),
        )
    }

    /// The model's stand-in for the case upstream found in Bitwig (where the spaces really differ
    /// is not documented): OLE's point in physical pixels, a thread that sees the screen at 96 dpi.
    /// The patched form lands on the pointer at 150 % and 200 % (points chosen so that no step
    /// rounds), at the client area's corner, inside it and outside it.
    #[test]
    fn a_dpi_aware_window_gets_physical_client_pixels_on_a_96_dpi_thread() {
        for scale in [1.5, 2.0] {
            let model = ModelThread::new(scale, ORIGIN);
            for screen in [at(300, 150), at(600, 450), at(306, 156), at(0, 0), at(1200, 900)] {
                assert_eq!(
                    drag_point_to_client(&model, screen, true),
                    Ok(truth(&model, screen)),
                    "{screen:?} at {scale}"
                );
            }
            assert_eq!(drag_point_to_client(&model, at(300, 150), true), Ok(at(0, 0)));
        }
    }

    /// The negative control: baseview 0.4.1's plain `ScreenToClient` on the same thread subtracts a
    /// logical origin from a physical point, so the drag lands away from the pointer by the origin
    /// times (1 − 1 / scale), and further at points away from the client area's corner.
    #[test]
    fn the_plain_call_lands_away_from_the_pointer_on_a_96_dpi_thread() {
        let model = ModelThread::new(1.5, ORIGIN);
        // At the client area's top left: the pointer is at (0, 0), the plain call said (100, 50).
        assert_eq!(model.screen_to_client(Point { x: 300, y: 150 }), Ok(Point { x: 100, y: 50 }));
        assert_eq!(drag_point_to_client(&model, at(300, 150), true), Ok(at(0, 0)));
        for screen in [at(306, 156), at(600, 450)] {
            let plain = model.screen_to_client(Point { x: screen.x, y: screen.y });
            let plain = plain.map(|p| at(p.x, p.y));
            assert_ne!(plain, Ok(truth(&model, screen)), "{screen:?}");
        }
    }

    /// On a per-monitor-aware thread the conversions change nothing, so the patched form reports
    /// what the plain call did, which was right (upstream: REAPER).
    #[test]
    fn a_per_monitor_aware_thread_reports_what_the_plain_call_did() {
        let model = ModelThread::new(1.0, ORIGIN);
        for screen in [at(300, 150), at(301, 151), at(777, 433), at(0, 0)] {
            let plain = model.screen_to_client(Point { x: screen.x, y: screen.y });
            let plain = plain.map(|p| at(p.x, p.y));
            assert_eq!(drag_point_to_client(&model, screen, true), plain, "{screen:?}");
            assert_eq!(plain, Ok(truth(&model, screen)), "{screen:?}");
        }
    }

    /// A window that assumes 96 dpi gets exactly the plain call: one `ScreenToClient`, the same
    /// point, whatever the thread's scale.
    #[test]
    fn a_window_that_assumes_96_dpi_takes_the_plain_call_alone() {
        for scale in [1.0, 1.5, 2.0] {
            let model = ModelThread::new(scale, ORIGIN);
            let screen = at(451, 302);
            let plain = model.screen_to_client(Point { x: screen.x, y: screen.y });
            model.calls.borrow_mut().clear();
            assert_eq!(drag_point_to_client(&model, screen, false), plain.map(|p| at(p.x, p.y)));
            assert_eq!(model.calls(), vec![Step::ScreenToClient], "at {scale}");
        }
    }

    /// The steps run in order. A conversion that fails leaves the plain call to decide, on the
    /// original point; a `ScreenToClient` that fails ends the conversion with its error.
    #[test]
    fn a_failing_conversion_falls_back_to_the_plain_call() {
        let screen = at(600, 450);
        let model = ModelThread::new(1.5, ORIGIN);
        assert!(drag_point_to_client(&model, screen, true).is_ok());
        assert_eq!(
            model.calls(),
            vec![Step::PhysicalToLogical, Step::ScreenToClient, Step::LogicalToPhysical]
        );
        let plain =
            model.screen_to_client(Point { x: screen.x, y: screen.y }).map(|p| at(p.x, p.y));

        let mut model = ModelThread::new(1.5, ORIGIN);
        model.fails_at = Some(Step::PhysicalToLogical);
        assert_eq!(drag_point_to_client(&model, screen, true), plain);
        assert_eq!(model.calls(), vec![Step::PhysicalToLogical, Step::ScreenToClient]);

        let mut model = ModelThread::new(1.5, ORIGIN);
        model.fails_at = Some(Step::LogicalToPhysical);
        assert_eq!(drag_point_to_client(&model, screen, true), plain);
        assert_eq!(
            model.calls(),
            vec![
                Step::PhysicalToLogical,
                Step::ScreenToClient,
                Step::LogicalToPhysical,
                Step::ScreenToClient
            ]
        );

        let mut model = ModelThread::new(1.5, ORIGIN);
        model.fails_at = Some(Step::ScreenToClient);
        assert_eq!(drag_point_to_client(&model, screen, true), Err(Step::ScreenToClient));
        assert_eq!(model.calls(), vec![Step::PhysicalToLogical, Step::ScreenToClient]);

        let mut model = ModelThread::new(1.5, ORIGIN);
        model.fails_at = Some(Step::ScreenToClient);
        assert_eq!(drag_point_to_client(&model, screen, false), Err(Step::ScreenToClient));
        assert_eq!(model.calls(), vec![Step::ScreenToClient]);
    }

    /// Upstream's form, written out: any failing step ends the conversion, and the drop target
    /// then keeps its last position.
    fn upstream_form(
        model: &ModelThread, screen: PhysicalPosition<i32>, dpi_aware: bool,
    ) -> Result<PhysicalPosition<i32>, Step> {
        let point = Point { x: screen.x, y: screen.y };
        let client = if dpi_aware {
            let logical = model.physical_to_logical(point)?;
            let client = model.screen_to_client(logical)?;
            model.logical_to_physical(client)?
        } else {
            model.screen_to_client(point)?
        };
        Ok(at(client.x, client.y))
    }

    /// Under Wine both conversions fail for a null window, so upstream's form never yields a
    /// position there (the drop target keeps the one it started with, the window's top left);
    /// the fork's answers what baseview 0.4.1 answered, which at 100 % is the pointer.
    #[test]
    fn where_both_conversions_are_refused_the_plain_call_decides() {
        for (scale, at_100_percent) in [(1.0, true), (1.5, false)] {
            let mut model = ModelThread::new(scale, ORIGIN);
            model.conversions_refused = true;
            for screen in [at(300, 150), at(451, 302), at(777, 433)] {
                let plain = model.screen_to_client(Point { x: screen.x, y: screen.y });
                let plain = plain.map(|p| at(p.x, p.y));
                assert!(plain.is_ok());
                assert_eq!(drag_point_to_client(&model, screen, true), plain, "{screen:?}");
                assert_eq!(upstream_form(&model, screen, true), Err(Step::PhysicalToLogical));
                if at_100_percent {
                    assert_eq!(plain, Ok(truth(&model, screen)), "{screen:?}");
                }
            }
        }
    }

    /// Where the steps round (scales of 125, 150, 175 and 200 %, every point of a grid over and
    /// around the client area), the patched form stays within 2 physical pixels of the pointer, at
    /// most one pixel of egui's at 150 %; the plain call is off by up to the scaled origin.
    #[test]
    fn rounding_keeps_the_patched_form_within_two_pixels() {
        for scale in [1.25, 1.5, 1.75, 2.0] {
            let model = ModelThread::new(scale, Point { x: 301, y: 157 });
            for x in (250..=700).step_by(7) {
                for y in (100..=520).step_by(11) {
                    let screen = at(x, y);
                    let Ok(patched) = drag_point_to_client(&model, screen, true) else {
                        panic!("the model does not fail unless told to");
                    };
                    let expected = truth(&model, screen);
                    let error_x = patched.x.saturating_sub(expected.x).unsigned_abs();
                    let error_y = patched.y.saturating_sub(expected.y).unsigned_abs();
                    assert!(error_x <= 2 && error_y <= 2, "{screen:?} at {scale}: {patched:?}");
                }
            }
        }
    }
}
