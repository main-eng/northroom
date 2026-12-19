//! The skin's picture behind the window (ADR-0027). When the skin in use names one
//! (`nr_skin_picture`), it is read off the UI thread with the system's decoders (ADR-0004),
//! handed to the core, which takes its colours and the spot text is worst over
//! (`nr_skin_picture_read`), and kept blurred for the window's ground to draw under its veil
//! (`hosted::ground`).
//!
//! The decoders give pixels in the window's colour space (Display P3 on a Mac), which the core
//! reads as sRGB: a picture's colours come out a touch less vivid there, which its palette, a
//! starting point, can bear.

use crate::core::{c, text};
use crate::nr::{nr_skin_picture, nr_skin_picture_read};
use gpui::{Bounds, RenderImage, Window};
use northroom_core::Relock;
use std::sync::{Arc, Mutex};

/// The picture is read at most this many pixels on its long side: the blur leaves nothing finer.
const READ_PIXELS: u32 = 640;
/// The blur, in pixels of the picture as read: stretched over a window about twice as wide, some
/// 20 points of the window.
const BLUR: f32 = 10.0;

/// A picture a reader finished.
struct Read {
    path: String,
    width: u32,
    height: u32,
    bgra: Vec<u8>,
    blurred: Option<Arc<RenderImage>>,
}

#[derive(Default)]
struct State {
    /// The picture asked for: read, being read, or failed.
    path: String,
    /// It, blurred, once read.
    image: Option<Arc<RenderImage>>,
    /// What a reader finished, for the UI thread to hand to the core.
    arrived: Option<Read>,
    /// Pictures no longer shown, whose atlas slots the next frame frees.
    retired: Vec<Arc<RenderImage>>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(action: impl FnOnce(&mut State) -> T) -> T {
    action(STATE.relock().get_or_insert_with(State::default))
}

/// The picture to draw behind the window, blurred, once it is read. Starts reading one the skin
/// newly names, and hands one read to the core. Call once a frame, on the UI thread.
pub fn picture(window: &mut Window) -> Option<Arc<RenderImage>> {
    let (arrived, retired) = follow(text(&nr_skin_picture()));
    for image in retired {
        let _ = window.drop_image(image);
    }
    if let Some(read) = arrived {
        hand_over(read);
    }
    state(|state| state.image.clone())
}

/// Starts reading `wanted` when it is not the picture asked for before. Returns a picture a
/// reader finished, and those no longer shown.
fn follow(wanted: String) -> (Option<Read>, Vec<Arc<RenderImage>>) {
    state(|state| {
        if state.path != wanted {
            state.retired.extend(state.image.take());
            state.arrived = None;
            if !wanted.is_empty() {
                start(wanted.clone());
            }
            state.path = wanted;
        }
        (state.arrived.take(), std::mem::take(&mut state.retired))
    })
}

/// Hands a picture read to the core, and keeps it blurred while it is still the one asked for.
fn hand_over(read: Read) {
    let named = c(&read.path);
    // SAFETY: a NUL-terminated path and `bgra.len()` readable bytes.
    let changed = unsafe {
        nr_skin_picture_read(
            named.as_ptr(),
            read.width,
            read.height,
            read.bgra.as_ptr(),
            read.bgra.len(),
        )
    };
    state(|state| {
        if state.path == read.path {
            state.image = read.blurred;
        }
    });
    if changed {
        // The colours this frame read are the old ones.
        crate::wake::wake();
    }
}

/// Reads the picture at `path` on a thread of its own, and wakes the window when it is ready.
fn start(path: String) {
    std::thread::spawn(move || {
        let Some(pixels) = crate::platform::image_thumbnail(&path, READ_PIXELS) else {
            return;
        };
        let blurred = blurred(&pixels);
        state(|state| {
            if state.path == path {
                state.arrived = Some(Read {
                    path,
                    width: pixels.width,
                    height: pixels.height,
                    bgra: pixels.bgra,
                    blurred,
                });
            }
        });
        crate::wake::wake();
    });
}

/// The picture blurred as a frosted pane blurs what is under it (`layer::Under::blurred`).
fn blurred(pixels: &crate::platform::Pixels) -> Option<Arc<RenderImage>> {
    let rgba = pixels
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], 255])
        .collect();
    crate::layer::Under {
        pixels: Bounds::default(),
        width: pixels.width,
        height: pixels.height,
        rgba,
        taken: 0,
    }
    .blurred(BLUR, 1.0)
}
