//! The start box (`sessions::begin`): the message box at the foot of a tab that shows
//! nothing, where a conversation has its own, and where a session begins with what is said in
//! it. The window shows it while no file
//! or settings is in the tab and an agent that starts a conversation is offered
//! (`Workspace::begins`).
//!
//! The core lays the box out and says what it starts (`begin::place`, `begin::begins`). This
//! screen keeps the field and the files attached, draws the box's buttons as a conversation's
//! are drawn and the agent's name on the line under it, and turns Return, a press on the button
//! at the right and a row of the name's menu into the core's `begin`. While a command is being
//! typed, the list of what the agent takes is over the box, as over a conversation's
//! (`command_list`). The session started shows in the tab, and its conversation says what was
//! typed here as it first shows (`conversation::Shown::take_draft`).

use super::command_list::{CommandList, PressedOn};
use super::microphone::{self, Microphone, paint_quiet, placed as in_frame};
use super::terminal::conversation::paint_part;
use super::{Ask, Screen, on_bubble};
use gpui::{
    App, AppContext, Bounds, Context, DispatchPhase, Entity, EventEmitter, ExternalPaths,
    Focusable, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render, ScrollEvent,
    StatefulInteractiveElement, Styled, Subscription, Window, canvas, div, point, px, size,
};
use kit::controls::input::{
    Changed as FieldTyped, Command as FieldCommand, Down as FieldDown, Field, Ground, Keys,
    Paste as FieldPaste, Placeholder, Shape, Up as FieldUp,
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
use northroom_core::sessions::begin::{self, Begins, Does, NUMBER, Placed};
use northroom_core::sessions::conversation::ffi::{
    BeginLine, Commands, Drawn, FooterWord, Listed, Role, begin_attached, begin_command,
    begin_commands, begin_dictation, begin_line, begin_tiles, conversation_begins,
    conversation_picks_files_with, keep_pasted,
};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

/// A button of the box, or a word under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    /// The plus: lists what the box takes.
    Lists,
    Microphone,
    /// Starts the session, as Return does.
    Says,
    /// The name of the agent a session starts with, which lists the others.
    Agent,
    /// A word of the line after it, by its place: an option a session starts with, whose
    /// values a press lists.
    Option(usize),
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
    /// The list over the box of what the agent takes by name, and whether Escape put it away
    /// for what is typed now.
    list: CommandList,
    dismissed: bool,
    /// What the list is for while a button opened it, the plus or a word of the line: what is
    /// typed in the box stays as it is.
    menu: Option<String>,
    /// What the pointer resting on each option's word is told, in the line's order.
    hints: Vec<String>,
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
            list: CommandList::default(),
            dismissed: false,
            menu: None,
            hints: Vec::new(),
            lines: 1,
            _events: events,
        }
    }

    /// Shows the box in a tab at `area`, or with none puts it away.
    pub fn show(&mut self, area: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        if self.area != area {
            if area.is_none() {
                self.microphone.put_away(NUMBER);
                self.menu = None;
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

    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.field.focus_handle(cx).is_focused(window)
    }

    /// Where the words of the line under the box in a tab at `area` end: Home's dots are on the
    /// same line.
    pub fn line_ends(&self, area: Bounds<Pixels>) -> f64 {
        let Some(begins) = &self.begins else {
            return 0.0;
        };
        let line = begin_line(begins, begin::line_under(framed(area)));
        let ends = |word: &FooterWord| word.square.x + word.square.width;
        let agent = line.agent.x + line.agent.width;
        line.words.iter().map(ends).fold(agent, f64::max)
    }

    /// Gives the box the keys.
    pub fn take_keys(&self, window: &mut Window, cx: &mut App) {
        let keys = self.field.focus_handle(cx);
        window.focus(&keys, cx);
    }

    fn typed(&mut self, _: &Entity<Field>, _: &FieldTyped, _: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.dismissed = false;
        self.list.start_over();
        cx.notify();
    }

    /// Return picks the row lit in the list, starts the session, or ends listening while the
    /// person is heard; Tab types the row out; Escape drops what was being said, or puts the
    /// list away. ⇧Tab, which a dialog would take, does nothing here.
    fn key(
        &mut self,
        _: &Entity<Field>,
        command: &FieldCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            FieldCommand::Return => self.says(window, cx),
            FieldCommand::Escape if dictation_cancelled(NUMBER) => cx.notify(),
            FieldCommand::Escape => {
                self.dismissed |= self.list.shows();
                self.menu = None;
                cx.notify();
            }
            FieldCommand::Tab => {
                if let Some(row) = self.lit_row(cx) {
                    self.complete(&row, cx);
                }
            }
            FieldCommand::BackTab => {}
        }
    }

    /// Up and Down light the row before and after while the list shows, and are not the
    /// field's then.
    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        if self.list.step(down) {
            cx.notify();
            cx.stop_propagation();
        }
    }

    /// The row lit in the list; none when no list shows.
    fn lit_row(&self, cx: &App) -> Option<Listed> {
        let begins = self.begins.as_ref().filter(|_| self.list.shows())?;
        begin_command(begins, self.listed_for(cx), self.list.lit())
    }

    /// What the list is for: what a button opened it with, else what is typed.
    fn listed_for<'a>(&'a self, cx: &'a App) -> &'a str {
        let typed = &self.field.read(cx).editing.content;
        self.menu.as_deref().unwrap_or(typed)
    }

    /// Puts `typed` in the box.
    fn put(&mut self, typed: &str, cx: &mut Context<Self>) {
        self.field
            .update(cx, |field, cx| field.set_content(typed, cx));
        self.dismissed = false;
        self.list.start_over();
        cx.notify();
    }

    /// Types `row` of the list out, as a conversation's box does. While a button opened the
    /// list, what follows the row is listed and the box stays as it is; a command that takes
    /// words goes in the box before them.
    fn complete(&mut self, row: &Listed, cx: &mut Context<Self>) {
        if self.menu.is_none() {
            self.put(&row.typed, cx);
        } else if row.input {
            self.menu = None;
            let words = format!("{}{}", row.typed, self.field.read(cx).editing.content);
            self.put(&words, cx);
        } else {
            self.menu = Some(row.typed.clone());
            self.list.start_over();
            cx.notify();
        }
    }

    /// What was picked or said is done with: the list a button opened is put away and the box
    /// left as it is, else the box is emptied.
    fn empty(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_none() {
            self.put("", cx);
        }
        self.list.start_over();
        cx.notify();
    }

    /// Return, or the button at the right: ends listening while the person is heard, which says
    /// what is in the box once it is written down; else starts the session.
    fn says(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if dictation_ended(NUMBER) {
            cx.notify();
        } else {
            self.start(window, cx);
        }
    }

    /// Starts a session with the agent the box names, saying what is typed with the files
    /// attached (`begin::begin`), and empties the box. Nothing while it holds nothing. While the
    /// list shows, its row lit is what is said, as in a conversation: one that goes on, or takes
    /// words, is typed out instead, and one that is the box's own to do starts nothing
    /// (`begin::does`).
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.lit_row(cx);
        if let Some(row) = row
            .as_ref()
            .filter(|row| row.input || row.goes_on || !row.command)
        {
            self.complete(row, cx);
            return;
        }
        let Some(begins) = &self.begins else {
            return;
        };
        let typed = || self.listed_for(cx).to_owned();
        let words = row.map_or_else(typed, |row| row.typed);
        match begin::does(&begins.takes, &words) {
            Some(Does::PicksFiles) => {
                self.empty(cx);
                self.pick_files(window, cx);
                return;
            }
            Some(Does::Sets(option, value)) => {
                self.empty(cx);
                self.set(&option, &value, cx);
                return;
            }
            None => {}
        }
        if !begin::begin(&begins.command, &words, &self.files) {
            return;
        }
        self.files.clear();
        self.empty(cx);
        cx.emit(Ask::Tooltip(None));
        cx.emit(Ask::Changed);
    }

    /// The next session starts with `option` set to `value`, which the line under the box says.
    fn set(&mut self, option: &str, value: &str, cx: &mut Context<Self>) {
        if let Some(begins) = &self.begins {
            begin::set(begins, option, value);
        }
        self.read_again(cx);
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
                // What was heard is said, and not the row lit in a list a button opened.
                if self.menu.take().is_some() {
                    self.list.gone();
                }
                self.start(window, cx);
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
        // Home's dots stand clear of the line.
        cx.emit(Ask::Changed);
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
            (Some(Control::Option(index)), Some(_)) => {
                let hint = self.hints.get(index);
                hint.map(|hint| (at, hint.clone()))
            }
            (Some(Control::Says), Some(_)) => Some((at, begin::says_hint().to_owned())),
            (Some(Control::Lists), Some(_)) => Some((at, begin::lists_hint().to_owned())),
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
            self.menu = None;
            cx.emit(Ask::Choices {
                menu,
                at: point(left, px(top as f32)),
                run,
            });
        }
        self.pressed(window, cx);
    }

    /// The plus was pressed: the list of what the box takes opens over it, as typing the mark
    /// that begins a command lists it, or is put away again. What is typed stays as it is.
    fn press_lists(&mut self) {
        self.menu = match self.menu {
            Some(_) => None,
            None => Some(conversation_begins()),
        };
        self.dismissed = false;
        self.list.start_over();
    }

    /// The word of the line that `lists` an option's values was pressed: they are listed the
    /// same way, or put away again.
    fn press_option(&mut self, lists: &str) {
        self.menu = match self.menu.as_deref() == Some(lists) {
            true => None,
            false => Some(lists.to_owned()),
        };
        self.dismissed = false;
        self.list.start_over();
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

    /// The ground of the line under the box over a skin's picture, one under all its words.
    /// Nothing on a plain tab.
    fn paint_line_ground(&self, whole: Bounds<Pixels>, window: &mut Window) {
        if self.pictured.get() {
            kit::draw::rounded(window, whole, color(Token::Panel), CONTROL_RADIUS);
        }
    }

    /// Lights the word of the line at `square` while its list is `open`, or the pointer is over
    /// it and it takes a press, as a conversation's line lights its words.
    fn paint_word(
        &self,
        control: Control,
        open: bool,
        square: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let chooses = self.begins.as_ref().is_some_and(|begins| begins.chooses);
        let pointed = self.over == Some(control) && (control != Control::Agent || chooses);
        if !open && !pointed {
            return;
        }
        let ground = match self.pictured.get() {
            true => color(Token::Accent),
            false => mixed(Token::Foreground, 0.08),
        };
        kit::draw::rounded(window, square, ground, CONTROL_RADIUS);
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
        let (lists, plus) = (bounds(placed.lists), bounds(placed.plus));
        let lists = Self::button(
            "begin-lists",
            Control::Lists,
            lists,
            |screen, _, _, _| screen.press_lists(),
            move |screen, window, cx| {
                let lit = screen.over == Some(Control::Lists) || screen.menu.is_some();
                let lit = lit.then_some(lists);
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
            |screen, press, window, cx| {
                if press.click_count <= 1 {
                    screen.says(window, cx);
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
            .capture_action(cx.listener(|screen, _: &FieldUp, _, cx| screen.step(false, cx)))
            .capture_action(cx.listener(|screen, _: &FieldDown, _, cx| screen.step(true, cx)))
            .capture_key_down(cx.listener(Self::microphone_key))
            .on_key_up(cx.listener(Self::microphone_key_up))
            .child(self.field.clone())
            .child(drop)
            .child(lists)
            .children(microphone)
            .child(says)
            .children(self.line(placed, cx))
            .children(self.tiles(&placed, cx))
            .children(self.commands(area, &placed, cx))
    }
}

impl Begin {
    /// The line under the box as `placed`: the agent's name, a press on which lists the others,
    /// then what a session starts with, each word a press on which lists its values.
    fn line(&mut self, placed: Placed, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let Some(begins) = &self.begins else {
            return Vec::new();
        };
        let BeginLine {
            drawn,
            agent,
            words,
        } = begin_line(begins, placed.line);
        self.hints = words.iter().map(|word| word.hint.clone()).collect();
        let agent = bounds(agent);
        let squares: Vec<_> = words
            .iter()
            .map(|word| in_frame(&word.square, Bounds::default()))
            .collect();
        let whole = squares.iter().fold(agent, |all, one| all.union(one));
        let screen = cx.entity();
        let ground = canvas(
            |_, _, _| (),
            move |_, (), window, cx| screen.read(cx).paint_line_ground(whole, window),
        );
        // The words are drawn over the light under the one the pointer is on.
        let said = canvas(
            |_, _, _| (),
            move |_, (), window, cx| paint_whole(&drawn, window, cx),
        );
        let mut line = vec![ground.absolute().size_full().into_any_element()];
        let name = Self::button(
            "begin-agent",
            Control::Agent,
            agent,
            move |screen, _, window, cx| {
                screen.press_agent(agent.left(), &placed, window, cx);
            },
            move |screen, window, _| screen.paint_word(Control::Agent, false, agent, window),
            cx,
        );
        line.push(name.into_any_element());
        for (index, (word, square)) in words.into_iter().zip(squares).enumerate() {
            line.push(Self::option(index, word, square, cx).into_any_element());
        }
        line.push(said.absolute().size_full().into_any_element());
        line
    }

    /// The `word` at `index` of the line, at `square`.
    fn option(
        index: usize,
        word: FooterWord,
        square: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let name = match word.role {
            Role::Model => "begin-model",
            Role::Effort => "begin-effort",
            Role::Mode => "begin-mode",
            Role::Other => "begin-option",
        };
        let control = Control::Option(index);
        let lists = word.lists.clone();
        Self::button(
            name,
            control,
            square,
            move |screen, _, _, _| screen.press_option(&word.lists),
            move |screen, window, _| {
                let open = screen.menu.as_ref() == Some(&lists);
                screen.paint_word(control, open, square, window);
            },
            cx,
        )
    }

    /// The list over the box as `placed` in the tab at `area`, of what the agent takes by name
    /// that what is typed could be.
    fn commands(
        &mut self,
        area: Bounds<Pixels>,
        placed: &Placed,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let room = (placed.frame.width, placed.top() - framed(area).y);
        let begins = self.begins.as_ref().filter(|_| !self.dismissed);
        let list = begins.and_then(|begins| {
            begin_commands(begins, self.listed_for(cx), self.list.place(), room)
        });
        let Some(list) = list else {
            // A list a button opened that has nothing in it is put away.
            self.menu = None;
            self.list.gone();
            return None;
        };
        let frame = Bounds {
            origin: point(px(placed.frame.x as f32), area.top()),
            size: size(px(placed.frame.width as f32), area.size.height),
        };
        let at = in_frame(&list.frame, frame);
        let screen = cx.entity();
        let drawn = canvas(
            |_, _, _| (),
            move |_, (), window, cx| Self::paint_list(&screen, list, frame, window, cx),
        );
        let element = kit::controls::placed("begin-list", cx.entity_id(), at)
            .occlude()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press_list))
            .on_scroll(cx.listener(Self::wheel_list))
            .child(drawn.size_full());
        Some(element.into_any_element())
    }

    /// Draws the `list` in the tab's column at `frame`, and hears the pointer's moves and the
    /// button coming up wherever they are, for the row lit and the scrollbar's knob.
    fn paint_list(
        screen: &Entity<Self>,
        list: Commands,
        frame: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        screen.update(cx, |screen, cx| {
            screen.list.paint(list, false, frame, window, cx);
        });
        let moved = screen.clone();
        on_bubble(window, move |event: &MouseMoveEvent, _, cx| {
            moved.update(cx, |screen, cx| {
                if screen.list.point(event.position).changed {
                    cx.notify();
                }
            });
        });
        Self::hear_presses_off(screen.clone(), window, cx);
        let released = screen.clone();
        on_bubble(window, move |event: &MouseUpEvent, _, cx| {
            released.update(cx, |screen, cx| {
                if event.button == MouseButton::Left && screen.list.release() {
                    cx.notify();
                }
            });
        });
    }

    /// A press off the list puts away one a button opened, but for a press on the button, which
    /// puts it away itself.
    fn hear_presses_off(screen: Entity<Self>, window: &mut Window, cx: &App) {
        let within = screen.read(cx).list.frame();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
            let on_list = within.is_some_and(|frame| kit::core::contains(&frame, event.position));
            if phase == DispatchPhase::Capture && !on_list {
                screen.update(cx, Self::pressed_off);
            }
        });
    }

    fn pressed_off(&mut self, cx: &mut Context<Self>) {
        let on_button = matches!(self.over, Some(Control::Lists | Control::Option(_)));
        if !on_button && self.menu.take().is_some() {
            cx.notify();
        }
    }

    /// A press on the list: a row is picked, as Return picks the one lit. The keys stay the
    /// box's.
    fn press_list(&mut self, press: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.list.press(press.position) == Some(PressedOn::Row) {
            self.start(window, cx);
        }
        self.pressed(window, cx);
    }

    /// A wheel or trackpad event on the list scrolls its rows, and nothing under it.
    fn wheel_list(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.list.wheel(event) == Some(true) {
            cx.notify();
        }
        cx.stop_propagation();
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
