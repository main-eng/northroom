//! The skin's picture as a living scene under the window, with the window's panes as frosted
//! glass over it (ADR-0027). The core draws it on a thread of its own into a layer kept below
//! every other view (`northroom_core::scene`), so rain falls and leaves move without the shell
//! drawing anything again. The shell leaves its own frame clear over it (`hosted::ground`), says
//! where its panes are as it draws them (`pane`), and hands them over once a frame (`lay`).
//!
//! GPUI has a place under its own frame for another layer on a Mac only. On Windows and Linux the
//! same scene is read back, and the shell paints it first in its frame (`Host::Painted`), so a
//! theme looks the same there. A check has a Mac do as they do with `NR_SCENE=painted`.

use crate::hosted::{HostedView, Picture};
use crate::nr::nr_skin_picture;
use crate::svg_picture::Drawn;
use crate::theme::{Token, color};
use crate::title::Words;
use gpui::{App, Bounds, Pixels, RenderImage, Window, px};
use northroom_core::Relock;
use northroom_core::scene::title::{Act, Named};
use northroom_core::scene::{Air, Art, DEPTH_DETAIL, Pane, Pixels as Read, Pressed, Stage, View};
use northroom_core::skin::glass::Glass;
use northroom_core::skin::{Painted, ShownScene, shown_scene};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// How far a pane is from the window's edge, as a share of what is between two panes.
const TO_EDGE: f32 = 0.75;
/// How far past the window's edge a pane goes that has no rim there, in points: clear of the
/// light the rim catches and of the picture it bends.
const PAST_EDGE: f32 = 24.0;
/// The picture is read at the most detail a window shows of it.
const DETAIL: u32 = 3840;

/// The scene's thread, while the skin in use has one. The reader hands it what it read.
static VIEW: Mutex<Option<Arc<View>>> = Mutex::new(None);

/// How many times a picture was asked for.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// How the scene comes into the window.
enum Host {
    /// Into a layer of its own under GPUI's.
    Under(HostedView),
    /// Read back, and painted by the shell under all it draws: the last frame, once there is one.
    Painted(Option<Arc<RenderImage>>),
}

struct Shown {
    /// Dropped before `host`, whose layer it may draw into.
    view: Arc<View>,
    host: Host,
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

/// What a pane has of the theme's glass besides being made of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// Its corners, and what is between it and the panes it stands beside.
    Stands,
    /// Its corners: it floats over the others in a place of its own, such as a widget.
    Floats,
    /// Neither.
    Own,
}

/// A pane as it was laid, in points of the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Laid {
    pub frame: Bounds<Pixels>,
    pub radius: f32,
    pub kind: Kind,
}

impl Laid {
    /// Where it is, and its corners, in a window `whole` large whose glass is `glass`, when the
    /// window it was laid in had `was`.
    pub(crate) fn in_glass(
        &self,
        whole: gpui::Size<Pixels>,
        was: &Glass,
        glass: &Glass,
    ) -> (Bounds<Pixels>, f32) {
        let (gap, corners) = (glass.spacing as f32, glass.corners as f32);
        match self.kind {
            Kind::Own => (self.frame, self.radius),
            Kind::Floats => (self.frame, corners),
            Kind::Stands => {
                let at = apart_by(self.frame, whole, was.spacing as f32, gap);
                (
                    run_out(at, whole, gap),
                    if gap > 0.0 { corners } else { 0.0 },
                )
            }
        }
    }
}

thread_local! {
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
    static PANES: RefCell<Vec<Pane>> = const { RefCell::new(Vec::new()) };
    /// The same panes as they were laid, glass or not.
    static LAID: RefCell<Vec<Laid>> = const { RefCell::new(Vec::new()) };
    /// Those of the last whole frame (`last_laid`).
    static LAST: RefCell<Vec<Laid>> = const { RefCell::new(Vec::new()) };
    /// This frame is drawn without the scene (`bared`).
    static BARE: Cell<bool> = const { Cell::new(false) };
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
        shown.as_ref().is_some_and(|shown| {
            let there = !matches!(shown.host, Host::Painted(None));
            there && shown.view.ready() && !shown.view.failed()
        })
    })
}

/// Whether the shell paints the scene itself.
fn paints() -> bool {
    !cfg!(target_os = "macos") || northroom_core::script::get().paints_scene
}

/// The glass of the theme in use, as its maker made it and the person changed it.
fn glass() -> Glass {
    crate::nr::nr_skin_effects().glass
}

/// The corners of what floats over a skin's picture, such as a widget. They are as round without
/// a scene, in a theme that has no glass to say.
pub fn corners() -> f32 {
    glass().corners as f32
}

/// The corners of a pane that stands in the window beside others: panes that touch have none.
pub fn standing_corners() -> f32 {
    let glass = glass();
    if glass.spacing > 0.0 {
        glass.corners as f32
    } else {
        0.0
    }
}

/// Starts a frame: forgets the last one's panes, and opens, changes or closes the scene as the
/// skin asks. Call once a frame, before any view draws.
pub(crate) fn begin(window: &mut Window) {
    PANES.with_borrow_mut(Vec::clear);
    LAID.with_borrow_mut(Vec::clear);
    if !wanted() {
        close(window);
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
        let shown = shown.get_or_insert_with(|| open(window));
        shown.follow(window);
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

fn open(window: &mut Window) -> Shown {
    let (view, host) = if paints() {
        let view = View::open(Some(crate::wake::wake));
        (view, Host::Painted(None))
    } else {
        let ground = crate::theme::stated(Token::Ground);
        let rgb = [ground.r, ground.g, ground.b].map(f64::from);
        let under = HostedView::metal_lowest(window, rgb);
        (View::open(None), Host::Under(under))
    };
    let view = Arc::new(view);
    *VIEW.relock() = Some(view.clone());
    Shown {
        view,
        host,
        scene: Default::default(),
        flat: None,
    }
}

impl Shown {
    /// Takes the frame drawn since the last one, where the shell paints them.
    fn follow(&mut self, window: &mut Window) {
        let Host::Painted(last) = &mut self.host else {
            return;
        };
        let Some(frame) = self.view.take() else {
            return;
        };
        // Its pixels are in the window's colours already.
        let pixels = image::ImageBuffer::from_raw(frame.width, frame.height, frame.bgra);
        let Some(pixels) = pixels else {
            return;
        };
        let image = Arc::new(RenderImage::new([image::Frame::new(pixels)]));
        match last.replace(image) {
            Some(was) => {
                let _ = window.drop_image(was);
            }
            // This frame was laid out before there was glass to stand clear of (`live`), and a
            // scene that keeps still draws no other.
            None => crate::wake::wake(),
        }
    }

    /// Leaves nothing of it in the window's atlas.
    fn end(self, window: &mut Window) {
        if let Host::Painted(Some(last)) = self.host {
            let _ = window.drop_image(last);
        }
    }
}

/// Has the window draw a frame with nothing under what stands on the glass, for `read` to read
/// back: as every frame is where the scene is in a layer of its own.
pub fn bared(window: &mut Window, cx: &mut App, read: impl FnOnce(&mut Window, &mut App)) {
    BARE.with(|bare| bare.set(true));
    window.refresh();
    window.draw(cx).clear(cx);
    read(window, cx);
    BARE.with(|bare| bare.set(false));
    window.refresh();
}

/// Paints the scene over `area`, the window, where the shell does, except where a hole was cut
/// this frame. A window whose size just changed has the last frame drawn to it until the next.
pub(crate) fn paint(window: &mut Window, area: Bounds<Pixels>) {
    if BARE.with(Cell::get) {
        return;
    }
    let image = SHOWN.with_borrow(|shown| match &shown.as_ref()?.host {
        Host::Painted(image) => image.clone(),
        Host::Under(_) => None,
    });
    let Some(image) = image else {
        return;
    };
    for part in crate::hosted::around(area) {
        let _ = window.paint_image(part, area, Default::default(), image.clone(), 0, false);
    }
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
fn close(window: &mut Window) {
    if asked() {
        return;
    }
    if let Some(shown) = SHOWN.with_borrow_mut(Option::take) {
        VIEW.relock().take();
        // A reader may hold the view a moment longer; without a layer it draws nothing.
        shown.view.place(std::ptr::null_mut(), Stage::default());
        shown.end(window);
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
    if live() {
        drawn_in(area, whole, glass().spacing as f32)
    } else {
        area
    }
}

/// `area`, which is under the title bar, out to the panes it stands between: all that is free there
/// for what has a space of its own round it, whatever the theme has between its panes.
pub fn free_in(area: Bounds<Pixels>) -> Bounds<Pixels> {
    if live() {
        out_to_panes(area, glass().spacing as f32)
    } else {
        area
    }
}

/// `area` out to the title bar over it and to the pane at its left, unless that is the window's
/// edge, when `gap` is between panes.
fn out_to_panes(area: Bounds<Pixels>, gap: f32) -> Bounds<Pixels> {
    let beside = if area.left() < px(1.0) {
        0.0
    } else {
        gap / 2.0
    };
    let bar = strip(
        Bounds::from_corners(gpui::point(area.left(), px(0.0)), area.top_right()),
        gap,
    );
    Bounds::from_corners(
        gpui::point(area.left() - px(beside), bar.bottom()),
        area.bottom_right(),
    )
}

/// `area` drawn in from its neighbours by half of the `gap` between two panes, and from the edges
/// of a window `whole` large.
fn drawn_in(area: Bounds<Pixels>, whole: gpui::Size<Pixels>, gap: f32) -> Bounds<Pixels> {
    apart_by(area, whole, 0.0, gap)
}

/// `area`, which stands in a window `whole` large with `was` between its panes, as it stands when
/// `gap` is between them.
fn apart_by(area: Bounds<Pixels>, whole: gpui::Size<Pixels>, was: f32, gap: f32) -> Bounds<Pixels> {
    let by = |at_edge: bool| px((gap - was) * if at_edge { TO_EDGE } else { 0.5 });
    // Layouts are rounded to whole points, so an edge is one within a point of it.
    let near = px(was * TO_EDGE + 1.0);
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
    pane(window, strip(frame, glass().spacing as f32), 0.0)
}

fn strip(frame: Bounds<Pixels>, gap: f32) -> Bounds<Pixels> {
    // Its other edges, and the light they catch, are out of the window.
    let out = px(PAST_EDGE);
    // The panes under it stand as far from its foot as from the window's edges.
    let foot = frame.bottom() + px(gap * (0.5 - TO_EDGE));
    Bounds::from_corners(
        gpui::point(frame.left() - out, frame.top() - out),
        gpui::point(frame.right() + out, foot),
    )
}

/// The pane that stands in `area` beside the window's others, and where it is.
pub fn stand(window: &Window, area: Bounds<Pixels>) -> Bounds<Pixels> {
    let stands = inset(window, area);
    standing_pane(window, stands);
    stands
}

/// `stand`, of a pane already drawn in to `frame`.
pub fn standing_pane(window: &Window, frame: Bounds<Pixels>) -> bool {
    let gap = glass().spacing as f32;
    let whole = window.viewport_size();
    let radius = standing_corners();
    laid(frame, radius, Kind::Stands);
    push(window, run_out(frame, whole, gap), radius, (0.0, 0.0))
}

/// `frame`, past the edges it touches of a window `whole` large when nothing is to be between them:
/// a rim along the window's edge would frame it.
fn run_out(frame: Bounds<Pixels>, whole: gpui::Size<Pixels>, gap: f32) -> Bounds<Pixels> {
    if gap > 0.0 || crate::core::is_empty(&frame) {
        return frame;
    }
    let near = px(1.0);
    let by = |at_edge: bool| px(if at_edge { PAST_EDGE } else { 0.0 });
    Bounds::from_corners(
        gpui::point(frame.left() - by(frame.left() < near), frame.top()),
        gpui::point(
            frame.right() + by(frame.right() > whole.width - near),
            frame.bottom() + by(frame.bottom() > whole.height - near),
        ),
    )
}

/// A pane of glass at `frame` this frame, over those already said. Without a scene it is none,
/// and the caller draws its ground. Whether it is glass.
pub fn pane(window: &Window, frame: Bounds<Pixels>, radius: f32) -> bool {
    laid(frame, radius, Kind::Own);
    push(window, frame, radius, (0.0, 0.0))
}

/// `pane`, with an agent at work in it by `works`, 0 to 1: the scene's rain or flakes fall in it.
pub(crate) fn pane_at_work(
    window: &Window,
    frame: Bounds<Pixels>,
    radius: f32,
    works: f32,
) -> bool {
    laid(frame, radius, Kind::Own);
    push(window, frame, radius, (0.0, works))
}

/// A pane that floats over the window's others with the theme's corners (`corners`), turned about
/// its middle by `tilt` radians clockwise.
pub fn floating_pane(window: &Window, frame: Bounds<Pixels>, tilt: f32) -> bool {
    let radius = corners();
    laid(frame, radius, Kind::Floats);
    push(window, frame, radius, (tilt, 0.0))
}

/// Keeps what the themes' tiles lay the pane by (`last_laid`).
fn laid(frame: Bounds<Pixels>, radius: f32, kind: Kind) {
    if crate::core::is_empty(&frame) {
        return;
    }
    let pane = Laid {
        frame,
        radius,
        kind,
    };
    LAID.with_borrow_mut(|laid| laid.push(pane));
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

/// The window's panes in the frame last drawn, back to front, whether or not they were glass, and
/// the glass they were laid by: without a scene they are in the same places, and none apart.
pub(crate) fn last_laid() -> (Vec<Laid>, Glass) {
    let mut by = glass();
    if !live() {
        by.spacing = 0.0;
    }
    (LAST.with_borrow(Vec::clone), by)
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
    LAST.with_borrow_mut(|last| *last = LAID.with_borrow_mut(std::mem::take));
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
        glass: Pressed::from(&glass()),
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
        let layer = match &mut shown.host {
            Host::Under(host) => {
                host.place(area, window);
                host.layer()
            }
            Host::Painted(_) => std::ptr::null_mut(),
        };
        shown.view.place(layer, stage);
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

/// The scene under a window capture, as it was last drawn; none where it is in the window's own
/// frame.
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

    const WHOLE: gpui::Size<Pixels> = size(px(1000.0), px(700.0));

    fn area(left: f32, top: f32, right: f32, foot: f32) -> Bounds<Pixels> {
        Bounds::from_corners(point(px(left), px(top)), point(px(right), px(foot)))
    }

    #[test]
    fn panes_stand_apart_evenly_and_clear_of_the_window_s_edge() {
        for gap in [0.0, 8.0, 24.0] {
            let bar = strip(area(0.0, 0.0, 1000.0, 42.0), gap);
            let side = drawn_in(area(0.0, 42.0, 240.0, 700.0), WHOLE, gap);
            let open = drawn_in(area(240.0, 42.0, 1000.0, 700.0), WHOLE, gap);
            assert!(bar.left() < px(0.0) && bar.top() < px(0.0) && bar.right() > WHOLE.width);
            assert_eq!(open.left() - side.right(), px(gap));
            for edge in [
                side.top() - bar.bottom(),
                side.left(),
                WHOLE.height - side.bottom(),
                WHOLE.width - open.right(),
            ] {
                assert_eq!(edge, px(gap * TO_EDGE));
            }
        }
    }

    #[test]
    fn what_is_free_between_panes_ends_where_they_do() {
        for gap in [0.0, 8.0, 24.0] {
            let bar = strip(area(0.0, 0.0, 1000.0, 42.0), gap);
            let side = drawn_in(area(0.0, 42.0, 240.0, 700.0), WHOLE, gap);
            let beside = area(240.0, 42.0, 1000.0, 600.0);
            let free = out_to_panes(beside, gap);
            assert_eq!((free.left(), free.top()), (side.right(), bar.bottom()));
            assert_eq!(free.bottom_right(), beside.bottom_right());
            let alone = out_to_panes(area(0.0, 42.0, 1000.0, 600.0), gap);
            assert_eq!(alone.left(), px(0.0), "the sidebar is put away");
        }
    }

    #[test]
    fn panes_that_touch_leave_no_rim_at_the_window_s_edge() {
        let side = area(0.0, 42.0, 240.0, 700.0);
        assert_eq!(run_out(side, WHOLE, 8.0), side, "apart, it has its rim");
        let out = run_out(side, WHOLE, 0.0);
        assert!(out.left() < px(0.0) && out.bottom() > WHOLE.height);
        assert_eq!((out.top(), out.right()), (side.top(), side.right()));
    }

    #[test]
    fn a_pane_laid_in_one_theme_s_glass_stands_as_another_s_would_have_it() {
        let place = area(0.0, 42.0, 240.0, 700.0);
        let glass = |spacing, corners| Glass {
            spacing,
            corners,
            ..Glass::PLAIN
        };
        for was in [0.0, 8.0, 24.0] {
            let pane = |kind| Laid {
                frame: drawn_in(place, WHOLE, was),
                radius: 12.0,
                kind,
            };
            let stands = pane(Kind::Stands);
            assert_eq!(
                stands.in_glass(WHOLE, &glass(f64::from(was), 12.0), &glass(16.0, 20.0)),
                (drawn_in(place, WHOLE, 16.0), 20.0)
            );
            let (touching, corners) =
                stands.in_glass(WHOLE, &glass(f64::from(was), 12.0), &glass(0.0, 20.0));
            assert_eq!((touching, corners), (run_out(place, WHOLE, 0.0), 0.0));
            let floats = pane(Kind::Floats);
            assert_eq!(
                floats.in_glass(WHOLE, &glass(f64::from(was), 12.0), &glass(0.0, 20.0)),
                (floats.frame, 20.0)
            );
            let own = pane(Kind::Own);
            assert_eq!(
                own.in_glass(WHOLE, &glass(f64::from(was), 12.0), &glass(0.0, 20.0)),
                (own.frame, 12.0)
            );
        }
    }
}
