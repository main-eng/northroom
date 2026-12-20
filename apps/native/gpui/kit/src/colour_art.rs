//! A skin's glyphs and marks drawn in their own colours (ADR-0027, 2026-12-19). An SVG that names
//! a colour of its own (anything but black, a gradient, a pattern) is art and is drawn as it is: a
//! football in black and white, a torch in fire. One drawn only in black, or in `currentColor`,
//! which is black unless a view sets it, is a mask the view colours, as the app's own glyphs are.
//! Art is drawn with resvg at the size it shows and at its turn, in `TURN_STEPS` steps a turn, and
//! kept while the skin's art is the same (`nr_skin_art_revision`).

use crate::nr::nr_skin_art_revision;
use gpui::{Bounds, Pixels, RenderImage, SharedString, Window};
use resvg::{tiny_skia, usvg};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// A turning mark is drawn at this many turns of a turn, one apart.
const TURN_STEPS: u16 = 48;

/// What was made of the skin's art at one revision of it.
#[derive(Default)]
struct Kept {
    revision: u64,
    /// Each SVG parsed, by its key: `None` for one drawn in a single colour, or that won't parse.
    art: HashMap<SharedString, Option<Arc<usvg::Tree>>>,
    /// Each drawing made, by its key, pixels across and down, and turn step.
    drawn: HashMap<(SharedString, Pixels2, u16), Option<Arc<RenderImage>>>,
    /// Drawings of an earlier revision, whose atlas slots the next frame frees.
    retired: Vec<Arc<RenderImage>>,
}

thread_local! {
    static KEPT: RefCell<Kept> = RefCell::new(Kept::default());
}

fn kept<T>(action: impl FnOnce(&mut Kept) -> T) -> T {
    let revision = nr_skin_art_revision();
    KEPT.with(|kept| {
        let mut kept = kept.borrow_mut();
        if kept.revision != revision {
            let retired: Vec<_> = kept.drawn.drain().filter_map(|(_, drawn)| drawn).collect();
            kept.retired.extend(retired);
            kept.art.clear();
            kept.revision = revision;
        }
        action(&mut kept)
    })
}

/// Whether the SVG kept as `key` names colours of its own, so it is drawn in them.
pub fn in_colour(key: &SharedString, svg: &[u8]) -> bool {
    tree(key, svg).is_some()
}

/// Draws the SVG kept as `key` in its own colours, filling `bounds`, turned `turns` of a turn
/// clockwise about its middle. False when it is not art or will not draw, for the caller to draw
/// it as a mask instead.
pub fn paint(
    window: &mut Window,
    key: &SharedString,
    svg: &[u8],
    bounds: Bounds<Pixels>,
    turns: f32,
) -> bool {
    for image in kept(|kept| std::mem::take(&mut kept.retired)) {
        let _ = window.drop_image(image);
    }
    let Some(tree) = tree(key, svg) else {
        return false;
    };
    let scale = window.scale_factor();
    let pixels = (
        (f32::from(bounds.size.width) * scale).round() as u32,
        (f32::from(bounds.size.height) * scale).round() as u32,
    );
    let step = turn_step(turns);
    let drawn = kept(|kept| {
        kept.drawn
            .entry((key.clone(), pixels, step))
            .or_insert_with(|| draw(&tree, pixels, step))
            .clone()
    });
    let Some(drawn) = drawn else {
        return false;
    };
    window
        .paint_image(bounds, bounds, Default::default(), drawn, 0, false)
        .is_ok()
}

/// The SVG kept as `key`, parsed, when it is art.
fn tree(key: &SharedString, svg: &[u8]) -> Option<Arc<usvg::Tree>> {
    kept(|kept| {
        kept.art
            .entry(key.clone())
            .or_insert_with(|| {
                let tree = usvg::Tree::from_data(svg, &usvg::Options::default()).ok()?;
                names_colours(tree.root()).then(|| Arc::new(tree))
            })
            .clone()
    })
}

/// The step of `turns` of a turn a drawing is made at, of `TURN_STEPS` a turn.
fn turn_step(turns: f32) -> u16 {
    let steps = f32::from(TURN_STEPS);
    ((turns.rem_euclid(1.0) * steps).round() as u16) % TURN_STEPS
}

/// Whether anything in `group` is painted in a colour other than black, a gradient or a pattern,
/// or is a picture.
fn names_colours(group: &usvg::Group) -> bool {
    group.children().iter().any(|node| match node {
        usvg::Node::Group(group) => names_colours(group),
        usvg::Node::Path(path) => {
            path.fill().is_some_and(|fill| is_colour(fill.paint()))
                || path
                    .stroke()
                    .is_some_and(|stroke| is_colour(stroke.paint()))
        }
        usvg::Node::Image(_) => true,
        usvg::Node::Text(text) => names_colours(text.flattened()),
    })
}

fn is_colour(paint: &usvg::Paint) -> bool {
    match paint {
        usvg::Paint::Color(colour) => (colour.red, colour.green, colour.blue) != (0, 0, 0),
        usvg::Paint::LinearGradient(_)
        | usvg::Paint::RadialGradient(_)
        | usvg::Paint::Pattern(_) => true,
    }
}

/// `tree` drawn `width` × `height` pixels at turn `step`, as large as fits and centred, in the
/// window's colours.
fn draw(tree: &usvg::Tree, (width, height): Pixels2, step: u16) -> Option<Arc<RenderImage>> {
    if width == 0 || height == 0 {
        return None;
    }
    let size = tree.size();
    let (across, down) = (width as f32, height as f32);
    let scale = (across / size.width()).min(down / size.height());
    let degrees = 360.0 * f32::from(step) / f32::from(TURN_STEPS);
    let transform = tiny_skia::Transform::from_rotate_at(degrees, across / 2.0, down / 2.0)
        .pre_translate(
            (across - size.width() * scale) / 2.0,
            (down - size.height() * scale) / 2.0,
        )
        .pre_scale(scale, scale);
    let mut canvas = tiny_skia::Pixmap::new(width, height)?;
    resvg::render(tree, transform, &mut canvas.as_mut());
    let bgra = crate::svg_picture::straight_bgra(canvas.take());
    crate::display::image(width, height, bgra)
}

/// A drawing's size in pixels, across and down.
type Pixels2 = (u32, u32);

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(svg: &str) -> usvg::Tree {
        usvg::Tree::from_str(svg, &usvg::Options::default()).expect("an SVG")
    }

    #[test]
    fn an_svg_in_black_or_current_colour_is_a_mask_and_one_in_colours_is_art() {
        let open = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 20 20\">";
        for mask in [
            "<path d=\"M0 0h20v20z\" fill=\"#000\"/>",
            "<circle cx=\"10\" cy=\"10\" r=\"8\" fill=\"none\" stroke=\"currentColor\"/>",
            "<path d=\"M0 0h20v20z\" fill-opacity=\".5\"/>",
        ] {
            assert!(
                !names_colours(parsed(&format!("{open}{mask}</svg>")).root()),
                "{mask}"
            );
        }
        for art in [
            "<circle cx=\"10\" cy=\"10\" r=\"8\" fill=\"#fafafa\" stroke=\"#111\"/>",
            "<g><path d=\"M0 0h20v20z\" fill=\"#000\"/><path d=\"M0 0h9v9z\" fill=\"#ff8a2a\"/></g>",
            "<defs><linearGradient id=\"g\"><stop offset=\"0\" stop-color=\"#000\"/><stop offset=\"1\" stop-color=\"#fff\"/></linearGradient></defs><path d=\"M0 0h20v20z\" fill=\"url(#g)\"/>",
        ] {
            assert!(
                names_colours(parsed(&format!("{open}{art}</svg>")).root()),
                "{art}"
            );
        }
    }

    #[test]
    fn a_turn_is_drawn_at_the_nearest_of_its_steps() {
        assert_eq!(turn_step(0.0), 0);
        assert_eq!(turn_step(0.5), TURN_STEPS / 2);
        assert_eq!(turn_step(1.0), 0);
        assert_eq!(turn_step(-0.25), TURN_STEPS * 3 / 4);
        assert_eq!(turn_step(0.999), 0);
    }
}
