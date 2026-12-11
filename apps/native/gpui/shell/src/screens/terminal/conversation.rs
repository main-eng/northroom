//! A session's conversation, drawn in place of its terminal's grid when the core says it shows
//! as one (`sessions::conversation`). The core reads the agent's history, lays its parts out
//! and says what a press does; this draws the marks it lends, as a page's are drawn, and
//! scrolls them with the kit's scroller, whose offset the core answers each draw.
//!
//! A press selects: dragged from, pressed twice for a word and three times for a block, and
//! with Shift to where it is. A press that selected nothing does, when the button comes up,
//! what the core says a press there does.
//!
//! Under it is the message box, the kit's field where the core places it: what is typed there
//! is said to the agent with Return (`conversation_say`), and Escape is pressed in the
//! terminal, which is how an agent is stopped.

use crate::screens::page::marks;
use gpui::{
    App, AppContext, Bounds, ContentMask, CursorStyle, Entity, FocusHandle, Focusable, Hitbox,
    MouseDownEvent, Pixels, Point, ScrollEvent, Window, point, px, size,
};
use kit::controls::input::{Field, Ground, Keys, Placeholder, Shape};
use kit::lists::scroll::Scroller;
use kit::motion::now;
use kit::nr::{NrCardMark, NrRect};
use kit::theme::{Face, Token, color};
use northroom_core::sessions::conversation::ffi::{
    Answered, Commands, Listed, Message, PartShown, Pressed, conversation_answer,
    conversation_attach, conversation_attach_picture, conversation_attached, conversation_command,
    conversation_commands, conversation_copied, conversation_detach, conversation_draft,
    conversation_dragged, conversation_keep_draft, conversation_message, conversation_message_asks,
    conversation_pressed, conversation_presses, conversation_put_away, conversation_refer,
    conversation_released, conversation_say, conversation_select_all, conversation_shown,
    conversation_stop,
};

/// The conversation a terminal's screen shows, when it shows one.
pub struct Shown {
    scroller: Scroller,
    /// Whether the conversation was drawn at the last draw, and not the terminal.
    shows: bool,
    /// The message box was given what the session's last view left typed in it.
    drafted: bool,
    /// The list of commands over the message box: the command lit and the first in view, as
    /// the core last said; whether Escape put the list away for what is typed now; and its
    /// rows in the window as last drawn, none when it does not show.
    lit: usize,
    first: usize,
    dismissed: bool,
    /// The list is the choices the agent gives with what it asks, as last drawn.
    asked: bool,
    listed: Vec<Bounds<Pixels>>,
    /// The row that names what is attached, in the window as last drawn.
    attached: Option<Bounds<Pixels>>,
    /// Whether the pointer is over something a press acts on.
    presses: bool,
    /// The button is held from a press on the conversation: the pointer's moves select.
    selecting: bool,
    /// Where the conversation was last drawn: the screen, down to the message box.
    room: Bounds<Pixels>,
    /// The message box, and what has the keys when it does.
    message: Entity<Field>,
    typing: FocusHandle,
}

/// `rect`, which the core gives from the top left corner of the view at `frame`, in the window.
fn in_window(rect: NrRect, frame: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds {
        origin: frame.origin + point(px(rect.x as f32), px(rect.y as f32)),
        size: size(px(rect.width as f32), px(rect.height as f32)),
    }
}

/// A view's width and height as the core takes them.
fn extent(frame: Bounds<Pixels>) -> (f64, f64) {
    (
        f64::from(f32::from(frame.size.width)),
        f64::from(f32::from(frame.size.height)),
    )
}

/// The marks a part lends and the frame of each.
fn lent(part: &PartShown) -> (&[NrCardMark], &[NrRect]) {
    if part.count == 0 {
        return (&[], &[]);
    }
    // SAFETY: the core lends `count` marks and as many frames until the conversation is next
    // asked for, which is the next draw.
    unsafe {
        (
            std::slice::from_raw_parts(part.marks, part.count),
            std::slice::from_raw_parts(part.bounds, part.count),
        )
    }
}

/// Draws the marks of `part` that are in a view `height` tall, the part's corner at `corner`
/// in the window and `top` under the view's top.
fn paint_part(
    part: &PartShown,
    corner: Point<Pixels>,
    height: f64,
    window: &mut Window,
    cx: &mut App,
) {
    let (marks, bounds) = lent(part);
    for (mark, frame) in marks.iter().zip(bounds) {
        let above = part.top + frame.y + frame.height < 0.0;
        let below = part.top + frame.y > height;
        if !above && !below {
            marks::paint(window, cx, mark, corner);
        }
    }
}

impl Shown {
    /// A conversation not shown yet, with its message box. A check's pictures keep the caret.
    pub fn new(blinks: bool, window: &mut Window, cx: &mut App) -> Self {
        let asks = conversation_message_asks();
        let message = cx.new(|cx| {
            let mut field = Field::new(asks, "", window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Message;
            field.placeholder = Placeholder::Words(asks.to_owned());
            field.blinks = blinks;
            field
        });
        let typing = message.focus_handle(cx);
        Self {
            scroller: Scroller::default(),
            shows: false,
            drafted: false,
            lit: 0,
            first: 0,
            dismissed: false,
            asked: false,
            listed: Vec::new(),
            attached: None,
            presses: false,
            selecting: false,
            room: Bounds::default(),
            message,
            typing,
        }
    }

    /// Whether the conversation was drawn at the last draw.
    pub fn shows(&self) -> bool {
        self.shows
    }

    /// The message box.
    pub fn message(&self) -> &Entity<Field> {
        &self.message
    }

    /// What has the keys while the message box does.
    pub fn typing(&self) -> &FocusHandle {
        &self.typing
    }

    /// The message box of the screen at `frame`, as the core places it for the lines typed in
    /// it now.
    fn message_place(&self, number: u64, frame: Bounds<Pixels>, cx: &App) -> Message {
        let lines = self.message.read(cx).line_count();
        conversation_message(number, extent(frame), lines)
    }

    /// Puts the message box where the core places it in the screen at `frame`. Its lines are
    /// counted at the width it is given, so it is as tall as what is typed in the same draw.
    pub fn place_message(&self, number: u64, frame: Bounds<Pixels>, cx: &mut App) {
        let wide = conversation_message(number, extent(frame), 1).words.width as f32;
        self.message.update(cx, |field, _| {
            field.words.size.width = px(wide);
        });
        let placed = self.message_place(number, frame, cx);
        let (at, words) = (
            in_window(placed.frame, frame),
            in_window(placed.words, frame),
        );
        self.message.update(cx, |field, cx| {
            field.shape = Shape::Wrapped {
                line_height: placed.line as f32,
            };
            field.face = Face::sans(placed.size as f32, 400.0);
            if field.frame != at || field.words != words {
                field.place(at, words, cx);
            }
        });
    }

    /// Puts in the message box what was typed and not said when the session's last view went,
    /// once, as this view first shows the conversation.
    fn take_draft(&mut self, number: u64, cx: &mut App) {
        if std::mem::replace(&mut self.drafted, true) {
            return;
        }
        let draft = conversation_draft(number);
        if !draft.is_empty() {
            self.message
                .update(cx, |field, cx| field.set_content(&draft, cx));
        }
    }

    /// Says what is typed in the message box to the agent of terminal `number`, and empties
    /// the box. True when something was said.
    ///
    /// While the list shows what the agent asks, the row lit answers it, and what is typed
    /// stays in the box unless it was the answer. While it shows commands, the one lit is
    /// what is said; an option with no value yet is typed out instead, and the list offers
    /// its values.
    pub fn say(&mut self, number: u64, cx: &mut App) -> bool {
        let typed = self.message.read(cx).editing.content.clone();
        if self.asked && self.lists() {
            return self.answer(number, &typed, cx);
        }
        let lit = self.lit_row(number, &typed);
        // A row that goes on, and a file's name, are typed out; a command is what is said.
        if let Some(row) = lit.as_ref().filter(|row| row.goes_on || !row.command) {
            return self.type_out(number, &row.typed, cx);
        }
        let lit = lit.map(|row| row.typed);
        let said = conversation_say(number, lit.as_deref().unwrap_or(&typed));
        if said {
            self.message
                .update(cx, |field, cx| field.set_content("", cx));
            self.typed(number, "");
        }
        said
    }

    /// Answers what the agent asks with the row lit, while `typed` is in the message box.
    /// True when that did something.
    fn answer(&mut self, number: u64, typed: &str, cx: &mut App) -> bool {
        let answered = conversation_answer(number, self.lit, typed);
        if answered == Answered::NextInWords {
            self.message
                .update(cx, |field, cx| field.set_content("", cx));
            self.typed(number, "");
        }
        if answered == Answered::Next {
            (self.lit, self.first) = (0, 0);
        }
        answered != Answered::Nothing
    }

    /// Has the agent of terminal `number` stop what it does.
    pub fn stop(number: u64) {
        conversation_stop(number);
    }

    /// Draws the conversation of terminal `number` in `bounds`. False when the terminal shows
    /// as itself, and nothing was drawn.
    pub fn paint(
        &mut self,
        number: u64,
        bounds: Bounds<Pixels>,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        // The conversation has the screen down to the message box.
        let over = self.message_place(number, bounds, cx).over as f32;
        let screen = bounds;
        let bounds = Bounds {
            origin: screen.origin,
            size: size(screen.size.width, px(over)),
        };
        let (width, height) = extent(bounds);
        let wanted = self.scroller.long_offset();
        let shown = conversation_shown(number, (width, height), wanted);
        self.shows = shown.is_some();
        let Some(shown) = shown else {
            return false;
        };
        self.take_draft(number, cx);
        self.room = bounds;
        kit::draw::fill(window, screen, color(Token::Background));
        let corner = bounds.origin + point(px(shown.left as f32), px(0.0));
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for part in &shown.parts {
                let under = point(px(0.0), px(part.top as f32));
                paint_part(part, corner + under, height, window, cx);
            }
            paint_part(&shown.working, corner, height, window, cx);
        });
        self.scroller.set_long_extent(shown.view, shown.length);
        self.scroller.scroll_to_long(shown.offset);
        let moment = now();
        // The scrollbar fade animates frame by frame.
        if self.scroller.tick(moment) {
            window.request_animation_frame();
        }
        self.scroller.paint_bar(window, bounds, moment);
        self.paint_attached(number, screen, corner, window, cx);
        self.paint_commands(number, screen, corner, window, cx);
        let pointer = if self.presses {
            CursorStyle::PointingHand
        } else {
            CursorStyle::Arrow
        };
        window.set_cursor_style(pointer, hitbox);
        true
    }

    /// A wheel or trackpad event over the conversation. True when it scrolled.
    pub fn wheel(&mut self, event: &ScrollEvent) -> bool {
        self.scroller.wheel(event, now())
    }

    /// The pointer moved to `at`. True when what is drawn changed: the scrollbar, or whether
    /// a press there would act.
    pub fn moved(&mut self, number: u64, at: Point<Pixels>) -> bool {
        let bounds = self.room;
        if self.selecting {
            let (x, y) = within(at, bounds);
            return conversation_dragged(number, x, y);
        }
        if self.scroller.is_held() || self.scroller.pointer(at, bounds, now()) {
            return true;
        }
        let (x, y) = within(at, bounds);
        let presses = kit::core::contains(&bounds, at) && conversation_presses(number, x, y);
        let changed = presses != self.presses;
        self.presses = presses;
        changed
    }

    /// The button went down: on the scrollbar, or on the conversation, where selecting begins
    /// and the message box's own selection ends. A press under the conversation, on the
    /// message box or beside it, is not the conversation's. True when what is drawn changed.
    ///
    /// A press on a row of the list picks it: a command is said, a choice answers the agent.
    pub fn pressed(&mut self, number: u64, event: &MouseDownEvent, cx: &mut App) -> bool {
        let (at, bounds) = (event.position, self.room);
        if let Some(row) = self.listed_at(at) {
            self.lit = row;
            self.say(number, cx);
            return true;
        }
        // A press on the row that names what is attached takes it off.
        if self
            .attached
            .is_some_and(|row| kit::core::contains(&row, at))
        {
            return conversation_detach(number);
        }
        if self.scroller.press(at, bounds, now()) {
            return true;
        }
        if !kit::core::contains(&bounds, at) {
            return false;
        }
        self.selecting = true;
        self.message.update(cx, |field, cx| field.deselect(cx));
        let (x, y) = within(at, bounds);
        conversation_pressed(number, x, y, event.click_count, event.modifiers.shift)
    }

    /// The button came up at `at`: the scrollbar is let go, or a press on the conversation
    /// that selected nothing does what a press there does.
    pub fn released(&mut self, number: u64, at: Point<Pixels>) -> Pressed {
        if self.scroller.release(now()) {
            return Pressed::Changed;
        }
        if !std::mem::take(&mut self.selecting) {
            return Pressed::Nothing;
        }
        let (x, y) = within(at, self.room);
        conversation_released(number, x, y)
    }

    /// What is selected in the conversation of terminal `number`, as words to copy.
    pub fn copied(number: u64) -> Option<String> {
        conversation_copied(number)
    }

    /// Selects the whole conversation of terminal `number`. True when that changed anything.
    pub fn select_all(number: u64) -> bool {
        conversation_select_all(number)
    }

    /// Takes the conversation of terminal `number` off screen, as its view goes. The core
    /// keeps it for the session's next view.
    pub fn put_away(number: u64) {
        conversation_put_away(number);
    }

    /// What is in the message box of terminal `number` changed to `typed`: it is kept with
    /// the conversation, for the view that shows the session next, and the list of commands
    /// starts again from its first.
    pub fn typed(&mut self, number: u64, typed: &str) {
        conversation_keep_draft(number, typed);
        (self.lit, self.first, self.dismissed) = (0, 0, false);
    }

    /// Draws the list of the agent's commands that what is typed in the message box could
    /// be, over the box of the screen at `screen`, its marks from `corner`; and keeps where
    /// its rows are.
    fn paint_commands(
        &mut self,
        number: u64,
        screen: Bounds<Pixels>,
        corner: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let list = self.commands(number, screen, cx);
        self.listed.clear();
        let Some(list) = list else {
            return;
        };
        (self.lit, self.first) = (list.lit, list.first);
        // What the agent asks is listed from its first choice.
        if list.asked && !self.asked {
            (self.lit, self.first) = (0, 0);
            window.request_animation_frame();
        }
        self.asked = list.asked;
        let frame = Bounds {
            origin: corner,
            size: screen.size,
        };
        self.listed = list
            .rows
            .into_iter()
            .map(|row| in_window(row, frame))
            .collect();
        paint_part(&list.marks, corner, extent(screen).1, window, cx);
    }

    /// Draws the row over the message box that names what is attached to the next thing
    /// said, its marks from `corner`, and keeps where it is.
    fn paint_attached(
        &mut self,
        number: u64,
        screen: Bounds<Pixels>,
        corner: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lines = self.message.read(cx).line_count();
        let row = conversation_attached(number, extent(screen), lines);
        self.attached = row.map(|(marks, row)| {
            paint_part(&marks, corner, extent(screen).1, window, cx);
            in_window(row, screen)
        });
    }

    /// Attaches the files at `paths` to the next thing said to the agent of terminal
    /// `number`. True when it shows a conversation to attach them in.
    pub fn attach(number: u64, paths: &[std::path::PathBuf]) -> bool {
        conversation_attach(number, paths)
    }

    /// Attaches the drive's files `ids` the same way.
    pub fn refer(number: u64, ids: &[String]) -> bool {
        conversation_refer(number, ids)
    }

    /// Attaches a picture the person pasted, made of `bytes`, with the `ending` of its kind.
    pub fn attach_picture(number: u64, bytes: &[u8], ending: &str) -> bool {
        conversation_attach_picture(number, bytes, ending)
    }

    /// The list for what is typed in the message box now: what the agent asks, or its
    /// commands unless Escape put those away.
    fn commands(&self, number: u64, screen: Bounds<Pixels>, cx: &App) -> Option<Commands> {
        let field = self.message.read(cx);
        let (typed, lines) = (&field.editing.content, field.line_count());
        let at = (self.lit, self.first);
        conversation_commands(number, typed, at, extent(screen), lines)
            .filter(|list| list.asked || !self.dismissed)
    }

    /// Whether the list of commands shows over the message box.
    pub fn lists(&self) -> bool {
        !self.listed.is_empty()
    }

    /// Up or Down while the list of commands shows: the command lit is the one before, or
    /// after; Up from the first is the last, which the core finds. False when no list shows.
    pub fn step(&mut self, down: bool) -> bool {
        if !self.lists() {
            return false;
        }
        self.lit = if down {
            self.lit.saturating_add(1)
        } else {
            self.lit.checked_sub(1).unwrap_or(usize::MAX)
        };
        true
    }

    /// Escape while the list of commands shows puts it away until something more is typed.
    /// False when no list shows, or it is what the agent asks, which is not put away.
    pub fn put_list_away(&mut self) -> bool {
        let listed = self.lists() && !self.asked;
        self.dismissed |= listed;
        self.listed.clear();
        listed
    }

    /// Tab while the list of commands shows: the row lit is typed out, with room after it
    /// for what it is given. False when no list shows.
    pub fn complete(&mut self, number: u64, cx: &mut App) -> bool {
        let typed = self.message.read(cx).editing.content.clone();
        match self.lit_row(number, &typed) {
            Some(row) => self.type_out(number, &row.typed, cx),
            None => false,
        }
    }

    /// What picking the row lit in the list for what is `typed` does. None when no list
    /// shows, or it is what the agent asks.
    fn lit_row(&self, number: u64, typed: &str) -> Option<Listed> {
        (self.lists() && !self.asked)
            .then(|| conversation_command(number, typed, self.lit))
            .flatten()
    }

    /// Puts `typed` in the message box, as a row of the list typed out.
    fn type_out(&mut self, number: u64, typed: &str, cx: &mut App) -> bool {
        self.message
            .update(cx, |field, cx| field.set_content(typed, cx));
        self.typed(number, typed);
        true
    }

    /// The row of the list of commands at window point `at`.
    fn listed_at(&self, at: Point<Pixels>) -> Option<usize> {
        let row = self
            .listed
            .iter()
            .position(|row| kit::core::contains(row, at))?;
        Some(self.first + row)
    }
}

/// Window point `at` from the top left corner of `bounds`.
fn within(at: Point<Pixels>, bounds: Bounds<Pixels>) -> (f64, f64) {
    (
        f64::from(f32::from(at.x - bounds.origin.x)),
        f64::from(f32::from(at.y - bounds.origin.y)),
    )
}
