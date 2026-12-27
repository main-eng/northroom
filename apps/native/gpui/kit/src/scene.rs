//! The skin's picture as a living scene under the window, with the window's panes as frosted
//! glass over it (ADR-0027). The core draws it on a thread of its own into a layer kept below
//! every other view (`northroom_core::scene`), so rain falls and leaves move without the shell
//! drawing anything again. The shell leaves its own frame clear over it (`hosted::ground`), says
//! where its panes are as it draws them (`pane`), and hands them over once a frame (`lay`).

use crate::hosted::{HostedView, Picture};
use crate::nr::nr_skin_picture;
use crate::svg_picture::Drawn;
use crate::theme::{Token, color};
use crate::title::Words;
use gpui::{Bounds, Pixels, Window, px};
use northroom_core::Relock;
use northroom_core::scene::title::{Act, Named};
use northroom_core::scene::{Air, Art, DEPTH_DETAIL, Pane, Pixels as Read, Stage, View};
use northroom_core::skin::{Painted, ShownScene, shown_scene};
use northroom_core::window::widgets::SPACE;
use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The space between two panes, half of it on each side of the line they share, and between a
/// pane and the window's edge.
const GAP: f32 = SPACE as f32;
const EDGE: f32 = 6.0;
/// How far a pane is drawn in from a neighbour it would touch without a scene, in points.
pub(crate) const APART: f32 = GAP / 2.0;
/// A pane's corners, and the message box's (`controls::input`).
pub const RADIUS: f32 = 12.0;
/// The picture is read at the most detail a window shows of it.
const DETAIL: u32 = 3840;

/// The scene's thread, while the skin in use has one. The reader hands it what it read.
static VIEW: Mutex<Option<Arc<View>>> = Mutex::new(None);

/// How many times a picture was asked for.
static ASKED: AtomicU64 = AtomicU64::new(0);

struct Shown {
    /// Dropped before `host`, whose layer it draws into.
    view: Arc<View>,
    host: HostedView,
    /// What it was asked to show.
    scene: ShownScene,
    /// The colour of a theme with no picture, in the first run.
    flat: Option<[u8; 3]>,
}

/// The words last drawn into the picture (`title`): which picture asked for, and the size of both.
#[derive(Clone)]
struct Lettered {
    asked: u64,
    words: Words,
    art: (u32, u32),
    window: (u32, u32),
}

static LETTERED: Mutex<Option<Lettered>> = Mutex::new(None);
/// The window's size in pixels, for letters drawn away from its thread.
static WINDOW: Mutex<(u32, u32)> = Mutex::new((0, 0));

thread_local! {
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    static PANES: RefCell<Vec<Pane>> = const { RefCell::new(Vec::new()) };
    /// Those of the last whole frame, glass or not (`last_panes`).
    static LAST: RefCell<Vec<Pane>> = const { RefCell::new(Vec::new()) };
}

/// Whether the skin in use asks for a scene and this computer draws them.
pub(crate) fn wanted() -> bool {
    let failed = SHOWN.with_borrow(|shown| shown.as_ref().is_some_and(|shown| shown.view.failed()));
    asked() && !failed
}

/// Whether the skin in use has a picture that shows as a scene. In the first run one with no
/// picture has its own colour in one, so that every theme arrives over the last the same way.
fn asked() -> bool {
    let path = crate::core::text(&nr_skin_picture());
    let shows = northroom_core::skin::is_scene(Path::new(&path));
    shows && (!path.is_empty() || crate::title::showing().is_some())
}

/// Whether the scene is up: the window's grounds are its glass, and the shell lays none.
pub fn live() -> bool {
    SHOWN.with_borrow(|shown| {
        shown
            .as_ref()
            .is_some_and(|shown| shown.view.ready() && !shown.view.failed())
    })
}

/// Starts a frame: forgets the last one's panes, and opens, changes or closes the scene as the
/// skin asks. Call once a frame, before any view draws.
pub(crate) fn begin(window: &mut Window) {
    PANES.with_borrow_mut(Vec::clear);
    if !wanted() {
        close();
        return;
    }
    let scene = shown_scene();
    let showing = crate::title::showing();
    *WINDOW.relock() = in_pixels(window);
    let ground = || in_bytes(color(Token::Ground));
    let flat = scene.painted.picture.is_none().then(ground);
    let changed = SHOWN.with_borrow(|shown| {
        let same = |shown: &Shown| shown.scene == scene && shown.flat == flat;
        !shown.as_ref().is_some_and(same)
    });
    let words = showing.filter(|_| changed);
    let words = words.map(|showing| Words::of(&showing, window));
    SHOWN.with_borrow_mut(|shown| {
        let shown = shown.get_or_insert_with(|| {
            let view = Arc::new(View::open());
            *VIEW.relock() = Some(view.clone());
            let ground = crate::theme::stated(Token::Ground);
            let rgb = [ground.r, ground.g, ground.b].map(f64::from);
            Shown {
                view,
                host: HostedView::metal_lowest(window, rgb),
                scene: Default::default(),
                flat: None,
            }
        });
        if !changed {
            return;
        }
        if words.is_some() {
            shown.view.leave();
        }
        if let Some(colour) = flat {
            lay_flat(colour, words);
        } else if shown.scene.painted == scene.painted {
            shown.view.pass(air_of(&scene));
        } else if let Some(picture) = &scene.painted.picture {
            let path = picture.to_string_lossy().into_owned();
            read(path, scene.painted.clone(), words);
        }
        shown.flat = flat;
        shown.scene = scene;
    });
}

fn in_pixels(window: &Window) -> (u32, u32) {
    let (size, scale) = (window.viewport_size(), window.scale_factor());
    let pixels = |points: Pixels| (f32::from(points) * scale).round().max(0.0) as u32;
    (pixels(size.width), pixels(size.height))
}

/// `colour` as a picture has it: blue, green, red.
fn in_bytes(colour: gpui::Hsla) -> [u8; 3] {
    let colour: gpui::Rgba = colour.into();
    [colour.b, colour.g, colour.r].map(|part| (part * 255.0).round() as u8)
}

/// Ends the scene. A view that failed stays to say so, until the skin asks for none.
fn close() {
    if asked() {
        return;
    }
    if let Some(shown) = SHOWN.with_borrow_mut(Option::take) {
        VIEW.relock().take();
        // A reader may hold the view a moment longer; without a layer it draws nothing.
        shown.view.place(std::ptr::null_mut(), Stage::default());
        drop(shown);
    }
}

fn air_of(scene: &ShownScene) -> Air {
    Air {
        moves: scene.moves.clone(),
        light: scene.light,
    }
}

/// The scene, while the picture asked for as the `asked`th is still the last: what a reader comes
/// to counts only while nothing was asked for after it.
fn view_for(asked: u64) -> Option<Arc<View>> {
    let last = ASKED.load(Ordering::Relaxed) == asked;
    VIEW.relock().clone().filter(|_| last)
}

/// `words` in a picture `art` large, for the window as it is now.
fn lettered(asked: u64, words: Option<Words>, art: (u32, u32)) -> Named {
    let window = *WINDOW.relock();
    let named = words.as_ref().map(|words| words.drawn(art, window));
    if ASKED.load(Ordering::Relaxed) == asked {
        *LETTERED.relock() = words.map(|words| Lettered {
            asked,
            words,
            art,
            window,
        });
    }
    named.unwrap_or_default()
}

/// Sets the words in the picture anew once the window has another size.
fn letter_again(window: (u32, u32)) {
    let mut lettered = LETTERED.relock();
    let Some(last) = lettered.as_mut().filter(|last| last.window != window) else {
        return;
    };
    last.window = window;
    let last = last.clone();
    std::thread::spawn(move || {
        let named = last.words.drawn(last.art, window);
        let same = *WINDOW.relock() == window;
        if let Some(view) = view_for(last.asked).filter(|_| same) {
            view.name(named);
        }
    });
}

/// A theme with no picture: its colour in one, for the first run.
fn lay_flat(colour: [u8; 3], words: Option<Words>) {
    const SIZE: (u32, u32) = (256, 144);
    let asked = ASKED.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || {
        let named = lettered(asked, words, SIZE);
        let [blue, green, red] = colour;
        let picture = Read {
            width: SIZE.0,
            height: SIZE.1,
            bgra: [blue, green, red, 255].repeat((SIZE.0 * SIZE.1) as usize),
        };
        if let Some(view) = view_for(asked) {
            view.wear(Art {
                picture,
                named,
                ..Art::default()
            });
        }
    });
}

/// The picture at `path`, its depth and the night it passes into, read on a thread of their own
/// and handed to the scene if it is still the one asked for, with `words` in it.
fn read(path: String, painted: Painted, words: Option<Words>) {
    let asked = ASKED.fetch_add(1, Ordering::Relaxed) + 1;
    let view = move || view_for(asked);
    std::thread::spawn(move || {
        let Some(picture) = pixels("skin's picture", Path::new(&path), DETAIL) else {
            if let Some(view) = view() {
                view.bare();
            }
            return;
        };
        let depth =
            (painted.depth.as_ref()).and_then(|file| pixels("skin's depth", file, DEPTH_DETAIL));
        let night = painted.night.as_ref().and_then(|file| {
            let night = pixels("skin's night", file, DETAIL)?;
            // Text is measured over the two as they pass, before they show.
            crate::backdrop::read_colours(file);
            Some(night)
        });
        let named = lettered(asked, words, (picture.width, picture.height));
        if let Some(view) = view() {
            // The sun may have moved while they were read.
            view.wear(Art {
                picture,
                depth,
                night,
                air: air_of(&shown_scene()),
                named,
            });
        }
    });
}

/// The picture in `file`, `most` pixels on its long side.
fn pixels(what: &str, file: &Path, most: u32) -> Option<Read> {
    let read = crate::backdrop::read_picture(&file.to_string_lossy(), Drawn::Long(most))
        .and_then(crate::backdrop::Picture::in_window);
    if read.is_none() {
        eprintln!("the {what} could not be read: {}", file.display());
    }
    read.map(|read| Read {
        width: read.width,
        height: read.height,
        bgra: read.bgra,
    })
}

/// `area` drawn in from its neighbours and the window's edges, as a pane of glass stands in its
/// place; `area` itself without a scene.
pub fn inset(window: &Window, area: Bounds<Pixels>) -> Bounds<Pixels> {
    inset_in(window.viewport_size(), area)
}

/// `inset`, for a window `whole` large, where a screen is placed before it is drawn.
pub fn inset_in(whole: gpui::Size<Pixels>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    if live() { drawn_in(area, whole) } else { area }
}

/// `area` as what fills it with panes of its own is given it: drawn in as a pane over a scene,
/// and without one by as much as is between panes. What is under its foot has a place of its own,
/// so the foot has the whole of what is between panes.
pub fn stood_in(whole: gpui::Size<Pixels>, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let mut stands = crate::core::inset(area, GAP, GAP);
    if live() {
        let foot = stands.bottom();
        stands = drawn_in(area, whole);
        stands.size.height = foot - stands.top();
    }
    stands
}

fn drawn_in(area: Bounds<Pixels>, whole: gpui::Size<Pixels>) -> Bounds<Pixels> {
    let by = |at_edge: bool| px(if at_edge { EDGE } else { GAP / 2.0 });
    // Layouts are rounded to whole points, so an edge is one within a point of it.
    let near = px(1.0);
    Bounds::from_corners(
        gpui::point(
            area.left() + by(area.left() < near),
            area.top() + by(area.top() < near),
        ),
        gpui::point(
            area.right() - by(area.right() > whole.width - near),
            area.bottom() - by(area.bottom() > whole.height - near),
        ),
    )
}

/// The window's title bar in `frame`, as glass: one strip from edge to edge of the window, whose
/// only edge in sight is its foot, so the panes under it are all that float.
pub fn title_bar(window: &Window, frame: Bounds<Pixels>) -> bool {
    pane(window, strip(frame), 0.0)
}

fn strip(frame: Bounds<Pixels>) -> Bounds<Pixels> {
    // Its other edges, and the light they catch, are out of the window.
    let out = px(24.0);
    // The panes under it stand as far from its foot as from the window's edges.
    let foot = frame.bottom() + px(GAP / 2.0 - EDGE);
    Bounds::from_corners(
        gpui::point(frame.left() - out, frame.top() - out),
        gpui::point(frame.right() + out, foot),
    )
}

/// A pane of glass at `frame` this frame, over those already said. Without a scene it is none,
/// and the caller draws its ground. Whether it is glass.
pub fn pane(window: &Window, frame: Bounds<Pixels>, radius: f32) -> bool {
    turned_pane(window, frame, radius, 0.0)
}

/// `pane`, with an agent at work in it by `works`, 0 to 1: the scene's rain or flakes fall in it.
pub(crate) fn pane_at_work(
    window: &Window,
    frame: Bounds<Pixels>,
    radius: f32,
    works: f32,
) -> bool {
    push(window, frame, radius, (0.0, works))
}

/// `pane`, turned about its middle by `tilt` radians clockwise.
pub fn turned_pane(window: &Window, frame: Bounds<Pixels>, radius: f32, tilt: f32) -> bool {
    push(window, frame, radius, (tilt, 0.0))
}

fn push(window: &Window, frame: Bounds<Pixels>, radius: f32, (tilt, works): (f32, f32)) -> bool {
    if crate::core::is_empty(&frame) {
        return live();
    }
    let scale = window.scale_factor();
    let pixels = |points: Pixels| f32::from(points) * scale;
    PANES.with_borrow_mut(|panes| {
        panes.push(Pane {
            x: pixels(frame.origin.x),
            y: pixels(frame.origin.y),
            width: pixels(frame.size.width),
            height: pixels(frame.size.height),
            radius: radius * scale,
            shows: 1.0,
            tilt,
            works,
        });
    });
    live()
}

/// Where the window's panes were in the frame last drawn, in its pixels and back to front,
/// whether or not they were glass: a theme without a scene has them in the same places.
pub(crate) fn last_panes() -> Vec<Pane> {
    LAST.with_borrow(Vec::clone)
}

/// Hands the scene this frame's panes and look. Call once a frame, after every view drew.
pub fn lay(window: &mut Window) {
    let area = Bounds {
        origin: Default::default(),
        size: window.viewport_size(),
    };
    let tint: gpui::Rgba = color(Token::Ground).into();
    let parts = |colour: gpui::Rgba| [colour.r, colour.g, colour.b];
    let edge = northroom_core::scene::rim(
        parts(tint),
        parts(color(Token::Foreground).into()),
        parts(color(Token::Popover).into()),
    );
    let moves = crate::nr::nr_skin_effects().motion && crate::motion::theme_moves(window);
    let scale = window.scale_factor();
    let (width, height) = in_pixels(window);
    let mut panes = PANES.with_borrow_mut(std::mem::take);
    LAST.with_borrow_mut(|last| last.clone_from(&panes));
    if !moves {
        // Rain that hangs still in the glass says nothing.
        panes.iter_mut().for_each(|pane| pane.works = 0.0);
    }
    let stage = Stage {
        width,
        height,
        scale,
        panes,
        tint: [tint.r, tint.g, tint.b, tint.a],
        edge,
        veil: color(Token::Scene).a,
        holds: northroom_core::ffi::glass_holds(),
        moves,
    };
    let view = SHOWN.with_borrow_mut(|shown| {
        let shown = shown.as_mut()?;
        let calm = !crate::title::moves();
        let act = crate::title::showing().map_or(Act::Off, |showing| showing.act);
        shown.view.play(act, calm);
        // Once the first run is over nobody sees the letters.
        if act != Act::Off {
            letter_again((width, height));
        }
        shown.host.place(area, window);
        shown.view.place(shown.host.layer(), stage);
        Some(shown.view.clone())
    });
    #[cfg(target_os = "macos")]
    crate::hosted::let_go_unplaced(window);
    let Some(view) = view else {
        return;
    };
    window.on_mouse_event(move |event: &gpui::MouseMoveEvent, _, window, _| {
        let size = window.viewport_size();
        let from_middle =
            |at: Pixels, whole: Pixels| f32::from(at) / f32::from(whole.max(px(1.0))) * 2.0 - 1.0;
        view.point(
            from_middle(event.position.x, size.width),
            from_middle(event.position.y, size.height),
        );
    });
}

/// Whether a window capture would show the scene as it is now.
pub(crate) fn settled() -> bool {
    !wanted() || SHOWN.with_borrow(|shown| shown.as_ref().is_some_and(|shown| shown.view.settled()))
}

/// The scene under a window capture, as it was last drawn.
pub(crate) fn capture() -> Option<Picture> {
    let view = SHOWN.with_borrow(|shown| Some(shown.as_ref()?.view.clone()))?;
    let frame = view.frame()?;
    let rgb = frame
        .bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[b, g, r, _]| [r, g, b])
        .collect();
    Some(Picture {
        width: frame.width,
        height: frame.height,
        rgb,
        alpha: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn panes_stand_apart_evenly_and_clear_of_the_window_s_edge() {
        let whole = size(px(1000.0), px(700.0));
        let bar = strip(Bounds::from_corners(
            point(px(0.0), px(0.0)),
            point(px(1000.0), px(42.0)),
        ));
        let side = drawn_in(
            Bounds::from_corners(point(px(0.0), px(42.0)), point(px(240.0), px(700.0))),
            whole,
        );
        let open = drawn_in(
            Bounds::from_corners(point(px(240.0), px(42.0)), point(px(1000.0), px(700.0))),
            whole,
        );
        assert!(bar.left() < px(0.0) && bar.top() < px(0.0) && bar.right() > whole.width);
        assert_eq!(open.left() - side.right(), px(GAP));
        for edge in [
            side.top() - bar.bottom(),
            side.left(),
            whole.height - side.bottom(),
            whole.width - open.right(),
        ] {
            assert_eq!(edge, px(EDGE));
        }
    }
}
