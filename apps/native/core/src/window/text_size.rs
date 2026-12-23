//! How large the window's words and everything with them are drawn: one size for the whole app,
//! in per cent, as a browser zooms a page. Every layout keeps its own points. The shell draws a
//! point larger or smaller and hands the layouts a window that is that much smaller or larger
//! (`kit::zoom`), so nothing here or in a view knows of it but the title bar, whose left end the
//! system's own buttons take (`past_window_buttons`).
//!
//! The person's choice is kept with the appearance (`Settings::text_size`). What is drawn is the
//! largest of it that leaves the layouts room (`fitted`), so a large size in a small window
//! never hides part of the app, and comes back when the window grows.

use std::sync::atomic::{AtomicU32, Ordering};

/// The size everything is designed at.
pub const ACTUAL: u32 = 100;
/// The sizes Zoom In and Zoom Out step through, as browsers do.
pub const SIZES: [u32; 8] = [80, 90, 100, 110, 125, 150, 175, 200];
/// The least room, in the layouts' own points, a size above `ACTUAL` may leave them.
pub const ROOM_FEWEST: (f64, f64) = (720.0, 450.0);

/// What the menu bar asks of the size: of the web page in front, or else of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Closer,
    Farther,
    /// Back to `ACTUAL`.
    Actual,
}

/// `size` within the sizes on offer: a settings file written by hand may name any.
pub fn held(size: f64) -> u32 {
    let (fewest, most) = (SIZES[0], SIZES[SIZES.len() - 1]);
    if size.is_finite() {
        size.round().clamp(f64::from(fewest), f64::from(most)) as u32
    } else {
        ACTUAL
    }
}

/// The size drawn in a window `width` by `height` of the system's points for a person who wants
/// `wanted`: that, or the largest step under it that leaves `ROOM_FEWEST`. `ACTUAL` and under
/// always fit, since the window is never smaller than `WINDOW_MIN_SIZE`.
pub fn fitted(wanted: u32, width: f64, height: f64) -> u32 {
    let fits = |size: u32| {
        let scale = f64::from(size) / f64::from(ACTUAL);
        size <= ACTUAL || (width / scale >= ROOM_FEWEST.0 && height / scale >= ROOM_FEWEST.1)
    };
    let under = SIZES.into_iter().rev().filter(|size| *size < wanted);
    std::iter::once(wanted)
        .chain(under)
        .find(|size| fits(*size))
        .unwrap_or(ACTUAL)
}

/// The size `step` leads to from `shown`, the size drawn now.
pub fn stepped(shown: u32, step: Step) -> u32 {
    let next = match step {
        Step::Actual => Some(ACTUAL),
        Step::Closer => SIZES.into_iter().find(|size| *size > shown),
        Step::Farther => SIZES.into_iter().rev().find(|size| *size < shown),
    };
    next.unwrap_or(shown)
}

/// The size drawn now, and the window it was fitted to, in the system's points.
static SHOWN: AtomicU32 = AtomicU32::new(ACTUAL);
static ROOM: std::sync::Mutex<(f64, f64)> = std::sync::Mutex::new(super::WINDOW_SIZE);

/// The size drawn now, in per cent.
pub fn shown() -> u32 {
    SHOWN.load(Ordering::Acquire)
}

/// Fits the person's choice `wanted` to a window `width` by `height` of the system's points, and
/// gives how much larger than designed to draw: 1 for `ACTUAL`.
pub fn fit(wanted: u32, width: f64, height: f64) -> f64 {
    use crate::Relock;
    *ROOM.relock() = (width, height);
    let size = fitted(wanted, width, height);
    SHOWN.store(size, Ordering::Release);
    f64::from(size) / f64::from(ACTUAL)
}

/// The size a person comes to by `step` from the one drawn, or `None` when it is past the last
/// one the window has room for.
pub fn reached(step: Step) -> Option<u32> {
    use crate::Relock;
    let (width, height) = *ROOM.relock();
    let size = stepped(shown(), step);
    let fits = fitted(size, width, height) == size;
    (fits && (size != shown() || step == Step::Actual)).then_some(size)
}

/// Where the title bar's first control starts, in the bar's own points, while the system draws
/// the window's buttons at its left end: 18 of the system's points past the last of them.
/// `size` is the one drawn.
pub fn past_window_buttons(size: u32) -> f64 {
    const LAST_BUTTON: f64 = 14.0;
    const CLEAR: f64 = 18.0;
    let (last, _) = super::screen_layout::window_button(2, size);
    (last + LAST_BUTTON + CLEAR) * f64::from(ACTUAL) / f64::from(size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{TITLE_BAR_HEIGHT, WINDOW_MIN_SIZE, WINDOW_SIZE};

    #[test]
    fn a_size_is_drawn_when_the_window_has_room_for_it_and_else_the_largest_that_fits() {
        let (width, height) = WINDOW_SIZE;
        assert_eq!(fitted(150, width, height), 150);
        assert_eq!(fitted(175, width, height), 175);
        assert_eq!(fitted(200, width, height), 175);
        // One written by hand is drawn as it is while it fits, and else steps down.
        assert_eq!(fitted(133, width, height), 133);
        assert_eq!(fitted(199, width, height), 175);
        let (width, height) = WINDOW_MIN_SIZE;
        assert_eq!(fitted(200, width, height), 125);
        // A laptop's whole screen takes the largest.
        assert_eq!(fitted(200, 1512.0, 982.0), 200);
        // Nothing smaller than designed is ever refused, whatever the window says of itself.
        for size in [80, 90, 100] {
            assert_eq!(fitted(size, 0.0, 0.0), size);
        }
        assert_eq!(fitted(200, 0.0, 0.0), ACTUAL);
    }

    #[test]
    fn steps_go_through_the_sizes_and_stop_at_the_ends() {
        let walk = |from: u32, step: Step| {
            std::iter::successors(Some(from), |size| {
                Some(stepped(*size, step)).filter(|next| next != size)
            })
            .collect::<Vec<u32>>()
        };
        assert_eq!(walk(80, Step::Closer), SIZES);
        assert_eq!(
            walk(200, Step::Farther),
            [200, 175, 150, 125, 110, 100, 90, 80]
        );
        // From a size between two, to the next one either way.
        assert_eq!(stepped(133, Step::Closer), 150);
        assert_eq!(stepped(133, Step::Farther), 125);
        assert_eq!(stepped(175, Step::Actual), ACTUAL);
    }

    #[test]
    fn a_size_written_by_hand_is_held_to_the_ends() {
        for (written, size) in [(125.0, 125), (133.4, 133), (5.0, 80), (9000.0, 200)] {
            assert_eq!(held(written), size);
        }
        assert_eq!(held(f64::NAN), ACTUAL);
    }

    /// The system draws its buttons at its own size whatever ours is.
    #[test]
    fn the_windows_buttons_stay_in_the_bars_middle_and_clear_of_its_controls() {
        assert_eq!(past_window_buttons(ACTUAL), 86.0);
        for size in SIZES {
            let scale = f64::from(size) / 100.0;
            let (x, y) = crate::window::screen_layout::window_button(0, size);
            assert_eq!(x, y, "as far in as down");
            let middle = y + 7.0;
            assert!(
                (middle - TITLE_BAR_HEIGHT * scale / 2.0).abs() < 1e-9,
                "{size}"
            );
            let (last, _) = crate::window::screen_layout::window_button(2, size);
            let first_control = past_window_buttons(size) * scale;
            assert!(
                (first_control - (last + 14.0 + 18.0)).abs() < 1e-9,
                "{size}"
            );
        }
    }
}
