//! Renders SVG files with resvg, which GPUI also uses for its icons. Image I/O, the Windows
//! Imaging Component and the `image` crate don't read SVG. A vector has no pixel size, so it is
//! drawn at the size asked for.

use crate::platform::Pixels;
use northroom_core::Relock;
use resvg::{tiny_skia, usvg};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

/// The largest SVG file drawn; a larger one shows its kind's glyph.
const SVG_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// The system faces SVG text is set in, loaded by the first SVG drawn.
static SYSTEM_FACES: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();

/// Whether `path` names an SVG, by its extension.
pub fn is_svg(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

/// Draws the SVG at `path` with `pixels` on its long side, in the window's colour space with
/// premultiplied alpha, as the platform readers return pictures. `None` if it can't be read or
/// drawn.
pub fn svg_picture(path: &str, pixels: u32) -> Option<Pixels> {
    if std::fs::metadata(path).ok()?.len() > SVG_MAX_BYTES {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    let options = usvg::Options {
        // Resolve relative image links beside the SVG.
        resources_dir: Path::new(path).parent().map(Path::to_path_buf),
        fontdb: system_faces(),
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_data(&data, &options).ok()?;
    let size = tree.size();
    let scale = pixels as f32 / size.width().max(size.height());
    let width = (size.width() * scale).round().max(1.0) as u32;
    let height = (size.height() * scale).round().max(1.0) as u32;
    let mut canvas = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut canvas.as_mut(),
    );
    // tiny-skia gives premultiplied RGBA; GPUI wants BGRA.
    let mut bgra = canvas.take();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    crate::display::convert(&mut bgra, width, height, 4, [2, 1, 0]);
    Some(Pixels {
        width,
        height,
        bgra,
    })
}

/// How an SVG is drawn to pixels: to a size on its long side, or at a scale of its own units.
#[derive(Clone, Copy, Debug)]
pub enum Drawn {
    Long(u32),
    Scale(f32),
}

/// Draws the SVG `text` as `drawn` says, as sRGB BGRA with straight alpha (the form
/// `display::image` takes). Nothing it names is read: no image beside it, no file it links to.
pub fn drawn(text: &str, drawn: Drawn) -> Option<Pixels> {
    let options = usvg::Options {
        fontdb: system_faces(),
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(text, &options).ok()?;
    let size = tree.size();
    let scale = match drawn {
        Drawn::Long(pixels) => pixels as f32 / size.width().max(size.height()),
        Drawn::Scale(scale) => scale,
    };
    let width = (size.width() * scale).round().max(1.0) as u32;
    let height = (size.height() * scale).round().max(1.0) as u32;
    let mut canvas = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut canvas.as_mut(),
    );
    Some(Pixels {
        width,
        height,
        bgra: straight_bgra(canvas.take()),
    })
}

/// tiny-skia's premultiplied RGBA as the straight-alpha BGRA GPUI draws.
pub fn straight_bgra(mut rgba: Vec<u8>) -> Vec<u8> {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
        pixel.swap(0, 2);
    }
    rgba
}

/// The faces a diagram is drawn in, loaded by the first diagram drawn in them
/// (`typeface::epoch`): the system's, for
/// letters the app's faces lack, and the app's (`fonts::diagram_faces`), which the families its
/// words name by their kind are given, so it is drawn in the faces it was measured in.
static DIAGRAM_FACES: Mutex<Option<(u64, Arc<usvg::fontdb::Database>)>> = Mutex::new(None);

/// Draws a diagram's SVG `text` (`northroom_core::diagram`) as `drawn` says, in the app's faces,
/// in the window's colour space with straight alpha. Nothing it names is read. `None` if it
/// can't be drawn.
pub fn diagram(text: &str, drawn: Drawn) -> Option<Pixels> {
    let options = usvg::Options {
        fontdb: diagram_faces(),
        // A diagram draws from nothing but itself: a picture its source names by a path or an
        // address is left out, so no file is read for it, however large or wherever it is.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(text, &options).ok()?;
    let size = tree.size();
    let scale = match drawn {
        Drawn::Long(pixels) => pixels as f32 / size.width().max(size.height()),
        Drawn::Scale(scale) => scale,
    };
    let width = (size.width() * scale).round().max(1.0) as u32;
    let height = (size.height() * scale).round().max(1.0) as u32;
    let mut canvas = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut canvas.as_mut(),
    );
    // Straight alpha, as GPUI draws a picture: premultiplied, the row a diagram's last pixels
    // only partly cover was drawn darker than the ground under it.
    let mut bgra = straight_bgra(canvas.take());
    crate::display::convert(&mut bgra, width, height, 4, [2, 1, 0]);
    Some(Pixels {
        width,
        height,
        bgra,
    })
}

fn diagram_faces() -> Arc<usvg::fontdb::Database> {
    let epoch = northroom_core::text::typeface::epoch();
    let mut kept = DIAGRAM_FACES.relock();
    if let Some((of, faces)) = kept.as_ref()
        && *of == epoch
    {
        return faces.clone();
    }
    // The app's faces first, so its Inter is found before one the system has.
    let mut faces = usvg::fontdb::Database::new();
    for face in crate::fonts::diagram_faces() {
        faces.load_font_data(face);
    }
    faces.load_system_fonts();
    faces.set_sans_serif_family(crate::fonts::family(false));
    faces.set_monospace_family(crate::fonts::family(true));
    let faces = Arc::new(faces);
    *kept = Some((epoch, faces.clone()));
    faces
}

/// Lines of words set in one face, for letters drawn into a picture (`title`).
pub(crate) struct Lines {
    faces: Arc<usvg::fontdb::Database>,
    family: String,
}

/// Where a line's ink is, from its beginning on its baseline.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ink {
    pub x: f64,
    pub width: f64,
    pub height: f64,
}

impl Lines {
    /// In the face of the OpenType `file`, whose family is `family`.
    pub(crate) fn new(file: &[u8], family: &str) -> Self {
        let mut faces = usvg::fontdb::Database::new();
        faces.load_font_data(file.to_vec());
        let named = faces.faces().next().and_then(|face| face.families.first());
        Self {
            family: named.map_or_else(|| family.to_owned(), |(name, _)| name.clone()),
            faces: Arc::new(faces),
        }
    }

    fn tree(
        &self,
        lines: &[(&str, f64, f64)],
        size: f64,
        (width, height): (u32, u32),
    ) -> Option<usvg::Tree> {
        let texts: String = lines
            .iter()
            .map(|(line, x, y)| {
                format!(
                    r#"<text xml:space="preserve" x="{x}" y="{y}">{}</text>"#,
                    escaped(line)
                )
            })
            .collect();
        // In quotes: a name with a word that begins with a digit is none without them.
        let family = escaped(&self.family).replace('\'', "\\'");
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" fill="#fff" font-family="'{family}'" font-size="{size}">{texts}</svg>"##
        );
        let options = usvg::Options {
            fontdb: self.faces.clone(),
            ..usvg::Options::default()
        };
        usvg::Tree::from_str(&svg, &options).ok()
    }

    /// Where the ink of `line` is at `size`; `None` for one with none.
    pub(crate) fn ink(&self, line: &str, size: f64) -> Option<Ink> {
        let tree = self.tree(&[(line, 0.0, 0.0)], size, (1, 1))?;
        let usvg::Node::Text(text) = tree.root().children().first()? else {
            return None;
        };
        let ink = text.flattened().bounding_box();
        (ink.width() > 0.0).then(|| Ink {
            x: f64::from(ink.x()),
            width: f64::from(ink.width()),
            height: f64::from(ink.height()),
        })
    }

    /// `lines`, each from its place on its baseline, on a canvas of `canvas` pixels: how much of
    /// each pixel is ink, a byte each.
    pub(crate) fn drawn(
        &self,
        lines: &[(&str, f64, f64)],
        size: f64,
        canvas: (u32, u32),
    ) -> Option<Vec<u8>> {
        let tree = self.tree(lines, size, canvas)?;
        let mut drawn = tiny_skia::Pixmap::new(canvas.0, canvas.1)?;
        resvg::render(&tree, tiny_skia::Transform::identity(), &mut drawn.as_mut());
        let pixels = drawn.data().as_chunks::<4>().0;
        Some(pixels.iter().map(|pixel| pixel[3]).collect())
    }
}

/// `words` as XML has them.
fn escaped(words: &str) -> String {
    words
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

fn system_faces() -> Arc<usvg::fontdb::Database> {
    SYSTEM_FACES
        .get_or_init(|| {
            let mut faces = usvg::fontdb::Database::new();
            faces.load_system_fonts();
            Arc::new(faces)
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diagram_reads_no_picture_it_names_by_a_path() {
        // Read, `/dev/zero` would never end.
        let named = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10" width="20" height="10"><rect width="20" height="10" fill="#202020"/><image href="/dev/zero" width="20" height="10"/></svg>"##;
        let drawn = diagram(named, Drawn::Scale(2.0)).expect("drawn without the picture");
        assert_eq!((drawn.width, drawn.height), (40, 20));
        // Straight alpha: the ground it was drawn on, as it is.
        assert_eq!(drawn.bgra[3], 255);
    }
}
