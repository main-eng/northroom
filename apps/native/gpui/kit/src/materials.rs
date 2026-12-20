//! The skin's materials (ADR-0027): a tile laid under the title bar's and the sidebar's colour,
//! oak or stone or jersey mesh, so a genre reads at a glance. The core names the material for each
//! surface (`nr_skin_material`); it is read off the UI thread, a picture file with the system's
//! decoders and a tile in vectors with resvg, and its pixels are handed to the core
//! (`nr_skin_picture_read`), which lays as much of the surface's colour over it as the surface's
//! words need to read (`theme::Theme::over_materials`). A tile is drawn two of its pixels to a
//! point, and an SVG's units are points.

use crate::backdrop::{Picture, read_picture};
use crate::core::{c, text};
use crate::nr::{nr_skin_material, nr_skin_picture_read};
use crate::svg_picture::Drawn;
use gpui::{Bounds, Pixels, RenderImage, Size, Window, point, px, size};
use northroom_core::Relock;
use northroom_core::skin::Surface;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A tile's pixels to a point.
const PIXELS_PER_POINT: f32 = 2.0;

/// A tile read, as it is drawn.
#[derive(Clone)]
struct Tile {
    image: Arc<RenderImage>,
    /// Its size in points.
    points: Size<Pixels>,
}

/// One surface's material: the file asked for, and its tile once read.
#[derive(Default)]
struct Laid {
    path: String,
    tile: Option<Tile>,
    /// What a reader finished, its pixels for the core with it.
    arrived: Option<(String, Picture, Tile)>,
}

static STATE: Mutex<Option<HashMap<Surface, Laid>>> = Mutex::new(None);
/// Tiles no longer laid, whose atlas slots the next frame frees.
static RETIRED: Mutex<Vec<Arc<RenderImage>>> = Mutex::new(Vec::new());

fn laid<T>(surface: Surface, action: impl FnOnce(&mut Laid) -> T) -> T {
    let mut state = STATE.relock();
    action(
        state
            .get_or_insert_with(HashMap::new)
            .entry(surface)
            .or_default(),
    )
}

/// Lays the skin's material for `surface` over `bounds`, tiled from its top left corner, once it
/// is read; nothing for a skin without one. The caller then lays the surface's colour over it
/// (`Token::TitleBar`, `Token::Sidebar`). Starts reading a material the skin newly names and hands
/// one read to the core. Call while painting, on the UI thread.
pub fn lay(window: &mut Window, surface: Surface, bounds: Bounds<Pixels>) {
    let named = c(surface.name());
    // SAFETY: a NUL-terminated name.
    let wanted = text(&unsafe { nr_skin_material(named.as_ptr()) });
    let arrived = laid(surface, |laid| follow(surface, laid, wanted));
    for image in std::mem::take(&mut *RETIRED.relock()) {
        let _ = window.drop_image(image);
    }
    if let Some((path, picture, tile)) = arrived {
        hand_over(&path, &picture);
        laid(surface, |laid| {
            if laid.path == path {
                laid.tile = Some(tile);
            }
        });
    }
    if let Some(tile) = laid(surface, |laid| laid.tile.clone()) {
        paint_tiles(window, &tile, bounds);
    }
}

/// Starts reading `wanted` for `surface` when it is not the material asked for before, retiring
/// the last one's tile. Returns what a reader finished.
fn follow(surface: Surface, laid: &mut Laid, wanted: String) -> Option<(String, Picture, Tile)> {
    if laid.path != wanted {
        RETIRED
            .relock()
            .extend(laid.tile.take().map(|tile| tile.image));
        laid.arrived = None;
        if !wanted.is_empty() {
            start(surface, wanted.clone());
        }
        laid.path = wanted;
    }
    laid.arrived.take()
}

/// Hands the material's pixels to the core, which lays the surface's colour over it as its words
/// need; the window draws again in the colours that gives.
fn hand_over(path: &str, picture: &Picture) {
    let named = c(path);
    let read = &picture.read;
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
    if changed {
        crate::wake::wake();
    }
}

/// Reads the material at `path` for `surface` on a thread of its own, and wakes the window when it
/// is ready.
fn start(surface: Surface, path: String) {
    std::thread::spawn(move || {
        let Some(picture) = read_picture(&path, Drawn::Scale(PIXELS_PER_POINT)) else {
            return;
        };
        let (width, height) = (picture.read.width, picture.read.height);
        let pixels = Picture::copied(&picture);
        let Some(image) = pixels.shown() else {
            return;
        };
        let tile = Tile {
            image,
            points: size(
                px(width as f32 / PIXELS_PER_POINT),
                px(height as f32 / PIXELS_PER_POINT),
            ),
        };
        laid(surface, |laid| {
            if laid.path == path {
                laid.arrived = Some((path, picture, tile));
            }
        });
        crate::wake::wake();
    });
}

/// Draws `tile` over `bounds`, repeated across and down from its top left corner.
fn paint_tiles(window: &mut Window, tile: &Tile, bounds: Bounds<Pixels>) {
    for at in tile_origins(tile.points, bounds) {
        let _ = window.paint_image(
            bounds,
            Bounds {
                origin: at,
                size: tile.points,
            },
            Default::default(),
            tile.image.clone(),
            0,
            false,
        );
    }
}

/// Where each tile `points` large goes to cover `bounds`, from its top left corner.
fn tile_origins(points: Size<Pixels>, bounds: Bounds<Pixels>) -> Vec<gpui::Point<Pixels>> {
    if points.width <= px(0.5) || points.height <= px(0.5) || crate::core::is_empty(&bounds) {
        return Vec::new();
    }
    let across = (f32::from(bounds.size.width) / f32::from(points.width)).ceil() as usize;
    let down = (f32::from(bounds.size.height) / f32::from(points.height)).ceil() as usize;
    (0..down)
        .flat_map(|row| (0..across).map(move |column| (column, row)))
        .map(|(column, row)| {
            point(
                bounds.origin.x + points.width * column as f32,
                bounds.origin.y + points.height * row as f32,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_cover_the_surface_from_its_top_left_corner() {
        let bounds = Bounds {
            origin: point(px(10.0), px(20.0)),
            size: size(px(250.0), px(100.0)),
        };
        let origins = tile_origins(size(px(128.0), px(64.0)), bounds);
        assert_eq!(origins.len(), 4);
        assert_eq!(origins[0], point(px(10.0), px(20.0)));
        assert_eq!(origins[1], point(px(138.0), px(20.0)));
        assert_eq!(origins[3], point(px(138.0), px(84.0)));
        assert!(tile_origins(size(px(0.0), px(64.0)), bounds).is_empty());
    }
}
