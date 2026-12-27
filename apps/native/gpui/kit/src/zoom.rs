//! How large the whole window is drawn: the person's text size (`northroom_core::window::text_size`).
//! Views, the core's layouts and GPUI keep to their own points. The window GPUI is given
//! (`window::Zoomed`) says it is that much smaller or larger than it is, with that many more or
//! fewer pixels to a point, so every view is laid out again and drawn sharp with no part in it.
//!
//! Only what hands points to the system beside GPUI turns them into the system's own: native views
//! (`hosted`, `system`), the box a word being composed is in (`outside`) and a check's presses.

mod platform;
mod window;

pub use window::moved_in;

use gpui::{App, Application, Bounds, Pixels, Point, Size, Window};
use northroom_core::window::ffi::nr_text_size_fit;
use std::cell::Cell;
use std::rc::Rc;

thread_local! {
    /// How many of the system's points one of the app's is drawn as.
    static SHOWN: Cell<f32> = const { Cell::new(1.0) };
    /// The window's size in the system's points, as it last said.
    static ROOM: Cell<Size<Pixels>> = const {
        Cell::new(Size { width: Pixels::ZERO, height: Pixels::ZERO })
    };
}

/// The app, whose window is drawn at the person's text size.
pub fn application() -> Application {
    Application::with_platform(Rc::new(platform::Zoomed(gpui_platform::current_platform(
        false,
    ))))
}

/// How many of the system's points one of the app's is drawn as: 1 at the size everything is
/// designed at.
pub fn now() -> f32 {
    SHOWN.get()
}

/// How many pixels the display gives one of the system's points, which `Window::scale_factor`
/// says of the app's.
pub fn backing_scale(window: &Window) -> f64 {
    f64::from(window.scale_factor()) / f64::from(now())
}

/// Fits the person's text size to a window `room` large, in the system's points.
fn fit(room: Size<Pixels>) {
    ROOM.set(room);
    let shown = nr_text_size_fit(f64::from(room.width), f64::from(room.height));
    SHOWN.set(shown as f32);
}

/// Has the window drawn at the text size the person has chosen since, once what is being updated
/// is done: every view is laid out again, and told that the window's size is another.
pub fn settle(window: &mut Window, cx: &mut App) {
    let before = now();
    fit(ROOM.get());
    if now() != before {
        window.defer(cx, |window, cx| window.bounds_changed(cx));
    }
}

/// Puts the window's own buttons in the middle of the title bar. A Mac draws them at one size,
/// whatever size the bar is drawn at.
pub fn place_buttons(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        let at = crate::nr::nr_window_button_place(0);
        let at = gpui::point(gpui::px(at.x as f32), gpui::px(at.y as f32));
        window.set_traffic_light_position(at);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// `point`, in the system's points, in the app's.
fn inside(point: Point<Pixels>) -> Point<Pixels> {
    point.map(|at| at / now())
}

/// A size in the system's points, in the app's.
fn inside_size(size: Size<Pixels>) -> Size<Pixels> {
    size.map(|side| side / now())
}

/// The window's point `at`, in the system's points.
pub fn outside_point(at: Point<Pixels>) -> Point<Pixels> {
    at.map(|at| at * now())
}

/// The window's `bounds`, in the system's points: what a text field tells the system of where
/// its words are, for the input method's window.
pub fn outside(bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    bounds.map(|side| side * now())
}

/// The other way round (`outside_point`): a point the system asks a text field about.
pub fn from_outside(at: Point<Pixels>) -> Point<Pixels> {
    inside(at)
}

/// A frame in the system's points, from the window's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Where a native view stands to fill `bounds` of the window. While the app is drawn at another
/// size than its own, its edges are put on whole pixels of the display, `backing_scale` to a
/// point, as GPUI puts those of what it draws round it.
pub fn system(bounds: Bounds<Pixels>, backing_scale: f64) -> Frame {
    let zoom = f64::from(now());
    if zoom == 1.0 {
        return Frame {
            x: f64::from(bounds.origin.x),
            y: f64::from(bounds.origin.y),
            width: f64::from(bounds.size.width),
            height: f64::from(bounds.size.height),
        };
    }
    let edge = |at: Pixels| (f64::from(at) * zoom * backing_scale).round() / backing_scale;
    let (x, y) = (edge(bounds.left()), edge(bounds.top()));
    Frame {
        x,
        y,
        width: edge(bounds.right()) - x,
        height: edge(bounds.bottom()) - y,
    }
}

/// How tall the window is in the system's points, whose views count up from its foot.
pub fn system_height(window: &Window) -> f64 {
    let whole = Bounds {
        origin: Point::default(),
        size: window.viewport_size(),
    };
    system(whole, backing_scale(window)).height
}

#[cfg(test)]
pub(crate) fn drawn_at(zoom: f32, check: impl FnOnce()) {
    let before = SHOWN.replace(zoom);
    check();
    SHOWN.set(before);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    #[test]
    fn points_go_out_and_come_back() {
        drawn_at(1.25, || {
            let at = point(px(100.0), px(40.0));
            assert_eq!(outside_point(at), point(px(125.0), px(50.0)));
            assert_eq!(from_outside(outside_point(at)), at);
            assert_eq!(
                inside_size(size(px(1280.0), px(800.0))),
                size(px(1024.0), px(640.0))
            );
            let bounds = Bounds::new(at, size(px(8.0), px(20.0)));
            assert_eq!(outside(bounds).size, size(px(10.0), px(25.0)));
        });
    }

    /// At its own size nothing is moved by a rounding: a view that slides keeps its half pixels.
    #[test]
    fn a_native_view_stands_on_whole_pixels_only_while_the_size_is_another() {
        let bounds = Bounds::new(point(px(10.25), px(20.0)), size(px(30.5), px(40.0)));
        let frame = |x, y, width, height| Frame {
            x,
            y,
            width,
            height,
        };
        assert_eq!(system(bounds, 2.0), frame(10.25, 20.0, 30.5, 40.0));
        drawn_at(1.25, || {
            assert_eq!(system(bounds, 2.0), frame(13.0, 25.0, 38.0, 50.0));
            assert_eq!(system(bounds, 1.0), frame(13.0, 25.0, 38.0, 50.0));
        });
    }
}
