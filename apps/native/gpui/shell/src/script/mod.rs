//! Runs a check's script. The core parses `NR_DO` and runs its own steps (`core/src/script.rs`);
//! steps that need the window are handed to the shell as they come due.
//!
//! `table` maps each step's route (its kind, or its event for events) to a handler. Steps every
//! window handles the same way (synthetic input, snapshots, keys, menu frames, state lines) live
//! in `events`; a screen registers its own steps in its module's `register` and is listed in
//! `table`. A step with no handler ends the run at once with `gpui\tnot supported yet`, so an
//! unsupported check neither hangs nor reads as a failure.
//!
//! With `NR_STEPS_TIMED` set, each step also says how many milliseconds passed until the window
//! was drawn after it.

pub mod events;
pub mod probe;
pub mod record;

use crate::workspace::Workspace;
use gpui::{App, AppContext, AsyncApp, Modifiers, Pixels, Point, Window, WindowHandle, point, px};
use kit::core::text;
use kit::nr::*;
use std::time::{Duration, Instant};

/// An owned copy of the core's `NrScriptStep`.
#[derive(Clone, Debug)]
pub struct Step {
    pub kind: NrScriptKind,
    pub event: NrScriptEvent,
    pub sync: bool,
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
    pub modifiers: u32,
    pub key: NrKey,
    pub number: i64,
    pub alone: bool,
    pub text: String,
    pub name: String,
}

impl Step {
    pub fn of(step: &NrScriptStep) -> Self {
        Self {
            kind: step.kind,
            event: step.event,
            sync: step.sync,
            x: step.x,
            y: step.y,
            dx: step.dx,
            dy: step.dy,
            modifiers: step.modifiers,
            key: step.key,
            number: step.number,
            alone: step.alone,
            text: text(&step.text),
            name: text(&step.name),
        }
    }

    pub fn at(&self) -> Point<Pixels> {
        point(px(self.x as f32), px(self.y as f32))
    }

    /// The modifier keys the step holds (`NR_HELD_*`).
    pub fn held(&self) -> Modifiers {
        Modifiers {
            shift: self.modifiers & NR_HELD_SHIFT != 0,
            alt: self.modifiers & NR_HELD_OPTION != 0,
            control: self.modifiers & NR_HELD_CONTROL != 0,
            platform: self.modifiers & NR_HELD_COMMAND != 0,
            function: false,
        }
    }
}

/// How a step finds its handler: events by event, everything else by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Kind(NrScriptKind),
    Event(NrScriptEvent),
}

impl Route {
    fn of(step: &Step) -> Self {
        if step.kind == NrScriptKind::Event {
            Self::Event(step.event)
        } else {
            Self::Kind(step.kind)
        }
    }
}

/// The synthetic pointer a check's events move.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    pub at: Point<Pixels>,
    /// The left button is held between `down` and `up`, so moves in between are drags.
    pub down: bool,
    /// AppKit gets an up only if it also got the down. A divider can be released over a page.
    #[cfg(target_os = "macos")]
    posted: bool,
}

/// What a handler returns to the runner.
pub enum Answer {
    Done,
    /// Save a snapshot to `path`. `whole` includes overlays (menus, tooltips, a drag's chip).
    Picture {
        path: String,
        whole: bool,
    },
    /// Run another step now, such as an `at:` step's event aimed at the row's position.
    Then(Step),
}

/// Performs a step in the window; get the workspace with `workspace(window)`. Dispatched events
/// go through the window as a user's would.
pub type Handler = fn(&Step, &mut Pointer, &mut Window, &mut App) -> Answer;

/// The steps the shell handles, one handler per route.
#[derive(Default)]
pub struct Table {
    routes: Vec<(Route, Handler)>,
}

impl Table {
    /// Registers `handler` for `route`. Panics if the route already has one.
    pub fn answer(&mut self, route: Route, handler: Handler) {
        assert!(self.find(route).is_none(), "two handlers answer {route:?}");
        self.routes.push((route, handler));
    }

    fn find(&self, route: Route) -> Option<Handler> {
        self.routes
            .iter()
            .find(|(answered, _)| *answered == route)
            .map(|(_, handler)| *handler)
    }
}

/// All handlers: the window's, then each screen's.
fn table() -> Table {
    let mut table = Table::default();
    events::register(&mut table);
    record::register(&mut table);
    crate::screens::html::register(&mut table);
    crate::screens::title_bar::register(&mut table);
    crate::menu_bar::register(&mut table);
    crate::screens::preview::register(&mut table);
    crate::screens::page::register(&mut table);
    crate::screens::terminal::register(&mut table);
    #[cfg(target_os = "macos")]
    crate::screens::web::register(&mut table);
    table
}

pub fn workspace(window: &Window) -> gpui::Entity<Workspace> {
    window
        .root::<Workspace>()
        .flatten()
        .expect("the window shows the workspace")
}

/// Runs the check's script, if there is one, to the end.
pub fn run(handle: WindowHandle<Workspace>, cx: &mut App) {
    let table = table();
    cx.spawn(async move |cx| {
        // Let the window draw before the first step.
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
        let mut pointer = Pointer::default();
        loop {
            let next = nr_script_next(kit::motion::now());
            let (over, delay) = (next.over, next.delay_ms);
            let step = Step::of(&next);
            if !perform(&table, handle, step, &mut pointer, cx).await {
                cx.update(|cx| cx.quit());
                break;
            }
            if over {
                break;
            }
            wait_for_frame(handle, delay, cx).await;
        }
    })
    .detach();
}

/// A background window can miss every display tick during a scripted pause.
/// Attach new views before the next step tries to use them, such as when
/// pasting into a terminal that is attached during draw.
async fn wait_for_frame(handle: WindowHandle<Workspace>, delay: u32, cx: &mut AsyncApp) {
    cx.background_executor()
        .timer(Duration::from_millis(u64::from(delay)))
        .await;
    if delay > 0 && nr_script_run().scripted {
        let _ = cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx));
    }
}

/// Performs `step`. Returns false when the run ends: the step is unsupported or the window is
/// gone.
async fn perform(
    table: &Table,
    handle: WindowHandle<Workspace>,
    step: Step,
    pointer: &mut Pointer,
    cx: &mut AsyncApp,
) -> bool {
    let sync = step.sync;
    let (began, asked) = (Instant::now(), Route::of(&step));
    let mut due = Some(step);
    while let Some(step) = due.take() {
        if step.kind == NrScriptKind::Nothing {
            break;
        }
        let route = Route::of(&step);
        let Some(handler) = table.find(route) else {
            say_unsupported(route, &step);
            return false;
        };
        let Ok(answer) = cx.update_window(handle.into(), |_, window, cx| {
            handler(&step, pointer, window, cx)
        }) else {
            return false;
        };
        match answer {
            Answer::Done => {}
            Answer::Picture { path, whole } => picture(handle, &path, whole, cx).await,
            Answer::Then(next) => due = Some(next),
        }
    }
    if sync {
        let _ = handle.update(cx, |workspace, window, cx| workspace.changed(window, cx));
    }
    if std::env::var_os("NR_STEPS_TIMED").is_some() {
        let _ = cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx));
        let took = began.elapsed().as_secs_f64() * 1000.0;
        eprintln!("gpui\ttook\t{took:.1}\t{asked:?}");
    }
    true
}

/// Reports that `step` is unsupported, which ends the run.
fn say_unsupported(route: Route, step: &Step) {
    let gap = if step.name.is_empty() || step.text.is_empty() {
        ""
    } else {
        " "
    };
    eprintln!(
        "gpui\tnot supported yet: {route:?} {}{gap}{} (the run ends here)",
        step.name, step.text
    );
}

/// Longest a snapshot waits for hosted views to render at their current size
/// (`kit::hosted::holes_shown`).
const HOSTED_PICTURE_WAIT: Duration = Duration::from_secs(2);

/// Longest a snapshot waits for the core to draw the pictures of the open deck.
const DECK_PICTURE_WAIT: Duration = Duration::from_secs(5);

/// The web view a check's picture of the window takes the pixels of: a live page's or a web
/// page's.
#[cfg(all(target_os = "macos", feature = "pictures"))]
#[derive(Clone)]
enum Hosted {
    Html(std::rc::Rc<webhost::HtmlPage>),
    Web(webhost::WebTab),
}

#[cfg(all(target_os = "macos", feature = "pictures"))]
impl Hosted {
    /// All the live pages in this frame, including the widgets beside a web tab.
    fn shown(window: &Window, cx: &App) -> Vec<(Self, gpui::Bounds<Pixels>)> {
        if crate::screens::preview::filling_screen(cx).is_some() {
            return Vec::new();
        }
        let web =
            crate::screens::web::viewport(window, cx).map(|(page, frame)| (Self::Web(page), frame));
        crate::screens::html::viewports(window, cx)
            .into_iter()
            .map(|(page, frame)| (Self::Html(page), frame))
            .chain(web)
            .collect()
    }

    fn snapshot(&self) -> webhost::run::Promise<Option<webhost::Picture>> {
        match self {
            Self::Html(page) => page.snapshot(),
            Self::Web(page) => page.snapshot(),
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Html(one), Self::Html(other)) => std::rc::Rc::ptr_eq(one, other),
            (Self::Web(one), Self::Web(other)) => one.same(other),
            _ => false,
        }
    }
}

/// Capture the web view just before drawing the frame. A hidden or stalled
/// page must never hold the script open indefinitely.
#[cfg(all(target_os = "macos", feature = "pictures"))]
async fn web_pictures(
    handle: WindowHandle<Workspace>,
    cx: &mut AsyncApp,
) -> Vec<(Hosted, kit::hosted::Picture)> {
    let views = cx
        .update_window(handle.into(), |_, window, cx| Hosted::shown(window, cx))
        .unwrap_or_default();
    let pictures = views.into_iter().map(|(page, _)| web_picture(page, cx));
    futures::future::join_all(pictures)
        .await
        .into_iter()
        .flatten()
        .collect()
}

#[cfg(all(target_os = "macos", feature = "pictures"))]
async fn web_picture(page: Hosted, cx: &AsyncApp) -> Option<(Hosted, kit::hosted::Picture)> {
    use futures::future::{Either, select};
    let deadline = cx.background_executor().timer(HOSTED_PICTURE_WAIT);
    let Either::Left((Some(pixels), _)) = select(page.snapshot(), deadline).await else {
        eprintln!("gpui\tno picture of the web view");
        return None;
    };
    let mut rgb = Vec::with_capacity(pixels.rgba.len() / 4 * 3);
    let mut alpha = Vec::with_capacity(pixels.rgba.len() / 4);
    for &[r, g, b, a] in pixels.rgba.as_chunks::<4>().0 {
        rgb.extend([r, g, b]);
        alpha.push(a);
    }
    Some((
        page,
        kit::hosted::Picture {
            width: pixels.width,
            height: pixels.height,
            rgb,
            alpha: Some(alpha),
        },
    ))
}

/// Saves a snapshot of the window. Draws the frame here because GPUI only draws on display
/// refresh while the window is uncovered, and a check's window often isn't.
async fn picture(handle: WindowHandle<Workspace>, path: &str, whole: bool, cx: &mut AsyncApp) {
    let _ = handle.update(cx, |workspace, window, cx| {
        workspace.changed(window, cx);
        workspace.picture_whole = whole;
    });
    // The first draw requests its thumbnails. Wait up to 1 s for them, as a user would see
    // them arrive.
    let _ = cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx));
    // Pages the core draws off the UI thread (a PDF's) come first, then their files load as
    // thumbnails on the next draw.
    let deadline = Instant::now() + DECK_PICTURE_WAIT;
    if northroom_core::deck::ffi::drawing() {
        while northroom_core::deck::ffi::drawing() && Instant::now() < deadline {
            cx.background_executor()
                .timer(Duration::from_millis(10))
                .await;
        }
        let _ = cx.update_window(handle.into(), |_, window, cx| window.draw(cx).clear(cx));
    }
    let deadline = Instant::now() + Duration::from_secs(1);
    while kit::lists::thumbs::reading() > 0 && Instant::now() < deadline {
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    // Hosted views drawn on their own threads (the core's preview) lag a moment behind a
    // resize, so also wait for them to match their size.
    let deadline = Instant::now() + HOSTED_PICTURE_WAIT;
    while !kit::hosted::holes_shown() && Instant::now() < deadline {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    // On Linux the snapshot is the on-screen frame (`platform::save_window_picture`), so redraw
    // and allow a few frames to present.
    #[cfg(target_os = "linux")]
    {
        let _ = cx.update_window(handle.into(), |_, window, _| window.refresh());
        cx.background_executor()
            .timer(Duration::from_millis(250))
            .await;
    }
    #[cfg(all(target_os = "macos", feature = "pictures"))]
    let web = web_pictures(handle, cx).await;
    let path = path.to_owned();
    let _ = cx.update_window(handle.into(), move |_, window, cx| {
        window.draw(cx).clear(cx);
        // The user could have switched tabs while WebKit was taking the picture.
        #[cfg(all(target_os = "macos", feature = "pictures"))]
        let web = {
            let shown = Hosted::shown(window, cx);
            web.into_iter()
                .filter_map(|(page, picture)| {
                    let (_, frame) = shown.iter().find(|(other, _)| page.same(other))?;
                    Some((*frame, picture))
                })
                .collect()
        };
        save(
            window,
            &path,
            #[cfg(all(target_os = "macos", feature = "pictures"))]
            web,
        );
    });
    let _ = handle.update(cx, |workspace, _, cx| {
        workspace.picture_whole = true;
        cx.notify();
    });
}

#[cfg(target_os = "linux")]
fn save(window: &mut Window, path: &str) {
    if let Err(error) = kit::platform::save_window_picture(window, path) {
        eprintln!("gpui\tthe picture {path} was not saved: {error}");
    }
}

#[cfg(all(feature = "pictures", not(target_os = "linux")))]
fn save(
    window: &mut Window,
    path: &str,
    #[cfg(target_os = "macos")] web: Vec<(gpui::Bounds<Pixels>, kit::hosted::Picture)>,
) {
    match window.render_to_image() {
        Ok(mut image) => {
            // Paint native hosted views into their holes.
            kit::hosted::fill_holes(&mut image, window.scale_factor());
            #[cfg(target_os = "macos")]
            for (frame, picture) in web {
                kit::hosted::lay_under(&mut image, window.scale_factor(), frame, &picture);
            }
            kit::hosted::lay_scene_under(&mut image, window.scale_factor());
            if let Err(error) = kit::display::save(&image, path) {
                eprintln!("gpui\tthe picture {path} was not saved: {error}");
            }
        }
        Err(error) => eprintln!("gpui\tno picture of the window: {error}"),
    }
}

#[cfg(all(not(feature = "pictures"), not(target_os = "linux")))]
fn save(_: &mut Window, path: &str) {
    eprintln!("gpui\tbuilt without pictures: {path} was not saved");
}
