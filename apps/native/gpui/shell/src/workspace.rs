//! The window content: title bar, sidebar, settings, welcome and the open file, each its own
//! screen (`screens`), with overlays above (`overlay`).
//! It keeps no core state. It syncs the screens when the core's revision changes (`sync`), places them per
//! `nr_window_layout`, and handles what screens ask (`asked`). Focus is GPUI's; keys no view
//! takes go to the window (`keys`).

mod miniature;
#[cfg(all(target_os = "macos", feature = "pictures"))]
pub(crate) use miniature::hosted;

use crate::overlay::Overlay;
use crate::screens::begin::Begin;
use crate::screens::first_run::FirstRun;
use crate::screens::settings::Settings;
use crate::screens::sidebar::Sidebar;
use crate::screens::title_bar::TitleBar;
use crate::screens::widgets::{PageAfter, PageBefore, Widgets};
use crate::screens::window_frame::WindowFrame;
use crate::screens::{self, Ask, Hosted, Screen};
use crate::script::probe::Probe;
use crate::{effects, keys, news};
use gpui::{
    AnyElement, AnyView, App, AppContext, Bounds, Context, DispatchPhase, Entity, FocusHandle,
    IntoElement, KeyBinding, KeyContext, KeyDownEvent, MouseButton, MouseUpEvent, ParentElement,
    Pixels, Point, Render, Styled, Subscription, Window, canvas, div, prelude::*,
};
use kit::controls::input::{Redo, Undo};
use kit::core::{contains, rect, text};
use kit::lists::{chip, thumbs};
use kit::menu::Opens;
use kit::nr::*;
use kit::theme::Token;
use std::cell::Cell;
use std::rc::Rc;

/// The window's key context while ⌘Z or ⇧⌘Z changes Home's widgets (`undoes_widgets`).
const WIDGETS_UNDO: &str = "NorthroomWidgets";
/// The window's key context while ← and → turn Home's pages (`turns_home`).
const HOME_PAGES: &str = "NorthroomHome";

pub fn bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("cmd-z", Undo, Some(WIDGETS_UNDO)),
        KeyBinding::new("cmd-shift-z", Redo, Some(WIDGETS_UNDO)),
        KeyBinding::new("left", PageBefore, Some(HOME_PAGES)),
        KeyBinding::new("right", PageAfter, Some(HOME_PAGES)),
    ]
}

/// Puts the faces words are to be set in in place (`kit::fonts::settle`). Whether any is another.
pub fn settle_faces(cx: &App) -> bool {
    kit::fonts::settle(|faces| cx.text_system().add_fonts(faces).is_ok())
}

/// The open file and the view showing it.
pub struct Opened {
    pub kind: NrOpenedViewKind,
    /// The view's name in check reports.
    pub name: &'static str,
    pub screen: Box<dyn Hosted>,
    _heard: Subscription,
}

pub struct Workspace {
    /// The window's own focus, held while no view is focused.
    focus: FocusHandle,
    pub bar: Entity<TitleBar>,
    pub sidebar: Entity<Sidebar>,
    pub widgets: Entity<Widgets>,
    pub settings: Option<Entity<Settings>>,
    /// The window's last frame was drawn for the themes' tiles (`open_settings_bared`).
    bared: bool,
    pub first_run: Option<Entity<FirstRun>>,
    /// The message box a tab that shows nothing has, where a session begins.
    pub begin: Entity<Begin>,
    /// The first run is just over: the box takes the keys once it shows, with these words in it
    /// for a person who has never started a session, who is shown where to type and what.
    begins_typing: Option<&'static str>,
    /// Whether the skin's picture showed in the empty tab as it was last drawn
    /// (`empty_picture`): the dots under Home's widgets then have a ground of their own.
    pictured: Rc<Cell<bool>>,
    pub opened: Option<Opened>,
    pub overlay: Overlay,
    /// The window's own buttons and edges, where the system draws none.
    frame: Entity<WindowFrame>,
    /// The core revision the screens were last synced to.
    drawn_revision: u64,
    /// Identity of the shown file (`nr_opened_identity`).
    opened_key: String,
    /// Whether the next frame includes menus, tooltips and what is dragged: a snapshot's may not,
    /// and the themes' tiles' does not.
    pub picture_whole: bool,
    first_drawn: bool,
    /// The text size the window was last drawn at (`kit::zoom::now`).
    drawn_at: f32,
    subscriptions: Vec<Subscription>,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let bar = cx.new(|cx| TitleBar::new(window, cx));
        let sidebar = cx.new(|cx| Sidebar::new(window, cx));
        let pictured = Rc::<Cell<bool>>::default();
        let tree = sidebar.read(cx).keys(cx);
        let widgets = cx.new(|_| Widgets::new(pictured.clone(), tree));
        let begin = cx.new(|cx| Begin::new(window, cx));
        let frame = cx.new(|_| WindowFrame::default());
        let mut workspace = Self {
            focus,
            bar: bar.clone(),
            sidebar: sidebar.clone(),
            widgets: widgets.clone(),
            settings: None,
            bared: false,
            first_run: None,
            begin: begin.clone(),
            begins_typing: None,
            pictured,
            opened: None,
            overlay: Overlay::new(cx),
            frame: frame.clone(),
            drawn_revision: 0,
            opened_key: String::new(),
            picture_whole: true,
            first_drawn: false,
            drawn_at: kit::zoom::now(),
            subscriptions: Vec::new(),
        };
        workspace.listen(&bar, window, cx);
        workspace.listen(&frame, window, cx);
        workspace.listen(&sidebar, window, cx);
        workspace.listen(&widgets, window, cx);
        workspace.listen(&begin, window, cx);
        workspace
            .subscriptions
            .push(cx.observe_window_activation(window, Self::activation_changed));
        workspace
            .subscriptions
            .push(cx.observe_keystrokes(|_, _, _, _| northroom_core::app_ffi::person_typed()));
        workspace
            .subscriptions
            .push(cx.observe_window_bounds(window, Self::bounds_changed));
        kit::zoom::place_buttons(window);
        workspace.sync(window, cx);
        workspace
    }

    /// The text is drawn at another size: the person chose one, or the window has another room.
    fn bounds_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drawn_at != kit::zoom::now() {
            self.drawn_at = kit::zoom::now();
            kit::zoom::place_buttons(window);
            self.changed(window, cx);
        }
    }

    /// Tells the core the window came forward or went back, which decides whether a file
    /// another program opens shows at once or waits in its tab (`columns::Arrivals`). Coming
    /// forward may show a file that brought it forward.
    fn activation_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active() {
            nr_window_came_forward();
            self.sync(window, cx);
        } else {
            nr_window_went_back();
        }
    }

    /// Subscribes to `screen`'s asks.
    fn listen<T: Screen>(
        &mut self,
        screen: &Entity<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.subscriptions.push(cx.subscribe_in(
            screen,
            window,
            |workspace, _, ask: &Ask, window, cx| workspace.asked(ask, window, cx),
        ));
    }

    /// Creates a screen and subscribes to it.
    fn made<T: Screen>(
        &mut self,
        make: impl FnOnce(&mut Window, &mut Context<T>) -> T,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<T> {
        let screen = cx.new(|cx| make(window, cx));
        self.listen(&screen, window, cx);
        screen
    }

    fn asked(&mut self, ask: &Ask, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            Ask::Changed => self.changed(window, cx),
            Ask::Menu {
                which,
                again,
                at,
                opens,
            } => self
                .overlay
                .menu(*which, again.clone(), *at, *opens, None, window, cx),
            Ask::FileMenu {
                which,
                again,
                at,
                folder,
            } => self.overlay.menu(
                *which,
                again.clone(),
                *at,
                Opens::Beside,
                Some(folder.clone()),
                window,
                cx,
            ),
            Ask::Choices { menu, at, run } => {
                let again_menu = menu.clone();
                let again: kit::menu::Again = std::rc::Rc::new(move |_| again_menu.clone());
                let (menu, at, run) = (menu.clone(), *at, run.clone());
                self.overlay.menus.update(cx, |menus, cx| {
                    menus.open_below(menu, at, run, again, window, cx)
                });
            }
            Ask::Said(said) => effects::carry_out(self, said.clone(), window, cx),
            Ask::Look(picture) => {
                self.overlay.look(picture.clone(), window, cx);
                cx.notify();
            }
            Ask::ThemeChanged => self.theme_changed(window, cx),
            Ask::Tooltip(rest) => {
                // An open menu says what its control does, and is where a hint would be.
                let rest = rest.as_ref();
                let rest = rest.filter(|_| !self.overlay.menus.read(cx).is_open());
                self.overlay.tooltips.update(cx, |tips, cx| match rest {
                    Some((anchor, words)) => tips.rest_on(*anchor, words, window, cx),
                    None => tips.hide(cx),
                });
            }
        }
    }

    fn screens(&self) -> Vec<&dyn Hosted> {
        let mut all: Vec<&dyn Hosted> = vec![&self.bar, &self.sidebar, &self.widgets];
        if let Some(settings) = &self.settings {
            all.push(settings);
        }
        if let Some(first_run) = &self.first_run {
            all.push(first_run);
        }
        if let Some(opened) = &self.opened {
            all.push(opened.screen.as_ref());
        }
        all
    }

    /// Returns whether the revision changed and all screens were reloaded.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        northroom_core::ffi::columns_follow_disk();
        if !self.sync_first_run(window, cx) {
            return false;
        }
        // A just-opened file the window can't show goes to its default app.
        let elsewhere = text(&nr_take_opened_elsewhere());
        if !elsewhere.is_empty() {
            effects::open_elsewhere(&elsewhere);
        }
        let revision = nr_columns_revision();
        if revision == self.drawn_revision {
            return false;
        }
        self.drawn_revision = revision;
        self.sync_settings(nr_shell_view().settings, window, cx);
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.reload(window, cx));
        self.sync_opened(window, cx);
        self.reload_begin(window, cx);
        self.widgets.reload(window, cx);
        if let Some(opened) = &self.opened {
            opened.screen.reload(window, cx);
        }
        // The web views of pages no tab shows any more go (ADR-0028).
        #[cfg(target_os = "macos")]
        screens::web::keep_only(&northroom_core::web::ffi::web_ids());
        self.bar.update(cx, |bar, cx| bar.reload(window, cx));
        cx.notify();
        true
    }

    /// Shows the first run over everything while no folder is open, and until the person is
    /// through it: a folder is open before its last step. Returns whether the window is past it.
    fn sync_first_run(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(first_run) = &self.first_run {
            let Some(says) = first_run.read(cx).is_over() else {
                return false;
            };
            self.first_run = None;
            self.drawn_revision = 0;
            self.begins_typing = Some(says.unwrap_or_default());
        }
        if nr_drive_ready() {
            return true;
        }
        self.first_run = Some(self.made(FirstRun::new, window, cx));
        // It put a theme on.
        cx.defer_in(window, Self::theme_changed);
        false
    }

    /// Reads again what the empty tab's box starts (`Begin::reload`), while a tab shows
    /// nothing: the agents installed are found a moment after the app starts, and the
    /// settings file may list others since.
    fn reload_begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.opened.is_none() {
            self.begin.update(cx, |begin, cx| begin.reload(window, cx));
        }
    }

    /// Whether the tab shows nothing, with no first screen or settings over it: it then has
    /// the box where a session begins.
    fn tab_is_empty(&self, laid: &NrWindowLayout) -> bool {
        self.opened.is_none()
            && self.settings.is_none()
            && self.first_run.is_none()
            && !laid.opened_hidden
    }

    /// Whether the box where a session begins is in the tab: on an empty one, but while the
    /// widgets are edited their bar has its place.
    fn begins(&self, laid: &NrWindowLayout, cx: &App) -> bool {
        self.tab_is_empty(laid) && !self.widgets.read(cx).edited()
    }

    /// Gives the keys to the empty tab's box the first time it shows after the first run. A file
    /// or session opened before then has them instead.
    fn begin_typing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(says) = self.begins_typing else {
            return;
        };
        if self.opened.is_some() {
            self.begins_typing = None;
        } else if self.begin.read(cx).shows() {
            self.begins_typing = None;
            let begin = self.begin.clone();
            begin.update(cx, |begin, cx| begin.offer(says, window, cx));
        }
    }

    /// Creates or drops settings to match `shown`, and reloads it when it stays.
    fn sync_settings(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        match (shown, self.settings.is_some()) {
            (true, false) => {
                if self.first_drawn && !self.bared {
                    return self.open_settings_bared(window, cx);
                }
                self.take_miniature(window, cx);
                self.settings = Some(self.made(Settings::new, window, cx));
            }
            (false, true) => {
                if let Some(settings) = self.settings.take() {
                    settings.update(cx, |settings, cx| settings.leave(cx));
                }
            }
            _ => {}
        }
        if let Some(settings) = &self.settings {
            settings.update(cx, |settings, cx| settings.reload(window, cx));
        }
    }

    /// Opens settings once the window has drawn a frame without its scene and without the menu or
    /// the search that opened them. The tiles show each theme's own scene under what stands on it,
    /// so the window they are taken from has none, and a menu fades for a moment after its choice.
    fn open_settings_bared(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = cx.entity();
        window.defer(cx, move |window, cx| {
            let whole = workspace.update(cx, |workspace, _| {
                std::mem::replace(&mut workspace.picture_whole, false)
            });
            kit::scene::bared(window, cx, |window, cx| {
                workspace.update(cx, |workspace, cx| {
                    workspace.picture_whole = whole;
                    workspace.bared = true;
                    workspace.sync_settings(nr_shell_view().settings, window, cx);
                    workspace.bared = false;
                    cx.notify();
                });
            });
        });
    }

    /// Replaces the file view when the shown file changes: another file, another tab, or the
    /// same file moving from beside the sidebar to filling the tab.
    fn sync_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = text(&nr_opened_identity());
        if key == self.opened_key {
            return;
        }
        self.opened_key = key;
        // A picture shown large is of the view going. Left over the next, as a notice pressed opens
        // one, it would be in front of a view that has the keys: Escape would stop its agent.
        self.overlay.look_away(window, cx);
        // The view going keeps what it has not saved yet, while the core still holds its file.
        if let Some(opened) = &self.opened {
            opened.screen.leave(window, cx);
        }
        let previous = self
            .opened
            .take()
            .and_then(|opened| opened.screen.view().downcast::<screens::html::Html>().ok());
        let file = nr_opened_view();
        let Some((screen, name)) =
            screens::opened(file.view, &text(&file.path), previous, window, cx)
        else {
            return;
        };
        // Focus a view that takes keys; a view beside the sidebar leaves focus with the tree.
        if file.takes_keys
            && let Some(keys) = screen.keys(cx)
        {
            window.focus(&keys, cx);
        }
        let heard = screen.heard(window, cx, |workspace, ask, window, cx| {
            workspace.asked(ask, window, cx)
        });
        self.opened = Some(Opened {
            kind: file.view,
            name,
            screen,
            _heard: heard,
        });
    }

    /// Updates everything after the core changes.
    pub fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        news::pump_transport();
        kit::zoom::settle(window, cx);
        if settle_faces(cx) {
            return self.theme_changed(window, cx);
        }
        // A conversation an agent has just opened again shows in the session already in it.
        northroom_core::sessions::ffi::merge_reopened();
        effects::carry_out_left(self, window, cx);
        screens::looks::draw(cx);
        if !self.sync(window, cx) {
            // Sessions also change independently of the drive revision.
            self.bar.update(cx, |bar, cx| bar.reload(window, cx));
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.reload_sessions(cx));
            self.reload_begin(window, cx);
        }
        crate::menu_bar::refresh(cx);
        crate::sessions::tell(window, cx);
        #[cfg(target_os = "macos")]
        crate::app_icon::follow(cx);
        // Refresh open menus, which the core rebuilds as sessions change state.
        self.overlay
            .menus
            .update(cx, |menus, cx| menus.read_again(window, cx));
        if let Some(settings) = &self.settings {
            settings.update(cx, |settings, cx| settings.reload(window, cx));
        }
        cx.notify();
    }

    /// Redraws every screen after the theme's colours or the faces of its words change.
    pub fn theme_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        kit::theme::forget();
        settle_faces(cx);
        if let Some(settings) = &self.settings {
            settings.update(cx, |settings, cx| settings.reload(window, cx));
        }
        self.changed(window, cx);
        window.refresh();
    }

    /// Shows the dialog the core describes (`nr_prompt`).
    pub fn show_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A menu that stayed open for its row's X gives way to the question.
        self.overlay
            .menus
            .update(cx, |menus, cx| menus.close_all(window, cx));
        self.overlay.dialog(window, cx);
    }

    /// Starts an in-place rename of `id` in the tree, or falls back to the rename
    /// dialog (`nr_prompt_rename`). Syncs first so a just-created file (New Folder) is listed.
    pub fn rename(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.sync(window, cx);
        let in_place = self
            .sidebar
            .update(cx, |sidebar, cx| sidebar.rename(id, window, cx));
        if in_place {
            return;
        }
        let named = kit::core::c(id);
        // SAFETY: a NUL-terminated id.
        if unsafe { nr_prompt_rename(named.as_ptr()) } {
            self.show_dialog(window, cx);
        }
    }

    /// Starts typing in the title of the page just made. Syncs first so its tab shows it, and
    /// places it, since a page without its room has no line to type in yet.
    pub fn name_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync(window, cx);
        let laid = self.layout(window);
        self.place_screens(&laid, window, cx);
        let tree = self.sidebar.read(cx).keys(cx);
        screens::page::name(tree.filter(|_| !laid.sidebar_hidden), window, cx);
    }

    pub fn palette_event(
        &mut self,
        _: &Entity<kit::lists::palette::Palette>,
        event: &kit::lists::palette::Event,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(said) = self.overlay.palette_closed(event, window, cx) {
            effects::carry_out(self, said, window, cx);
        }
        cx.notify();
    }

    /// The skin's picture in a tab that shows nothing. It is drawn before the box where a
    /// session begins, which is over it: drawn after the box, it covered it. Says whether it shows (`pictured`).
    fn empty_picture(&self, laid: &NrWindowLayout) -> Option<AnyElement> {
        if !self.tab_is_empty(laid) {
            return None;
        }
        let room = rect(&laid.opened);
        let pictured = self.pictured.clone();
        let picture = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                pictured.set(kit::backdrop::open(window, room, Default::default()));
            },
        );
        Some(picture.absolute().size_full().into_any_element())
    }

    /// Over a skin's scene, the glass under the screens that lay none of their own (`lays_glass`):
    /// settings, and a file.
    fn glass(&self, laid: &NrWindowLayout) -> AnyElement {
        let lays_own = self
            .opened
            .as_ref()
            .is_none_or(|opened| lays_glass(opened.kind));
        let under = if self.settings.is_some() {
            Some(rect(&laid.content))
        } else if laid.opened_hidden || lays_own {
            None
        } else {
            Some(rect(&laid.opened))
        };
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if let Some(under) = under {
                    kit::scene::stand(window, under);
                }
            },
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    /// The core's layout for the current window size and content.
    fn layout(&self, window: &Window) -> NrWindowLayout {
        let (view, shown) = (window.viewport_size(), nr_shell_view());
        nr_window_layout(
            f64::from(view.width),
            f64::from(view.height),
            shown.sidebar_hidden,
            shown.sidebar_width,
            self.opened
                .as_ref()
                .map_or(NrOpenedViewKind::None, |opened| opened.kind),
            self.settings.is_some(),
        )
    }

    /// The sidebar's frame; `None` while it is hidden.
    fn sidebar_frame(laid: &NrWindowLayout) -> Option<Bounds<Pixels>> {
        (!laid.sidebar_hidden).then(|| rect(&laid.sidebar))
    }

    // MARK: Check reports

    /// The window's state for `ev:observe` and `ev:state`.
    pub fn probe(&self, window: &Window, cx: &App) -> Probe {
        let mut probe = Probe {
            settings: self.settings.is_some(),
            keys: if self.focus.is_focused(window) || window.focused(cx).is_none() {
                "WorkspaceWindow".to_owned()
            } else {
                String::new()
            },
            ..Probe::default()
        };
        for screen in self.screens() {
            screen.probe(&mut probe, window, cx);
        }
        self.overlay.probe(&mut probe, window, cx);
        if let Some(opened) = &self.opened {
            probe.file = opened.name.to_owned();
            probe.beside = self.layout(window).beside;
        }
        if probe.keys.is_empty() {
            probe.keys = "none".to_owned();
        }
        probe
    }

    /// The centre of the row named `title`, in window points; in the first run, of what it calls
    /// that.
    pub fn point_of(&self, title: &str, cx: &App) -> Option<Point<Pixels>> {
        match &self.first_run {
            Some(first_run) => first_run.point_of(title, cx),
            None => self.sidebar.point_of(title, cx),
        }
    }

    /// For the scroller a wheel at `at` would move: offset, visible height and content height.
    /// All zero when nothing scrolls there (`ev:scrolled`).
    pub fn scrolled_under(&self, at: Point<Pixels>, window: &Window, cx: &App) -> (f32, f32, f32) {
        let laid = self.layout(window);
        let opened = self
            .opened
            .as_ref()
            .filter(|_| !laid.opened_hidden)
            .map(|opened| opened.screen.as_ref());
        // Open menus first (deepest wins), then the shown file, then the other screens.
        if let Some(menu) = self.overlay.menus.read(cx).scrolled() {
            return menu;
        }
        opened
            .into_iter()
            .chain(self.screens())
            .find_map(|screen| screen.scrolled_at(at, cx))
            .unwrap_or_default()
    }

    /// The name of the screen under `at`, for checks.
    pub fn hit(&self, at: Point<Pixels>, window: &Window, _: &App) -> &'static str {
        let laid = self.layout(window);
        let opened = self.opened.as_ref().filter(|_| !laid.opened_hidden);
        if contains(&rect(&laid.title_bar), at) {
            "TitleBarView"
        } else if let Some(opened) = opened.filter(|_| contains(&rect(&laid.opened), at)) {
            opened.name
        } else if self.settings.is_some() {
            "SettingsView"
        } else if contains(&rect(&laid.widgets), at) {
            "WidgetsView"
        } else if Self::sidebar_frame(&laid).is_some_and(|sidebar| contains(&sidebar, at)) {
            "SidebarView"
        } else {
            "WorkspaceRootView"
        }
    }
}

/// Whether the screen of a `kind` lays its own glass over a skin's scene: a session's
/// fills the tab (`conversation`), and a live page is a pane itself. The others are placed on one.
fn lays_glass(kind: NrOpenedViewKind) -> bool {
    matches!(
        kind,
        NrOpenedViewKind::None | NrOpenedViewKind::Terminal | NrOpenedViewKind::Html
    )
}

/// Where the screen of the open file is placed: its room, or the pane of glass in it.
fn opened_frame(kind: NrOpenedViewKind, laid: &NrWindowLayout) -> Bounds<Pixels> {
    let room = rect(&laid.opened);
    if lays_glass(kind) {
        room
    } else {
        screens::on_glass(room, laid)
    }
}

impl Workspace {
    /// Places each screen per the core's layout.
    fn place_screens(&self, laid: &NrWindowLayout, window: &mut Window, cx: &mut Context<Self>) {
        let content = rect(&laid.content);
        self.bar.place(rect(&laid.title_bar), laid, cx);
        // The first run takes the whole window: until it is over there is nothing for the bar's
        // tabs and buttons to act on, so the bar is not shown.
        if let Some(first_run) = &self.first_run {
            first_run.place(content.union(&rect(&laid.title_bar)), laid, cx);
        }
        if let Some(settings) = &self.settings {
            settings.place(screens::on_glass(content, laid), laid, cx);
        }
        match Self::sidebar_frame(laid) {
            Some(sidebar) => self.sidebar.place(sidebar, laid, cx),
            None => self.sidebar.update(cx, |sidebar, cx| sidebar.put_away(cx)),
        }
        if let Some(opened) = &self.opened {
            opened
                .screen
                .place(opened_frame(opened.kind, laid), laid, cx);
        }
        self.place_widgets(laid, window, cx);
        let empty = self.begins(laid, cx).then(|| rect(&laid.opened));
        self.begin.update(cx, |begin, cx| begin.show(empty, cx));
    }

    fn place_widgets(&self, laid: &NrWindowLayout, window: &mut Window, cx: &mut Context<Self>) {
        if laid.widgets.width > 0.0
            && self.first_run.is_none()
            && screens::preview::filling_screen(cx).is_none()
        {
            let mut room = rect(&laid.widgets);
            if !self.widgets.read(cx).edited() {
                let grows = self.begin.read(cx).grows(rect(&laid.opened), cx);
                room.size.height -= gpui::px(grows as f32);
            }
            self.widgets.place(screens::home_room(room, laid), laid, cx);
        } else {
            let widgets = self.widgets.read(cx);
            if widgets.has_keys(window, cx) || widgets.waits_for_escape(window) {
                window.focus(&self.focus, cx);
            }
            self.widgets.update(cx, |widgets, cx| widgets.hide(cx));
        }
    }

    /// Whether the open file is a live page or a web page whose screen has GPUI focus on the
    /// page itself, so its web view may hold AppKit focus.
    pub fn page_has_keys(&self, window: &Window, cx: &App) -> bool {
        if self.settings.is_none() && self.widgets.read(cx).has_keys(window, cx) {
            return true;
        }
        self.opened
            .as_ref()
            .is_some_and(|opened| match opened.kind {
                NrOpenedViewKind::Html => opened
                    .screen
                    .keys(cx)
                    .is_some_and(|keys| keys.is_focused(window)),
                #[cfg(target_os = "macos")]
                NrOpenedViewKind::Web => opened
                    .screen
                    .view()
                    .downcast::<screens::web::Web>()
                    .is_ok_and(|web| web.read(cx).page_has_keys(window)),
                _ => false,
            })
    }

    /// Whether ⌘Z and ⇧⌘Z change Home's widgets now: they have a change to take back or to make
    /// again, and the keys are nobody else's. The message box has them for its own words first.
    fn undoes_widgets(&self, window: &Window, cx: &App) -> (bool, bool) {
        if self.home_has_keys(window, cx) {
            widgets_undoable()
        } else {
            (false, false)
        }
    }

    /// Whether the keys are nobody's, or those of Home's widgets while they are edited, or of
    /// its message box.
    fn home_has_keys(&self, window: &Window, cx: &App) -> bool {
        self.focus.is_focused(window)
            || self.widgets.read(cx).waits_for_escape(window)
            || self.begin.read(cx).has_keys(window, cx)
    }

    /// Whether ← and → turn Home's pages now. The message box has them for its own words first
    /// (`Begin::turn_home`), and a widget the person works in keeps them.
    fn turns_home(&self, laid: &NrWindowLayout, window: &Window, cx: &App) -> bool {
        self.tab_is_empty(laid)
            && self.widgets.read(cx).has_pages()
            && self.home_has_keys(window, cx)
    }

    /// The window's key context: which keys of Home's work now.
    fn home_keys(undoes: bool, turns: bool) -> KeyContext {
        let mut keys = KeyContext::default();
        if undoes {
            keys.add(WIDGETS_UNDO);
        }
        if turns {
            keys.add(HOME_PAGES);
        }
        keys
    }

    fn turn_home(&mut self, after: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.widgets
            .update(cx, |widgets, cx| widgets.step(after, window, cx));
    }

    fn drive_views(&self, laid: &NrWindowLayout) -> Vec<AnyView> {
        let mut shown: Vec<AnyView> = Vec::new();
        if !laid.sidebar_hidden {
            shown.push(self.sidebar.view());
        }
        if !laid.opened_hidden {
            shown.extend(self.opened.as_ref().map(|opened| opened.screen.view()));
        }
        shown
    }

    /// Logs the first frame once, for window-time and checks.
    fn note_first_frame(&mut self) {
        if !self.first_drawn {
            self.first_drawn = true;
            eprintln!(
                "window\tfirst frame {:.1} ms after start",
                kit::motion::now() * 1000.0
            );
        }
    }
}

impl Workspace {
    /// Before a frame is built: the window takes the keys when no view has them, the core's
    /// changes are taken in, and the keys leave a web view whose page no longer has them.
    fn settle_keys_and_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Focus the window when no view has focus (say, the focused sidebar was hidden), as AppKit makes the window first responder. Otherwise keys would never reach
        // the menu bar shortcuts (`keys`).
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        self.sync(window, cx);
        // AppKit focus follows GPUI focus: only a live page whose screen has GPUI focus keeps
        // the keys on its web view (`hosted_input`). Checked after the sync, which may have
        // replaced the page.
        if !self.page_has_keys(window, cx) {
            kit::hosted_input::keep_keys(window);
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.settle_keys_and_sync(window, cx);
        let laid = self.layout(window);
        self.place_screens(&laid, window, cx);
        self.begin_typing(window, cx);
        // Back to front: the sidebar and the shown file, settings, title bar, then overlays.
        let shown = self.drive_views(&laid);
        let mut above: Vec<AnyView> = Vec::new();
        above.extend(self.settings.as_ref().map(|settings| settings.view()));
        above.push(self.bar.view());
        // The first run replaces everything, and so does a full-screen video. Each draws in window
        // coordinates, so it sits at the window origin.
        let filling = (self.first_run.as_ref())
            .map(|first_run| first_run.view())
            .or_else(|| screens::preview::filling_screen(cx).map(AnyView::from))
            .map(|alone| div().absolute().top_0().left_0().size_full().child(alone));
        let widgets = (laid.widgets.width > 0.0).then(|| self.widgets.view());
        let (shown, widgets, above) = match filling {
            Some(_) => (Vec::new(), None, Vec::new()),
            None => (shown, widgets, above),
        };
        let whole = self.picture_whole;
        let picture = self.empty_picture(&laid);
        let glass = self.glass(&laid);
        let begin = self.begin.read(cx).shows().then(|| self.begin.clone());
        let workspace = cx.entity();
        let (undoes, redoes) = self.undoes_widgets(window, cx);
        let turns = self.turns_home(&laid, window, cx);
        div()
            .id("northroom")
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|workspace, event: &KeyDownEvent, window, cx| {
                keys::window_key(workspace, event, window, cx)
            }))
            .key_context(Self::home_keys(undoes || redoes, turns))
            .when(turns, |root| {
                root.on_action(cx.listener(|workspace, _: &PageBefore, window, cx| {
                    workspace.turn_home(false, window, cx);
                }))
                .on_action(cx.listener(
                    |workspace, _: &PageAfter, window, cx| {
                        workspace.turn_home(true, window, cx);
                    },
                ))
            })
            .when(undoes, |root| {
                root.on_action(cx.listener(|workspace, _: &Undo, window, cx| {
                    undo_widgets();
                    workspace.changed(window, cx);
                }))
            })
            .when(redoes, |root| {
                root.on_action(cx.listener(|workspace, _: &Redo, window, cx| {
                    redo_widgets();
                    workspace.changed(window, cx);
                }))
            })
            // The ground, over the skin's picture if it has one, leaving holes for native hosted
            // views (`kit::hosted`).
            .child(kit::hosted::ground(Token::Ground))
            // Added first so it hears a release last and can end a drag no view took.
            .child(
                canvas(
                    |_, _, _| (),
                    |_, _, window, _| {
                        window.on_mouse_event(|event: &MouseUpEvent, phase, window, _| {
                            if phase == DispatchPhase::Bubble
                                && event.button == MouseButton::Left
                                && chip::end().is_some()
                            {
                                window.refresh();
                            }
                        });
                    },
                )
                .size_full(),
            )
            .child(glass)
            .children(shown)
            .children(picture)
            .children(widgets)
            .children(begin)
            .children(above)
            .children(filling)
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| {
                        kit::scene::lay(window);
                        if whole {
                            chip::paint(window, cx);
                        }
                        // Release pictures no screen drew this frame.
                        thumbs::release_undrawn(window);
                        // Restore the window if a full-screen player went away.
                        screens::preview::give_back_window(window);
                        crate::frame_times::drawn();
                        workspace.update(cx, |workspace, _| workspace.note_first_frame());
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(self.overlay.views(whole))
            // Over all of it, as the system's are: its listeners are asked first.
            .child(self.frame.clone())
    }
}
