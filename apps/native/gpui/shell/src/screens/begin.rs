//! The start box (`sessions::begin`): the message box at the foot of a tab that shows
//! nothing, where a conversation has its own, and where a session begins with what is said in
//! it. The window shows it while no file
//! or settings is in the tab and an agent that starts a conversation is offered
//! (`Workspace::begins`).
//!
//! The core lays the box out and says what it starts (`begin::place`, `begin::begins`). This
//! screen keeps the field and the files attached, draws the box's buttons as a conversation's
//! are drawn and the agent's name on the line under it, and turns Return, a press on the button
//! at the right and a row of the name's menu into the core's `begin`. The session started shows in the tab, and its conversation says what was
//! typed here as it first shows (`conversation::Shown::take_draft`).

use super::microphone::{self, Microphone, paint_quiet};
use super::terminal::conversation::paint_part;
use super::{Ask, Screen};
use gpui::{
    App, AppContext, Bounds, Context, Entity, EventEmitter, ExternalPaths, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent,
    MouseUpEvent, ParentElement, Pixels, Render, StatefulInteractiveElement, Styled, Subscription,
    Window, canvas, div, point, px, size,
};
use kit::controls::input::{
    Changed as FieldTyped, Command as FieldCommand, Field, Ground, Keys, Paste as FieldPaste,
    Placeholder, Shape,
};
use kit::menu::{Menus, Run};
use kit::nr::{NrWindowLayout, nr_script_run};
use kit::theme::{CONTROL_RADIUS, Face, Token, color, mixed};
use northroom_core::board::Frame;
use northroom_core::dictation::Then;
use northroom_core::dictation::ffi::{
    dictation_cancelled, dictation_ended, dictation_offered, dictation_pressed, dictation_released,
};
use northroom_core::glyph::Glyph;
use northroom_core::sessions::begin::{self, Begins, NUMBER, Placed};
use northroom_core::sessions::conversation::ffi::{
    Drawn, begin_agent, begin_attached, begin_dictation, begin_tiles,
    conversation_picks_files_with, keep_pasted,
};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

/// A button of the box, or a word under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    /// Attaches files to what is said.
    Attach,
    Microphone,
    /// Starts the session, as Return does.
    Says,
    /// The name of the agent a session starts with, which lists the others.
    Agent,
}

/// Where the tab's hint, "Search ⌘K", goes while the tab shows nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hinted {
    /// The tab has no box: the tab's middle.
    Tab,
    /// The end of the box's line, in this room of the window, while the box is empty.
    Box(Frame),
    /// Nowhere: something is typed in the box, or the box is too narrow for it.
    Nowhere,
}

pub struct Begin {
    field: Entity<Field>,
    /// The tab's frame in the window while the tab shows the box.
    area: Option<Bounds<Pixels>>,
    /// What the box starts, as the core last said; none while it offers nothing.
    begins: Option<Begins>,
    /// The files that go with what is said.
    files: Vec<PathBuf>,
    microphone: Microphone,
    /// Whether a skin's picture is behind the box, where the agent's name has a ground of its
    /// own to be read on (`Workspace::empty_picture`).
    pictured: Rc<Cell<bool>>,
    /// The command of the row picked in the name's menu, which the box starts while it is
    /// offered.
    picked: Option<String>,
    /// The button the pointer is over.
    over: Option<Control>,
    /// How many lines the widgets were told the box has.
    lines: usize,
    _events: [Subscription; 2],
}

/// `frame`, which the core gives in window points, as GPUI takes it.
fn bounds(frame: Frame) -> Bounds<Pixels> {
    Bounds {
        origin: point(px(frame.x as f32), px(frame.y as f32)),
        size: size(px(frame.width as f32), px(frame.height as f32)),
    }
}

impl Begin {
    pub fn new(pictured: Rc<Cell<bool>>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let mut field = Field::new("", "", window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Message;
            field.blinks = !nr_script_run().scripted;
            field
        });
        let events = [
            cx.subscribe_in(&field, window, Self::typed),
            cx.subscribe_in(&field, window, Self::key),
        ];
        Self {
            field,
            area: None,
            begins: None,
            files: Vec::new(),
            microphone: Microphone::default(),
            pictured,
            picked: None,
            over: None,
            lines: 1,
            _events: events,
        }
    }

    /// Shows the box in a tab at `area`, or with none puts it away.
    pub fn show(&mut self, area: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        if self.area != area {
            if area.is_none() {
                self.microphone.put_away(NUMBER);
            }
            self.area = area;
            cx.notify();
        }
    }

    /// Whether the tab has the box: it is shown, and offers something to start.
    pub fn shows(&self) -> bool {
        self.area.is_some() && self.begins.is_some()
    }

    /// Where the box is in the tab at `area`, laid out for the lines typed in it.
    fn placed(&self, area: Bounds<Pixels>, cx: &App) -> Placed {
        begin::place(
            framed(area),
            self.field.read(cx).line_count(),
            &begin_tiles(&self.files),
            dictation_offered(),
        )
    }

    /// How much higher the box and what is attached over it reach than the box at rest, in a tab
    /// at `area`.
    pub fn grows(&self, area: Bounds<Pixels>, cx: &App) -> f64 {
        begin::rests(framed(area)).y - self.placed(area, cx).top()
    }

    /// Where the tab's hint goes (`Hinted`): in the box while it is empty, as what it takes
    /// is said there.
    pub fn hinted(&self, cx: &App) -> Hinted {
        let Some(area) = self.area.filter(|_| self.begins.is_some()) else {
            return Hinted::Tab;
        };
        if !self.field.read(cx).editing.content.is_empty() {
            return Hinted::Nowhere;
        }
        let room = self.placed(area, cx).hint;
        room.map_or(Hinted::Nowhere, Hinted::Box)
    }

    /// Gives the box the keys.
    pub fn take_keys(&self, window: &mut Window, cx: &mut App) {
        let keys = self.field.focus_handle(cx);
        window.focus(&keys, cx);
    }

    fn typed(&mut self, _: &Entity<Field>, _: &FieldTyped, _: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }

    /// Return starts the session, or ends listening while the person is heard; Escape drops what
    /// was being said. The other keys a dialog would take do nothing here.
    fn key(
        &mut self,
        _: &Entity<Field>,
        command: &FieldCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            FieldCommand::Return => self.says(cx),
            FieldCommand::Escape if dictation_cancelled(NUMBER) => cx.notify(),
            FieldCommand::Escape | FieldCommand::Tab | FieldCommand::BackTab => {}
        }
    }

    /// Return, or the button at the right: ends listening while the person is heard, which says
    /// what is in the box once it is written down; else starts the session.
    fn says(&mut self, cx: &mut Context<Self>) {
        if dictation_ended(NUMBER) {
            cx.notify();
        } else {
            self.start(cx);
        }
    }

    /// Starts a session with the agent the box names, saying what is typed with the files
    /// attached (`begin::begin`), and empties the box. Nothing while it holds nothing.
    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(begins) = &self.begins else {
            return;
        };
        let words = self.field.read(cx).editing.content.clone();
        if !begin::begin(&begins.command, &words, &self.files) {
            return;
        }
        self.files.clear();
        self.field.update(cx, |field, cx| field.set_content("", cx));
        cx.emit(Ask::Tooltip(None));
        cx.emit(Ask::Changed);
    }

    /// Attaches the files at `paths` to what is said.
    fn attach(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        self.files.extend_from_slice(paths);
        // The widgets over the box make room for them.
        cx.emit(Ask::Changed);
        cx.notify();
    }

    /// Asks the person which files go with what is said, with the system's file picker.
    fn pick_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            // Where the system's picker takes only one or the other, it is files.
            directories: cx.can_select_mixed_files_and_dirs(),
            multiple: true,
            prompt: Some(conversation_picks_files_with().into()),
        });
        cx.spawn_in(window, async move |screen, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let _ = screen.update(cx, |screen, cx| screen.attach(&paths, cx));
        })
        .detach();
    }

    /// Paste with files or a picture on the clipboard attaches them; words are the field's to
    /// paste.
    fn paste(&mut self, _: &FieldPaste, _: &mut Window, cx: &mut Context<Self>) {
        let mut files = kit::platform::read_clipboard_files(cx);
        if files.is_empty() {
            let picture = kit::platform::clipboard_picture(cx);
            files.extend(picture.and_then(|(bytes, ending)| keep_pasted(&bytes, ending)));
        }
        if !files.is_empty() {
            self.attach(&files, cx);
            cx.stop_propagation();
        }
    }

    /// The microphone's key in the box: down, it is a press on the microphone, and it is not
    /// the field's to type.
    fn microphone_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if microphone::is_key(&event.keystroke) && dictation_offered() {
            self.microphone.key(NUMBER);
            cx.notify();
            cx.stop_propagation();
        }
    }

    fn microphone_key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "space" && self.microphone.key_up(NUMBER) {
            cx.notify();
        }
    }

    fn release_microphone(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        dictation_released(NUMBER);
        cx.notify();
    }

    /// Settles the microphone as the core says it is now, and puts what was heard in the box.
    fn listen(&mut self, placed: &Placed, window: &mut Window, cx: &mut Context<Self>) {
        let Some(begins) = &self.begins else {
            return;
        };
        let asks = begins.asks.clone();
        let asked = |loud| begin_dictation(placed, loud, &asks);
        let Some(heard) = self.microphone.listen(NUMBER, asked, cx) else {
            return;
        };
        if let Some(says) = self.microphone.shows.as_ref().map(|shows| &shows.asks) {
            self.field
                .update(cx, |field, cx| microphone::ask(field, says, cx));
        }
        if let Some(heard) = heard {
            self.field.update(cx, |field, cx| {
                microphone::put_in(field, &heard.words, window, cx);
            });
            if heard.then == Then::AreSaid {
                self.start(cx);
            }
        }
    }

    /// The row of the name's menu that starts `command` was picked: the box starts it.
    fn pick(&mut self, command: &str, cx: &mut Context<Self>) {
        self.picked = Some(command.to_owned());
        self.read_again(cx);
    }

    /// Reads again what the box starts, and says it where the box is empty.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        let begins = begin::begins(self.picked.as_deref());
        if self.begins == begins {
            return;
        }
        let asks = begins.as_ref().map(|begins| begins.asks.clone());
        self.field.update(cx, |field, cx| {
            field.placeholder = asks.map_or(Placeholder::Nothing, Placeholder::Words);
            cx.notify();
        });
        self.begins = begins;
        cx.notify();
    }

    fn hover(&mut self, control: Control, over: bool, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        let now = over.then_some(control);
        if !over && self.over != Some(control) {
            return;
        }
        self.over = now;
        let hint = match (now, &self.begins) {
            (Some(Control::Agent), Some(begins)) => Some((at, begins.hint.clone())),
            (Some(Control::Says), Some(_)) => Some((at, begin::says_hint().to_owned())),
            (Some(Control::Attach), Some(_)) => Some((at, begin::attach_hint().to_owned())),
            (Some(Control::Microphone), Some(_)) => {
                let shows = self.microphone.shows.as_ref();
                shows.map(|shows| (at, shows.hint.clone()))
            }
            _ => None,
        };
        cx.emit(Ask::Tooltip(hint));
        cx.notify();
    }

    /// A button of the box was pressed: the press is not the box's, and the keys go to the
    /// box.
    fn pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_keys(window, cx);
        window.prevent_default();
        cx.stop_propagation();
        cx.emit(Ask::Tooltip(None));
        cx.notify();
    }

    /// A press on the agent's name, which begins at `left`, lists what else the box can start,
    /// over the box as `placed`.
    fn press_agent(
        &mut self,
        left: Pixels,
        placed: &Placed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.begins.as_ref().is_some_and(|begins| begins.chooses) {
            let menu = begin::begins_menu(self.picked.as_deref());
            let top = placed.menu_top(f64::from(Menus::height_of(&menu)));
            let screen = cx.entity();
            let run: Run = Rc::new(move |entry, _, cx| {
                if let Some(command) = begin::picked(&entry.id) {
                    screen.update(cx, |screen, cx| screen.pick(command, cx));
                }
            });
            cx.emit(Ask::Choices {
                menu,
                at: point(left, px(top as f32)),
                run,
            });
        }
        self.pressed(window, cx);
    }

    /// A button of the box at `square`: a press on it is not the box's, and the pointer over
    /// it is told what it does.
    fn control(
        name: &'static str,
        control: Control,
        square: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        kit::controls::placed(name, cx.entity_id(), square)
            .occlude()
            .cursor_pointer()
            .on_hover(cx.listener(move |screen, over: &bool, _, cx| {
                screen.hover(control, *over, square, cx);
            }))
    }

    /// A button of the box at `square` that `press` answers and `paint` draws.
    fn button(
        name: &'static str,
        control: Control,
        square: Bounds<Pixels>,
        press: impl Fn(&mut Self, &MouseDownEvent, &mut Window, &mut Context<Self>) + 'static,
        paint: impl Fn(&Self, &mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let screen = cx.entity();
        Self::control(name, control, square, cx)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |screen, event: &MouseDownEvent, window, cx| {
                    press(screen, event, window, cx);
                    screen.pressed(window, cx);
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, cx| {
                        screen.update(cx, |screen, cx| paint(screen, window, cx));
                    },
                )
                .size_full(),
            )
    }

    /// Draws the agent's `name` in its `square`: on a ground while the pointer is over a name
    /// that takes a press, as a conversation's line lights its words, and on one of its own over
    /// a skin's picture, as the tab's hint has there.
    fn paint_agent(&self, name: &Drawn, square: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let chooses = self.begins.as_ref().is_some_and(|begins| begins.chooses);
        let lit = chooses && self.over == Some(Control::Agent);
        if self.pictured.get() {
            let ground = if lit { Token::Accent } else { Token::Panel };
            kit::draw::rounded(window, square, color(ground), CONTROL_RADIUS);
        } else if lit {
            kit::draw::rounded(
                window,
                square,
                mixed(Token::Foreground, 0.08),
                CONTROL_RADIUS,
            );
        }
        paint_whole(name, window, cx);
    }

    /// Draws the button that starts the session, as a conversation's box draws the one that
    /// says what is in it: lit in the theme's call to action once something is typed or
    /// attached or the person is heard, faint until then.
    fn paint_says(
        &self,
        square: Bounds<Pixels>,
        arrow: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let heard = self.microphone.shows.as_ref();
        let heard = heard.is_some_and(|shows| shows.bars.is_some());
        let typed = !self.field.read(cx).editing.content.trim().is_empty();
        let (ground, ink) = if typed || heard || !self.files.is_empty() {
            (color(Token::Cta), color(Token::CtaForeground))
        } else {
            (mixed(Token::Foreground, 0.1), color(Token::MutedForeground))
        };
        kit::draw::rounded(window, square, ground, CONTROL_RADIUS);
        kit::icons::draw(window, cx, Glyph::ArrowUp, arrow, ink);
    }
}

impl EventEmitter<Ask> for Begin {}

impl Screen for Begin {
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.read_again(cx);
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        self.show(Some(frame), cx);
    }
}

impl Render for Begin {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The widgets over the box make room for its lines, which are known once it was drawn.
        let lines = self.field.read(cx).line_count();
        if std::mem::replace(&mut self.lines, lines) != lines {
            cx.emit(Ask::Changed);
        }
        let root = div().absolute().top_0().left_0().size_full();
        let Some(area) = self.area.filter(|_| self.begins.is_some()) else {
            return root;
        };
        let placed = self.placed(area, cx);
        self.listen(&placed, window, cx);
        let (at, words) = (bounds(placed.frame), bounds(placed.words));
        self.field.update(cx, |field, cx| {
            field.shape = Shape::Wrapped {
                line_height: placed.face.1 as f32,
            };
            field.face = Face::sans(placed.face.0 as f32, 400.0);
            if field.frame != at || field.words != words {
                field.place(at, words, cx);
            }
        });
        let (attach, plus) = (bounds(placed.attach), bounds(placed.plus));
        let attach = Self::button(
            "begin-attach",
            Control::Attach,
            attach,
            |screen, _, window, cx| screen.pick_files(window, cx),
            move |screen, window, cx| {
                let lit = (screen.over == Some(Control::Attach)).then_some(attach);
                paint_quiet(Glyph::Plus, plus, lit, window, cx);
            },
            cx,
        );
        let microphone = placed.microphone.map(|square| {
            Self::button(
                "begin-microphone",
                Control::Microphone,
                bounds(square),
                |_, _, _, _| dictation_pressed(NUMBER),
                |screen, window, cx| {
                    let lit = screen.over == Some(Control::Microphone);
                    let window_whole = Bounds::default();
                    screen.microphone.paint(window_whole, lit, window, cx);
                },
                cx,
            )
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_microphone))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_microphone))
        });
        let (says, arrow) = (bounds(placed.says), bounds(placed.arrow));
        let says = Self::button(
            "begin-says",
            Control::Says,
            says,
            |screen, press, _, cx| {
                if press.click_count <= 1 {
                    screen.says(cx);
                }
            },
            move |screen, window, cx| screen.paint_says(says, arrow, window, cx),
            cx,
        );
        let drop = kit::controls::placed("begin-drop", cx.entity_id(), at).on_drop(cx.listener(
            |screen, dropped: &ExternalPaths, window, cx| {
                screen.attach(dropped.paths(), cx);
                screen.take_keys(window, cx);
            },
        ));
        root.capture_action(cx.listener(Self::paste))
            .capture_key_down(cx.listener(Self::microphone_key))
            .on_key_up(cx.listener(Self::microphone_key_up))
            .child(self.field.clone())
            .child(drop)
            .child(attach)
            .children(microphone)
            .child(says)
            .children(self.agent(placed, cx))
            .children(self.tiles(&placed, cx))
    }
}

impl Begin {
    /// The agent's name on the line under the box as `placed`: a press on it lists the others.
    fn agent(&self, placed: Placed, cx: &mut Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        let (name, square) = begin_agent(&self.begins.as_ref()?.name, placed.line);
        let square = bounds(square);
        Some(Self::button(
            "begin-agent",
            Control::Agent,
            square,
            move |screen, _, window, cx| {
                screen.press_agent(square.left(), &placed, window, cx);
            },
            move |screen, window, cx| screen.paint_agent(&name, square, window, cx),
            cx,
        ))
    }

    /// The tiles of the files attached over the box as `placed`, and on each the square a press
    /// takes it off by.
    fn tiles(&self, placed: &Placed, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let Some(row) = placed.attached else {
            return Vec::new();
        };
        let (tiles, offs) = begin_attached(&begin_tiles(&self.files), row);
        let corner = point(px(row.x as f32), px(0.0));
        let tiles = canvas(
            |_, _, _| (),
            move |_, (), window, cx| {
                let height = f64::from(f32::from(window.viewport_size().height));
                paint_part(&tiles.marks(), corner, height, window, cx);
            },
        );
        let off = |(index, square): (usize, Frame)| {
            div()
                .id(("begin-off", index))
                .absolute()
                .left(px(square.x as f32))
                .top(px(square.y as f32))
                .w(px(square.width as f32))
                .h(px(square.height as f32))
                .occlude()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |screen, _: &MouseDownEvent, window, cx| {
                        if index < screen.files.len() {
                            screen.files.remove(index);
                            cx.emit(Ask::Changed);
                        }
                        screen.pressed(window, cx);
                    }),
                )
                .into_any_element()
        };
        let mut drawn = vec![tiles.absolute().size_full().into_any_element()];
        drawn.extend(offs.into_iter().enumerate().map(off));
        drawn
    }
}

/// Draws `drawn`, which is laid out in the window.
fn paint_whole(drawn: &Drawn, window: &mut Window, cx: &mut App) {
    let height = f64::from(f32::from(window.viewport_size().height));
    paint_part(&drawn.marks(), point(px(0.0), px(0.0)), height, window, cx);
}

fn framed(area: Bounds<Pixels>) -> Frame {
    Frame {
        x: f64::from(f32::from(area.origin.x)),
        y: f64::from(f32::from(area.origin.y)),
        width: f64::from(f32::from(area.size.width)),
        height: f64::from(f32::from(area.size.height)),
    }
}
