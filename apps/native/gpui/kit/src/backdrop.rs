//! The skin's picture behind the window (ADR-0027). When the skin in use names one
//! (`nr_skin_picture`), it is read off the UI thread twice: small, for the core to take its
//! colours and the spot text is worst over (`nr_skin_picture_read`), and at the window's size, to
//! show sharp. The window's ground lays a veil over it thick enough for text anywhere
//! (`hosted::ground`); a view that knows where its text ends lets the picture show below it,
//! and beside it under the scene's own thin veil (`open`).
//!
//! A picture file is decoded with the system's decoders (ADR-0004), which give pixels in the
//! window's colour space (Display P3 on a Mac); the core reads them as sRGB, so a picture's colours
//! come out a touch less vivid there, which its palette, a starting point, can bear. A scene in
//! vectors (an SVG, `skin::art::scene_svg`) is drawn with resvg at the size it shows.

mod gif;

use crate::core::{c, text};
use crate::nr::{nr_skin_picture, nr_skin_picture_read};
use crate::platform::Pixels as Read;
use crate::svg_picture::Drawn as SvgDrawn;
use crate::theme::Token;
use gpui::{Bounds, BoxShadow, ContentMask, Pixels, RenderImage, Size, Window, point, px};
use northroom_core::Relock;
use std::sync::{Arc, Mutex};

/// The picture is read this many pixels on its long side for its colours: they need no more.
const COLOUR_PIXELS: u32 = 640;
/// It shows at least this many pixels on its long side, and at most this many.
const SHOWN_LEAST: u32 = 1024;
const SHOWN_MOST: u32 = 4096;
/// It is read again once the window has grown this much past the size it was read at.
const SHOWN_GROWTH: f32 = 1.25;
/// The veil fades like a soft shadow. Begin the falloff beyond the text, so even the last
/// character rests on the full ground.
const BLUR: f32 = 58.0;
const SPREAD: f32 = BLUR * 2.35;
/// The distance over which a conversation clears above and below the picture.
const FADE: f32 = 148.0;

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
    /// Only open areas animate. The first frame remains the ground measured under text.
    player: Option<gif::Player>,
    opened: bool,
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
    // The core draws a scene itself (`crate::scene`); only the picture's colours are read here.
    let pixels = (!crate::scene::wanted()).then(|| shown_pixels(long));
    let (arrived, retired) = follow(text(&nr_skin_picture()), pixels);
    for image in retired {
        let _ = window.drop_image(image);
    }
    if let Some(arrived) = arrived {
        hand_over(arrived);
    }
    state(|state| {
        if state.player.is_some() {
            state.advance(window);
        } else {
            state.opened = false;
        }
        state.area = state.image.is_some().then_some(area);
        state.image.clone()
    })
}

impl State {
    fn stop(&mut self) {
        if let Some(player) = self.player.take() {
            self.retired.extend(player.image());
        }
    }

    fn advance(&mut self, window: &Window) {
        let visible = std::mem::take(&mut self.opened);
        if !visible || !self.motion_allowed(window) {
            self.stop();
        } else if let Some(player) = &mut self.player {
            self.retired.extend(player.advance());
        }
    }

    fn motion_allowed(&self, window: &Window) -> bool {
        northroom_core::skin::is_gif(std::path::Path::new(&self.path))
            && crate::nr::nr_skin_effects().motion
            && crate::motion::theme_moves(window)
    }

    fn scene(&mut self, window: &Window) -> Option<(Arc<RenderImage>, Bounds<Pixels>)> {
        let area = self.area?;
        if !self.opened && self.player.is_none() && self.motion_allowed(window) {
            self.player = Some(gif::Player::start(self.path.clone()));
        }
        self.opened = true;
        let image = self
            .player
            .as_ref()
            .and_then(gif::Player::image)
            .or_else(|| self.image.clone())?;
        Some((image, area))
    }
}

/// How many pixels on its long side a picture is read at to fill a window `long` pixels on its
/// own, in steps of 512 so a window dragged wider does not read it at every size.
fn shown_pixels(long: f32) -> u32 {
    let wanted = (long.max(0.0) / 512.0).ceil() as u32 * 512;
    wanted.clamp(SHOWN_LEAST, SHOWN_MOST)
}

/// Starts reading `wanted` at `pixels` (only for its colours at `None`) when it is not the picture asked for before, or was asked
/// for at a size the window has grown past. Returns what a reader finished, and the pictures no
/// longer shown.
fn follow(wanted: String, pixels: Option<u32>) -> (Option<Arrived>, Vec<Arc<RenderImage>>) {
    state(|state| {
        if state.path != wanted {
            state.stop();
            state.opened = false;
            state.retired.extend(state.image.take());
            state.arrived = None;
            if !wanted.is_empty() {
                start(wanted.clone(), pixels, true);
            }
            state.path = wanted;
            state.asked = pixels.unwrap_or(0);
        } else if let Some(more) = pixels.filter(|pixels| {
            !wanted.is_empty() && *pixels as f32 > state.asked as f32 * SHOWN_GROWTH
        }) {
            start(wanted, pixels, false);
            state.asked = more;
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

/// Reads the picture at `path` on a thread of its own, `pixels` on its long side to show if any and,
/// when `colours`, small for its colours, and wakes the window when it is ready.
fn start(path: String, pixels: Option<u32>, colours: bool) {
    std::thread::spawn(move || {
        let small = colours
            .then(|| read_picture(&path, SvgDrawn::Long(COLOUR_PIXELS)))
            .flatten();
        if colours && small.is_none() {
            return;
        }
        let shown = pixels
            .and_then(|pixels| read_picture(&path, SvgDrawn::Long(pixels)))
            .and_then(Picture::shown);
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

/// Reads the picture at `path` small and hands the core its colours, unless it has them. For a
/// thread of its own.
pub(crate) fn read_colours(path: &std::path::Path) {
    if northroom_core::skin::reading(path).is_some() {
        return;
    }
    let Some(small) = read_picture(&path.to_string_lossy(), SvgDrawn::Long(COLOUR_PIXELS)) else {
        return;
    };
    let pixels = northroom_core::skin::picture::Pixels {
        width: small.read.width as usize,
        height: small.read.height as usize,
        bgra: &small.read.bgra,
    };
    if northroom_core::app_ffi::picture_read(path, &pixels) {
        crate::wake::wake();
    }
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

    /// Its pixels in the window's colours.
    pub(crate) fn in_window(mut self) -> Option<Read> {
        if !self.in_window_colours {
            let (width, height) = (self.read.width, self.read.height);
            crate::display::convert(&mut self.read.bgra, width, height, 4, [2, 1, 0]);
        }
        Some(self.read)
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

/// Show the picture at its chosen strength outside the rectangle of words at the top
/// left of a pane. An empty tab has no words. Return whether the scene is showing, so what
/// stands on it can have a ground of its own.
pub fn open(window: &mut Window, pane: Bounds<Pixels>, words: Size<Pixels>) -> bool {
    // A scene shows wherever no pane is.
    if crate::scene::live() {
        return true;
    }
    let scene = crate::theme::color(Token::Scene);
    if scene.a >= 1.0 {
        return false;
    }
    let ink = Bounds {
        origin: pane.origin,
        size: words,
    }
    .intersect(&pane);
    let Some(area) = state(|s| s.area) else {
        return false;
    };
    let mut parts = blank_parts(pane, ink)
        .into_iter()
        .map(|room| room.intersect(&area))
        .filter(|room| !crate::core::is_empty(room))
        .flat_map(crate::hosted::around)
        .peekable();
    if parts.peek().is_none() {
        return true;
    }
    let Some((picture, area)) = state(|s| s.scene(window)) else {
        return false;
    };
    let Some(covered) = crate::draw::covering(&picture, area) else {
        return false;
    };
    let ground = crate::theme::color(Token::Ground);
    // The two veils have the same hue. Only add the difference on top of the scene.
    let additional = extra_opacity(ground.a, scene.a);
    let shadow = BoxShadow {
        color: ground.alpha(additional),
        offset: Default::default(),
        blur_radius: px(BLUR),
        spread_radius: px(SPREAD),
        inset: false,
    };
    for part in parts {
        let _ = window.paint_image(part, covered, Default::default(), picture.clone(), 0, false);
        crate::draw::fill(window, part, scene);
        if !crate::core::is_empty(&ink) {
            window.with_content_mask(Some(ContentMask { bounds: part }), |window| {
                window.paint_drop_shadows(
                    ink,
                    gpui::Corners::all(px(BLUR)),
                    std::slice::from_ref(&shadow),
                );
            });
        }
    }
    true
}

/// Between the conversation and the message box the scene meets words on both
/// edges. As the gap closes, fade out the whole scene so no bright strip remains.
pub fn between(window: &mut Window, room: Bounds<Pixels>) {
    if crate::scene::live() || crate::core::is_empty(&room) || !open(window, room, Size::default())
    {
        return;
    }
    let ground = crate::theme::color(Token::Ground);
    let extra = extra_opacity(ground.a, crate::theme::color(Token::Scene).a);
    let height = (room.size.height / 2.0).min(px(FADE));
    let middle = extra * (1.0 - f32::from(height) / FADE);
    for (top, angle) in [(room.top(), 180.0), (room.bottom() - height, 0.0)] {
        let band = Bounds {
            origin: point(room.left(), top),
            size: gpui::size(room.size.width, height),
        };
        let gradient = gpui::linear_gradient(
            angle,
            gpui::linear_color_stop(ground.alpha(extra), 0.0),
            gpui::linear_color_stop(ground.alpha(middle), 1.0),
        );
        for part in crate::hosted::around(band) {
            window.with_content_mask(Some(ContentMask { bounds: part }), |window| {
                window.paint_quad(gpui::fill(band, gradient));
            });
        }
    }
}

/// The window already drew the ground under the words. Redraw only the rest, in two
/// disjoint rectangles so no pixel gets a double veil.
fn blank_parts(pane: Bounds<Pixels>, ink: Bounds<Pixels>) -> [Bounds<Pixels>; 2] {
    let below = point(pane.origin.x, ink.bottom());
    let beside = point(ink.right(), pane.origin.y);
    [
        Bounds::from_corners(below, pane.bottom_right()),
        Bounds::from_corners(beside, point(pane.right(), ink.bottom())),
    ]
}

fn extra_opacity(ground: f32, scene: f32) -> f32 {
    if ground <= scene {
        return 0.0;
    }
    (ground - scene) / (1.0 - scene)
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
    fn the_picture_opens_below_and_beside_text_without_overlap() {
        let pane = Bounds {
            origin: point(px(240.0), px(42.0)),
            size: size(px(900.0), px(640.0)),
        };
        let ink = Bounds {
            origin: pane.origin,
            size: size(px(330.0), px(72.0)),
        };
        let [below, beside] = blank_parts(pane, ink);
        assert_eq!(below.origin, point(px(240.0), px(114.0)));
        assert_eq!(below.size, size(px(900.0), px(568.0)));
        assert_eq!(beside.origin, point(px(570.0), px(42.0)));
        assert_eq!(beside.size, size(px(570.0), px(72.0)));
        let empty = Bounds {
            origin: pane.origin,
            size: Default::default(),
        };
        assert_eq!(blank_parts(pane, empty)[0], pane);
        assert!(blank_parts(pane, pane).iter().all(crate::core::is_empty));
    }

    #[test]
    fn the_edge_of_the_scene_meets_the_text_ground_at_every_strength() {
        for strength in 0..=100 {
            let shown = strength as f32 / 100.0;
            let (ground, scene) = (1.0 - shown * 0.2, 1.0 - shown);
            let extra = extra_opacity(ground, scene);
            assert!((0.0..=1.0).contains(&extra));
            assert!((scene + (1.0 - scene) * extra - ground).abs() < 1e-6);
        }
    }
}
