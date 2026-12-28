//! The parts of a window's frame the app has where the system draws none: its close, minimise and
//! zoom buttons, on Windows and on a Linux desktop that leaves the frame to the app, and there the
//! edges it is sized by. A Mac draws its buttons itself, in the same place and at the same size
//! (`screen_layout::window_button`), so the window looks the same on all three. Places are in the
//! app's points, from the window's top left.

use super::screen_layout::{window_button, WINDOW_BUTTON};
use super::text_size::ACTUAL;
use crate::board::Frame;

/// One of the window's buttons, in the order they stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Closes the window, which quits, asking first while a session is busy.
    Close,
    Minimise,
    /// Fills the screen with the window, or gives it back the size it had.
    Zoom,
}

impl Button {
    pub const ALL: [Self; 3] = [Self::Close, Self::Minimise, Self::Zoom];

    /// Its colour while the window is the one in use, as a Mac's.
    pub const fn colour(self) -> &'static str {
        match self {
            Self::Close => "#ff5f57",
            Self::Minimise => "#febc2e",
            Self::Zoom => "#28c840",
        }
    }

    /// The round button while the app is drawn at `size` per cent (`text_size`). It keeps its size
    /// on the screen, as a Mac's does.
    pub fn frame(self, size: u32) -> Frame {
        let points = f64::from(ACTUAL) / f64::from(size);
        let (x, y) = window_button(self as u32, size);
        Frame {
            x: x * points,
            y: y * points,
            width: WINDOW_BUTTON * points,
            height: WINDOW_BUTTON * points,
        }
    }
}

/// Where the three buttons are together, with what is between them.
pub fn buttons(size: u32) -> Frame {
    let (first, last) = (Button::Close.frame(size), Button::Zoom.frame(size));
    Frame {
        width: last.x + last.width - first.x,
        ..first
    }
}

/// The buttons as they are pressed. One acts as it is let go, so a press can be taken back by
/// moving off it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pressed(Option<Button>);

impl Pressed {
    /// The left button went down at `(x, y)`. Whether that is on one of them.
    pub fn press(&mut self, (x, y): (f64, f64), size: u32) -> bool {
        self.0 = at(x, y, size);
        self.0.is_some()
    }

    /// It was let go at `(x, y)`: the button that acts, the one that was pressed.
    pub fn let_go(&mut self, (x, y): (f64, f64), size: u32) -> Option<Button> {
        let pressed = self.0.take()?;
        (at(x, y, size) == Some(pressed)).then_some(pressed)
    }

    /// The button held down.
    pub fn held(self) -> Option<Button> {
        self.0
    }
}

fn at(x: f64, y: f64, size: u32) -> Option<Button> {
    let holds = |frame: Frame| {
        (frame.x..frame.x + frame.width).contains(&x)
            && (frame.y..frame.y + frame.height).contains(&y)
    };
    Button::ALL
        .into_iter()
        .find(|button| holds(button.frame(size)))
}

/// How far into the window an edge is taken hold of, and how far from a corner both its edges are.
const EDGE: f64 = 5.0;
const CORNER: f64 = 14.0;

/// The sides of the window something is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
    pub left: bool,
}

impl Sides {
    fn any(self) -> bool {
        self.top || self.right || self.bottom || self.left
    }

    /// Those of them that `(x, y)` is within `reach` of, in a window `width` by `height`.
    fn near(self, (x, y): (f64, f64), (width, height): (f64, f64), reach: f64) -> Self {
        Self {
            top: self.top && y < reach,
            right: self.right && x >= width - reach,
            bottom: self.bottom && y >= height - reach,
            left: self.left && x < reach,
        }
    }
}

/// The sides that a press at `at` in a window as large as `window` sizes it by: one, or the two
/// of a corner; none away from its edges. Only those that are `free` are: one against the edge of
/// the screen is not.
pub fn sized_by(at: (f64, f64), window: (f64, f64), free: Sides) -> Option<Sides> {
    let on_an_edge = free.near(at, window, EDGE).any();
    on_an_edge.then(|| free.near(at, window, CORNER))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn middle(button: Button, size: u32) -> (f64, f64) {
        let frame = button.frame(size);
        (frame.x + frame.width / 2.0, frame.y + frame.height / 2.0)
    }

    #[test]
    fn a_button_acts_where_it_was_pressed_and_not_once_the_pointer_left_it() {
        for size in super::super::text_size::SIZES {
            for button in Button::ALL {
                let mut pressed = Pressed::default();
                assert!(pressed.press(middle(button, size), size));
                assert_eq!(pressed.held(), Some(button));
                assert_eq!(pressed.let_go(middle(button, size), size), Some(button));
                assert_eq!(pressed, Pressed::default());
            }
            let mut pressed = Pressed::default();
            assert!(pressed.press(middle(Button::Close, size), size));
            assert_eq!(pressed.let_go(middle(Button::Zoom, size), size), None);
            // Between two of them is the title bar's.
            let all = buttons(size);
            let between = Button::Close.frame(size);
            let past = between.x + between.width + 1.0;
            assert!(past < all.x + all.width);
            assert!(!pressed.press((past, between.y + 1.0), size));
        }
    }

    #[test]
    fn a_window_is_sized_by_its_edges_and_by_two_of_them_at_a_corner() {
        let window = (1000.0, 800.0);
        let all = Sides {
            top: true,
            right: true,
            bottom: true,
            left: true,
        };
        let by = |at, free| sized_by(at, window, free);
        assert_eq!(by((500.0, 400.0), all), None);
        // Near a corner and on neither edge.
        assert_eq!(by((990.0, 790.0), all), None);
        let right = Sides {
            right: true,
            ..Sides::default()
        };
        assert_eq!(by((998.0, 400.0), all), Some(right));
        let corner = Sides {
            bottom: true,
            ..right
        };
        assert_eq!(by((998.0, 790.0), all), Some(corner));
        assert_eq!(by((990.0, 798.0), all), Some(corner));
        // Against the right edge of the screen only its foot moves.
        let free = Sides {
            right: false,
            ..all
        };
        let bottom = Sides {
            right: false,
            ..corner
        };
        assert_eq!(by((998.0, 400.0), free), None);
        assert_eq!(by((998.0, 798.0), free), Some(bottom));
        assert_eq!(by((998.0, 798.0), Sides::default()), None);
    }
}
