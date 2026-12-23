//! The core's glyphs (`glyph::Glyph`), drawn from their SVG (`Glyph::svg`) as masks in one colour,
//! or from the skin's own SVG for that glyph when it has one (`skin::art`, ADR-0027).

use crate::core::{c, text};
use crate::nr::{nr_skin_art_revision, nr_skin_icon, nr_skin_mark, nr_skin_mark_frames};
use gpui::{App, Bounds, Hsla, Pixels, SharedString, TransformationMatrix, Window};
use std::cell::RefCell;
use std::collections::HashMap;

pub use northroom_core::glyph::Glyph;
use northroom_core::text::typeface;

/// An SVG and the key GPUI keeps its drawing under.
pub type Drawing = (SharedString, Vec<u8>);

/// What drawings were made at: the skin's art revision, and the faces (`typeface::epoch`), whose
/// weight the strokes follow.
type MadeAt = (u64, u64);

thread_local! {
    /// Each glyph's drawing.
    static DRAWINGS: RefCell<(MadeAt, HashMap<Glyph, Drawing>)> =
        RefCell::new(((0, 0), HashMap::new()));
    /// The app's own folders among files, closed and open (`folder`).
    static FOLDERS: RefCell<(MadeAt, [Option<Drawing>; 2])> =
        const { RefCell::new(((0, 0), [None, None])) };
    /// The skin's own SVGs asked for so far by name (glyphs, media glyphs and marks), and the
    /// revision they were asked at.
    static OWN: RefCell<(u64, HashMap<String, Option<Drawing>>)> = RefCell::new((0, HashMap::new()));
}

/// The glyph the core names in a view; `None` for `""`.
pub fn named(name: &str) -> Option<Glyph> {
    (!name.is_empty())
        .then(|| Glyph::named(name).unwrap_or_else(|| panic!("the core named no glyph {name}")))
}

fn made_at() -> MadeAt {
    (nr_skin_art_revision(), typeface::epoch())
}

/// The glyph's SVG and its cache key, made once: the skin's own when it has one.
pub fn drawing(glyph: Glyph) -> Drawing {
    let now = made_at();
    let kept = DRAWINGS.with(|drawings| {
        let mut drawings = drawings.borrow_mut();
        if drawings.0 != now {
            *drawings = (now, HashMap::new());
        }
        drawings.1.get(&glyph).cloned()
    });
    if let Some(kept) = kept {
        return kept;
    }
    let made = skin_icon(glyph.name()).unwrap_or_else(|| shipped(glyph));
    DRAWINGS.with(|drawings| drawings.borrow_mut().1.insert(glyph, made.clone()));
    made
}

/// The app's own drawing of `glyph`, its strokes as heavy as the words' (`glyph_stroke`).
fn shipped(glyph: Glyph) -> Drawing {
    let stroke = typeface::glyph_stroke();
    (
        SharedString::from(format!("glyph/{}-{stroke}.svg", glyph.name())),
        glyph.svg_stroked(stroke).into_bytes(),
    )
}

/// The skin's own SVG for the glyph (or media glyph) `name`, if it has one.
pub fn skin_icon(name: &str) -> Option<Drawing> {
    own(format!("icon/{name}"), || {
        let named = c(name);
        // SAFETY: a NUL-terminated name.
        text(&unsafe { nr_skin_icon(named.as_ptr()) })
    })
}

/// The skin's own frames of the mark for `state` (`skin::art::STATES`); none when it has none.
pub fn skin_mark(state: &str) -> Vec<Drawing> {
    let named = c(state);
    // SAFETY: a NUL-terminated name.
    let count = unsafe { nr_skin_mark_frames(named.as_ptr()) };
    (0..count)
        .filter_map(|frame| {
            own(format!("mark/{state}-{frame}"), || {
                // SAFETY: a NUL-terminated name.
                text(&unsafe { nr_skin_mark(named.as_ptr(), frame) })
            })
        })
        .collect()
}

/// The skin's SVG kept as `name`, asked of the core with `ask` the first time at this revision.
fn own(name: String, ask: impl FnOnce() -> String) -> Option<Drawing> {
    let revision = nr_skin_art_revision();
    let kept = OWN.with(|own| {
        let mut own = own.borrow_mut();
        if own.0 != revision {
            *own = (revision, HashMap::new());
        }
        own.1.get(&name).cloned()
    });
    if let Some(kept) = kept {
        return kept;
    }
    let svg = ask();
    let made = (!svg.is_empty()).then(|| {
        (
            SharedString::from(format!("skin/{revision}/{name}.svg")),
            svg.into_bytes(),
        )
    });
    OWN.with(|own| own.borrow_mut().1.insert(name, made.clone()));
    made
}

/// Whether a folder's icon can show that it is open: not when the skin draws folders its own way
/// and brings no open one, since the app's own beside it would be another hand's.
pub fn folder_opens() -> bool {
    skin_icon(Glyph::Folder.name()).is_none() || skin_icon(Glyph::FolderOpen.name()).is_some()
}

/// Draws a folder that stands among files, closed or `open`: the skin's own drawing, else the
/// app's with its body lightly filled (`Glyph::folder_svg`).
pub fn draw_folder(window: &mut Window, cx: &App, open: bool, bounds: Bounds<Pixels>, color: Hsla) {
    let glyph = if open {
        Glyph::FolderOpen
    } else {
        Glyph::Folder
    };
    if crate::core::is_empty(&bounds) {
        return;
    }
    if skin_icon(glyph.name()).is_some() {
        draw(window, cx, glyph, bounds, color);
        return;
    }
    let (key, svg) = folder(open);
    let unit = TransformationMatrix::unit();
    let _ = window.paint_svg(bounds, key, Some(&svg), unit, color, cx);
}

/// The app's own drawing of a folder among files, made once for each skin's art and font.
fn folder(open: bool) -> Drawing {
    let now = made_at();
    FOLDERS.with(|folders| {
        let mut folders = folders.borrow_mut();
        if folders.0 != now {
            *folders = (now, [None, None]);
        }
        folders.1[usize::from(open)]
            .get_or_insert_with(|| {
                let stroke = typeface::glyph_stroke();
                (
                    SharedString::from(format!("glyph/folder-{open}-{stroke}.svg")),
                    Glyph::folder_svg(open, stroke).into_bytes(),
                )
            })
            .clone()
    })
}

/// Draws `glyph` filling `bounds` in `color`. A skin's SVG that will not draw gives way to the
/// app's own.
pub fn draw(window: &mut Window, cx: &App, glyph: Glyph, bounds: Bounds<Pixels>, color: Hsla) {
    if crate::core::is_empty(&bounds) {
        return;
    }
    let (key, svg) = drawing(glyph);
    // A skin's glyph in colours of its own is drawn in them (`colour_art`).
    if crate::colour_art::paint(window, &key, &svg, bounds, 0.0) {
        return;
    }
    let unit = TransformationMatrix::unit();
    if window
        .paint_svg(bounds, key, Some(&svg), unit, color, cx)
        .is_err()
    {
        let (key, svg) = shipped(glyph);
        let _ = window.paint_svg(bounds, key, Some(&svg), unit, color, cx);
    }
}
