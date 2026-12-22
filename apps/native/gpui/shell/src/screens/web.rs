//! A page from the web in a tab (ADR-0028): a web tab, or the page a web location file holds.
//! An address row sits over the page, one field in its middle: it shows the page's host while
//! the page has the keys, and its whole address to type over once pressed or at ⌘L; Return
//! opens what is typed (`web::typed`). The title bar's Back and Forward walk the page's history
//! first (`columns::web`), and ⌘R, ⌘F, ⌘= and ⌘- reach the page from the menu bar, whose asks
//! wait in the core for this view (`web_take_ask`). The row's empty ends move the window, as the
//! title bar's middle does, and a line under it shows how far a page has loaded.
//!
//! The page is a sealed web view (`webhost::WebTab`), kept while any tab shows it (`PAGES`),
//! so another tab or another space and back finds it as it was left, signed in, played or
//! typed into. It sits under the window's GPUI view (`kit::hosted`) as a live page's does, and
//! presses, drags and scrolls over it are passed on (`kit::hosted_input`).

use super::{Ask, Screen};
use crate::script::probe::Probe;
use crate::script::{Answer, Pointer, Route, Step, Table, workspace};
use gpui::{
    App, AppContext, AsyncApp, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Hitbox, HitboxBehavior, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    ParentElement, Pixels, Render, StatefulInteractiveElement, Styled, Subscription, Task,
    WeakEntity, Window, canvas, prelude::FluentBuilder,
};
use kit::controls::input::{
    Align, Changed, Command, Field, Ground, Keys, NewLine, Placeholder, Submitted,
};
use kit::controls::placed;
use kit::hosted_input::Forward;
use kit::lists::rename::Said;
use kit::nr::*;
use kit::theme::{Token, mixed};
use northroom_core::board::Frame;
use northroom_core::columns::{Opening, WebAsk};
use northroom_core::web::ffi as core;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;
use webhost::{Shown, TabEvent, WebTab};

/// How often a shown page is asked what it shows: a page that changes its address or title by
/// its own script tells no navigation.
const READ_SHOWN: Duration = Duration::from_millis(250);
/// How far in from its pane's edge the page stands over a skin's scene, in points.
const IN_GLASS: f64 = 4.0;

thread_local! {
    /// The web view of each web page a tab shows, by the page's id, kept while a tab shows it.
    static PAGES: RefCell<HashMap<String, WebTab>> = RefCell::new(HashMap::new());
}

/// Lets go of the web views of pages no tab shows any more (`core::web_ids`).
pub fn keep_only(ids: &[String]) {
    PAGES.with(|pages| pages.borrow_mut().retain(|id, _| ids.contains(id)));
}

/// The web view of the page `opened` names: the one kept for it, else a new one loading its
/// address at its zoom.
fn page_of(opened: &core::WebOpened) -> WebTab {
    if let Some(page) = PAGES.with(|pages| pages.borrow().get(&opened.id).cloned()) {
        return page;
    }
    let page = WebTab::new(core::web_store());
    if opened.zoom != 1.0 {
        page.set_zoom(opened.zoom);
    }
    if !opened.address.is_empty() {
        page.load(&opened.address);
    }
    PAGES.with(|pages| pages.borrow_mut().insert(opened.id.clone(), page.clone()));
    page
}

pub struct Web {
    frame: Bounds<Pixels>,
    focus: FocusHandle,
    /// The page's id in the core, which names its web view.
    id: String,
    page: WebTab,
    address: Entity<Field>,
    finder: Entity<Field>,
    finding: bool,
    /// What the page showed when last asked.
    shown: Shown,
    /// Why the page asked for last did not load, shown in its place until another loads.
    failed: Option<String>,
    host: kit::hosted::HostedView,
    forward: Forward,
    _reading: Task<()>,
    _heard: Vec<Subscription>,
}

impl Web {
    pub fn new(opened: core::WebOpened, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = page_of(&opened);
        hear(&page, &opened.id, cx.weak_entity(), cx.to_async());
        let words = core::web_words();
        let blinks = !nr_script_run().scripted;
        let address = cx.new(|cx| {
            let mut field = Field::new(words.asks, "", window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Settings;
            field.align = Align::Centre;
            field.placeholder = Placeholder::Words(words.asks.to_owned());
            field.identifier = "web-address".into();
            field.blinks = blinks;
            field
        });
        let finder = cx.new(|cx| {
            let mut field = Field::new(words.find, "", window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Dialog { wrong: false };
            field.placeholder = Placeholder::Words(words.find.to_owned());
            field.blinks = blinks;
            field
        });
        let focus = cx.focus_handle();
        kit::hosted_input::follow_focus(page.view(), &focus, window, cx);
        let heard = vec![
            cx.subscribe_in(&address, window, Self::address_key),
            cx.subscribe_in(&address, window, Self::address_sent),
            cx.subscribe_in(&finder, window, Self::find_key),
            cx.subscribe_in(&finder, window, Self::find_typed),
        ];
        let ground = kit::theme::stated(Token::Panel);
        let host = kit::hosted::HostedView::plain(
            window,
            [
                f64::from(ground.r),
                f64::from(ground.g),
                f64::from(ground.b),
            ],
        );
        host.hold(page.view(), None);
        let mut web = Self {
            frame: Bounds::default(),
            focus,
            id: opened.id,
            page,
            address,
            finder,
            finding: false,
            shown: Shown::default(),
            failed: None,
            host,
            forward: Forward::default(),
            _reading: cx.spawn(async move |web, cx| read_shown(web, cx).await),
            _heard: heard,
        };
        web.read(cx);
        web
    }

    /// Whether the page itself has the keys, so its web view may hold AppKit's.
    pub fn page_has_keys(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Reads what the page shows, tells the core when it changed, and shows its host in the
    /// address field unless it is being typed in. Returns whether anything changed.
    fn read(&mut self, cx: &mut Context<Self>) -> bool {
        let now = self.page.shown();
        if now == self.shown {
            return false;
        }
        let told = now.address != self.shown.address
            || now.title != self.shown.title
            || now.back != self.shown.back
            || now.forward != self.shown.forward;
        if told {
            core::web_reported(&self.id, &now.address, &now.title, now.back, now.forward);
        }
        if now.loading && !self.shown.loading {
            self.failed = None;
        }
        self.shown = now;
        self.show_address(cx);
        if told {
            cx.emit(Ask::Changed);
        }
        cx.notify();
        true
    }

    /// The address field shows the page's host, centred, while the page has the keys, and its
    /// whole address to type over while it is typed in.
    fn show_address(&mut self, cx: &mut Context<Self>) {
        let typing = self.address.read(cx).align == Align::Left;
        if typing {
            return;
        }
        let host = core::web_shows(&self.shown.address);
        self.address
            .update(cx, |field, cx| field.set_content(&host, cx));
    }

    /// The address field shows the whole address to type over while it has the keys, and the
    /// host again once it gives them up, however they came or went (a press, ⌘L, Escape, the
    /// page pressed). Read as the view draws.
    fn follow_keys(&mut self, window: &Window, cx: &mut Context<Self>) {
        let has = self.address.read(cx).is_focused(window);
        let typing = self.address.read(cx).align == Align::Left;
        if has != typing {
            self.typing(has, cx);
        }
    }

    /// The address field took the keys (`true`) or gave them up.
    fn typing(&mut self, typing: bool, cx: &mut Context<Self>) {
        let address = self.shown.address.clone();
        self.address.update(cx, |field, cx| {
            if typing {
                field.align = Align::Left;
                field.set_content(&address, cx);
                field.editing.selected = 0..field.editing.content.len();
            } else {
                field.align = Align::Centre;
            }
            cx.notify();
        });
        if !typing {
            self.show_address(cx);
        }
    }

    /// Return in the address field opens what is typed and gives the page the keys; Escape
    /// gives them back with the address as it was.
    fn address_key(
        &mut self,
        _: &Entity<Field>,
        command: &Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            Command::Return => self.address.update(cx, |field, cx| {
                field.pass_on(Command::Return, window, cx);
            }),
            Command::Escape => window.focus(&self.focus, cx),
            Command::Tab | Command::BackTab => {}
        }
    }

    fn address_sent(
        &mut self,
        _: &Entity<Field>,
        sent: &Submitted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(address) = core::web_typed(&sent.0) else {
            return;
        };
        self.failed = None;
        self.page.load(&address);
        self.shown.address = address;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// What is typed in the find field changed: it is found from the top of the page.
    fn find_typed(
        &mut self,
        _: &Entity<Field>,
        typed: &Changed,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.find(typed.0.clone(), false, cx);
    }

    /// Return in the find field shows the next match; Escape closes it.
    fn find_key(
        &mut self,
        _: &Entity<Field>,
        command: &Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            Command::Return => self.find_next(false, cx),
            Command::Escape => {
                self.finding = false;
                window.focus(&self.focus, cx);
                cx.notify();
            }
            Command::Tab | Command::BackTab => {}
        }
    }

    /// ⇧Return in the find field shows the match before.
    fn find_before(&mut self, _: &NewLine, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding && self.finder.read(cx).is_focused(window) {
            self.find_next(true, cx);
            cx.stop_propagation();
        }
    }

    fn find_next(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let text = self.finder.read(cx).editing.content.clone();
        self.find(text, backwards, cx);
    }

    /// Finds `text` in the page and marks the field when it is nowhere.
    fn find(&mut self, text: String, backwards: bool, cx: &mut Context<Self>) {
        if text.is_empty() {
            self.found(true, cx);
            return;
        }
        let found = self.page.find(&text, backwards);
        cx.spawn(async move |web, cx| {
            let found = found.await;
            let _ = web.update(cx, |web, cx| web.found(found, cx));
        })
        .detach();
    }

    fn found(&mut self, found: bool, cx: &mut Context<Self>) {
        self.finder.update(cx, |field, cx| {
            field.ground = Ground::Dialog { wrong: !found };
            cx.notify();
        });
    }

    /// Carries out what the person asked of the page from the menu bar.
    fn carry_out(&mut self, ask: WebAsk, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            WebAsk::Back => self.page.back(),
            WebAsk::Forward => self.page.forward(),
            WebAsk::Reload => {
                self.failed = None;
                if self.shown.address.is_empty() {
                    return;
                }
                self.page.reload();
            }
            WebAsk::Address => {
                let keys = self.address.focus_handle(cx);
                window.focus(&keys, cx);
                self.typing(true, cx);
            }
            WebAsk::Find => {
                self.finding = true;
                self.finder.update(cx, |field, cx| {
                    field.editing.selected = 0..field.editing.content.len();
                    cx.notify();
                });
                let keys = self.finder.focus_handle(cx);
                window.focus(&keys, cx);
            }
            WebAsk::Closer | WebAsk::Farther => {
                let zoom = core::web_zoom_step(self.page.zoom(), ask == WebAsk::Closer);
                self.page.set_zoom(zoom);
                core::web_zoomed(&self.id, zoom);
            }
        }
        cx.notify();
    }

    /// What the page said that the view carries out: a page that failed, or a download.
    fn heard(&mut self, event: TabEvent, cx: &mut Context<Self>) {
        match event {
            TabEvent::Changed => {
                self.read(cx);
            }
            TabEvent::Failed(why) => {
                self.failed = Some(why);
                self.read(cx);
                cx.notify();
            }
            TabEvent::Downloaded(path) => {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let words = core::web_words();
                cx.emit(Ask::Said(Said {
                    effect: NrEffect::Toast,
                    text: words.downloaded.to_owned(),
                    detail: name,
                }));
            }
            TabEvent::DownloadFailed(why) => cx.emit(Ask::Said(Said {
                effect: NrEffect::Toast,
                text: core::web_words().download_failed.to_owned(),
                detail: why,
            })),
            TabEvent::Opens(_)
            | TabEvent::OpensBehind(_)
            | TabEvent::Closes
            | TabEvent::System(_) => {}
        }
    }

    fn layout(&self) -> northroom_core::web::Layout {
        let frame = Frame {
            x: f64::from(f32::from(self.frame.origin.x)),
            y: f64::from(f32::from(self.frame.origin.y)),
            width: f64::from(f32::from(self.frame.size.width)),
            height: f64::from(f32::from(self.frame.size.height)),
        };
        let mut laid = core::web_layout(frame, self.finding);
        if kit::scene::live() {
            laid.page.x += IN_GLASS;
            laid.page.width = (laid.page.width - 2.0 * IN_GLASS).max(0.0);
            laid.page.height = (laid.page.height - IN_GLASS).max(0.0);
        }
        laid
    }

    /// Whether the page shows through its hole: once it has an address, and while nothing says
    /// why it failed.
    fn page_shows(&self) -> bool {
        self.failed.is_none() && !self.shown.address.is_empty()
    }

    /// The line under the address, none on glass, and how far the page has loaded along it.
    fn paint_line(&self, line: Bounds<Pixels>, window: &mut Window) {
        if !kit::scene::live() {
            kit::draw::fill(window, line, mixed(Token::Foreground, 0.1));
        }
        if self.shown.loading && self.shown.progress < 1.0 {
            let mut done = line;
            done.size.width = line.size.width * self.shown.progress.max(0.05) as f32;
            kit::draw::fill(window, done, mixed(Token::Foreground, 0.45));
        }
    }

    /// Places the web view at `page`, its corners following its pane's over a skin's scene.
    fn place_page(&mut self, page: Bounds<Pixels>, window: &Window) {
        let corners = if kit::scene::live() {
            f64::from(kit::scene::RADIUS) - IN_GLASS
        } else {
            0.0
        };
        let ground = kit::theme::stated(Token::Panel);
        let ground = [ground.r, ground.g, ground.b].map(f64::from);
        self.host.shape(corners, false, ground);
        self.host.place(page, window);
    }

    fn paint(
        &mut self,
        laid: &northroom_core::web::Layout,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paint_line(bounds(laid.line), window);
        let page = bounds(laid.page);
        if let Some(why) = &self.failed {
            super::html::say_in_middle(why, page, window, cx);
            return;
        }
        if !self.page_shows() {
            if !kit::scene::live() {
                kit::draw::fill(window, page, kit::theme::color(Token::Panel));
            }
            return;
        }
        self.place_page(page, window);
        let entity = cx.entity();
        super::html::pass_pointer_on(window, hitbox, move |hitbox, window, cx| {
            let over = hitbox.is_hovered(window);
            entity.update(cx, |web, cx| {
                let view = web.page.view();
                if web.forward.pass_on(view, over, window) && over {
                    window.focus(&web.focus, cx);
                }
            });
        });
    }

    /// A press on the row's empty ends moves the window, as on the title bar.
    fn press_row(&mut self, event: &MouseDownEvent, window: &mut Window, _: &mut Context<Self>) {
        let laid = self.layout();
        let on_field = [Some(laid.field), laid.find]
            .into_iter()
            .flatten()
            .any(|frame| kit::core::contains(&bounds(frame), event.position));
        if on_field {
            return;
        }
        if event.click_count == 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    }
}

/// A core frame in window points as GPUI's bounds.
fn bounds(frame: Frame) -> Bounds<Pixels> {
    kit::core::frame(
        frame.x as f32,
        frame.y as f32,
        frame.width as f32,
        frame.height as f32,
    )
}

/// Sends what `page` (the page `id`) says to `web`, its view while it lives. What concerns the
/// tabs is carried out even with no view: a page that opens another gets a tab for it, a link
/// ⌘-pressed waits in a tab behind, a page that closes itself closes its tab, and a mail link
/// goes to the system's app.
fn hear(page: &WebTab, id: &str, web: WeakEntity<Web>, cx: AsyncApp) {
    let id = id.to_owned();
    page.on_event(move |event| match event {
        TabEvent::Opens(opened) => {
            if let Some(tab) = core::web_open("", Opening::Front) {
                PAGES.with(|pages| pages.borrow_mut().insert(tab, opened));
            }
        }
        TabEvent::OpensBehind(address) => {
            core::web_open(&address, Opening::Behind);
        }
        TabEvent::Closes => core::web_close(&id),
        TabEvent::System(address) => {
            cx.update(|cx| kit::platform::open_address(&address, cx));
        }
        event => {
            let _ = web.update(&mut cx.clone(), |web, cx| web.heard(event, cx));
        }
    });
}

/// Asks the page what it shows every `READ_SHOWN` while the view lives.
async fn read_shown(web: WeakEntity<Web>, cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(READ_SHOWN).await;
        if web.update(cx, |web, cx| web.read(cx)).is_err() {
            return;
        }
    }
}

impl Drop for Web {
    /// The page's web view leaves this view's holder, kept for when its tab shows again.
    fn drop(&mut self) {
        kit::hosted::HostedView::let_go(self.page.view());
    }
}

impl EventEmitter<Ask> for Web {}

impl Screen for Web {
    /// Carries out what the menu bar asked of the page, if anything.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ask) = core::web_take_ask(&self.id) {
            self.carry_out(ask, window, cx);
        }
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    fn keys(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn probe(&self, probe: &mut Probe, window: &Window, cx: &App) {
        if self.focus.is_focused(window) {
            probe.keys = "WebView".to_owned();
        } else if self.address.read(cx).is_focused(window) {
            probe.keys = "WebAddress".to_owned();
        } else if self.finder.read(cx).is_focused(window) {
            probe.keys = "WebFind".to_owned();
        }
    }
}

impl Render for Web {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_keys(window, cx);
        let laid = self.layout();
        let web = cx.entity();
        let shows = self.page_shows();
        let page_frame = bounds(laid.page);
        let address = self.address.clone();
        let field = bounds(laid.field);
        address.update(cx, |field_view, cx| {
            if field_view.frame != field {
                field_view.place(field, Field::settings(field), cx);
            }
        });
        let finder = laid.find.map(bounds);
        if let Some(find) = finder {
            self.finder.update(cx, |field, cx| {
                if field.frame != find {
                    field.place(find, Field::settings(find), cx);
                }
            });
        }
        let row = bounds(laid.row);
        placed("web", cx.entity_id(), self.frame)
            .track_focus(&self.focus)
            .role(gpui::Role::Group)
            .accessibility_id(self.host.read_in_place())
            .capture_action(cx.listener(Self::find_before))
            .child(
                placed("web-row", cx.entity_id(), row)
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::press_row)),
            )
            .child(
                canvas(
                    move |_, window, _| {
                        // The page shows through the window here.
                        if shows {
                            kit::hosted::cut_used(page_frame, None);
                        }
                        window.insert_hitbox(page_frame, HitboxBehavior::Normal)
                    },
                    move |_, hitbox, window, cx| {
                        web.update(cx, |web, cx| web.paint(&laid, &hitbox, window, cx))
                    },
                )
                .size_full(),
            )
            .child(address)
            .when_some(finder.map(|_| self.finder.clone()), |view, finder| {
                view.child(finder)
            })
    }
}

// MARK: A check's steps

pub fn register(table: &mut Table) {
    table.answer(Route::Kind(NrScriptKind::WebProbe), probe_step);
}

fn open(window: &Window, cx: &App) -> Option<Entity<Web>> {
    workspace(window)
        .read(cx)
        .opened
        .as_ref()?
        .screen
        .view()
        .downcast::<Web>()
        .ok()
}

/// The page the open web tab shows and where, for a check's picture of the window.
#[cfg(feature = "pictures")]
pub fn viewport(window: &Window, cx: &App) -> Option<(WebTab, Bounds<Pixels>)> {
    let web = open(window, cx)?;
    let web = web.read(cx);
    web.page_shows()
        .then(|| (web.page.clone(), bounds(web.layout().page)))
}

/// Reports what the open web page shows and what it can reach (`webhost::SEAL_PROBE`), or that
/// none is open.
fn probe_step(_: &Step, _: &mut Pointer, window: &mut Window, cx: &mut App) -> Answer {
    let Some(web) = open(window, cx) else {
        eprintln!("web\tnone open");
        return Answer::Done;
    };
    let page = web.read(cx).page.clone();
    let shown = web.read(cx).shown.clone();
    cx.foreground_executor()
        .spawn(async move {
            let said = page.evaluate_async(webhost::SEAL_PROBE).await;
            let reached: serde_json::Value = match &said {
                Ok(Some(json)) => serde_json::from_str(json).unwrap_or_default(),
                _ => serde_json::Value::Null,
            };
            let state = serde_json::json!({
                "address": shown.address,
                "title": shown.title,
                "back": shown.back,
                "loading": shown.loading,
                "seal": reached,
                "evaluate": said.err(),
            });
            eprintln!("web\t{state}");
        })
        .detach();
    Answer::Done
}
