//! Overlay motion. Menus, tooltips and dialogs fade in, grow from 95% about the point they open
//! from and slide the last 8 pt; they leave by fading and shrinking. Durations, curves and poses
//! come from the core (`motion.rs`, `nr_motion_frame`). When a test holds time
//! (`NR_MOTION_AT`, `NR_MOTION_EXIT_AT`), each move is drawn frozen at that moment.
//!
//! GPUI has no transform for quads or text, so `Pose` places every part where the scaled panel
//! would put it and applies the panel's opacity to each colour.

use crate::text::draw_line;
use crate::theme::Face;
use gpui::{App, Bounds, Hsla, Pixels, Point, Window, WindowId, point, px, size};
use northroom_core::app_ffi::{NrMotionFrame, nr_motion_frame, nr_motion_held};
use northroom_core::ffi::{NrMotion, nr_motion_number};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static STARTED: OnceLock<Instant> = OnceLock::new();

/// The monotonic clock, in seconds, shared by the kit's motion and the core's tooltip timing.
pub fn now() -> f64 {
    STARTED.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// How long what moves for as long as something lasts waits between its steps: a mark that turns
/// while an agent works, a border that flows. Each step draws the whole window again, so at the
/// display's own rate a small mark would take a good part of a processor for hours, and of every
/// frame the person scrolls or types in. Thirty steps a second, as the scene under the window has.
/// A little short of that, since a frame goes out with the display's next refresh after it.
pub const STEADY: Duration = Duration::from_millis(29);
/// The same for the light round a message box, which goes far in a second: sixty steps.
pub const SWIFT: Duration = Duration::from_micros(12_500);

thread_local! {
    /// When each window is to be drawn again by `again_in`, while it is.
    static AGAIN: RefCell<HashMap<WindowId, Instant>> = RefCell::default();
}

/// Draws `window` again once `wait` has passed, for what changes in it by itself. Asked for by
/// several things in it, it is drawn again as the first of them is due, and they ask again then.
/// For a motion that ends (a fade, a menu that opens) ask for the next frame instead.
pub fn again_in(window: &Window, cx: &App, wait: Duration) {
    let handle = window.window_handle();
    let id = handle.window_id();
    let due = cx.background_executor().now() + wait;
    let sooner = AGAIN.with_borrow_mut(|again| {
        let sooner = again.get(&id).is_none_or(|&set| due < set);
        if sooner {
            again.insert(id, due);
        }
        sooner
    });
    if !sooner {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        let still = AGAIN.with_borrow_mut(|again| {
            let still = again.get(&id) == Some(&due);
            if still {
                again.remove(&id);
            }
            still
        });
        if still {
            let _ = handle.update(cx, |_, window, _| window.refresh());
        }
    })
    .detach();
}

/// A scripted window acts as key without taking focus from the person using the computer.
/// Both scripted and foreground windows respect Reduce Motion and a held animation clock.
pub(crate) fn theme_moves(window: &Window) -> bool {
    (window.is_window_active() || crate::nr::nr_script_run().scripted)
        && crate::nr::nr_motion_spins(crate::platform::reduce_motion())
}

/// A core motion value: a duration or delay in ms, or the slide in pt.
pub fn number(which: NrMotion) -> f64 {
    nr_motion_number(which)
}

/// An entrance, or an exit when `leaving`, that began at a `now()` time.
#[derive(Clone, Copy, Debug)]
pub struct Move {
    began: f64,
    duration_ms: f64,
    leaving: bool,
}

impl Move {
    pub fn entering(duration: NrMotion) -> Self {
        Self {
            began: now(),
            duration_ms: number(duration),
            leaving: false,
        }
    }

    pub fn leaving(duration: NrMotion) -> Self {
        Self {
            began: now(),
            duration_ms: number(duration),
            leaving: true,
        }
    }

    pub fn frame(&self) -> NrMotionFrame {
        nr_motion_frame(self.began, now(), self.duration_ms, self.leaving)
    }

    /// Whether it needs more frames. A held move is drawn once.
    pub fn runs(&self) -> bool {
        !nr_motion_held(!self.leaving) && !self.frame().done
    }

    /// Whether this is a finished exit. A held exit never finishes.
    pub fn gone(&self) -> bool {
        self.leaving && !nr_motion_held(false) && self.frame().done
    }
}

/// Where a panel is drawn: its resting top-left plus its slide, scaled by `scale` about `origin`
/// (panel-local, from its top-left), at `opacity`.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub at: Point<Pixels>,
    pub origin: Point<Pixels>,
    pub scale: f32,
    pub opacity: f32,
}

impl Pose {
    /// A panel at rest with its top-left at `at`.
    pub fn rest(at: Point<Pixels>) -> Self {
        Self {
            at,
            origin: Point::default(),
            scale: 1.0,
            opacity: 1.0,
        }
    }

    /// The pose `frame` gives a panel resting at `at`, sliding in from `slide` (the full slide,
    /// in window points) and growing about `origin`.
    pub fn of(
        frame: &NrMotionFrame,
        at: Point<Pixels>,
        slide: Point<Pixels>,
        origin: Point<Pixels>,
    ) -> Self {
        let travelled = frame.slide as f32;
        Self {
            at: point(at.x + slide.x * travelled, at.y + slide.y * travelled),
            origin,
            scale: frame.scale as f32,
            opacity: frame.opacity as f32,
        }
    }

    /// A panel-local point in window coordinates.
    pub fn place(&self, x: f32, y: f32) -> Point<Pixels> {
        let (ox, oy) = (f32::from(self.origin.x), f32::from(self.origin.y));
        point(
            self.at.x + px(ox + (x - ox) * self.scale),
            self.at.y + px(oy + (y - oy) * self.scale),
        )
    }

    /// A panel-local rect in window coordinates.
    pub fn rect(&self, local: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds {
            origin: self.place(f32::from(local.origin.x), f32::from(local.origin.y)),
            size: size(
                local.size.width * self.scale,
                local.size.height * self.scale,
            ),
        }
    }

    /// A panel-local length, scaled.
    pub fn length(&self, length: f32) -> f32 {
        length * self.scale
    }

    pub fn color(&self, color: Hsla) -> Hsla {
        color.alpha(color.a * self.opacity)
    }

    /// Draws a line of text in the panel-local line box `frame` (`text::draw_line`).
    #[allow(clippy::too_many_arguments)]
    pub fn line(
        &self,
        window: &mut Window,
        cx: &mut App,
        text: &str,
        face: Face,
        color: Hsla,
        frame: Bounds<Pixels>,
        max_width: f32,
    ) {
        let shown = self.rect(frame);
        draw_line(
            window,
            cx,
            text,
            Face {
                size: self.length(face.size),
                ..face
            },
            self.color(color),
            f32::from(shown.origin.x),
            f32::from(shown.origin.y),
            f32::from(shown.size.height),
            self.length(max_width),
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Context, IntoElement, Render, TestAppContext};
    use std::cell::Cell;
    use std::rc::Rc;

    /// However many marks move in a window, it is drawn again once for each step of theirs.
    #[gpui::test]
    fn what_moves_in_a_window_draws_it_again_as_the_first_of_it_is_due(cx: &mut TestAppContext) {
        struct Marks(Rc<Cell<usize>>);
        impl Render for Marks {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                self.0.set(self.0.get() + 1);
                for _ in 0..5 {
                    again_in(window, cx, Duration::from_millis(40));
                }
                again_in(window, cx, Duration::from_millis(20));
                gpui::div()
            }
        }
        let drawn = Rc::new(Cell::new(0));
        let counted = Rc::clone(&drawn);
        let (_, cx) = cx.add_window_view(|_, _| Marks(counted));
        cx.run_until_parked();
        drawn.set(0);
        for _ in 0..10 {
            cx.executor().advance_clock(Duration::from_millis(20));
            cx.run_until_parked();
        }
        assert_eq!(drawn.get(), 10);
    }

    #[test]
    fn a_pose_grows_about_its_origin_and_slides_by_what_is_left_of_the_slide() {
        let frame = NrMotionFrame {
            opacity: 0.5,
            scale: 0.5,
            slide: 0.25,
            done: false,
        };
        let pose = Pose::of(
            &frame,
            point(px(100.0), px(50.0)),
            point(px(0.0), px(-8.0)),
            point(px(20.0), px(0.0)),
        );
        // A quarter of the slide remains: 2 of the 8 pt.
        assert_eq!(pose.at, point(px(100.0), px(48.0)));
        // The origin stays put; other points move halfway towards it.
        assert_eq!(pose.place(20.0, 0.0), point(px(120.0), px(48.0)));
        assert_eq!(pose.place(40.0, 10.0), point(px(130.0), px(53.0)));
        assert_eq!(pose.length(12.0), 6.0);
        assert_eq!(pose.color(gpui::black()).a, 0.5);
    }
}
