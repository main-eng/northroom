//! An HTML file on the drive, run as a live page. It runs beside the sidebar, or fills the
//! tab when the sidebar is put away. Only its own folder is served and the network is closed
//! (`webhost::HtmlPage`). When the file, or a folder file the page read, changes on disk, the
//! page reloads (the core's `page::watch`). A database the page queried (`window.__nr.sql`) is
//! different: when something else changes it, the page stays and is notified.
//!
//! The page opens where its tab left it and comes back there when it reloads (`Scrolled`).
//!
//! The web view sits under the window's GPUI view (`kit::hosted`), which leaves a hole for it.
//! Presses, drags and scrolls GPUI receives over the hole are forwarded (`kit::hosted_input`),
//! and the pressed view takes the keys. AppKit sends it every key, and keys the page ignores
//! reach the menu bar (`keys`). Off macOS the web view is offscreen: this view draws its
//! snapshots and forwards input (`drawn`). Switching files keeps the last visible page in place
//! until the new one has loaded and restored its scroll position.

use super::fault_notice::{Answer as Told, FaultNotice};
#[cfg(target_os = "macos")]
use super::on_bubble;
use super::{Ask, Screen};
use crate::script::probe::Probe;
use crate::script::{Answer, Pointer, Route, Step, Table, workspace};
use gpui::{
    AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Context, Entity, EventEmitter, FocusHandle,
    Hitbox, HitboxBehavior, InteractiveElement, IntoElement, ParentElement, Pixels, Render, Styled,
    Subscription, Task, Window, canvas,
};
#[cfg(target_os = "macos")]
use gpui::{MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollEvent};
use kit::controls::{at_window_frames, placed};
use kit::core::c;
#[cfg(target_os = "macos")]
use kit::hosted_input::Forward;
use kit::nr::*;
use northroom_core::app_ffi::{PageSaid, html_page_said};
use northroom_core::columns::PageIn;
use northroom_core::page::faults::{self, Faults, Shown};
use northroom_core::window::widgets::Background;
use std::cell::Cell;
#[cfg(target_os = "macos")]
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use webhost::HtmlPage;

/// How often a shown page is asked how far down it is scrolled: the web view scrolls it out of
/// the window's sight, by wheel, keys or its own script.
const READ_SCROLL: Duration = Duration::from_millis(500);

/// How long after a press or a key in a page it may open a file (`window.__nr.open`), as long as a
/// browser lets a page act on one.
const ACTS_WITHIN: Duration = Duration::from_secs(5);

/// How far past its frame the window is left clear for a page that is turned or lifted.
const CARRIED_PAST: f32 = 10.0;

/// How far down the page is scrolled, kept with the tab that shows it (`kept_scroll`): it loads
/// there, and each reload of the file comes back there.
struct Scrolled {
    /// In the page's pixels, which are points.
    at: Cell<f64>,
    /// The page has loaded and been scrolled there, so what it reads is the person's doing.
    settled: Cell<bool>,
}

pub struct Html {
    frame: Bounds<Pixels>,
    focus: FocusHandle,
    page: Rc<HtmlPage>,
    /// The core's id for this page.
    id: u64,
    scrolled: Rc<Scrolled>,
    showing: Showing,
    /// How a pinned page stands while the widgets are moved by hand.
    carried: Carried,
    /// What the person did in the page. The page can't say so itself: its scripts can post what
    /// they like.
    acted: Rc<Acts>,
    opening: Option<Task<()>>,
    failed: Option<String>,
    /// What went wrong in the page, and the notice of it while there is anything to say.
    faults: Faults,
    notice: Option<(Entity<FaultNotice>, Subscription)>,
    #[cfg(target_os = "macos")]
    stack: Stack,
    #[cfg(not(target_os = "macos"))]
    drawn: drawn::Drawn,
    #[cfg(target_os = "macos")]
    forward: Forward,
}

/// A pin has its own web view. Only a tab may read or update the active tab's scroll.
pub enum Place {
    Tab(Option<Entity<Html>>),
    Widget,
}

/// How a pinned page stands while the widgets are moved by hand, or Home's pages turned
/// (`Widgets`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carried {
    pub stance: kit::hosted::Stance,
    /// Where the page may show, while it is partly out of Home.
    pub within: Option<Bounds<Pixels>>,
    /// The person holds it over the others, so nothing of them may show through it.
    pub lifted: bool,
}

impl Carried {
    pub const REST: Self = Self {
        stance: kit::hosted::Stance::REST,
        within: None,
        lifted: false,
    };
}

/// Has the page let go of the press it was given, once that press turned out to pick up the
/// whole widget: the release that is still to come would press the button under it.
const LET_GO: &str = "(() => { const kinds = ['pointerup', 'mouseup', 'click'];\
    const stop = (event) => { event.stopImmediatePropagation(); event.preventDefault();\
        if (event.type === 'mouseup') setTimeout(() => kinds.forEach((kind) => removeEventListener(kind, stop, true)), 0) };\
    kinds.forEach((kind) => addEventListener(kind, stop, true));\
    document.dispatchEvent(new PointerEvent('pointercancel', { bubbles: true }));\
    getSelection()?.removeAllRanges(); return null })()";

enum Showing {
    Tab {
        _reading: Task<()>,
    },
    Widget {
        /// The theme the page was last told, and whether it was over the skin's glass.
        skin: Option<(u64, bool)>,
        /// What the person has it stand on.
        background: Background,
    },
}

impl Html {
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub fn new(path: &str, place: Place, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = Rc::new(HtmlPage::new(Path::new(path)));
        let named = c(path);
        // SAFETY: a NUL-terminated path.
        let id = unsafe { nr_html_page_open(named.as_ptr()) };
        let woken = cx.weak_entity();
        let async_cx = cx.to_async();
        let (previous, at, showing) = match place {
            Place::Tab(previous) => (
                previous,
                nr_opened_scroll(),
                Showing::Tab {
                    _reading: cx.spawn(async move |html, cx| read_scroll(html, cx).await),
                },
            ),
            Place::Widget => (
                None,
                0.0,
                Showing::Widget {
                    skin: None,
                    background: Background::default(),
                },
            ),
        };
        let scrolled = Rc::new(Scrolled {
            at: Cell::new(at),
            settled: Cell::new(false),
        });
        page.on_loaded(move |failure| {
            let _ = woken.update(&mut async_cx.clone(), |html, cx| html.loaded(failure, cx));
        });
        let (woken, async_cx) = (cx.weak_entity(), cx.to_async());
        let shown = match showing {
            Showing::Tab { .. } => PageIn::Tab,
            Showing::Widget { .. } => PageIn::Widget,
        };
        let focus = cx.focus_handle();
        let acted = Rc::<Acts>::default();
        let file = PathBuf::from(path);
        let (did, holds, shown_in) = (acted.clone(), focus.clone(), window.window_handle());
        page.on_said(move |message| {
            #[cfg(not(target_os = "macos"))]
            if let Some(asked) = northroom_core::page::host::asks_for_menu(message) {
                let _ = shown_in.update(&mut async_cx.clone(), |_, window, cx| {
                    let _ = woken.update(cx, |html, cx| html.open_menu(asked, window, cx));
                });
                return;
            }
            let typed = typed_in(&holds, shown_in, &async_cx);
            let acted = [did.since(), typed].into_iter().flatten().min();
            let _ = woken.update(&mut async_cx.clone(), |html, cx| {
                html.hear(message, acted, cx);
            });
            if northroom_core::page::host::asks_to_open(message).is_none()
                || (!did.spent() && typed.is_none_or(|ago| ago >= ACTS_WITHIN))
            {
                return;
            }
            let said = html_page_said(&file, message, shown);
            let _ = woken.update(&mut async_cx.clone(), |_, cx| Self::open_said(said, cx));
        });
        let starting = page.clone();
        webhost::run::spawn(async move { starting.start().await });
        #[cfg(target_os = "macos")]
        kit::hosted_input::follow_focus(page.view(), &focus, window, cx);
        Self {
            frame: Bounds::default(),
            focus,
            #[cfg(target_os = "macos")]
            stack: Stack::new(&page, previous.as_ref().map(|old| old.read(cx)), window),
            #[cfg(not(target_os = "macos"))]
            drawn: drawn::Drawn::new(
                page.clone(),
                previous.and_then(|old| old.read(cx).drawn.picture()),
                cx,
            ),
            page,
            id,
            scrolled,
            showing,
            carried: Carried::REST,
            acted,
            opening: Some(cx.spawn(async move |html, cx| {
                let deadline = Duration::from_secs_f64(webhost::core::ready_timeout_seconds());
                cx.background_executor().timer(deadline).await;
                let _ = html.update(cx, |html, cx| {
                    html.failed = Some("This page took too long to open.".into());
                    cx.notify();
                });
            })),
            failed: None,
            faults: Faults::default(),
            notice: None,
            #[cfg(target_os = "macos")]
            forward: Forward::default(),
        }
    }

    /// Shows what the page opened: a file has its tab, and a website goes to the person's browser.
    fn open_said(said: PageSaid, cx: &mut Context<Self>) {
        match said {
            PageSaid::Tab => cx.emit(Ask::Changed),
            PageSaid::Site(address) => kit::platform::open_address(&address, cx),
            PageSaid::Nothing => {}
        }
    }

    fn loaded(&mut self, failure: Option<webhost::HostError>, cx: &mut Context<Self>) {
        self.opening = None;
        let failure = failure.map(|error| error.to_string());
        if let Some(reason) = &failure {
            eprintln!("html\tthe page did not load: {reason}");
            // A link that could not be followed leaves the page that shows as it was, as a
            // browser does: only a page that has not drawn says it did not load.
            if self.scrolled.settled.get() {
                cx.notify();
                return;
            }
        }
        self.failed = failure;
        if self.failed.is_none() {
            self.skin_widget(true);
        }
        if self.failed.is_none() && !self.scrolled.settled.get() {
            // Only restore on open or reload. Followed links keep their own scroll position.
            let page = self.page.clone();
            let at = self.scrolled.at.get();
            self.opening = Some(cx.spawn(async move |html, cx| {
                first_frame(page, at, cx).await;
                let _ = html.update(cx, |html, cx| {
                    html.scrolled.settled.set(true);
                    #[cfg(not(target_os = "macos"))]
                    html.drawn.shown.load();
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    /// Takes in what the page posted of what went wrong in it, the person having last `acted` in
    /// it so long ago, if they did.
    fn hear(&mut self, message: &str, acted: Option<Duration>, cx: &mut Context<Self>) {
        if self.faults.hear(message, self.shown(acted)) {
            self.say_fault(cx);
        }
    }

    fn shown(&self, acted: Option<Duration>) -> Shown {
        match self.showing {
            Showing::Tab { .. } => Shown::Tab { acted },
            Showing::Widget { .. } => Shown::Widget,
        }
    }

    /// Shows the notice of what went wrong, or takes it away once there is nothing to say.
    fn say_fault(&mut self, cx: &mut Context<Self>) {
        let shown = self.shown(None);
        self.notice = self.faults.first().map(|fault| {
            let words = faults::words(&self.page.file, shown);
            let notice = cx.new(|cx| FaultNotice::new(words, fault, cx));
            let heard = cx.subscribe(&notice, |html, _, said, cx| html.answered(said, cx));
            (notice, heard)
        });
        if self.notice.is_none() {
            // Its own hint would stay where it was.
            cx.emit(Ask::Tooltip(None));
        }
        cx.notify();
    }

    fn answered(&mut self, said: &Told, cx: &mut Context<Self>) {
        match said {
            Told::Rests(rest) => return cx.emit(Ask::Tooltip(rest.clone())),
            Told::PutAway => self.faults.put_away(),
            Told::GoBack => {
                if !self.faults.go_back(&self.page.file) {
                    return;
                }
                cx.emit(Ask::Changed);
            }
            Told::Fix => {
                if !self.faults.fix(&self.page.file) {
                    return;
                }
                // The session it began is the tab in use.
                cx.emit(Ask::Changed);
            }
        }
        self.say_fault(cx);
    }

    /// The notice at the page's foot, where the page stands still and shows.
    fn notice(&self, window: &Window, cx: &mut App) -> Option<Entity<FaultNotice>> {
        let (notice, _) = self.notice.as_ref()?;
        if self.failed.is_some() || self.carried != Carried::REST {
            return None;
        }
        let frame = self.stands(window);
        notice.update(cx, |notice, cx| notice.place(frame, cx));
        Some(notice.clone())
    }

    /// Each new document, including a followed local link, gets the active skin. A theme
    /// change only replaces the colour properties, leaving the page and its state intact.
    fn skin_widget(&mut self, fresh: bool) {
        let Showing::Widget { skin, background } = &mut self.showing else {
            return;
        };
        let revision = nr_theme_revision();
        let told = Some((revision, kit::scene::live()));
        if !fresh && *skin == told {
            return;
        }
        *skin = told;
        let script = super::widgets::skin_script(background);
        let page = self.page.clone();
        webhost::run::spawn(async move {
            if let Err(error) = page.evaluate(&script).await {
                eprintln!("widget\tcould not set the skin: {error}");
            }
        });
    }

    /// Has the pinned page stand on `to`, at once and without loading it again.
    pub fn stand_on(&mut self, to: &Background, cx: &mut Context<Self>) {
        let Showing::Widget { skin, background } = &mut self.showing else {
            return;
        };
        if background == to {
            return;
        }
        *background = to.clone();
        *skin = None;
        self.skin_widget(false);
        cx.notify();
    }

    /// Has the pinned page stand as `carried` says from its next frame.
    pub fn carry(&mut self, carried: Carried, cx: &mut Context<Self>) {
        if self.carried == carried {
            return;
        }
        #[cfg(target_os = "macos")]
        if carried.lifted && !self.carried.lifted {
            self.stack.host.borrow().raise();
        }
        self.carried = carried;
        cx.notify();
    }

    /// Has the page forget the press it holds (`LET_GO`).
    pub fn let_go(&self) {
        let page = self.page.clone();
        webhost::run::spawn(async move {
            if let Err(error) = page.evaluate(LET_GO).await {
                eprintln!("widget\tcould not let go of a press: {error}");
            }
        });
    }

    /// The part of its frame the page shows in.
    fn shows(&self, frame: Bounds<Pixels>) -> Bounds<Pixels> {
        let within = self.carried.within;
        within.map_or(frame, |within| frame.intersect(&within))
    }

    pub fn hide(&self) {
        #[cfg(target_os = "macos")]
        self.stack.host.borrow_mut().hide();
    }
}

/// A background window can suspend animation frames. Never strand a loaded document behind
/// the old one if it stays busy or its rendering clock stops.
async fn first_frame(page: Rc<HtmlPage>, at: f64, cx: &mut gpui::AsyncApp) {
    let deadline = cx.background_executor().timer(Duration::from_secs(2));
    #[cfg(target_os = "macos")]
    let paint = page.first_paint(at);
    #[cfg(not(target_os = "macos"))]
    let paint = async {
        // Offscreen views may suspend animation frames. Ask only while a dashboard is busy.
        const BUSY: &str = "document.documentElement.getAttribute('aria-busy')";
        while let Ok(Some(state)) = page.evaluate(BUSY).await {
            if state != "true" {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(33))
                .await;
        }
        if at > 0.0 {
            let _ = page
                .evaluate(&format!("window.scrollTo(0, {at}); null"))
                .await;
        }
    };
    futures::future::select(Box::pin(paint), Box::pin(deadline)).await;
}

/// Asks the page how far down it is, every `READ_SCROLL` while it shows, and keeps each new
/// answer with its tab (`nr_keep_opened_scroll`).
async fn read_scroll(html: gpui::WeakEntity<Html>, cx: &mut gpui::AsyncApp) {
    loop {
        cx.background_executor().timer(READ_SCROLL).await;
        let Ok((page, scrolled)) =
            html.read_with(cx, |html, _| (html.page.clone(), html.scrolled.clone()))
        else {
            return;
        };
        if !scrolled.settled.get() {
            continue;
        }
        let said = page.evaluate("String(window.scrollY)").await;
        let Some(at) = said
            .ok()
            .flatten()
            .and_then(|said| said.parse::<f64>().ok())
        else {
            continue;
        };
        // The answer counts only while the page still shows, and only once it has settled.
        let shows = html.update(cx, |_, _| ()).is_ok();
        if shows && scrolled.settled.get() && at != scrolled.at.get() {
            scrolled.at.set(at);
            nr_keep_opened_scroll(at);
        }
    }
}

/// During a switch both web views share the same frame. The last visible page covers the
/// new one until WebKit paints. Only its pixels are needed, so the old screen and its scroll
/// reader can go away immediately.
#[cfg(target_os = "macos")]
struct Stack {
    host: Rc<RefCell<kit::hosted::HostedView>>,
    cover: Option<Rc<HtmlPage>>,
}

#[cfg(target_os = "macos")]
impl Stack {
    fn new(page: &HtmlPage, previous: Option<&Html>, window: &mut Window) -> Self {
        if let Some(old) = previous.filter(|old| old.failed.is_none()) {
            kit::hosted_input::keep_keys(window);
            let host = old.stack.host.clone();
            let cover = old.stack.visible(&old.page).clone();
            // Another click before the last switch finished: discard the unshown middle page.
            if old.stack.cover.is_some() {
                kit::hosted::HostedView::let_go(old.page.view());
            }
            host.borrow().hold(page.view(), Some(cover.view()));
            return Self {
                host,
                cover: Some(cover),
            };
        }
        let ground = kit::theme::stated(kit::theme::Token::Panel);
        let host = kit::hosted::HostedView::plain(
            window,
            [
                f64::from(ground.r),
                f64::from(ground.g),
                f64::from(ground.b),
            ],
        );
        host.hold(page.view(), None);
        Self {
            host: Rc::new(RefCell::new(host)),
            cover: None,
        }
    }

    fn visible<'a>(&'a self, page: &'a Rc<HtmlPage>) -> &'a Rc<HtmlPage> {
        self.cover.as_ref().unwrap_or(page)
    }

    fn uncover(&mut self) {
        if let Some(cover) = self.cover.take() {
            kit::hosted::HostedView::let_go(cover.view());
        }
    }
}

/// What a page stands on, whatever draws it.
struct Stands {
    /// Its corners, in points.
    radius: f32,
    /// What is behind a page that lets something through: Home itself for a background of the
    /// person's own, unless the scene is there already, else the theme's panel. `None` where that
    /// is the scene, which shows.
    behind: Option<kit::theme::Token>,
    /// Whether the page leaves clear what it does not paint.
    clear: bool,
}

/// `frame` as large and as low as `stance` has it, but for how it is turned.
fn stood(frame: Bounds<Pixels>, stance: kit::hosted::Stance) -> Bounds<Pixels> {
    let grown = gpui::size(
        frame.size.width * stance.scale as f32,
        frame.size.height * stance.scale as f32,
    );
    let middle = frame.center() + gpui::point(gpui::px(0.0), gpui::px(stance.drop as f32));
    Bounds::centered_at(middle, grown)
}

/// What `page` shows, for a check: its text, how far down it is scrolled, the colours of its
/// body and each element with an id, where it was served from, and the requests that failed.
fn probe_page(page: Rc<HtmlPage>, cx: &mut App) {
    const SCRIPT: &str = "(() => { const look = (e) => { const s = getComputedStyle(e); return { text: e.innerText ?? e.textContent, color: s.color, background: s.backgroundColor } };\
            const ids = {}; document.querySelectorAll('[id]').forEach((e, i) => { if (i < 20) ids[e.id] = look(e) });\
            return JSON.stringify({ href: location.href, title: document.title, scrollY: window.scrollY, text: document.body ? document.body.innerText : '', body: document.body ? look(document.body) : null, ids }) })()";
    cx.foreground_executor()
        .spawn(async move {
            let said = page.evaluate(SCRIPT).await;
            let shown = match &said {
                Ok(Some(json)) => serde_json::from_str(json).unwrap_or(serde_json::Value::Null),
                _ => serde_json::Value::Null,
            };
            let log = page.log();
            let mut state = serde_json::json!({
                "page": if shown.is_null() { serde_json::json!({}) } else { shown },
                "blocked": log.blocked(),
                "refused": log.refused(),
                "missing": log.missing(),
                "errors": log.page_errors(),
                "served": page.served().into_iter().collect::<Vec<_>>(),
            });
            if let Err(error) = said {
                state["evaluate"] = serde_json::Value::String(error);
            }
            eprintln!("html\t{state}");
        })
        .detach();
}

impl Html {
    fn paint(&mut self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(failure) = &self.failed {
            self.hide();
            #[cfg(target_os = "macos")]
            self.stack.uncover();
            say_in_middle(failure, self.frame, window, cx);
            return;
        }
        #[cfg(target_os = "macos")]
        {
            self.place_host(window);
            if self.scrolled.settled.get() {
                self.stack.uncover();
            } else {
                return;
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.draw(window);
            if !self.drawn.shown.ready.get() {
                return;
            }
        }
        self.listen(hitbox, window, cx);
    }

    /// Where the page is: over a skin's scene it stands as a pane does, but a pinned one is given
    /// a place that is already clear of the others.
    fn stands(&self, window: &Window) -> Bounds<Pixels> {
        match self.showing {
            Showing::Widget { .. } => self.frame,
            Showing::Tab { .. } => kit::scene::inset(window, self.frame),
        }
    }

    /// Lays the scene's glass under a page that stands on it, and says what the page is over. Over
    /// a skin's scene a pinned page is clear where it paints nothing, so it is on glass. A pinned
    /// page has round corners either way.
    fn stand(&self, frame: Bounds<Pixels>, window: &Window) -> Stands {
        let glass = kit::scene::live();
        let on = match &self.showing {
            Showing::Widget { background, .. } => Some(background),
            Showing::Tab { .. } => None,
        };
        let Carried { stance, lifted, .. } = self.carried;
        // Said without a scene too: the themes' tiles draw the panes of any (`kit::miniature`).
        if on.is_some_and(Background::on_glass) {
            let pane = stood(self.shows(frame), stance);
            kit::scene::floating_pane(window, pane, stance.tilt as f32);
        }
        let pinned = on.is_some();
        let own = matches!(on, Some(Background::Own(_)));
        let behind = match own && !glass {
            true => kit::theme::Token::Ground,
            false => kit::theme::Token::Panel,
        };
        Stands {
            radius: match (pinned, glass) {
                (true, _) => kit::scene::corners(),
                (false, true) => kit::scene::standing_corners(),
                (false, false) => 0.0,
            },
            behind: (!glass || !pinned || lifted).then_some(behind),
            clear: pinned && (glass || own),
        }
    }

    /// Places the web view, standing as `stand` says.
    #[cfg(target_os = "macos")]
    fn place_host(&self, window: &Window) {
        let frame = self.stands(window);
        let Stands {
            radius,
            behind,
            clear,
        } = self.stand(frame, window);
        let ground = kit::theme::stated(behind.unwrap_or(kit::theme::Token::Panel));
        let ground = [ground.r, ground.g, ground.b].map(f64::from);
        let mut host = self.stack.host.borrow_mut();
        host.shape(f64::from(radius), behind.is_none(), ground);
        match self.carried.within {
            Some(within) => host.stand_cut(frame, within, window),
            None => host.stand(frame, self.carried.stance, window),
        }
        self.page.set_clear(clear);
        self.page.draw_at(f64::from(kit::zoom::now()));
    }

    /// Draws the page's last picture, standing as `stand` says. A picture is not turned.
    #[cfg(not(target_os = "macos"))]
    fn draw(&self, window: &mut Window) {
        let frame = self.stands(window);
        let Stands {
            radius,
            behind,
            clear,
        } = self.stand(frame, window);
        let shows = stood(self.shows(frame), self.carried.stance);
        if let Some(behind) = behind {
            let ground = kit::theme::stated(behind);
            kit::draw::rounded(window, shows, kit::display::shown(ground), radius);
        }
        self.page.set_clear(clear);
        let whole = stood(frame, self.carried.stance);
        self.drawn.paint(frame, (whole, shows), radius, window);
    }

    /// Forwards presses, drags, releases and scrolls over the page to its web view. A press
    /// gives the view the keys.
    #[cfg(not(target_os = "macos"))]
    fn listen(&self, hitbox: &Hitbox, window: &mut Window, _: &mut Context<Self>) {
        let (focus, acted) = (self.focus.clone(), self.acted.clone());
        drawn::listen(&self.drawn.shown, hitbox, window, move |window, cx| {
            acted.note();
            window.focus(&focus, cx)
        });
    }

    /// Opens the menu for what the person right clicked in the page, which says what that was
    /// (`page-menu.js`). A widget has a menu of its own, and on a Mac the page's is WebKit's.
    #[cfg(not(target_os = "macos"))]
    fn open_menu(
        &mut self,
        asked: northroom_core::page::host::MenuAsked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use kit::platform::{read_clipboard, write_clipboard};
        use kit::text_menu::{self, On, Takes, Text};
        use northroom_core::menus::Role;
        use northroom_core::page::host::{MenuDoes, menu_script};
        // The page's scripts can post what they like, so only a press of the person's opens one.
        let pressed = self.drawn.shown.right_pressed.take();
        let Some(at) = pressed.filter(|_| matches!(self.showing, Showing::Tab { .. })) else {
            return;
        };
        let text = Text {
            selected: !asked.selected.is_empty(),
            takes: if asked.typed {
                Takes::Typed
            } else {
                Takes::Nothing
            },
            all: true,
            ..Text::default()
        };
        let on = On {
            words: Some(asked.selected),
            ..On::text(at, asked.link)
        };
        let menu = northroom_core::menus::ffi::menu_text(text_menu::as_it_stands(text, &on, cx));
        let shown = self.drawn.shown.clone();
        let run: kit::menu::Run = Rc::new(move |entry, window, cx| {
            let words = on.words.as_deref().unwrap_or_default();
            let pasted = read_clipboard(cx).unwrap_or_default();
            let does = match entry.role {
                Role::Copy => return write_clipboard(words, cx),
                Role::Cut => {
                    write_clipboard(words, cx);
                    MenuDoes::Delete
                }
                Role::Paste => MenuDoes::Insert(&pasted),
                Role::SelectAll => MenuDoes::SelectAll,
                _ => {
                    text_menu::choose(entry, &on, window, cx);
                    return;
                }
            };
            shown.evaluate(menu_script(does));
        });
        text_menu::show(menu, at, run, window, cx);
    }

    /// Forwards presses, drags, releases and scrolls over the page.
    #[cfg(target_os = "macos")]
    fn listen(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        pass_pointer_on(window, hitbox, move |hitbox, window, cx| {
            let over = hitbox.is_hovered(window);
            entity.update(cx, |html, cx| {
                let view = html.page.view();
                if html.forward.pass_on(view, over, window) && over {
                    html.acted.note();
                    window.focus(&html.focus, cx);
                }
            });
        });
    }
}

/// The person's presses in a page, and the keys passed on to it.
#[derive(Default)]
struct Acts {
    last: Cell<Option<Instant>>,
    spent: Cell<bool>,
}

impl Acts {
    fn note(&self) {
        self.last.set(Some(Instant::now()));
        self.spent.set(false);
    }

    /// How long ago the last one was.
    fn since(&self) -> Option<Duration> {
        self.last.get().map(|at| at.elapsed())
    }

    /// Whether there was one within `ACTS_WITHIN` that nothing was opened for. It is spent then.
    fn spent(&self) -> bool {
        !self.spent.replace(true) && self.since().is_some_and(|ago| ago < ACTS_WITHIN)
    }
}

/// How long ago the last key went down, if the page has the keys.
fn typed_in(focus: &FocusHandle, at: AnyWindowHandle, cx: &AsyncApp) -> Option<Duration> {
    let has_keys = at.update(&mut cx.clone(), |_, window, _| {
        window.is_window_active() && focus.is_focused(window)
    });
    has_keys.unwrap_or_default().then(since_key)
}

/// How long ago the last key went down. AppKit gives a page its keys itself, so on a Mac the
/// system is asked; elsewhere each key is passed on from here, and noted (`Acts`).
#[cfg(target_os = "macos")]
fn since_key() -> Duration {
    kit::hosted_input::since_key()
}

#[cfg(not(target_os = "macos"))]
fn since_key() -> Duration {
    Duration::MAX
}

/// Sends each bubbling press, release and scroll, and each move with a button held, to
/// `pass_on`. `hitbox` tells whether the pointer is over the hosted view.
#[cfg(target_os = "macos")]
pub fn pass_pointer_on(
    window: &mut Window,
    hitbox: &Hitbox,
    pass_on: impl Fn(&Hitbox, &mut Window, &mut App) + 'static,
) {
    let pass_on = Rc::new(pass_on);
    let (on, over) = (pass_on.clone(), hitbox.clone());
    on_bubble(window, move |_: &MouseDownEvent, window, cx| {
        on(&over, window, cx)
    });
    let (on, over) = (pass_on.clone(), hitbox.clone());
    on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
        if event.pressed_button.is_some() {
            on(&over, window, cx);
        }
    });
    let (on, over) = (pass_on.clone(), hitbox.clone());
    on_bubble(window, move |_: &MouseUpEvent, window, cx| {
        on(&over, window, cx)
    });
    let (on, over) = (pass_on, hitbox.clone());
    on_bubble(window, move |_: &ScrollEvent, window, cx| {
        on(&over, window, cx)
    });
}

/// Paints `words` centred in `frame` on the panel background, explaining a missing platform
/// view.
pub fn say_in_middle(words: &str, frame: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    use kit::theme::{Face, color};
    kit::draw::fill(window, frame, color(kit::theme::Token::Panel));
    let face = Face::sans(13.0, 400.0);
    let room = f32::from(frame.size.width) - 32.0;
    let wide = kit::text::width(words, face).min(room);
    kit::text::draw_line(
        window,
        cx,
        words,
        face,
        color(kit::theme::Token::MutedForeground),
        f32::from(frame.origin.x) + (f32::from(frame.size.width) - wide) / 2.0,
        f32::from(frame.origin.y) + f32::from(frame.size.height) / 2.0 - 10.0,
        20.0,
        room,
        None,
    );
}

impl Drop for Html {
    fn drop(&mut self) {
        nr_html_page_close(self.id);
    }
}

impl EventEmitter<Ask> for Html {}

impl Screen for Html {
    /// On redraw, reloads the page if a file it read changed since loading, and notifies it of
    /// databases it queried that something else changed.
    fn reload(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if nr_html_page_changed(self.id) {
            // What it reads while it reloads is not where the person left it.
            self.scrolled.settled.set(false);
            self.opening = None;
            #[cfg(not(target_os = "macos"))]
            self.drawn.shown.reload();
            self.page.reload();
        } else if self.page.data_changed() {
            let page = self.page.clone();
            webhost::run::spawn(async move { page.tell_data_changed().await });
        }
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.scrolled.settled.get() {
            self.skin_widget(false);
        }
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    fn keys(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn probe(&self, probe: &mut Probe, window: &Window, _: &App) {
        if self.focus.is_focused(window) {
            probe.keys = "HtmlFileView".to_owned();
        }
    }
}

impl Render for Html {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let html = cx.entity();
        let notice = self.notice(window, cx);
        let notice = notice.map(|notice| at_window_frames(self.frame).child(notice));
        let placed = placed("html", cx.entity_id(), self.frame).track_focus(&self.focus);
        // VoiceOver reads the page's web view where this element stands.
        #[cfg(target_os = "macos")]
        let placed = {
            use gpui::StatefulInteractiveElement;
            placed
                .role(gpui::Role::Group)
                .accessibility_id(self.stack.host.borrow().read_in_place())
        };
        // Off macOS, keys the view receives go to the page's web view.
        #[cfg(not(target_os = "macos"))]
        let placed = {
            if self.drawn.shown.ready.get() {
                let (down, up) = (self.drawn.shown.clone(), self.drawn.shown.clone());
                let acted = self.acted.clone();
                placed
                    .on_key_down(move |event, _, _| {
                        acted.note();
                        down.key_down(event);
                    })
                    .on_key_up(move |event, _, _| up.key_up(event))
            } else {
                placed
            }
        };
        let live = self.failed.is_none();
        let moves = self.carried.stance != kit::hosted::Stance::REST || self.carried.lifted;
        let shows = self.shows(self.frame);
        placed
            .child(
                canvas(
                    move |bounds, window, _| {
                        let bounds = bounds.intersect(&shows);
                        // The page shows through the window here.
                        if live && cfg!(target_os = "macos") {
                            // One that is turned or lifted reaches a little past its frame.
                            let past = if moves { -CARRIED_PAST } else { 0.0 };
                            kit::hosted::cut_used(kit::core::inset(bounds, past, past), None);
                        }
                        window.insert_hitbox(bounds, HitboxBehavior::Normal)
                    },
                    move |_, hitbox, window, cx| {
                        html.update(cx, |html, cx| html.paint(&hitbox, window, cx))
                    },
                )
                .size_full(),
            )
            .children(notice)
    }
}

// MARK: A check's steps

pub fn register(table: &mut Table) {
    table.answer(Route::Kind(NrScriptKind::HtmlProbe), probe_step);
}

fn open(window: &Window, cx: &App) -> Option<Entity<Html>> {
    workspace(window)
        .read(cx)
        .opened
        .as_ref()?
        .screen
        .view()
        .downcast::<Html>()
        .ok()
}

#[cfg(all(target_os = "macos", feature = "pictures"))]
pub fn viewports(window: &Window, cx: &App) -> Vec<(Rc<HtmlPage>, Bounds<Pixels>)> {
    let space = workspace(window).read(cx);
    if space.settings.is_some()
        || space.first_run.is_some()
        || super::preview::filling_screen(cx).is_some()
    {
        return Vec::new();
    }
    open(window, cx)
        .into_iter()
        .chain(space.widgets.read(cx).visible_pages().cloned())
        .filter_map(|html| viewport(&html, window, cx))
        .collect()
}

#[cfg(all(target_os = "macos", feature = "pictures"))]
pub(crate) fn viewport(
    html: &Entity<Html>,
    window: &Window,
    cx: &App,
) -> Option<(Rc<HtmlPage>, Bounds<Pixels>)> {
    let page = html.read(cx);
    let frame = page.stands(window);
    // One on its way out of sight is left out: its picture is of the whole page.
    let whole = page.shows(frame) == frame;
    (whole && page.failed.is_none()).then(|| (page.stack.visible(&page.page).clone(), frame))
}

/// Reports what the open HTML page shows, or that none is open.
fn probe_step(_: &Step, _: &mut Pointer, window: &mut Window, cx: &mut App) -> Answer {
    match open(window, cx) {
        Some(html) => {
            let page = html.read(cx).page.clone();
            probe_page(page, cx);
        }
        None => eprintln!("html\tnone open"),
    }
    Answer::Done
}

/// Off macOS a live page is a web view in an offscreen window (`webhost`). The view draws
/// pictures of it and forwards presses, drags, scrolls and keys. On Windows each is a frame the
/// page drew, as it draws it; on Linux it is asked for one, frequently while the person interacts
/// and occasionally otherwise. A page out of sight has none taken.
#[cfg(not(target_os = "macos"))]
pub mod drawn {
    use crate::screens::{on_bubble, on_bubble_over};
    use futures::FutureExt;
    use gpui::{
        App, AsyncApp, Bounds, Context, Hitbox, KeyDownEvent, KeyUpEvent, MouseButton,
        MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, RenderImage, ScrollEvent, Task,
        WeakEntity, Window,
    };
    use std::cell::{Cell, RefCell};
    use std::future::poll_fn;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::task::{Poll, Waker};
    use std::time::Duration;
    use webhost::{Button, Drawing, HtmlPage, Input, Modifiers};

    /// Snapshot interval while the person interacts with the page, and otherwise, where the page
    /// does not say when it drew.
    const BUSY: Duration = Duration::from_millis(33);
    const IDLE: Duration = Duration::from_millis(250);
    /// How long after the last press or key snapshots stay frequent.
    const BUSY_SECONDS: f64 = 1.5;

    pub struct Shown {
        pub page: Rc<HtmlPage>,
        image: RefCell<Option<Arc<RenderImage>>>,
        loaded: Cell<bool>,
        pub(super) ready: Cell<bool>,
        /// Snapshots stay frequent until this time (motion clock seconds).
        busy_until: Cell<f64>,
        /// The button pressed over the page, for the drags and release that follow.
        pressed: Cell<Option<Button>>,
        /// Where the person last pressed the right button, in window points, until the menu for it
        /// opens or another button is pressed.
        pub right_pressed: Cell<Option<gpui::Point<Pixels>>>,
        /// Where the page was last drawn, in window points.
        frame: Cell<Bounds<Pixels>>,
        /// Whether the snapshot kept now was drawn, and so has a place in the window's atlas.
        painted: Cell<bool>,
        /// Whether the page was in the window since its last snapshot was taken, and who waits
        /// for that.
        seen: Cell<bool>,
        waits: RefCell<Option<Waker>>,
        /// Snapshots drawn and since replaced, whose atlas slots the next paint frees: a
        /// pinned page is in sight for as long as the window is, and nothing else frees them.
        retired: RefCell<Vec<Arc<RenderImage>>>,
    }

    /// A live page shown in a view, with snapshots kept current while the view lives.
    pub struct Drawn {
        pub shown: Rc<Shown>,
        _drawing: Task<()>,
    }

    /// Converts a page host snapshot (premultiplied sRGB RGBA) to a GPUI image.
    fn image(picture: webhost::Picture) -> Option<Arc<RenderImage>> {
        let mut bgra = picture.rgba;
        for pixel in bgra.as_chunks_mut::<4>().0 {
            gpui::swap_rgba_pa_to_bgra(pixel);
        }
        kit::display::image(picture.width, picture.height, bgra)
    }

    impl Drawn {
        /// Shows `page` in `cx`'s view, which redraws with each new snapshot.
        pub fn new<T: 'static>(
            page: Rc<HtmlPage>,
            previous: Option<Arc<RenderImage>>,
            cx: &mut Context<T>,
        ) -> Self {
            let shown = Rc::new(Shown {
                page,
                image: RefCell::new(previous),
                loaded: Cell::new(false),
                ready: Cell::new(false),
                busy_until: Cell::new(kit::motion::now() + BUSY_SECONDS),
                pressed: Cell::new(None),
                right_pressed: Cell::new(None),
                frame: Cell::new(Bounds::default()),
                painted: Cell::new(false),
                seen: Cell::new(false),
                waits: RefCell::default(),
                retired: RefCell::default(),
            });
            let kept = shown.clone();
            let drawing = cx.spawn(async move |view: WeakEntity<T>, cx: &mut AsyncApp| {
                keep_pictures(&kept, view, cx).await;
            });
            Self {
                shown,
                _drawing: drawing,
            }
        }

        pub(super) fn picture(&self) -> Option<Arc<RenderImage>> {
            self.shown.image.borrow().clone()
        }

        /// Sizes the page to `frame` and draws its last snapshot over `whole`, as much of it as is
        /// in `shows`, with corners round by `radius`.
        pub fn paint(
            &self,
            frame: Bounds<Pixels>,
            (whole, shows): (Bounds<Pixels>, Bounds<Pixels>),
            radius: f32,
            window: &mut Window,
        ) {
            self.shown.frame.set(frame);
            self.shown.see();
            self.shown.page.resize(
                f32::from(frame.size.width).round() as u32,
                f32::from(frame.size.height).round() as u32,
            );
            for image in self.shown.retired.take() {
                let _ = window.drop_image(image);
            }
            if let Some(image) = self.shown.image.borrow().clone() {
                let round = gpui::Corners::all(gpui::px(radius));
                let _ = window.paint_image(shows, whole, round, image, 0, false);
                self.shown.painted.set(true);
            }
        }
    }

    /// Takes snapshots of the page while it is in sight, redrawing `view` after each, while the
    /// view lives.
    async fn keep_pictures<T: 'static>(shown: &Shown, view: WeakEntity<T>, cx: &mut AsyncApp) {
        loop {
            shown.in_sight().await;
            let Some(image) = shown.next_image(cx).await else {
                // Nothing redraws the window for a picture that could not be read.
                shown.see();
                cx.background_executor().timer(IDLE).await;
                continue;
            };
            shown.keep(image);
            shown.ready.set(true);
            if view.update(cx, |_, cx| cx.notify()).is_err() {
                return;
            }
        }
    }

    impl Shown {
        /// The page loads again: it shows as it was until it has.
        pub(super) fn reload(&self) {
            self.loaded.set(false);
        }

        /// The page has loaded and drawn itself: it has something to show.
        pub(super) fn load(&self) {
            self.loaded.set(true);
            self.wake();
        }

        /// The page is in the window: its next snapshot is wanted.
        fn see(&self) {
            self.seen.set(true);
            self.wake();
        }

        fn wake(&self) {
            if let Some(waits) = self.waits.take() {
                waits.wake();
            }
        }

        /// Waits until the page has loaded and is in the window, which it says each time it is
        /// drawn there.
        async fn in_sight(&self) {
            self.until(|| self.loaded.get() && self.seen.replace(false))
                .await;
        }

        /// Waits until `is`, asked each time the page loads or is drawn.
        async fn until(&self, is: impl Fn() -> bool) {
            poll_fn(|cx| {
                if is() {
                    return Poll::Ready(());
                }
                self.waits.replace(Some(cx.waker().clone()));
                Poll::Pending
            })
            .await;
        }

        /// What the page shows next, read off the main thread.
        async fn next_image(&self, cx: &AsyncApp) -> Option<Arc<RenderImage>> {
            let mut drawing = self.next_drawing(cx).await?;
            if !self.loaded.get() {
                // It loads again: what it drew meanwhile is not what it comes to, unless it drew
                // nothing since.
                self.until(|| self.loaded.get()).await;
                if let Some(newer) = self.page.next_drawing().now_or_never().flatten() {
                    drawing = newer;
                }
            }
            let read = async move { drawing.picture().and_then(image) };
            cx.background_executor().spawn(read).await
        }

        async fn next_drawing(&self, cx: &AsyncApp) -> Option<Drawing> {
            if let Some(drawing) = self.page.next_drawing().await {
                return Some(drawing);
            }
            if self.ready.get() {
                let apart = self.picture_interval();
                cx.background_executor().timer(apart).await;
            }
            self.page.picture().await.ok().map(Drawing::Picture)
        }

        /// Keeps `image` as the snapshot to draw. The one it takes over from, when that was
        /// drawn, gives its place in the atlas back at the next paint.
        fn keep(&self, image: Arc<RenderImage>) {
            let replaced = self.image.borrow_mut().replace(image);
            if let Some(replaced) = replaced
                && self.painted.replace(false)
            {
                self.retired.borrow_mut().push(replaced);
            }
        }

        /// Time until the next snapshot, short while the person interacts with the page.
        fn picture_interval(&self) -> Duration {
            if kit::motion::now() < self.busy_until.get() {
                BUSY
            } else {
                IDLE
            }
        }

        /// Forwards a press over the page after giving it the keys. Returns whether the page
        /// handles that button.
        fn press(&self, event: &MouseDownEvent) -> bool {
            let Some(button) = button(event.button) else {
                return false;
            };
            let (x, y) = self.at(event.position);
            self.pressed.set(Some(button));
            let right = event.button == MouseButton::Right;
            self.right_pressed.set(right.then_some(event.position));
            self.pass_on(Input::Focus(true));
            self.pass_on(Input::Press {
                x,
                y,
                button,
                clicks: event.click_count as u32,
            });
            true
        }

        /// Sends `input` to the page and makes snapshots frequent for a while.
        pub fn pass_on(&self, input: Input) {
            self.busy_until.set(kit::motion::now() + BUSY_SECONDS);
            self.page.input(&input);
        }

        /// Runs `script` in the page, and makes snapshots frequent for a while to show what it did.
        pub fn evaluate(&self, script: String) {
            self.busy_until.set(kit::motion::now() + BUSY_SECONDS);
            let page = self.page.clone();
            webhost::run::spawn(async move {
                if let Err(error) = page.evaluate(&script).await {
                    eprintln!("html\tthe page did not do what its menu asked: {error}");
                }
            });
        }

        /// Converts `position` (window points) to page coordinates.
        fn at(&self, position: gpui::Point<Pixels>) -> (f64, f64) {
            let frame = self.frame.get();
            (
                f64::from(f32::from(position.x - frame.origin.x)),
                f64::from(f32::from(position.y - frame.origin.y)),
            )
        }

        /// Forwards a key the view received.
        pub fn key_down(&self, event: &KeyDownEvent) {
            self.pass_on(Input::Key {
                key: event.keystroke.key.clone(),
                text: event.keystroke.key_char.clone(),
                modifiers: modifiers(&event.keystroke.modifiers),
            });
        }

        pub fn key_up(&self, event: &KeyUpEvent) {
            self.pass_on(Input::KeyUp {
                key: event.keystroke.key.clone(),
                modifiers: modifiers(&event.keystroke.modifiers),
            });
        }
    }

    /// The page has the keys of its own system.
    fn modifiers(held: &gpui::Modifiers) -> Modifiers {
        let held = kit::keys::as_is(held);
        Modifiers {
            shift: held.shift,
            control: held.control,
            alt: held.alt,
            platform: held.platform,
        }
    }

    fn button(pressed: MouseButton) -> Option<Button> {
        match pressed {
            MouseButton::Left => Some(Button::Left),
            MouseButton::Middle => Some(Button::Middle),
            MouseButton::Right => Some(Button::Right),
            MouseButton::Navigate(_) => None,
        }
    }

    /// Forwards presses over the page, the drags and release that follow, and moves and scrolls
    /// over it. `pressed` is called on a press over the page, so the view can take the keys.
    pub fn listen(
        shown: &Rc<Shown>,
        hitbox: &Hitbox,
        window: &mut Window,
        pressed: impl Fn(&mut Window, &mut App) + 'static,
    ) {
        let page = shown.clone();
        on_bubble_over(window, hitbox, move |event: &MouseDownEvent, window, cx| {
            if page.press(event) {
                pressed(window, cx);
            }
        });
        let (page, over) = (shown.clone(), hitbox.clone());
        on_bubble(window, move |event: &MouseMoveEvent, window, _| {
            let held = page.pressed.get();
            if held.is_some() || over.is_hovered(window) {
                let (x, y) = page.at(event.position);
                page.page.input(&Input::Move { x, y, held });
            }
        });
        let page = shown.clone();
        on_bubble(window, move |event: &MouseUpEvent, _, _| {
            if let Some(button) = page.pressed.take() {
                let (x, y) = page.at(event.position);
                page.pass_on(Input::Release { x, y, button });
            }
        });
        let page = shown.clone();
        on_bubble_over(window, hitbox, move |event: &ScrollEvent, _, _| {
            let (x, y) = page.at(event.position);
            let delta = event.delta.pixel_delta(gpui::px(20.0));
            page.pass_on(Input::Scroll {
                x,
                y,
                dx: -f64::from(f32::from(delta.x)),
                dy: -f64::from(f32::from(delta.y)),
            });
        });
    }
}
