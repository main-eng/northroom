//! The skin's picture behind the window (ADR-0027). When the skin in use names one
//! (`nr_skin_picture`), it is read off the UI thread twice: small, for the core to take its
//! colours and the spot text is worst over (`nr_skin_picture_read`), and at the window's size, to
//! show sharp. The window's ground lays a veil over it thick enough for text anywhere
//! (`hosted::ground`); a view that knows where its text ends lets the picture show below it,
//! under the scene's own thin veil (`open`).
//!
//! A picture file is decoded with the system's decoders (ADR-0004), which give pixels in the
//! window's colour space (Display P3 on a Mac); the core reads them as sRGB, so a picture's colours
//! come out a touch less vivid there, which its palette, a starting point, can bear. A scene in
//! vectors (an SVG, `skin::art::scene_svg`) is drawn with resvg at the size it shows.

use crate::core::{c, text};
use crate::nr::{nr_skin_picture, nr_skin_picture_read};
use crate::platform::Pixels as Read;
use crate::svg_picture::Drawn as SvgDrawn;
use crate::theme::Token;
use gpui::{Bounds, Pixels, RenderImage, Window, px};
use northroom_core::Relock;
use std::sync::{Arc, Mutex};

/// The picture is read this many pixels on its long side for its colours: they need no more.
const COLOUR_PIXELS: u32 = 640;
/// It shows at least this many pixels on its long side, and at most this many.
const SHOWN_LEAST: u32 = 1024;
const SHOWN_MOST: u32 = 4096;
/// It is read again once the window has grown this much past the size it was read at.
const SHOWN_GROWTH: f32 = 1.25;
/// Where a view's text ends, the veil thins from the text's to the scene's over this many points.
pub const FADE: f32 = 56.0;

/// What a reader finished.
struct Arrived {
    path: String,
    /// The picture small, for its colours; `None` when it was read again only to show larger.
    colours: Option<Read>,
    shown: Option<Arc<RenderImage>>,
}

#[derive(Default)]
struct State {
    /// The picture asked for: read, being read, or failed.
    path: String,
    /// How many pixels on its long side it was last asked to show at.
    asked: u32,
    /// It, as it shows, once read.
    image: Option<Arc<RenderImage>>,
    /// Where the window's ground drew it this frame, for `open` to draw it in the same place.
    area: Option<Bounds<Pixels>>,
    /// What a reader finished, for the UI thread to hand to the core.
    arrived: Option<Arrived>,
    /// Pictures no longer shown, whose atlas slots the next frame frees.
    retired: Vec<Arc<RenderImage>>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(action: impl FnOnce(&mut State) -> T) -> T {
    action(STATE.relock().get_or_insert_with(State::default))
}

/// The picture to draw over `area`, the window's ground, once it is read. Starts reading one the
/// skin newly names, or reads it again larger when the window has grown past it, and hands what
/// was read to the core. Call once a frame, on the UI thread, before any view draws.
pub fn picture(window: &mut Window, area: Bounds<Pixels>) -> Option<Arc<RenderImage>> {
    let long = f32::from(area.size.width.max(area.size.height)) * window.scale_factor();
    let (arrived, retired) = follow(text(&nr_skin_picture()), shown_pixels(long));
    for image in retired {
        let _ = window.drop_image(image);
    }
    if let Some(arrived) = arrived {
        hand_over(arrived);
    }
    state(|state| {
        state.area = state.image.is_some().then_some(area);
        state.image.clone()
    })
}

/// How many pixels on its long side a picture is read at to fill a window `long` pixels on its
/// own, in steps of 512 so a window dragged wider does not read it at every size.
fn shown_pixels(long: f32) -> u32 {
    let wanted = (long.max(0.0) / 512.0).ceil() as u32 * 512;
    wanted.clamp(SHOWN_LEAST, SHOWN_MOST)
}

/// Starts reading `wanted` at `pixels` when it is not the picture asked for before, or was asked
/// for at a size the window has grown past. Returns what a reader finished, and the pictures no
/// longer shown.
fn follow(wanted: String, pixels: u32) -> (Option<Arrived>, Vec<Arc<RenderImage>>) {
    state(|state| {
        if state.path != wanted {
            state.retired.extend(state.image.take());
            state.arrived = None;
            if !wanted.is_empty() {
                start(wanted.clone(), pixels, true);
            }
            state.path = wanted;
            state.asked = pixels;
        } else if !wanted.is_empty() && pixels as f32 > state.asked as f32 * SHOWN_GROWTH {
            start(wanted, pixels, false);
            state.asked = pixels;
        }
        (state.arrived.take(), std::mem::take(&mut state.retired))
    })
}

/// Hands a picture's colours to the core, and keeps it to show while it is still the one asked
/// for.
fn hand_over(arrived: Arrived) {
    let mut changed = false;
    if let Some(colours) = &arrived.colours {
        let named = c(&arrived.path);
        // SAFETY: a NUL-terminated path and `bgra.len()` readable bytes.
        changed = unsafe {
            nr_skin_picture_read(
                named.as_ptr(),
                colours.width,
                colours.height,
                colours.bgra.as_ptr(),
                colours.bgra.len(),
            )
        };
    }
    state(|state| {
        if state.path == arrived.path && arrived.shown.is_some() {
            let was = std::mem::replace(&mut state.image, arrived.shown);
            state.retired.extend(was);
        }
    });
    if changed {
        // The colours this frame read are the old ones.
        crate::wake::wake();
    }
}

/// Reads the picture at `path` on a thread of its own, `pixels` on its long side to show and, when
/// `colours`, small for its colours, and wakes the window when it is ready.
fn start(path: String, pixels: u32, colours: bool) {
    std::thread::spawn(move || {
        let small = colours
            .then(|| read_picture(&path, SvgDrawn::Long(COLOUR_PIXELS)))
            .flatten();
        if colours && small.is_none() {
            return;
        }
        let shown = read_picture(&path, SvgDrawn::Long(pixels)).and_then(Picture::shown);
        state(|state| {
            if state.path == path {
                state.arrived = Some(Arrived {
                    path,
                    colours: small.map(|small| small.read),
                    shown,
                });
            }
        });
        crate::wake::wake();
    });
}

/// A picture of the skin's as read: its pixels, and whether they are already in the window's
/// colours (a picture file, through the system's decoders) or in sRGB (a scene drawn with resvg).
pub(crate) struct Picture {
    pub read: Read,
    in_window_colours: bool,
}

impl Picture {
    /// A copy, so one can be drawn and the other handed to the core.
    pub(crate) fn copied(&self) -> Picture {
        Picture {
            read: Read {
                width: self.read.width,
                height: self.read.height,
                bgra: self.read.bgra.clone(),
            },
            in_window_colours: self.in_window_colours,
        }
    }

    /// The picture as GPUI draws it.
    pub(crate) fn shown(self) -> Option<Arc<RenderImage>> {
        let Read {
            width,
            height,
            bgra,
        } = self.read;
        if self.in_window_colours {
            image::ImageBuffer::from_raw(width, height, bgra)
                .map(|buffer| Arc::new(RenderImage::new([image::Frame::new(buffer)])))
        } else {
            crate::display::image(width, height, bgra)
        }
    }
}

/// Reads the skin's picture file or scene in vectors at `path`: a scene drawn as `drawn` says, a
/// picture file at most as many pixels on its long side as `drawn` names (its own, at a scale).
pub(crate) fn read_picture(path: &str, drawn: SvgDrawn) -> Option<Picture> {
    if crate::svg_picture::is_svg(path) {
        let scene = northroom_core::skin::art::scene_svg(std::path::Path::new(path))?;
        return Some(Picture {
            read: crate::svg_picture::drawn(&scene, drawn)?,
            in_window_colours: false,
        });
    }
    let long = match drawn {
        SvgDrawn::Long(pixels) => pixels,
        SvgDrawn::Scale(_) => SHOWN_MOST,
    };
    Some(Picture {
        read: crate::platform::image_thumbnail(path, long)?,
        in_window_colours: true,
    })
}

/// Lets the skin's picture show in `region` of the window, where a view has drawn no text and
/// will draw none: the picture as the ground drew it, under the scene's veil (`Token::Scene`),
/// which thickens to the text's over the region's first `FADE` points so the text's ground does
/// not end at a line. Nothing without a picture. Call while painting, after the window's ground
/// and before what the view draws over the region.
pub fn open(window: &mut Window, region: Bounds<Pixels>) {
    let Some((picture, area)) = state(|state| Some((state.image.clone()?, state.area?))) else {
        return;
    };
    let region = region.intersect(&area);
    if crate::core::is_empty(&region) {
        return;
    }
    let Some(covered) = crate::draw::covering(&picture, area) else {
        return;
    };
    let ground = crate::theme::color(Token::Ground);
    let scene = crate::theme::color(Token::Scene);
    let (fading, clear) = fade_and_rest(region, FADE);
    for part in crate::hosted::around(region) {
        let _ = window.paint_image(part, covered, Default::default(), picture.clone(), 0, false);
    }
    let gradient = gpui::linear_gradient(
        180.0,
        gpui::linear_color_stop(ground, 0.0),
        gpui::linear_color_stop(scene, 1.0),
    );
    for part in crate::hosted::around(fading) {
        // The gradient runs over the whole fade, whatever part of it shows.
        window.with_content_mask(Some(gpui::ContentMask { bounds: part }), |window| {
            window.paint_quad(gpui::fill(fading, gradient));
        });
    }
    crate::hosted::paint_around(window, clear, scene);
}

/// `region` split into its first `fade` points and the rest; a region shorter than the fade is all
/// fade.
fn fade_and_rest(region: Bounds<Pixels>, fade: f32) -> (Bounds<Pixels>, Bounds<Pixels>) {
    let fade = px(fade).min(region.size.height);
    let fading = Bounds {
        origin: region.origin,
        size: gpui::size(region.size.width, fade),
    };
    let clear = Bounds {
        origin: gpui::point(region.origin.x, region.origin.y + fade),
        size: gpui::size(region.size.width, region.size.height - fade),
    };
    (fading, clear)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn a_picture_is_read_at_the_window_s_size_in_steps() {
        assert_eq!(shown_pixels(0.0), SHOWN_LEAST);
        assert_eq!(shown_pixels(2560.0), 2560);
        assert_eq!(shown_pixels(2561.0), 3072);
        assert_eq!(shown_pixels(9000.0), SHOWN_MOST);
    }

    #[test]
    fn the_veil_thins_over_the_region_s_first_points_and_is_the_scene_s_below() {
        let region = Bounds {
            origin: point(px(10.0), px(100.0)),
            size: size(px(300.0), px(200.0)),
        };
        let (fading, clear) = fade_and_rest(region, 56.0);
        assert_eq!(fading.origin, region.origin);
        assert_eq!(fading.size, size(px(300.0), px(56.0)));
        assert_eq!(clear.origin, point(px(10.0), px(156.0)));
        assert_eq!(clear.size, size(px(300.0), px(144.0)));
        // A region shorter than the fade is all fade.
        let short = Bounds {
            size: size(px(300.0), px(20.0)),
            ..region
        };
        let (fading, clear) = fade_and_rest(short, 56.0);
        assert_eq!(fading, short);
        assert!(crate::core::is_empty(&clear));
    }
}
