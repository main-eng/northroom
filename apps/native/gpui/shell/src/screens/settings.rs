//! The Settings page shown. The core describes it (`app_ffi::settings_page`) and lays it
//! out from its controls' sizes (`app_ffi::settings_window`), both as the core's own types. Each
//! control is a `kit::controls` view placed where the core puts it. Input goes to the core as an
//! action (`nr_settings_act`), and the page rebuilds from the core's new description.
//!
//! A colour swatch opens kit's picker beside it. The page follows the colour while picking and
//! rebuilds once the picker closes. The page column scrolls on `kit::lists::scroll`, and the
//! controls are placed again as it moves.
//!
//! The themes' tiles (`kit::controls::skins`) are as tall as their rows, however many, so the
//! page's length and how far it has scrolled are kept at full precision. Their view outlives
//! the page's other controls: it keeps what is typed, the collection shown and the keys while
//! themes are tried on, and while the page shows the settings behind Customize.
//!
//! While the page asks for a command's keys (`Page::asked`) every key pressed in the window is
//! the answer, before any view or shortcut hears it, and a press of the pointer elsewhere ends
//! the asking.

use super::{Ask, Screen, on_bubble};
use crate::keys::{self, Said};
use crate::script::probe::Probe;
use gpui::{
    AnyView, App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle, Hitbox,
    HitboxBehavior, IntoElement, Keystroke, MouseUpEvent, ParentElement, Pixels, Point, Render,
    ScrollEvent, Styled, Subscription, Window, canvas, div,
};
use kit::controls::button::{Button, Look, Pressed, Words};
use kit::controls::keys::{self as key_cap, Keys};
use kit::controls::picker::{self, ColourChanged, OpenPicker, Popover, Swatch};
use kit::controls::select::{self, Choice, Opened, Select, Swatch as Dot};
use kit::controls::skins::{self, InUse, Skins};
use kit::controls::slider::{self, Moved, Released, Slider};
use kit::controls::tabs::{self, Tabs};
use kit::controls::theme_choice::{Picked, ThemeChoice};
use kit::controls::{Drawn, Frame};
use kit::core::{c, inset, offset};
use kit::draw::{fill, rounded, stroke};
use kit::lists::scroll::Scroller;
use kit::menu::Run;
use kit::motion::now;
use kit::nr::*;
use kit::text::{draw_line, width};
use kit::theme::{self, Face, Token, color};
use northroom_core::app_ffi::{settings_menu, settings_page, settings_window, theme_file};
use northroom_core::dialog::layout::Size;
use northroom_core::menus::shortcuts::page::{PRESS, STOP};
use northroom_core::settings::appearance::sharing::SHARE_ACTION;
use northroom_core::settings::appearance::text::FONT_ACTION;
use northroom_core::settings::page::layout::{PageLayout, Window as Laid};
use northroom_core::settings::page::{Control, Page};
use northroom_core::text::typeface;
use std::path::Path;
use std::rc::Rc;

// MARK: Controls

/// A built control: a kit view, or text the page draws itself.
enum View {
    Words(String),
    Select(Entity<Select>),
    Theme(Entity<ThemeChoice>),
    Swatch(Entity<Swatch>),
    Slider(Entity<Slider>),
    Skins(Entity<Skins>),
    InUse(Entity<InUse>),
    Tabs(Entity<Tabs>),
    /// The keys of a command, and whether others are asked for.
    Keys(Entity<Keys>, bool),
    Button(Entity<Button>),
}

impl View {
    fn view(&self) -> Option<AnyView> {
        Some(match self {
            Self::Words(_) => return None,
            Self::Select(view) => view.clone().into(),
            Self::Theme(view) => view.clone().into(),
            Self::Swatch(view) => view.clone().into(),
            Self::Slider(view) => view.clone().into(),
            Self::Skins(view) => view.clone().into(),
            Self::InUse(view) => view.clone().into(),
            Self::Tabs(view) => view.clone().into(),
            Self::Keys(view, _) => view.clone().into(),
            Self::Button(view) => view.clone().into(),
        })
    }

    /// Puts the control at `at` in the window. The themes' tiles are placed by where the
    /// page put them and how far it has scrolled (`Settings::place_controls`).
    fn place(&self, at: Bounds<Pixels>, cx: &mut App) {
        match self {
            Self::Words(_) | Self::Skins(_) => {}
            Self::Select(view) => view.update(cx, |select, cx| select.place(at, cx)),
            Self::Theme(view) => view.update(cx, |choice, cx| choice.place(at, cx)),
            Self::Swatch(view) => view.update(cx, |swatch, cx| swatch.place(at, cx)),
            Self::Slider(view) => view.update(cx, |slider, cx| slider.place(at, cx)),
            Self::InUse(view) => view.update(cx, |shown, cx| shown.place(at, cx)),
            Self::Tabs(view) => view.update(cx, |tabs, cx| tabs.place(at, cx)),
            Self::Keys(view, _) => view.update(cx, |keys, cx| keys.place(at, cx)),
            Self::Button(view) => view.update(cx, |button, cx| button.place(at, cx)),
        }
    }
}

/// A control's size as its view measures it.
fn sized((width, height): (f32, f32)) -> Size {
    Size {
        width: f64::from(width),
        height: f64::from(height),
    }
}

/// What the person picks a picture for.
#[derive(Clone, Copy)]
enum For {
    /// A skin made of it.
    Skin,
    /// The app's icon.
    Icon,
}

impl For {
    /// Why the picture at `path` can't be used, where that takes reading it: not for the window's
    /// thread, since a large one takes seconds.
    fn refuses(self, path: &Path) -> Option<std::io::Error> {
        match self {
            Self::Skin => None,
            Self::Icon => no_icon(path),
        }
    }

    /// Uses the picture at `path`. Whether the look is another for it.
    fn take(self, path: &Path) -> bool {
        match self {
            Self::Skin => {
                let named = c(&path.to_string_lossy());
                // SAFETY: a NUL-terminated path.
                unsafe { nr_skin_from_picture(named.as_ptr()) }
            }
            Self::Icon => northroom_core::app_ffi::icon_from_picture(path),
        }
    }
}

#[cfg(target_os = "macos")]
fn no_icon(path: &Path) -> Option<std::io::Error> {
    (!kit::app_icon::reads(path)).then(|| std::io::ErrorKind::InvalidData.into())
}

/// Only a Mac's icon is the app's to change.
#[cfg(not(target_os = "macos"))]
fn no_icon(_: &Path) -> Option<std::io::Error> {
    None
}

struct Built {
    view: View,
    /// The control's size, which the core lays the page out from.
    size: Size,
    /// Where the core put it in the window, with the page scrolled to the top.
    laid: Bounds<Pixels>,
    /// Where it is now, at the current scroll offset.
    at: Bounds<Pixels>,
    /// Text that sits in one of the page's own text lines.
    page_line: bool,
}

pub struct Settings {
    /// The page as described when its controls were built.
    page: Page,
    /// The faces its words were measured in (`typeface::epoch`).
    faces: u64,
    built: Vec<Built>,
    frame: Bounds<Pixels>,
    /// Where the core laid the page out.
    laid: Option<Laid>,
    /// The column the page scrolls in, in the window.
    column: Bounds<Pixels>,
    /// The height of the column's scrolling content.
    document: f64,
    scroller: Scroller,
    /// The scroll offset when the controls were last placed.
    placed_offset: f64,
    /// The themes' tiles, kept while the page shows something else.
    skins: Option<Entity<Skins>>,
    /// The action that keeps a theme of theirs, once the page has shown them.
    keeps: Option<String>,
    /// How far the themes had scrolled when the page last left them.
    themes_scrolled: f64,
    /// The open colour picker.
    picker: Option<Entity<Popover>>,
    picker_events: Vec<Subscription>,
    /// Hears every key while the page asks for a command's (`hear_keys`).
    hears: Option<Subscription>,
    events: Vec<Subscription>,
}

impl Settings {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut settings = Self {
            page: Page::default(),
            faces: 0,
            built: Vec::new(),
            frame: Bounds::default(),
            laid: None,
            column: Bounds::default(),
            document: 0.0,
            scroller: Scroller::default(),
            placed_offset: 0.0,
            skins: None,
            keeps: None,
            themes_scrolled: 0.0,
            picker: None,
            picker_events: Vec::new(),
            hears: None,
            events: Vec::new(),
        };
        settings.reload(window, cx);
        settings
    }

    /// Sends input on control `action` to the core and carries out any platform work it returns.
    /// Then rebuilds the page (`rebuild`), or only takes its new state, as dragging does.
    fn act(
        &mut self,
        action: &str,
        value: &str,
        rebuild: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (named, value) = (c(action), c(value));
        // SAFETY: NUL-terminated strings.
        match unsafe { nr_settings_act(named.as_ptr(), value.as_ptr()) } {
            NrSettingsActed::Nothing => {}
            NrSettingsActed::ThemeChanged => cx.emit(Ask::ThemeChanged),
            NrSettingsActed::AskForIcon => self.ask_for_picture(For::Icon, window, cx),
        }
        if rebuild {
            self.reload(window, cx);
        } else {
            self.page = settings_page();
        }
        cx.emit(Ask::Changed);
    }

    /// Asks the person for a picture with the system's file picker, and uses it for `what`.
    fn ask_for_picture(&mut self, what: For, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |settings, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.first() else {
                return;
            };
            let looked = path.clone();
            let look = async move { what.refuses(&looked) };
            let refused = cx.background_executor().spawn(look).await;
            let taken = match refused {
                Some(error) => {
                    northroom_core::app_ffi::icon_refused(&error);
                    false
                }
                None => what.take(path),
            };
            let _ = settings.update_in(cx, |settings, window, cx| {
                if taken {
                    cx.emit(Ask::ThemeChanged);
                }
                settings.reload(window, cx);
                cx.emit(Ask::Changed);
            });
        })
        .detach();
    }

    /// Does what the themes' tiles ask: keeps a theme (`keep`) or tries one on (`try_on`),
    /// goes back to what was on, makes a theme of a picture, shares one, or follows the tiles
    /// as they change height or ask to be seen.
    fn skins_picked(
        &mut self,
        picked: &skins::Picked,
        (keep, try_on): (&str, &str),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match picked {
            skins::Picked::Skin(id) => self.act(keep, id, true, window, cx),
            skins::Picked::Try(id) => self.act(try_on, id, true, window, cx),
            skins::Picked::Back => self.act(try_on, "", true, window, cx),
            skins::Picked::FromPicture => self.ask_for_picture(For::Skin, window, cx),
            skins::Picked::Resized => self.lay_out(cx),
            skins::Picked::Share(id, at) => {
                let at = Bounds::new(*at, gpui::size(gpui::px(1.0), gpui::px(1.0)));
                share_theme(id.clone(), at, window, cx);
            }
            skins::Picked::Reveal(from, to) => self.reveal_tiles(*from, *to, cx),
        }
    }

    /// The screen is going, and the themes' field with it, which so never loses the keys: a
    /// theme tried on stays, as it does when the keys go elsewhere. It is on already, so
    /// keeping it changes nothing drawn. No command's keys are asked for any longer.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.hears = None;
        let (stop, all) = (c(STOP), c(""));
        // SAFETY: NUL-terminated strings.
        unsafe { nr_settings_act(stop.as_ptr(), all.as_ptr()) };
        let tried = self
            .skins
            .as_ref()
            .and_then(|skins| skins.update(cx, |skins, _| skins.tried()));
        let (Some(id), Some(keep)) = (tried, &self.keeps) else {
            return;
        };
        let (named, value) = (c(keep), c(&id));
        // SAFETY: NUL-terminated strings.
        unsafe { nr_settings_act(named.as_ptr(), value.as_ptr()) };
    }

    /// The themes' tiles as the page has them now, if it shows them.
    fn tiles(&self) -> Option<&Built> {
        self.built
            .iter()
            .find(|built| matches!(built.view, View::Skins(_)))
    }

    /// Scrolls just far enough to show the tiles from `from` below their top to `to`.
    fn reveal_tiles(&mut self, from: f64, to: f64, cx: &mut Context<Self>) {
        let Some(top) = self.tiles().map(|built| built.laid.origin.y) else {
            return;
        };
        let top = f64::from(f32::from(top - self.column.origin.y));
        self.scroller.reveal_long(top + from, top + to);
        self.place_controls(cx);
    }

    /// Leaves the page where it was left, once it shows the themes and `had_themes` not, or the
    /// other way round: the settings at their top, the themes as far down as they were `scrolled`.
    fn scroll_back(&mut self, had_themes: bool, scrolled: f64, cx: &mut Context<Self>) {
        let has_themes = self.tiles().is_some();
        if had_themes == has_themes {
            return;
        }
        if had_themes {
            self.themes_scrolled = scrolled;
        }
        let to = if has_themes {
            self.themes_scrolled
        } else {
            0.0
        };
        self.scroller.scroll_to_long(to);
        self.place_controls(cx);
    }

    /// Gives the keys to the themes' search field, when the page shows the themes.
    fn focus_themes(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(keys) = self.keys(cx) {
            window.focus(&keys, cx);
        }
    }

    /// Hears every key of the window before anything else does, from when the page asks for a
    /// command's.
    fn hear_keys(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.page.asked().is_none() || self.hears.is_some() {
            return;
        }
        let settings = cx.weak_entity();
        let here = window.window_handle();
        self.hears = Some(cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != here {
                return;
            }
            let pressed = &event.keystroke;
            let taken = settings.update(cx, |settings, cx| settings.takes(pressed, window, cx));
            if taken.unwrap_or(false) {
                cx.stop_propagation();
            }
        }));
    }

    /// Takes a key while the page asks for a command's, and then the last one until it is let go:
    /// held down it comes again, and is neither pressed twice nor to run the command it was just
    /// given to. Returns whether nothing else is to hear it.
    fn takes(&mut self, pressed: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if kit::keys::repeats() {
            return true;
        }
        if self.page.asked().is_none() {
            self.hears = None;
            return false;
        }
        match keys::said(pressed) {
            Said::Stop => self.act(STOP, "", true, window, cx),
            Said::Keys(keys) => self.act(PRESS, &keys, true, window, cx),
        }
        true
    }

    /// Ends the asking for a command's keys once the pointer's button is let go anywhere but on
    /// them. What was pressed there does its part first: it may have asked for another's.
    fn end_with_a_press_elsewhere(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = self.page.asked().map(str::to_owned) else {
            return;
        };
        let asking = |built: &&Built| matches!(built.view, View::Keys(_, true));
        let Some(on) = self.built.iter().find(asking).map(|built| built.at) else {
            return;
        };
        let settings = cx.entity();
        on_bubble(window, move |event: &MouseUpEvent, window, cx| {
            if kit::core::contains(&on, event.position) {
                return;
            }
            let (settings, asked) = (settings.clone(), asked.clone());
            window.defer(cx, move |window, cx| {
                settings.update(cx, |settings, cx| {
                    settings.act(STOP, &asked, true, window, cx)
                });
            });
        });
    }

    /// The themes' tiles for the page as it is now: the view the screen keeps, told what
    /// the core now says, or a new one the first time.
    fn themes(
        &mut self,
        tiles: skins::Themes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Skins> {
        if let Some(kept) = &self.skins {
            kept.update(cx, |skins, cx| skins.set(tiles, cx));
            return kept.clone();
        }
        let made = cx.new(|cx| Skins::new(tiles, window, cx));
        self.skins = Some(made.clone());
        made
    }

    /// Builds the view for `control`, wired to the core, and returns its size.
    fn build(
        &mut self,
        control: Control,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (View, (f32, f32)) {
        match control {
            Control::Words { text } => {
                let size = (width(&text, Face::sans(14.0, 400.0)), 20.0);
                (View::Words(text), size)
            }
            Control::Select {
                action,
                enabled,
                choices,
                selected,
                width,
            } => {
                let choices = choices
                    .into_iter()
                    .map(|choice| Choice {
                        id: choice.id,
                        name: choice.name,
                        swatch: choice.swatch.as_deref().map(|swatch| Dot {
                            color: theme::named(swatch),
                        }),
                    })
                    .collect();
                let select = cx.new(|_| {
                    let mut select = Select::new(choices, selected);
                    select.enabled = enabled;
                    select
                });
                self.events.push(cx.subscribe_in(
                    &select,
                    window,
                    move |_, select, _: &Opened, _, cx| {
                        let select = select.read(cx);
                        let menu = settings_menu(&action, select.menu());
                        let settings = cx.entity();
                        let action = action.clone();
                        let run: Run = Rc::new(move |entry, window, cx| {
                            let id = entry.id.clone();
                            settings.update(cx, |settings, cx| {
                                settings.act(&action, &id, true, window, cx)
                            });
                        });
                        cx.emit(Ask::Choices {
                            menu,
                            at: select.menu_origin(),
                            run,
                        });
                    },
                ));
                (View::Select(select), (width as f32, select::HEIGHT))
            }
            Control::Theme {
                action,
                labels,
                selected,
            } => {
                let choice = ThemeChoice::new(labels, selected);
                let size = choice.size();
                let choice = cx.new(|_| choice);
                self.events.push(cx.subscribe_in(
                    &choice,
                    window,
                    move |settings, _, picked: &Picked, window, cx| {
                        settings.act(&action, &picked.0.to_string(), true, window, cx);
                    },
                ));
                (View::Theme(choice), size)
            }
            Control::Color { action, hex } => {
                let swatch = Swatch::new(&hex);
                let size = swatch.size();
                let swatch = cx.new(|_| swatch);
                self.events.push(cx.subscribe_in(
                    &swatch,
                    window,
                    move |settings, swatch, open: &OpenPicker, window, cx| {
                        settings.open_picker(swatch.clone(), &action, open, window, cx)
                    },
                ));
                (View::Swatch(swatch), size)
            }
            Control::Slider {
                action,
                value,
                most,
            } => {
                let slider = cx.new(|_| Slider::new(value, most));
                self.events.push(cx.subscribe_in(
                    &slider,
                    window,
                    move |settings, _, moved: &Moved, window, cx| {
                        settings.act(&action, &moved.0.to_string(), false, window, cx);
                    },
                ));
                // The rest of the page follows once the thumb is let go: what was changed has
                // Reset beside it, and the page is not built again under the pointer.
                self.events.push(cx.subscribe_in(
                    &slider,
                    window,
                    |settings, _, _: &Released, window, cx| settings.reload(window, cx),
                ));
                (View::Slider(slider), slider::SIZE)
            }
            Control::Skins {
                action,
                try_action,
                tiles,
                selected,
                yours,
                words,
            } => {
                let themes = skins::Themes {
                    tiles,
                    selected,
                    yours,
                    words,
                };
                let skins = self.themes(themes, window, cx);
                self.keeps = Some(action.clone());
                self.events.push(cx.subscribe_in(
                    &skins,
                    window,
                    move |settings, _, picked: &skins::Picked, window, cx| {
                        settings.skins_picked(picked, (&action, &try_action), window, cx)
                    },
                ));
                (View::Skins(skins), (0., 0.))
            }
            Control::InUse { tile } => {
                let shown = InUse::new(tile);
                let size = shown.size();
                (View::InUse(cx.new(|_| shown)), size)
            }
            Control::Tabs {
                action,
                labels,
                selected,
            } => {
                let names = Tabs::new(labels, selected);
                let size = names.size();
                let names = cx.new(|_| names);
                self.events.push(cx.subscribe_in(
                    &names,
                    window,
                    move |settings, _, picked: &tabs::Picked, window, cx| {
                        settings.act(&action, &picked.0.to_string(), true, window, cx);
                        settings.focus_themes(window, cx);
                    },
                ));
                (View::Tabs(names), size)
            }
            Control::Keys {
                action,
                value,
                of,
                words,
                set,
                asked,
            } => {
                let keys = Keys::new(of, words, set, asked);
                let size = keys.size();
                let keys = cx.new(|_| keys);
                self.events.push(cx.subscribe_in(
                    &keys,
                    window,
                    move |settings, _, _: &key_cap::Pressed, window, cx| {
                        settings.act(&action, &value, true, window, cx);
                    },
                ));
                (View::Keys(keys, asked), size)
            }
            Control::Button {
                action,
                value,
                title,
                glyph,
            } => {
                let words = Words::Title {
                    title,
                    icon: glyph,
                    inset: 10.0,
                };
                let button = Button::new(Look::Outline, words);
                let size = button.size();
                let button = cx.new(|_| button);
                self.events.push(cx.subscribe_in(
                    &button,
                    window,
                    move |settings, button, _: &Pressed, window, cx| {
                        if action == SHARE_ACTION {
                            let at = button.read(cx).frame;
                            return share_theme(value.clone(), at, window, cx);
                        }
                        settings.act(&action, &value, true, window, cx);
                        settings.focus_themes(window, cx);
                    },
                ));
                (View::Button(button), size)
            }
        }
    }

    /// Lays the page out from its controls' sizes and places them.
    fn lay_out(&mut self, cx: &mut Context<Self>) {
        let room =
            northroom_core::settings::page::layout::page_width(f64::from(self.frame.size.width));
        for built in &mut self.built {
            if let View::Skins(view) = &built.view {
                let (width, height) = view.update(cx, |skins, _| skins.fit(room as f32));
                built.size = Size { width, height };
            }
        }
        let sizes: Vec<Size> = self.built.iter().map(|built| built.size).collect();
        let content = self.frame;
        let laid = settings_window(
            &self.page,
            f64::from(content.size.width),
            f64::from(content.size.height),
            &sizes,
        );
        let (x0, y0) = (f32::from(content.origin.x), f32::from(content.origin.y));
        self.column = offset(laid.column.bounds(), x0, y0);
        self.document = laid.document.height;
        self.scroller
            .set_long_extent(f64::from(f32::from(self.column.size.height)), self.document);
        let pane = self.pane(&laid, 0.0);
        let (px0, py0) = (f32::from(pane.origin.x), f32::from(pane.origin.y));
        for (built, placed) in self.built.iter_mut().zip(&laid.page.controls) {
            built.laid = offset(placed.frame.bounds(), px0, py0);
            built.page_line = placed.page_line;
        }
        self.laid = Some(laid);
        self.place_controls(cx);
    }

    /// Puts each control where the core laid it, shifted up by the scroll offset.
    fn place_controls(&mut self, cx: &mut Context<Self>) {
        let scrolled = self.scroller.long_offset();
        self.placed_offset = scrolled;
        let column = self.column;
        for built in &mut self.built {
            built.at = offset(built.laid, 0.0, -scrolled as f32);
            built.view.place(built.at, cx);
            if let View::Skins(view) = &built.view {
                let place = skins::Place {
                    left: f32::from(built.laid.origin.x),
                    top: f32::from(built.laid.origin.y),
                    column,
                    scrolled,
                };
                view.update(cx, |skins, cx| skins.place(place, cx));
            }
        }
        cx.notify();
    }

    /// The page pane in the window per `laid`, scrolled down by `scrolled`.
    fn pane(&self, laid: &Laid, scrolled: f64) -> Bounds<Pixels> {
        let document = laid.document.bounds();
        let top = f64::from(f32::from(self.column.origin.y + document.origin.y)) - scrolled;
        offset(
            laid.page_frame.bounds(),
            f32::from(self.column.origin.x) + f32::from(document.origin.x),
            top as f32,
        )
    }

    // MARK: The colour picker

    /// Opens the picker for `swatch`, whose colour is set by `action`.
    fn open_picker(
        &mut self,
        swatch: Entity<Swatch>,
        action: &str,
        open: &OpenPicker,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let popover = cx.new(|cx| Popover::open(open.swatch, &open.hex, window, cx));
        let picker = popover.read(cx).picker.clone();
        let changing = action.to_owned();
        self.picker_events = vec![
            // The page follows the colour while picking and keeps its controls.
            cx.subscribe_in(
                &picker,
                window,
                move |settings, _, changed: &ColourChanged, window, cx| {
                    let hex = swatch.update(cx, |swatch, cx| {
                        swatch.set(&changed.0);
                        cx.notify();
                        swatch.hex.clone()
                    });
                    settings.act(&changing, &hex, false, window, cx);
                },
            ),
            cx.subscribe_in(&popover, window, |_, _, _: &picker::Closed, window, cx| {
                // Lay the page out again once the typed value is sent.
                let settings = cx.entity();
                window.defer(cx, move |window, cx| {
                    settings.update(cx, |settings, cx| {
                        settings.picker = None;
                        settings.picker_events.clear();
                        settings.page = Page::default();
                        settings.reload(window, cx);
                    })
                });
            }),
        ];
        self.picker = Some(popover);
        cx.notify();
    }

    // MARK: Scrolling

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.scroller.wheel(event, now()) {
            self.place_controls(cx);
        }
    }

    fn paint(&mut self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let Some(laid) = &self.laid else {
            return;
        };
        let moment = now();
        let pane = self.pane(laid, self.placed_offset);
        let page = &laid.page;
        let column = self.column;
        window.with_content_mask(Some(gpui::ContentMask { bounds: column }), |window| {
            paint_page(window, cx, pane, page);
            self.paint_built_words(window, cx);
        });
        // The scrollbar fade animates frame by frame.
        if self.scroller.tick(moment) {
            window.request_animation_frame();
        }
        let settings = cx.entity();
        let over = hitbox.clone();
        on_bubble(window, move |event: &ScrollEvent, window, cx| {
            if over.should_handle_scroll(window) && kit::core::contains(&column, event.position) {
                settings.update(cx, |settings, cx| settings.scroll(event, cx));
            }
        });
        self.end_with_a_press_elsewhere(window, cx);
    }

    /// Paints the controls the page draws as its own text.
    fn paint_built_words(&self, window: &mut Window, cx: &mut App) {
        for built in &self.built {
            if let View::Words(words) = &built.view {
                paint_words(window, cx, words, built.at, built.page_line);
            }
        }
    }

    /// Paints the overlay scrollbar above the controls.
    fn paint_bar(&self, window: &mut Window) {
        self.scroller.paint_bar(window, self.column, now());
    }
}

/// Paints the page background: its boxes, dividers and text lines.
fn paint_page(window: &mut Window, cx: &mut App, pane: Bounds<Pixels>, page: &PageLayout) {
    let (x0, y0) = (f32::from(pane.origin.x), f32::from(pane.origin.y));
    let border = color(Token::Border);
    for placed in &page.boxes {
        let at = offset(placed.bounds(), x0, y0);
        rounded(window, at, color(Token::Card), 6.0);
        stroke(window, inset(at, 0.5, 0.5), border, 5.5, 1.0);
    }
    for placed in &page.dividers {
        fill(window, offset(placed.bounds(), x0, y0), border);
    }
    for line in &page.lines {
        line.draw(window, cx, pane.origin, None);
    }
}

/// Text between controls: muted 14 px type, or 16 px type on a 24 px line when it sits in one
/// of the page's own text lines.
fn paint_words(
    window: &mut Window,
    cx: &mut App,
    words: &str,
    at: Bounds<Pixels>,
    page_line: bool,
) {
    let (line_height, line_face) = if page_line {
        (24.0, Some(Face::sans(16.0, 400.0)))
    } else {
        (20.0, None)
    };
    draw_line(
        window,
        cx,
        words,
        Face::sans(14.0, 400.0),
        color(Token::MutedForeground),
        f32::from(at.origin.x),
        f32::from(at.origin.y),
        line_height,
        f32::MAX,
        line_face,
    );
}

impl EventEmitter<Ask> for Settings {}

impl Screen for Settings {
    /// Rebuilds the page if it changed.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = settings_page();
        let faces = typeface::epoch();
        if page == self.page && faces == self.faces && !self.built.is_empty() {
            return;
        }
        self.faces = faces;
        let controls: Vec<Control> = page.controls().cloned().collect();
        self.page = page;
        self.events.clear();
        let first = self.built.is_empty();
        let had_themes = self.tiles().is_some();
        let scrolled = self.scroller.long_offset();
        self.built.clear();
        for control in controls {
            let (view, size) = self.build(control, window, cx);
            self.built.push(Built {
                view,
                size: sized(size),
                laid: Bounds::default(),
                at: Bounds::default(),
                page_line: false,
            });
        }
        self.hear_keys(window, cx);
        self.lay_out(cx);
        self.scroll_back(had_themes, scrolled, cx);
        // Settings just opened: what is typed finds a theme, without a press on the field.
        if first {
            self.focus_themes(window, cx);
        }
        // The page lists the computer's fonts, and is made again as they are read and change.
        if self.page.control(FONT_ACTION).is_some() {
            kit::fonts::installed::follow();
        }
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            self.lay_out(cx);
        }
    }

    /// The themes' search field, while the page shows the themes: what is typed finds a
    /// theme, and the arrow keys try the tiles on.
    fn keys(&self, cx: &App) -> Option<FocusHandle> {
        let View::Skins(skins) = &self.tiles()?.view else {
            return None;
        };
        Some(skins.read(cx).keys(cx))
    }

    fn probe(&self, probe: &mut Probe, _: &Window, _: &App) {
        probe.settings = true;
    }

    /// The page's scroll offset, visible height and content height; `None` outside the column.
    fn scrolled_at(&self, at: Point<Pixels>, _: &App) -> Option<(f32, f32, f32)> {
        kit::core::contains(&self.column, at).then(|| {
            (
                self.scroller.offset(),
                f32::from(self.column.size.height),
                self.document as f32,
            )
        })
    }
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The page scrolled since the controls were placed.
        if self.scroller.long_offset() != self.placed_offset {
            self.place_controls(cx);
        }
        let settings = cx.entity();
        let bar = cx.entity();
        let column = self.column;
        let controls: Vec<AnyView> = self
            .built
            .iter()
            .filter_map(|built| built.view.view())
            .collect();
        kit::controls::placed("settings", cx.entity_id(), self.frame)
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |_, hitbox, window, cx| {
                        settings.update(cx, |settings, cx| settings.paint(&hitbox, window, cx))
                    },
                )
                .size_full(),
            )
            // Controls are placed in window points and clipped to the page column.
            .child(
                div()
                    .absolute()
                    .left(column.origin.x - self.frame.origin.x)
                    .top(column.origin.y - self.frame.origin.y)
                    .w(column.size.width)
                    .h(column.size.height)
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left(-column.origin.x)
                            .top(-column.origin.y)
                            .children(controls),
                    ),
            )
            // The overlay scrollbar over the controls, and the colour picker over everything.
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, cx| bar.read(cx).paint_bar(window),
                )
                .absolute()
                .size_full(),
            )
            .children(self.picker.clone())
    }
}

/// Makes the file of the theme `id`, or of what is in use for none (`app_ffi::theme_file`), away
/// from the UI thread since it packs pictures, and hands it to the system's share sheet beside
/// `at`. The core leaves a notice of a file it could not make.
fn share_theme(id: String, at: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Settings>) {
    let made = cx.background_spawn(async move { theme_file(&id) });
    cx.spawn_in(window, async move |settings, cx| {
        let Some(file) = made.await else {
            return;
        };
        let _ = settings.update_in(cx, |_, window, _| {
            crate::effects::share(&[file], at, window);
        });
    })
    .detach();
}
