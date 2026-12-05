//! What an opened file's drawing shares: a rectangle (`Frame`), the marks and fonts a shell
//! draws text with (`card`), and their boundary (`ffi`).

pub mod card;
pub mod face;
pub mod ffi;

/// A rectangle in points, y downwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
