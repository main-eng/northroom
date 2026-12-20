//! The shell's calls for an opened model (`view`). The shell opens a view for the model it
//! shows, places it each frame, hands it the person's drags, scrolls and pinches, and closes it
//! when the model leaves the screen. Each view has a number; a call for a number that is closed
//! does nothing.

use super::view::View;
use crate::Relock;
use std::collections::HashMap;
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The open views by number.
static VIEWS: Mutex<Option<HashMap<u64, View>>> = Mutex::new(None);
/// The last number a view took.
static OPENED: AtomicU64 = AtomicU64::new(0);

fn with_view<T>(number: u64, act: impl FnOnce(&View) -> T) -> Option<T> {
    VIEWS.relock().as_ref()?.get(&number).map(act)
}

/// Opens a view of the 3D model at `path` and returns its number.
///
/// # Safety
/// `path` must point to a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn nr_model_view_open(path: *const c_char) -> u64 {
    // SAFETY: the caller passes a NUL-terminated string.
    let path = unsafe { crate::ffi::text_of(path) };
    let number = OPENED.fetch_add(1, Ordering::Relaxed) + 1;
    let view = View::open(std::path::Path::new(&path));
    VIEWS
        .relock()
        .get_or_insert_with(HashMap::new)
        .insert(number, view);
    number
}

/// Closes view `number`, waiting for its thread, so its layer can go.
#[no_mangle]
pub extern "C" fn nr_model_view_close(number: u64) {
    let view = VIEWS
        .relock()
        .as_mut()
        .and_then(|views| views.remove(&number));
    if let Some(view) = view {
        view.stop();
    }
}

/// Places view `number`: it draws into `layer` (a `CAMetalLayer` kept alive until the view is
/// closed) on a Mac, or a picture elsewhere (`layer` null), `width` × `height` pixels for a
/// stage `side` points across.
#[no_mangle]
pub extern "C" fn nr_model_view_place(
    number: u64,
    layer: *mut c_void,
    width: u32,
    height: u32,
    side: f64,
) {
    with_view(number, |view| view.place(layer, width, height, side as f32));
}

/// A drag of `across` and `down` points turns view `number`'s model.
#[no_mangle]
pub extern "C" fn nr_model_view_turn(number: u64, across: f64, down: f64) {
    with_view(number, |view| view.turn(across as f32, down as f32));
}

/// A drag with a modifier moves view `number`'s picture.
#[no_mangle]
pub extern "C" fn nr_model_view_move(number: u64, across: f64, down: f64) {
    with_view(number, |view| view.move_by(across as f32, down as f32));
}

/// The drag on view `number` ends.
#[no_mangle]
pub extern "C" fn nr_model_view_let_go(number: u64) {
    with_view(number, View::let_go);
}

/// Zooms view `number` by `factor` about `x`, `y` points from its stage's top left.
#[no_mangle]
pub extern "C" fn nr_model_view_zoom(number: u64, factor: f64, x: f64, y: f64) {
    with_view(number, |view| view.zoom(factor as f32, x as f32, y as f32));
}

/// Brings view `number` back to the still's view.
#[no_mangle]
pub extern "C" fn nr_model_view_back(number: u64) {
    with_view(number, View::go_back);
}

/// What the shell reads of a view.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NrModelShown {
    /// Its first frame is up: the still gives way to it.
    pub ready: bool,
    /// It could not be drawn: the still, or the model's glyph, stays.
    pub failed: bool,
    /// It moves on its own and wants frames.
    pub moving: bool,
}

#[no_mangle]
pub extern "C" fn nr_model_view_shown(number: u64) -> NrModelShown {
    with_view(number, View::shown)
        .map(|shown| NrModelShown {
            ready: shown.ready,
            failed: shown.failed,
            moving: shown.moving,
        })
        .unwrap_or_default()
}

/// A frame of a view, lent to the shell.
#[repr(C)]
pub struct NrModelFrame {
    pub width: u32,
    pub height: u32,
    /// Counts the view's frames, so the shell makes an image only of a new one.
    pub number: u64,
    /// `width` × `height` BGRA pixels with the studio's grey behind.
    pub bgra: *const u8,
}

/// Fills `out` with view `number`'s last frame: the one the shell draws off a Mac, and on a
/// Mac the one a check's window capture shows. False before there is one. The pixels are lent
/// until the next call.
///
/// # Safety
/// `out` must point to writable storage for one `NrModelFrame`.
#[no_mangle]
pub unsafe extern "C" fn nr_model_view_frame(number: u64, out: *mut NrModelFrame) -> bool {
    static LENT: Mutex<Option<Arc<super::view::Frame>>> = Mutex::new(None);
    let Some(frame) = with_view(number, View::frame).flatten() else {
        return false;
    };
    // SAFETY: the caller passes storage for one frame.
    unsafe {
        out.write(NrModelFrame {
            width: frame.width,
            height: frame.height,
            number: frame.number,
            bgra: frame.bgra.as_ptr(),
        });
    }
    *LENT.relock() = Some(frame);
    true
}
