//! A theme's tile (ADR-0027): the person's own window as it would look in that theme
//! (`miniature`), standing on the theme's painting. With the pointer on it the window grows to
//! fill the tile. Where the window has not been seen, the painting alone, or for a theme of
//! colours a small window drawn in them.

use super::super::origin_of;
use super::{RADIUS, inset};
use crate::core::{c, frame, is_empty};
use crate::draw::{cover, covering, oval, rounded, stroke};
use crate::lists::thumbs::{self, picture_file, skin_scene};
use crate::miniature::{self, Now, Shot};
use crate::nr::nr_hover_level;
use crate::platform::Pixels as Read;
use crate::svg_picture::Drawn;
use crate::theme::{faded, named};
use gpui::{Bounds, BoxShadow, ContentMask, Corners, Pixels, RenderImage, Window, black, px};
use northroom_core::settings::page::{SkinPicture, SkinTile};
use northroom_core::skin::picture::{self, Pixels as Seen};
use northroom_core::theme::Mode;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

/// The window on its painting: how large it is for the tile, and where its corner is, in shares
/// of the tile. It runs out of the tile at the right and the foot, so its own corner, the
/// sidebar and the first of what is open are what shows.
const STANDS: f32 = 0.84;
const STANDS_AT: (f32, f32) = (0.25, 0.27);
const WINDOW_RADIUS: f32 = 7.0;
/// The painting is this much larger than the tile and ends at its right and its foot, so its
/// middle, where what it is of is, comes out from behind the window.
const PAINTED: f32 = 1.25;

/// Paints `tile` in `preview`, with the pointer `over` it or not.
pub(super) fn paint(window: &mut Window, tile: &SkinTile, preview: Bounds<Pixels>, over: bool) {
    let shot = match miniature::now() {
        Now::Nothing => return paint_alone(window, tile, preview, RADIUS),
        Now::Coming => None,
        Now::Here(shot) => made(window, &shot, tile, preview),
    };
    paint_ground(window, tile, preview, RADIUS);
    let on_painting = tile.picture.is_some();
    if let Some(image) = art(tile, preview) {
        let (wide, tall) = (preview.size.width, preview.size.height);
        let larger = gpui::size(wide * PAINTED, tall * PAINTED);
        let whole = Bounds::new(
            preview.bottom_right() - gpui::point(larger.width, larger.height),
            larger,
        );
        if let Some(painted) = covering(&image, whole) {
            let corners = Corners::all(px(RADIUS));
            let _ = window.paint_image(preview, painted, corners, image, 0, false);
        }
    }
    if let Some(shot) = shot {
        let grown = if on_painting {
            grown(window, tile, over)
        } else {
            1.0
        };
        paint_window(window, tile, &shot, preview, grown);
    }
    paint_edge(window, tile, preview, RADIUS);
}

/// How far the window has grown over its painting, 0 to 1.
fn grown(window: &mut Window, tile: &SkinTile, over: bool) -> f32 {
    let end = if over { 1.0 } else { 0.0 };
    if crate::platform::reduce_motion() {
        return end;
    }
    let key = c(&format!("tile/{}", tile.id));
    // SAFETY: a NUL-terminated key.
    let hover = unsafe { nr_hover_level(key.as_ptr(), over, crate::motion::now()) };
    let level = hover.level as f32;
    if hover.began || level != end {
        window.request_animation_frame();
    }
    level
}

/// Paints `shot`, the person's window in the tile's theme, `grown` from where it stands on the
/// painting to the whole of the tile.
fn paint_window(
    window: &mut Window,
    tile: &SkinTile,
    shot: &Arc<RenderImage>,
    preview: Bounds<Pixels>,
    grown: f32,
) {
    let between = |rest: f32, full: f32| rest + (full - rest) * grown;
    let (wide, tall) = (preview.size.width, preview.size.height);
    let size = between(STANDS, 1.0);
    let corner = gpui::point(
        wide * between(STANDS_AT.0, 0.0),
        tall * between(STANDS_AT.1, 0.0),
    );
    let stands = Bounds::new(
        preview.origin + corner,
        gpui::size(wide * size, tall * size),
    );
    let seen = stands.intersect(&preview);
    let Some(whole) = covering(shot, stands).filter(|_| !is_empty(&seen)) else {
        return;
    };
    let own = between(WINDOW_RADIUS, RADIUS);
    let corners = Corners {
        top_left: px(own),
        // Cut off by the tile's side and its foot until it fills the tile.
        top_right: px(between(0.0, RADIUS)),
        bottom_left: px(between(0.0, RADIUS)),
        bottom_right: px(RADIUS),
    };
    let shadow = BoxShadow {
        color: black().alpha(0.5 * (1.0 - grown)),
        offset: Default::default(),
        blur_radius: px(16.0),
        spread_radius: px(0.0),
        inset: false,
    };
    window.with_content_mask(Some(ContentMask { bounds: preview }), |window| {
        window.paint_drop_shadows(stands, Corners::all(px(own)), &[shadow]);
        let _ = window.paint_image(seen, whole, corners, shot.clone(), 0, false);
        let line = faded(named(&tile.foreground), 0.18 * f64::from(1.0 - grown));
        stroke(window, inset(stands, 0.5), line, own - 0.5, 1.0);
    });
}

/// Has the tile's pictures made, to be there when the tile comes into view.
pub(super) fn prepare(window: &Window, tile: &SkinTile, preview: Bounds<Pixels>) {
    if let Now::Here(shot) = miniature::now() {
        art(tile, preview);
        made(window, &shot, tile, preview);
    }
}

/// The theme's painting, small, or nothing for a theme of colours or until it is read.
fn art(tile: &SkinTile, preview: Bounds<Pixels>) -> Option<Arc<RenderImage>> {
    let pixels = (f32::from(preview.size.width) * 2.0) as u32;
    match tile.picture.as_ref()? {
        SkinPicture::File(path) => picture_file(path, pixels),
        SkinPicture::Bundled(mode) => skin_scene(&tile.id, *mode, pixels),
        // Asked for as its tile comes into sight, and not before.
        SkinPicture::Library(digest) => northroom_core::skin::library::preview(digest)
            .and_then(|path| picture_file(&path.to_string_lossy(), pixels)),
    }
}

/// Where a tile's picture is read from. A theme still in the library has only the small one the
/// list names, which is asked for as its tile comes near, and not before.
#[derive(Clone, Hash)]
enum Painting {
    None,
    Bundled(String, bool),
    File(String),
}

impl Painting {
    /// `None` while it has not come from the library.
    fn of(tile: &SkinTile) -> Option<Self> {
        Some(match &tile.picture {
            None => Self::None,
            Some(SkinPicture::Bundled(mode)) => Self::Bundled(tile.id.clone(), *mode == Mode::Dark),
            Some(SkinPicture::File(path)) => Self::File(path.clone()),
            Some(SkinPicture::Library(digest)) => {
                let path = northroom_core::skin::library::preview(digest)?;
                Self::File(path.to_string_lossy().into_owned())
            }
        })
    }

    /// Its pixels in the window's colours, some `pixels` across.
    fn read(&self, pixels: u32) -> Option<Read> {
        match self {
            Self::None => None,
            Self::Bundled(id, dark) => {
                let mode = if *dark { Mode::Dark } else { Mode::Light };
                thumbs::read_skin(id, mode, u32::MAX)
            }
            Self::File(path) => {
                // Taller than the window, it is the picture's height that has to be enough.
                crate::backdrop::read_picture(path, Drawn::Long(pixels * 2))?.in_window()
            }
        }
    }

    /// Whether the window would show it through glass.
    fn glass(&self) -> bool {
        let path = match self {
            Self::File(path) => path.as_str(),
            Self::None | Self::Bundled(..) => "",
        };
        northroom_core::skin::is_scene(Path::new(path))
    }
}

fn made(
    window: &Window,
    shot: &Arc<Shot>,
    tile: &SkinTile,
    preview: Bounds<Pixels>,
) -> Option<Arc<RenderImage>> {
    let painting = Painting::of(tile)?;
    let width = miniature::pixels_for(preview.size.width, window);
    let mut version = DefaultHasher::new();
    let colours = [
        &tile.background,
        &tile.foreground,
        &tile.accent,
        &tile.cta,
        &tile.needs_you,
    ];
    let shows = [
        tile.strength,
        tile.glass.blur,
        tile.glass.spacing,
        tile.glass.corners,
        tile.glass.solid,
    ]
    .map(f64::to_bits);
    (shot.version, width, &painting, colours, shows).hash(&mut version);
    thumbs::made(&format!("tile/{}", tile.id), version.finish(), || {
        let (shot, tile) = (shot.clone(), tile.clone());
        Box::new(move || painted(&shot, &tile, &painting, width))
    })
}

/// The tile's theme on the window, as the window itself would derive it from the painting.
fn painted(shot: &Shot, tile: &SkinTile, painting: &Painting, width: usize) -> Option<Read> {
    let picture = painting.read(width as u32);
    let reading = picture.as_ref().and_then(|picture| {
        picture::read(&Seen {
            width: picture.width as usize,
            height: picture.height as usize,
            bgra: &picture.bgra,
        })
    });
    let plain = tile.theme(None, false)?;
    let theme = reading.and_then(|reading| {
        let glass = painting.glass();
        let blur = if glass {
            tile.glass.blur as f32 / 100.0
        } else {
            0.0
        };
        let worst = reading.blurred(plain.mode, blur);
        tile.theme(Some(worst), glass)
    });
    let theme = theme.unwrap_or(plain);
    Some(shot.painted(&theme, picture.as_ref(), &tile.glass, width))
}

fn paint_ground(window: &mut Window, tile: &SkinTile, preview: Bounds<Pixels>, radius: f32) {
    rounded(window, preview, named(&tile.background), radius);
}

fn paint_edge(window: &mut Window, tile: &SkinTile, preview: Bounds<Pixels>, radius: f32) {
    stroke(
        window,
        inset(preview, 0.5),
        faded(named(&tile.foreground), 0.14),
        radius - 0.5,
        1.0,
    );
}

/// Paints `tile` without the person's window: its painting whole, or its colours.
pub(super) fn paint_alone(
    window: &mut Window,
    tile: &SkinTile,
    preview: Bounds<Pixels>,
    radius: f32,
) {
    paint_ground(window, tile, preview, radius);
    if tile.picture.is_some() {
        if let Some(picture) = art(tile, preview) {
            cover(window, &picture, preview, Corners::all(px(radius)));
        }
    } else {
        paint_palette(window, tile, preview);
    }
    paint_edge(window, tile, preview, radius);
}

/// A title bar, a file list with a selection, then four lines in the terminal's actual inks.
fn paint_palette(window: &mut Window, tile: &SkinTile, preview: Bounds<Pixels>) {
    let (x, y) = origin_of(preview);
    let text = named(&tile.foreground);
    let accent = named(&tile.accent);
    let quiet = faded(text, 0.35);
    let [green, yellow, blue, purple] = tile.terminal.each_ref().map(|ink| named(ink));
    let sx = f32::from(preview.size.width) / 128.;
    let sy = f32::from(preview.size.height) / 80.;
    let rect =
        |left: f32, top: f32, w: f32, h: f32| frame(x + left * sx, y + top * sy, w * sx, h * sy);
    for (left, ink) in [(9.0, named(&tile.needs_you)), (16.0, quiet), (23.0, quiet)] {
        oval(window, rect(left, 8.0, 4.0, 4.0), ink);
    }
    rounded(window, rect(0.0, 19.0, 128.0, 1.0), faded(text, 0.12), 0.0);
    rounded(window, rect(36.0, 20.0, 1.0, 60.0), faded(text, 0.12), 0.0);
    rounded(
        window,
        rect(4.0, 36.0, 28.0, 10.0),
        faded(accent, 0.16),
        3.0,
    );
    for (top, width, ink) in [
        (28.0, 16.0, quiet),
        (40.0, 20.0, accent),
        (52.0, 12.0, quiet),
        (64.0, 17.0, quiet),
    ] {
        rounded(window, rect(8.0, top, width, 2.5), ink, 1.25);
    }
    for (left, top, width, ink) in [
        (46.0, 28.0, 14.0, purple),
        (64.0, 28.0, 26.0, blue),
        (94.0, 28.0, 10.0, text),
        (54.0, 40.0, 19.0, text),
        (77.0, 40.0, 8.0, quiet),
        (89.0, 40.0, 25.0, green),
        (54.0, 52.0, 24.0, purple),
        (82.0, 52.0, 16.0, yellow),
        (46.0, 64.0, 8.0, text),
    ] {
        rounded(window, rect(left, top, width, 3.5), ink, 1.75);
    }
}
