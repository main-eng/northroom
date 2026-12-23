//! A session's conversation, drawn in place of its terminal's grid when the core says it shows
//! as one (`sessions::conversation`). The core reads the agent's history, lays its parts out
//! and says what a press does; this draws the marks it lends, as a page's are drawn, and
//! scrolls them with the kit's scroller, whose offset the core answers each draw.
//!
//! A press selects: dragged from, pressed twice for a word and three times for a block, and
//! with Shift to where it is. Dragged past the conversation's top or bottom, it scrolls that
//! way, the faster the further past. A press that selected nothing does, when the button comes
//! up, what the core says a press there does.
//!
//! A code block shows a button in its corner while the pointer is on it, which copies the
//! block's source and shows a tick for a moment; and the agent's answer, on the pointer
//! anywhere in its turn, a button under its last words that copies all it said in the turn.
//! Beside that one, a speaker has the system's voice read the answer aloud; while it reads,
//! the button is a square that stops it.
//!
//! While the view is far from the conversation's end, a round button over its bottom goes
//! there. Up in an empty message box puts in what the person last said, and again what they
//! said before; Down goes forward again. ⌘F opens a find field over the conversation's top
//! right: what is typed there is marked wherever it is drawn, Return shows the match before
//! the one shown and ⇧Return the one after, and Escape closes it.
//!
//! Under it is the message box, the kit's field where the core places it: what is typed there
//! is said to the agent with Return (`conversation_say`), and Escape is pressed in the
//! terminal, which is how an agent is stopped.
//!
//! Over the box, while what is typed asks for a change to code that names no way to check it in
//! a folder that has tests or a benchmark, is the gap check's line, "Add a check: `cargo
//! test`" (`conversation_gap`): a press on it, or Tab, adds its sentence to the end of what is
//! typed (`conversation_gap_take`). It shows once the person stops typing, so the window is
//! drawn again then (`Shown::again_in_ms`).
//!
//! Under a receipt the agent handed in last, while it waits on the person, are its buttons,
//! Approve and Send back, lit under the pointer (`conversation_verdict_at`). While they show and
//! the box is empty, Return approves it (`conversation_approve`) and Escape sends it back:
//! the box begins with "Sent back: " for the person to say why, and Escape again takes that
//! out.
//!
//! The box has a button at each end (`conversation_buttons`). The one at its left lists what
//! the box takes, as typing the mark that begins a command does, without touching what is
//! typed. The one at its right says what is in the box, as Return does, or stops the agent
//! while it works and there is nothing to say.
//!
//! Left of that one is the microphone, where the app dictates (ADR-0022): a press or its key
//! has the microphone heard, bars in its place show how loud the person is, and what they
//! said is put in the box when they stop, and said at once when Return or the button at the
//! right stopped them. The core says what each press does and what shows
//! (`conversation_dictation`); this records, with the kit's microphone, and draws.

use crate::screens::page::marks;
use gpui::{
    App, AppContext, Bounds, ContentMask, CursorStyle, Entity, FocusHandle, Focusable, Hitbox,
    MouseDownEvent, Pixels, Point, ScrollDelta, ScrollEvent, TouchPhase, Window, point, px, size,
};
use kit::controls::input::{Field, Ground, Keys, Placeholder, Shape};
use kit::lists::scroll::Scroller;
use kit::microphone::{self, Leave, Recording};
use kit::motion::now;
use kit::nr::{NrCardMark, NrRect};
use kit::theme::{CONTROL_RADIUS, Face, Token, color};
use northroom_core::dictation::ffi::{
    dictation_cancelled, dictation_ended, dictation_given, dictation_placed, dictation_pressed,
    dictation_refused, dictation_released,
};
use northroom_core::dictation::{BARS, Hears, Then, Unrecorded};
use northroom_core::glyph::Glyph;
use northroom_core::page::layout::Diagram;
use northroom_core::scroll::route::WHEEL_CLICK_POINTS;
use northroom_core::sessions::conversation::ffi::{
    Answered, Buttons, Commands, CopyButton, Dictating, EditButton, Footer, FooterWord, GapLine,
    Latest, Lead, Listed, Message, Offers, Over, PartShown, Place, Pressed, Role, Sends,
    SheetButton, SourceButton, Speak, SpeakButton, conversation_answer, conversation_approve,
    conversation_attach, conversation_attach_picture, conversation_attached, conversation_awaits,
    conversation_begins, conversation_buttons, conversation_command, conversation_commands,
    conversation_copied, conversation_copy, conversation_copy_buttons, conversation_detach,
    conversation_dictation, conversation_draft, conversation_dragged, conversation_edge_scroll,
    conversation_edit, conversation_edit_button, conversation_end_edit, conversation_find,
    conversation_find_asks, conversation_find_end, conversation_find_next, conversation_footer,
    conversation_gap, conversation_gap_take, conversation_keep_draft, conversation_latest,
    conversation_message, conversation_message_asks, conversation_next_mode,
    conversation_picks_files, conversation_picks_files_with, conversation_pressed,
    conversation_presses, conversation_put_away, conversation_read_out, conversation_recalled,
    conversation_refer, conversation_released, conversation_say, conversation_scroll_code,
    conversation_select_all, conversation_sends_back, conversation_sheet_button,
    conversation_show_other, conversation_shown, conversation_source_button, conversation_speak,
    conversation_speak_button, conversation_stop, conversation_to_latest, conversation_tray,
    conversation_tray_point, conversation_tray_press, conversation_verdict_at,
};
use northroom_core::sessions::conversation::layout::GLASS_BESIDE;

/// How long a button that copied shows a tick in place of its mark, in seconds.
const COPIED_SHOWS: f64 = 1.5;
/// The find field (⌘F), as a deck's: its size and its inset from the conversation's top right.
/// A plain terminal's is the same (`find`).
pub(super) const FIND_WIDTH: f32 = 240.0;
pub(super) const FIND_HEIGHT: f32 = 28.0;
pub(super) const FIND_INSET: f32 = 12.0;

/// What a button that copies copies: its part, and its place among the part's code blocks,
/// none for the answer the part ends.
type Copies = (usize, Option<usize>);

/// A button in the message box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// Lists what the box takes.
    Lists,
    Microphone,
    /// Says what is in the box, or stops the agent.
    Sends,
    /// Goes to the conversation's end, over its bottom while the view is far from there.
    Latest,
    /// The gap check's line over the box, which adds its sentence to what is typed.
    Gap,
    /// A word of the line under the box, by its place among the line's words: one of the
    /// agent's options, whose values a press lists.
    Option(usize),
}

/// What saying what is in the message box, or a press, did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Nothing,
    /// What is drawn changed.
    Changed,
    /// The row for attaching files was picked: the person is asked which.
    PicksFiles,
}

/// The conversation a terminal's screen shows, when it shows one.
pub struct Shown {
    scroller: Scroller,
    /// Whether the conversation was drawn at the last draw, and not the terminal.
    shows: bool,
    /// The message box was given what the session's last view left typed in it.
    drafted: bool,
    /// The list of commands over the message box: the command lit and the first row that
    /// shows, as the core last said; whether Escape put the list away for what is typed now;
    /// and its rows in the window as last drawn, none when it does not show.
    lit: usize,
    first: usize,
    dismissed: bool,
    /// The list is the choices the agent gives with what it asks, as last drawn.
    asked: bool,
    listed: Vec<Bounds<Pixels>>,
    /// What moved the list last (`Lead`), and the row lit before the pointer came on the
    /// list, which is lit again as it leaves: a pointer that crossed the list on its way
    /// elsewhere leaves Return picking what it did.
    lead: Lead,
    unpointed: Option<usize>,
    /// How far the list's rows are scrolled, and their scrollbar; where the list was last
    /// drawn in the window, none when it does not show; where its rows show; and the corner
    /// its marks are drawn from.
    list_scroll: Scroller,
    list_frame: Option<Bounds<Pixels>>,
    list_view: Bounds<Pixels>,
    list_corner: Point<Pixels>,
    /// Whether the trackpad gesture going on began on the list, when one began since the list
    /// showed: its moves and momentum are the list's, or not, wherever the pointer goes.
    list_gesture: Option<bool>,
    /// The square in each tile over the message box that a press takes its file off by, in
    /// the window as last drawn, in the order the files were attached.
    attached: Vec<Bounds<Pixels>>,
    /// Whether the pointer is over something a press acts on.
    presses: bool,
    /// The button is held from a press on the conversation: the pointer's moves select.
    selecting: bool,
    /// Where the pointer was last, in the window. While a selection is dragged past the
    /// conversation's top or bottom it scrolls on with the pointer held still there, and the
    /// code block the pointer is on shows the button that copies it.
    pointer: Point<Pixels>,
    /// When the conversation last scrolled for a selection dragged past its edge, while it
    /// does.
    edge_at: Option<f64>,
    /// The buttons that copy what the pointer is on, as last drawn: the code block's, and the
    /// answer's.
    copies: Vec<CopyButton>,
    /// What a button last copied, and when: the button shows a tick a moment.
    copied: Option<(Copies, f64)>,
    /// How the diagram the pointer is on shows, and where its button is, as last drawn: the
    /// button shows its source, or its diagram again.
    sourced: Option<(Diagram, f64, f64)>,
    /// Where the button that opens the table the pointer is on as a sheet is, as last drawn, and
    /// whether the pointer was on it.
    sheeted: Option<(f64, f64, bool)>,
    /// Where the button that edits what the person said is, as last drawn, and whether the
    /// pointer was on it: it shows while the pointer is level with those words.
    edit: Option<(f64, f64, bool)>,
    /// Whether the button that reads an answer aloud showed as last drawn, and whether the
    /// pointer was on it.
    speak: Option<bool>,
    /// What Up put in the message box from what the person said before, and how many times
    /// before the last: Up again goes further back, Down forward, while the box holds it.
    recalled: Option<(usize, String)>,
    /// The find field (⌘F), whether it is open, and where it was last placed in the window.
    /// It has the warning border while what is typed in it is found nowhere.
    finder: Entity<Field>,
    finds: FocusHandle,
    finding: bool,
    find_frame: Option<Bounds<Pixels>>,
    /// The button that goes to the conversation's end, as last given.
    latest: Option<Latest>,
    /// Where the conversation was last drawn: the screen, down to the message box.
    room: Bounds<Pixels>,
    /// The part of it that is the conversation's own, whose right edge the scrollbar is at: all
    /// of it, or its pane of glass over a skin's scene.
    sheet: Bounds<Pixels>,
    /// The message box, and what has the keys when it does.
    message: Entity<Field>,
    typing: FocusHandle,
    /// The microphone while it records what is said for this box.
    recording: Option<Recording>,
    /// The box's microphone as the core last gave it, none where the app does not dictate.
    dictating: Option<Dictating>,
    /// The box's buttons as the core last gave them.
    buttons: Option<Buttons>,
    /// The button the pointer is over.
    over: Option<Control>,
    /// The list was opened by the button at the box's left: what it lists for, in place of
    /// what is typed in the box, which stays as it is.
    menu: Option<String>,
    /// The gap check's line over the box, as the core last settled it, and in how many
    /// milliseconds it is to be settled again though nothing else changes (0 for none).
    gap: Option<GapLine>,
    gap_again_ms: u32,
    /// The line under the box, as the core last laid it out: what the agent is set to, and a
    /// limit of the person's plan once it is nearly used up.
    footer: Option<Footer>,
    /// The microphone's key is down, so letting it go is the microphone's too.
    key_down: bool,
    /// The last press found the person has not let the app use the microphone: the next one
    /// that finds the same opens the system's settings for it.
    refused: bool,
}

/// `rect`, which the core gives from the top left corner of the view at `frame`, in the window.
fn in_window(rect: NrRect, frame: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds {
        origin: frame.origin + point(px(rect.x as f32), px(rect.y as f32)),
        size: size(px(rect.width as f32), px(rect.height as f32)),
    }
}

/// `rect` the same way, where the core's answer is kept.
fn placed(rect: &NrRect, frame: Bounds<Pixels>) -> Bounds<Pixels> {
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
        let finds = conversation_find_asks();
        let finder = cx.new(|cx| {
            let mut field = Field::new(finds, "", window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Dialog { wrong: false };
            field.placeholder = Placeholder::Words(finds.to_owned());
            field.blinks = blinks;
            field
        });
        let finds = finder.focus_handle(cx);
        Self {
            scroller: Scroller::default(),
            shows: false,
            drafted: false,
            lit: 0,
            first: 0,
            dismissed: false,
            asked: false,
            listed: Vec::new(),
            lead: Lead::Keys,
            unpointed: None,
            list_scroll: Scroller::default(),
            list_frame: None,
            list_view: Bounds::default(),
            list_corner: Point::default(),
            list_gesture: None,
            attached: Vec::new(),
            presses: false,
            selecting: false,
            pointer: Point::default(),
            edge_at: None,
            copies: Vec::new(),
            copied: None,
            sourced: None,
            sheeted: None,
            edit: None,
            speak: None,
            recalled: None,
            finder,
            finds,
            finding: false,
            find_frame: None,
            latest: None,
            room: Bounds::default(),
            sheet: Bounds::default(),
            message,
            typing,
            recording: None,
            dictating: None,
            buttons: None,
            over: None,
            menu: None,
            gap: None,
            gap_again_ms: 0,
            footer: None,
            key_down: false,
            refused: false,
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
    /// The gap check's line is settled first, once a draw, since the box and what is over it
    /// are placed with it or without it.
    pub fn place_message(&mut self, number: u64, frame: Bounds<Pixels>, cx: &mut App) {
        let wide = conversation_message(number, extent(frame), 1).words.width as f32;
        self.message.update(cx, |field, _| {
            field.words.size.width = px(wide);
        });
        let lines = self.message.read(cx).line_count();
        let over = match self.menu {
            Some(_) => Over::List,
            None => Over::Nothing,
        };
        let gap = conversation_gap(number, extent(frame), lines, over);
        (self.gap, self.gap_again_ms) = (gap.line, gap.again_in_ms);
        self.footer = conversation_footer(number, extent(frame), lines);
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
        // What was said in the empty tab's box to start this session (`sessions::begin`) is
        // the first thing said in it: now, or it waits in the box where it can't be yet.
        if let Some(first) = northroom_core::sessions::begin::take_first(number) {
            if !conversation_say(number, &first) {
                self.message
                    .update(cx, |field, cx| field.set_content(&first, cx));
                conversation_keep_draft(number, &first);
            }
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
    ///
    /// The row for attaching files is said to nobody: the person is asked which files.
    /// While the list was opened by the button, what is typed in the box stays as it is.
    pub fn say(&mut self, number: u64, cx: &mut App) -> Said {
        let typed = self.listed_for(cx);
        if self.asked && self.lists() {
            return match self.answer(number, &typed, cx) {
                true => Said::Changed,
                false => Said::Nothing,
            };
        }
        let lit = self.lit_row(number, &typed);
        // A row that goes on, and a file's name, are typed out; a command is what is said.
        if let Some(row) = lit
            .as_ref()
            .filter(|row| row.input || row.goes_on || !row.command)
        {
            self.complete_row(number, row, cx);
            return Said::Changed;
        }
        let text = lit.map_or(typed, |row| row.typed);
        if conversation_picks_files(number, &text) {
            self.empty(number, cx);
            return Said::PicksFiles;
        }
        if !conversation_say(number, &text) {
            return Said::Nothing;
        }
        self.empty(number, cx);
        Said::Changed
    }

    /// What the list is for: what the button at the box's left opened it with, else what is
    /// typed in the box.
    fn listed_for(&self, cx: &App) -> String {
        match &self.menu {
            Some(menu) => menu.clone(),
            None => self.message.read(cx).editing.content.clone(),
        }
    }

    /// What was said is said no more: the list the button opened is put away, with the box
    /// left as it is; else the box is emptied.
    fn empty(&mut self, number: u64, cx: &mut App) {
        if self.menu.take().is_some() {
            self.list_from_top();
            return;
        }
        self.message
            .update(cx, |field, cx| field.set_content("", cx));
        self.typed(number, "");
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
            self.list_from_top();
        }
        answered != Answered::Nothing
    }

    /// Has the agent of terminal `number` stop what it does, and every agent it started.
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
        let wanted = self.edge(number, bounds, window);
        // The list is found first: what the agent asks takes its room from the conversation.
        let list = self.commands(number, screen, cx);
        let shown = conversation_shown(number, (width, height), wanted);
        self.shows = shown.is_some();
        let Some(shown) = shown else {
            return false;
        };
        self.take_draft(number, cx);
        self.room = bounds;
        kit::draw::fill(window, screen, color(Token::Sheet));
        // Below what was said, down to the working line or the message box, the skin's picture
        // shows (ADR-0027).
        let said = (shown.length - shown.offset).clamp(0.0, shown.view) as f32;
        kit::backdrop::between(
            window,
            Bounds::from_corners(
                bounds.origin + point(px(0.0), px(said.ceil())),
                point(bounds.right(), bounds.top() + px(shown.view as f32)),
            ),
        );
        let corner = bounds.origin + point(px(shown.left as f32), px(0.0));
        let column = (shown.left as f32, shown.across as f32);
        self.sheet = bounds.intersect(&Self::lay_glass(screen, column, window));
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for part in &shown.parts {
                let under = point(px(0.0), px(part.top as f32));
                paint_part(part, corner + under, height, window, cx);
            }
            paint_part(&shown.working, corner, height, window, cx);
            self.paint_copy(number, bounds, window, cx);
            self.paint_speak(number, bounds, window, cx);
            self.paint_source(number, bounds, window, cx);
            self.paint_sheet(number, bounds, window, cx);
            self.paint_edit(number, bounds, window, cx);
            self.paint_verdict(number, bounds, window);
        });
        self.scroller.set_long_extent(shown.view, shown.length);
        self.scroller.scroll_to_long(shown.offset);
        let moment = now();
        // The scrollbar fade animates frame by frame.
        if self.scroller.tick(moment) {
            window.request_animation_frame();
        }
        self.scroller.paint_bar(window, self.sheet, moment);
        self.paint_attached(number, screen, corner, window, cx);
        self.paint_tray(number, screen, corner, window, cx);
        self.paint_footer(screen, window, cx);
        self.paint_commands(list, screen, corner, window, cx);
        let pointer = if self.presses {
            CursorStyle::PointingHand
        } else {
            CursorStyle::Arrow
        };
        window.set_cursor_style(pointer, hitbox);
        true
    }

    /// Over a skin's scene, the pane of glass under the conversation in `screen`, whose column
    /// is `across` wide from `left` in: as wide as the column, so the scene stands open beside
    /// it, or the whole screen where the column is in its middle (`layout::column`).
    fn lay_glass(
        screen: Bounds<Pixels>,
        (left, across): (f32, f32),
        window: &Window,
    ) -> Bounds<Pixels> {
        let whole = kit::scene::inset(window, screen);
        let beside = GLASS_BESIDE as f32;
        let right = screen.left() + px(left + across + beside);
        let leans = f32::from(screen.right() - right) > left;
        let sheet = if kit::scene::live() && leans {
            Bounds::from_corners(whole.origin, point(right, whole.bottom()))
        } else {
            whole
        };
        kit::scene::pane(window, sheet, kit::scene::RADIUS);
        sheet
    }

    /// While a selection is dragged with the pointer past the top or bottom of the
    /// conversation at `bounds`, scrolls it that way, the faster the further past, and has the
    /// selection run to the line at that edge. Where the scroller says the view's top is then.
    fn edge(&mut self, number: u64, bounds: Bounds<Pixels>, window: &mut Window) -> f64 {
        let (x, y) = within(self.pointer, bounds);
        let height = extent(bounds).1;
        if !self.selecting || (0.0..=height).contains(&y) {
            self.edge_at = None;
            return self.scroller.long_offset();
        }
        let moment = now();
        let since = self.edge_at.replace(moment).unwrap_or(moment);
        let was = self.scroller.long_offset();
        let by = conversation_edge_scroll(y, height, moment - since);
        self.scroller.scroll_to_long(was + by);
        let offset = self.scroller.long_offset();
        // The first frame past the edge starts the clock; after it, frames come while it moves.
        if offset != was || moment == since {
            window.request_animation_frame();
        }
        if offset != was {
            conversation_dragged(number, x, y.clamp(0.0, height));
        }
        offset
    }

    /// The buttons that copy what is at window point `at` of the conversation at `bounds`:
    /// none while selecting, or off the conversation.
    fn copies_at(&self, number: u64, at: Point<Pixels>, bounds: Bounds<Pixels>) -> Vec<CopyButton> {
        if self.selecting || !kit::core::contains(&bounds, at) {
            return Vec::new();
        }
        let (x, y) = within(at, bounds);
        conversation_copy_buttons(number, x, y)
    }

    /// The button that shows the source of the diagram at window point `at` of the
    /// conversation at `bounds`, or its diagram again: none while selecting, or off it.
    fn source_at(
        &self,
        number: u64,
        at: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> Option<SourceButton> {
        if self.selecting || !kit::core::contains(&bounds, at) {
            return None;
        }
        let (x, y) = within(at, bounds);
        conversation_source_button(number, x, y)
    }

    /// How the diagram at `at` shows and where its button is, to tell when it changed.
    fn sourced_at(
        &self,
        number: u64,
        at: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> Option<(Diagram, f64, f64)> {
        self.source_at(number, at, bounds)
            .map(|button| (button.shows, button.square.x, button.square.y))
    }

    /// The button that opens the table at window point `at` of the conversation at `bounds` as a
    /// sheet: none while selecting, or off a table.
    fn sheet_at(
        &self,
        number: u64,
        at: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> Option<SheetButton> {
        if self.selecting || !kit::core::contains(&bounds, at) {
            return None;
        }
        let (x, y) = within(at, bounds);
        conversation_sheet_button(number, x, y)
    }

    /// Where that button is, and whether `at` is on it, to tell when either changed.
    fn sheeted_at(
        &self,
        number: u64,
        at: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> Option<(f64, f64, bool)> {
        let button = self.sheet_at(number, at, bounds)?;
        let on = kit::core::contains(&placed(&button.square, bounds), at);
        Some((button.square.x, button.square.y, on))
    }

    /// What the pointer resting on that button is told it does, and where the button is in the
    /// window. `None` off it.
    pub fn sheet_hint(&self, number: u64) -> Option<(Bounds<Pixels>, String)> {
        let button = self.sheet_at(number, self.pointer, self.room)?;
        let square = placed(&button.square, self.room);
        kit::core::contains(&square, self.pointer).then(|| (square, button.hint.to_owned()))
    }

    /// The button that edits what the person said level with window point `at` of the
    /// conversation at `bounds`: none while selecting, or off the conversation.
    fn edit_at(
        &self,
        number: u64,
        at: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> Option<EditButton> {
        if self.selecting || !kit::core::contains(&bounds, at) {
            return None;
        }
        conversation_edit_button(number, within(at, bounds).1)
    }

    /// Where the button that edits what the person said level with `at` is, and whether `at`
    /// is on it, to tell when either changed.
    fn edited_at(
        &self,
        number: u64,
        at: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> Option<(f64, f64, bool)> {
        let button = self.edit_at(number, at, bounds)?;
        let on = kit::core::contains(&placed(&button.square, bounds), at);
        Some((button.square.x, button.square.y, on))
    }

    /// The button that reads aloud the answer level with window point `at` of the
    /// conversation at `bounds`: none while selecting, off the conversation, or where the
    /// system has no voice for the app.
    fn speak_at(
        &self,
        number: u64,
        at: Point<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> Option<SpeakButton> {
        let shows = kit::platform::has_voice() && !self.selecting;
        if !shows || !kit::core::contains(&bounds, at) {
            return None;
        }
        conversation_speak_button(number, within(at, bounds).1)
    }

    /// Whether that button shows, and whether `at` is on it, to tell when either changed.
    fn spoken_at(&self, number: u64, at: Point<Pixels>, bounds: Bounds<Pixels>) -> Option<bool> {
        let button = self.speak_at(number, at, bounds)?;
        Some(kit::core::contains(&placed(&button.square, bounds), at))
    }

    /// Draws the button that reads an answer aloud, a speaker beside the button that copies
    /// the answer; a square that stops the voice while that answer is the one being read.
    /// Once the voice is done no answer is being read (the voice has the window drawn again
    /// then).
    fn paint_speak(
        &mut self,
        number: u64,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !kit::platform::speaks() {
            conversation_read_out();
        }
        let at = self.pointer;
        let button = self.speak_at(number, at, bounds);
        let square = button.as_ref().map(|button| placed(&button.square, bounds));
        let lit = square.filter(|square| kit::core::contains(square, at));
        self.speak = button.as_ref().map(|_| lit.is_some());
        if let Some(button) = button {
            let glyph = if button.reads {
                Glyph::Stop
            } else {
                Glyph::SpeakerHigh
            };
            paint_quiet(glyph, placed(&button.mark, bounds), lit, window, cx);
        }
    }

    /// Draws the button that edits what the person said, a pencil at the left of their words,
    /// while the pointer is level with them; on a ground while the pointer is on it.
    fn paint_edit(
        &mut self,
        number: u64,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let at = self.pointer;
        let button = self.edit_at(number, at, bounds);
        let square = button.as_ref().map(|button| placed(&button.square, bounds));
        let lit = square.filter(|square| kit::core::contains(square, at));
        self.edit = button
            .as_ref()
            .map(|button| (button.square.x, button.square.y, lit.is_some()));
        if let Some(button) = button {
            let mark = placed(&button.mark, bounds);
            paint_quiet(Glyph::PencilSimple, mark, lit, window, cx);
        }
    }

    /// Draws the button beside the one that copies a diagram's block, while the pointer is on
    /// it: `</>` shows its source, the picture its diagram again.
    fn paint_source(
        &mut self,
        number: u64,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let at = self.pointer;
        let button = self.source_at(number, at, bounds);
        self.sourced = button
            .as_ref()
            .map(|button| (button.shows, button.square.x, button.square.y));
        let Some(button) = button else {
            return;
        };
        let square = placed(&button.square, bounds);
        kit::draw::rounded(window, square, color(Token::Muted), CONTROL_RADIUS);
        let glyph = match button.shows {
            Diagram::Drawn => Glyph::Code,
            Diagram::Source => Glyph::Image,
        };
        let lit = kit::core::contains(&square, at).then_some(square);
        paint_quiet(glyph, placed(&button.mark, bounds), lit, window, cx);
    }

    /// Draws the button that opens the table the pointer is on as a sheet, in the conversation
    /// at `bounds`: a small table, beside the button that copies it.
    fn paint_sheet(
        &mut self,
        number: u64,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let at = self.pointer;
        self.sheeted = self.sheeted_at(number, at, bounds);
        let Some(button) = self.sheet_at(number, at, bounds) else {
            return;
        };
        let square = placed(&button.square, bounds);
        // As the button that copies stands on one.
        kit::draw::rounded(window, square, color(Token::Muted), CONTROL_RADIUS);
        let lit = kit::core::contains(&square, at).then_some(square);
        paint_quiet(Glyph::Table, placed(&button.mark, bounds), lit, window, cx);
    }

    /// Draws the buttons that copy what the pointer is on, in the conversation at `bounds`: a
    /// code block's over what is in the block's corner, and the answer's under its words; a
    /// tick on one a moment once it copied.
    fn paint_copy(
        &mut self,
        number: u64,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let at = self.pointer;
        self.copies = self.copies_at(number, at, bounds);
        let moment = now();
        for button in &self.copies {
            let ticked = self.copied.is_some_and(|(copies, when)| {
                copies == button.copies && moment - when < COPIED_SHOWS
            });
            if ticked {
                // Drawn again until the tick goes.
                window.request_animation_frame();
            }
            let square = placed(&button.square, bounds);
            // A code block's words may run under its button.
            if button.copies.1.is_some() {
                kit::draw::rounded(window, square, color(Token::Muted), CONTROL_RADIUS);
            }
            let glyph = if ticked { Glyph::Check } else { Glyph::Copy };
            let lit = kit::core::contains(&square, at).then_some(square);
            paint_quiet(glyph, placed(&button.mark, bounds), lit, window, cx);
        }
    }

    /// Lights the button that judges a receipt the pointer is on, in the conversation at
    /// `bounds`: its words' colour at 8% over it, the call to action's on Approve, which is
    /// filled with the call to action.
    fn paint_verdict(&self, number: u64, bounds: Bounds<Pixels>, window: &mut Window) {
        if self.selecting || !kit::core::contains(&bounds, self.pointer) {
            return;
        }
        let (x, y) = within(self.pointer, bounds);
        if let Some((square, filled)) = conversation_verdict_at(number, x, y) {
            let words = if filled {
                Token::CtaForeground
            } else {
                Token::Foreground
            };
            let lit = kit::theme::mixed(words, 0.08);
            kit::draw::rounded(window, placed(&square, bounds), lit, CONTROL_RADIUS);
        }
    }

    /// Return in the message box: while a receipt waits on the person with its buttons in view,
    /// and the box is empty with nothing attached and no list over it, it approves the receipt;
    /// else it says what is typed (`say`). What "Sent back: " began, with nothing after it,
    /// is not said.
    pub fn returned(&mut self, number: u64, cx: &mut App) -> Said {
        let typed = self.message.read(cx).editing.content.clone();
        let listing = self.lists() || self.menu.is_some();
        if !listing && typed.is_empty() && conversation_awaits(number) {
            return match conversation_approve(number) {
                true => Said::Changed,
                false => Said::Nothing,
            };
        }
        if !listing && typed.trim() == conversation_sends_back().trim() {
            return Said::Nothing;
        }
        self.say(number, cx)
    }

    /// Escape in the message box: it puts the list over the box away; else ends the editing
    /// of something said (`end_edit`); else, while a receipt waits on the person and the box
    /// is empty, sends it back (`send_back`); else takes out what sending back put in, while
    /// the box holds only that; else stops the agent. True when what is drawn changed.
    pub fn escaped(&mut self, number: u64, cx: &mut App) -> bool {
        if self.put_list_away() || self.end_edit(number, cx) {
            return true;
        }
        let typed = self.message.read(cx).editing.content.clone();
        let back = conversation_sends_back();
        if typed.is_empty() && conversation_awaits(number) {
            self.send_back(number, back, cx);
            return true;
        }
        if typed == back {
            self.put_typed(number, "", cx);
            return true;
        }
        Self::stop(number);
        false
    }

    /// Sends the receipt that waits on the person back: the message box begins with `back`,
    /// "Sent back: ", before what it holds, with the caret at its end, for them to say why.
    fn send_back(&mut self, number: u64, back: &str, cx: &mut App) {
        let typed = self.message.read(cx).editing.content.clone();
        if typed.starts_with(back) {
            return;
        }
        self.put_typed(number, &format!("{back}{typed}"), cx);
        self.message.update(cx, |field, cx| {
            let end = field.editing.content.len();
            field.editing.selected = end..end;
            cx.notify();
        });
    }

    /// A wheel or trackpad event over the conversation of terminal `number`. True when it
    /// scrolled. A move more across than down, over a code block whose lines reach past it,
    /// scrolls the block's lines across (`conversation_scroll_code`), as a browser scrolls a
    /// `<pre>`; anything else scrolls the conversation.
    pub fn wheel(&mut self, number: u64, event: &ScrollEvent) -> bool {
        if let Some(scrolled) = self.wheel_list(event) {
            return scrolled;
        }
        let (across, down) = match event.delta {
            ScrollDelta::Pixels(delta) => (f32::from(delta.x), f32::from(delta.y)),
            ScrollDelta::Lines(delta) => {
                let click = WHEEL_CLICK_POINTS as f32;
                (delta.x * click, delta.y * click)
            }
        };
        if across.abs() > down.abs() {
            let (x, y) = within(event.position, self.room);
            return conversation_scroll_code(number, x, y, -f64::from(across));
        }
        self.scroller.wheel(event, now())
    }

    /// The pointer moved to `at`. True when what is drawn changed: the scrollbar, or whether
    /// a press there would act.
    pub fn moved(&mut self, number: u64, at: Point<Pixels>) -> bool {
        let bounds = self.room;
        self.pointer = at;
        let (x, y) = within(at, bounds);
        if self.selecting {
            // Past the top or the bottom, the selection runs to the line at that edge, and the
            // conversation scrolls on while it is drawn (`edge`).
            let height = extent(bounds).1;
            let dragged = conversation_dragged(number, x, y.clamp(0.0, height));
            return dragged || !(0.0..=height).contains(&y);
        }
        // The list over the box is over the conversation: the pointer on it is the list's.
        let (on_list, list_changed) = self.point_list(at);
        if on_list {
            return list_changed;
        }
        // A held knob follows the pointer wherever it goes, so the scroller hears every move.
        if self.scroller.pointer(at, self.sheet, now()) {
            return true;
        }
        // The tray over the message box is under the conversation, from the same corner.
        let tray = conversation_tray_point(number, x, y);
        let inside = kit::core::contains(&bounds, at);
        let edit = self.edited_at(number, at, bounds);
        let on_edit = edit.is_some_and(|(_, _, on)| on);
        let speak = self.spoken_at(number, at, bounds);
        let on_button = on_edit || speak == Some(true);
        let presses = tray.presses || on_button || (inside && conversation_presses(number, x, y));
        let copies = |buttons: &[CopyButton]| -> Vec<Copies> {
            buttons.iter().map(|button| button.copies).collect()
        };
        let now_copies = copies(&self.copies_at(number, at, bounds));
        let sourced = self.sourced_at(number, at, bounds) != self.sourced;
        let sheeted = self.sheeted_at(number, at, bounds) != self.sheeted;
        let changed = list_changed
            || tray.changed
            || presses != self.presses
            || now_copies != copies(&self.copies)
            || edit != self.edit
            || speak != self.speak
            || sourced
            || sheeted;
        self.presses = presses;
        changed
    }

    /// The button went down: on the scrollbar, or on the conversation, where selecting begins
    /// and the message box's own selection ends. A press under the conversation, on the
    /// message box or beside it, is not the conversation's. True when what is drawn changed.
    ///
    /// A press on a row of the list picks it: a command is said, a choice answers the agent.
    /// One on the list's scrollbar takes it, and one elsewhere on the list does nothing. A
    /// press anywhere else puts away a list the button at the box's left opened.
    pub fn pressed(&mut self, number: u64, event: &MouseDownEvent, cx: &mut App) -> Said {
        if let Some(said) = self.pressed_on_list(number, event.position, cx) {
            return said;
        }
        let put_away = self.menu.take().is_some();
        if put_away || self.pressed_under(number, event, cx) {
            Said::Changed
        } else {
            Said::Nothing
        }
    }

    /// A press at window point `at` on the list over the box: its scrollbar takes it, a row is
    /// picked, and anywhere else on the list it does nothing. None for a press off the list.
    fn pressed_on_list(&mut self, number: u64, at: Point<Pixels>, cx: &mut App) -> Option<Said> {
        if self.list_frame.is_some() && self.list_scroll.press(at, self.list_view, now()) {
            // The rows move under the knob, not under the pointer: the row lit stays lit.
            if matches!(self.lead, Lead::Pointer { .. }) {
                self.lead = Lead::Still;
            }
            return Some(Said::Changed);
        }
        if let Some(row) = self.listed_at(at) {
            self.lit = row;
            return Some(match self.say(number, cx) {
                Said::PicksFiles => Said::PicksFiles,
                Said::Nothing | Said::Changed => Said::Changed,
            });
        }
        self.on_list(at).then_some(Said::Nothing)
    }

    /// A press at (`x`, `y`) of the conversation on the button that reads an answer aloud: the
    /// voice reads it, or stops when that answer was the one being read. True when the press
    /// was on that button.
    fn press_speak(number: u64, x: f64, y: f64) -> bool {
        if !kit::platform::has_voice() {
            return false;
        }
        match conversation_speak(number, x, y) {
            Some(Speak::Read(words)) => kit::platform::start_speaking(&words),
            Some(Speak::Stop) => kit::platform::stop_speaking(),
            None => return false,
        }
        true
    }

    /// A press that is not on the list: on the mark in an attached file's tile, which takes
    /// that file off; on the tray, whose cross on a row stops that agent and whose line under
    /// the rows shows more or fewer; on the scrollbar; on a button that copies; or on the
    /// conversation, where selecting begins. True when what is drawn changed.
    fn pressed_under(&mut self, number: u64, event: &MouseDownEvent, cx: &mut App) -> bool {
        let (at, bounds) = (event.position, self.room);
        let mut offs = self.attached.iter();
        if let Some(index) = offs.position(|square| kit::core::contains(square, at)) {
            return conversation_detach(number, index);
        }
        let (x, y) = within(at, bounds);
        if conversation_tray_press(number, x, y) {
            return true;
        }
        if self.scroller.press(at, self.sheet, now()) {
            return true;
        }
        if !kit::core::contains(&bounds, at) {
            return false;
        }
        if conversation_show_other(number, x, y) {
            return true;
        }
        if let Some(words) = conversation_edit(number, x, y) {
            self.edit_words(number, &words, cx);
            return true;
        }
        if Self::press_speak(number, x, y) {
            return true;
        }
        if let Some((copies, text)) = conversation_copy(number, x, y) {
            kit::platform::write_clipboard(&text, cx);
            self.copied = Some((copies, now()));
            return true;
        }
        self.selecting = true;
        self.message.update(cx, |field, cx| field.deselect(cx));
        conversation_pressed(number, x, y, event.click_count, event.modifiers.shift)
    }

    // MARK: The box's buttons

    /// The buttons of terminal `number`'s message box in the screen at `frame`, in the
    /// window, as the core says they are now: the one that lists, then the one that says.
    pub fn buttons(
        &mut self,
        number: u64,
        frame: Bounds<Pixels>,
        cx: &App,
    ) -> (Bounds<Pixels>, Bounds<Pixels>) {
        let field = self.message.read(cx);
        let (typed, lines) = (&field.editing.content, field.line_count());
        let buttons = conversation_buttons(number, extent(frame), lines, typed);
        let squares = (
            placed(&buttons.lists.square, frame),
            placed(&buttons.sends.square, frame),
        );
        self.buttons = Some(buttons);
        squares
    }

    /// What the pointer resting on `control` is told, and where the control is in the screen
    /// at `frame`. `None` for one that is not there.
    pub fn hint(
        &self,
        control: Control,
        frame: Bounds<Pixels>,
    ) -> Option<(Bounds<Pixels>, String)> {
        let (square, hint) = match control {
            Control::Lists => {
                let lists = &self.buttons.as_ref()?.lists;
                (&lists.square, &lists.hint)
            }
            Control::Sends => {
                let sends = &self.buttons.as_ref()?.sends;
                (&sends.square, &sends.hint)
            }
            Control::Microphone => {
                let dictating = self.dictating.as_ref()?;
                (&dictating.square, &dictating.hint)
            }
            Control::Latest => {
                let latest = self.latest.as_ref()?;
                (&latest.disc, &latest.hint)
            }
            // Its words say what it does.
            Control::Gap => return None,
            Control::Option(index) => {
                let word = self.footer.as_ref()?.words.get(index)?;
                (&word.square, &word.hint)
            }
        };
        Some((placed(square, frame), hint.clone()))
    }

    /// Draws the button that lists what the box takes, in the screen at `frame`: brighter,
    /// on a ground, while the pointer is over it or its list is open.
    pub fn paint_lists(&self, frame: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(buttons) = &self.buttons else {
            return;
        };
        let lit = self.over == Some(Control::Lists) || self.menu.is_some();
        let square = lit.then(|| placed(&buttons.lists.square, frame));
        let mark = placed(&buttons.lists.mark, frame);
        paint_quiet(Glyph::Plus, mark, square, window, cx);
    }

    /// Draws the button that says what is in the box or stops the agent: its square filled
    /// with the corners of every control, as the box's other buttons are lit, with an arrow on
    /// it or the square that stands for stopping; faint while it does nothing. Lit, it is the
    /// theme's call to action (Primary in Settings), as the first run's button is: the text
    /// colour in a monochrome theme, a skin's accent in a skin.
    pub fn paint_sends(&self, frame: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(buttons) = &self.buttons else {
            return;
        };
        let (square, mark) = (
            placed(&buttons.sends.square, frame),
            placed(&buttons.sends.mark, frame),
        );
        let (ground, ink) = match buttons.does {
            Sends::Says | Sends::Stops => (color(Token::Cta), color(Token::CtaForeground)),
            Sends::Rests => (
                kit::theme::mixed(Token::Foreground, 0.1),
                color(Token::MutedForeground),
            ),
        };
        kit::draw::rounded(window, square, ground, CONTROL_RADIUS);
        match buttons.does {
            Sends::Says | Sends::Rests => kit::icons::draw(window, cx, Glyph::ArrowUp, mark, ink),
            Sends::Stops => kit::draw::rounded(window, mark, ink, 2.0),
        }
    }

    /// The button the pointer is over.
    pub fn pointed(&self) -> Option<Control> {
        self.over
    }

    /// The pointer came over `control`, or left it. True when what is drawn changed.
    pub fn over(&mut self, control: Control, over: bool) -> bool {
        let now = match (over, self.over) {
            (true, _) => Some(control),
            (false, Some(was)) if was == control => None,
            (false, other) => other,
        };
        std::mem::replace(&mut self.over, now) != now
    }

    /// The button that lists what the box takes was pressed: its list opens over the box,
    /// as typing the mark that begins a command lists it, or is put away again.
    pub fn press_lists(&mut self) {
        self.menu = match self.menu {
            Some(_) => None,
            None => Some(conversation_begins()),
        };
        self.dismissed = false;
        self.list_from_top();
    }

    /// The button at the box's right was pressed: what is in the box is said, which ends
    /// listening first while the person is heard; or the agent is stopped.
    pub fn press_sends(&mut self, number: u64, cx: &mut App) -> Said {
        match self.buttons.as_ref().map(|buttons| buttons.does) {
            Some(Sends::Says) if dictation_ended(number) => Said::Changed,
            Some(Sends::Says) => self.say(number, cx),
            Some(Sends::Stops) => {
                conversation_stop(number);
                Said::Changed
            }
            Some(Sends::Rests) | None => Said::Nothing,
        }
    }

    // MARK: The gap check's line

    /// Where the gap check's line is in the screen at `frame`, in the window, while it shows.
    pub fn gap_square(&self, frame: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        self.gap.as_ref().map(|gap| placed(&gap.square, frame))
    }

    /// The button beside something the person said was pressed: the box holds those `words`,
    /// the caret after them, to be changed and sent. The line over the box says they are
    /// being said anew, and what that does once sent.
    fn edit_words(&mut self, number: u64, words: &str, cx: &mut App) {
        self.put_typed(number, words, cx);
        self.message.update(cx, |field, cx| {
            let end = field.editing.content.len();
            field.editing.selected = end..end;
            cx.notify();
        });
    }

    /// Ends the editing of something the person said, when they are: the words go from the
    /// box, and the conversation is as it was. True when something was edited.
    fn end_edit(&mut self, number: u64, cx: &mut App) -> bool {
        if !conversation_end_edit(number) {
            return false;
        }
        self.put_typed(number, "", cx);
        true
    }

    /// A press on the line over the box does what its key does: it ends the editing of
    /// something said while the line says so, else takes the gap check's line.
    pub fn press_line(&mut self, number: u64, cx: &mut App) -> bool {
        self.end_edit(number, cx) || self.take_gap(number, cx)
    }

    /// In how many milliseconds the window is to be drawn again for the gap check's line to
    /// show, once the person has stopped typing; 0 for no such time.
    pub fn again_in_ms(&self) -> u32 {
        self.gap_again_ms
    }

    /// Draws the gap check's line in the screen at `frame`, on a ground while the pointer is
    /// over it, as the box's controls light.
    pub fn paint_gap(&self, frame: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(gap) = &self.gap else {
            return;
        };
        if self.over == Some(Control::Gap) {
            let ground = kit::theme::mixed(Token::Foreground, 0.08);
            kit::draw::rounded(window, placed(&gap.square, frame), ground, CONTROL_RADIUS);
        }
        paint_part(&gap.marks(), frame.origin, extent(frame).1, window, cx);
    }

    /// Takes the gap check's line: its sentence is added to the end of what is typed in the
    /// box of terminal `number`, all of which stays as it is, with the caret after it. True
    /// when the line showed.
    pub fn take_gap(&mut self, number: u64, cx: &mut App) -> bool {
        let typed = self.message.read(cx).editing.content.clone();
        let Some(text) = conversation_gap_take(number, &typed) else {
            return false;
        };
        self.gap = None;
        // It goes from under the pointer, which is told nothing of that.
        if self.over == Some(Control::Gap) {
            self.over = None;
        }
        self.put_typed(number, &text, cx);
        self.message.update(cx, |field, cx| {
            let end = field.editing.content.len();
            field.editing.selected = end..end;
            cx.notify();
        });
        true
    }

    // MARK: The line under the box

    /// Each word of the line under the box that a press acts on, in the line's order: the
    /// name of its element, which no two words share, and where it is in the screen at
    /// `frame`, in the window.
    pub fn footer_words(&self, frame: Bounds<Pixels>) -> Vec<(&'static str, Bounds<Pixels>)> {
        let words = self.footer.iter().flat_map(|footer| &footer.words);
        let named = |word: &FooterWord| {
            let name = match word.role {
                Role::Model => "model",
                Role::Effort => "effort",
                Role::Mode => "mode",
                Role::Other => "option",
            };
            (name, placed(&word.square, frame))
        };
        words.map(named).collect()
    }

    /// Draws the line under the box in the screen at `frame`, the word the pointer is over or
    /// whose values are listed on a ground, as the box's controls light.
    fn paint_footer(&self, frame: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(footer) = &self.footer else {
            return;
        };
        let lit = footer.words.iter().enumerate().filter(|(index, word)| {
            self.over == Some(Control::Option(*index)) || self.menu.as_ref() == Some(&word.lists)
        });
        for (_, word) in lit {
            let ground = kit::theme::mixed(Token::Foreground, 0.08);
            kit::draw::rounded(window, placed(&word.square, frame), ground, CONTROL_RADIUS);
        }
        paint_part(&footer.marks(), frame.origin, extent(frame).1, window, cx);
    }

    /// The word at `index` of the line under the box was pressed: the values of its option
    /// are listed over the box, as typing the option's command lists them, or put away again.
    pub fn press_option(&mut self, index: usize) {
        let Some(word) = self
            .footer
            .as_ref()
            .and_then(|footer| footer.words.get(index))
        else {
            return;
        };
        self.menu = match self.menu.as_ref() == Some(&word.lists) {
            true => None,
            false => Some(word.lists.clone()),
        };
        self.dismissed = false;
        self.list_from_top();
    }

    /// Shift-Tab in the message box: the agent of terminal `number` is set to the next of its
    /// modes, as the key does in the agents' own programs. True when it has one to go to.
    pub fn next_mode(number: u64) -> bool {
        conversation_next_mode(number)
    }

    /// What the button of the system's file picker says while files to attach are picked.
    pub fn picks_files_with() -> &'static str {
        conversation_picks_files_with()
    }

    /// The button came up at `at`: the scrollbar is let go, or a press on the conversation
    /// that selected nothing does what a press there does. A receipt's Send back has the box
    /// begin with what sends it back (`send_back`).
    pub fn released(&mut self, number: u64, at: Point<Pixels>, cx: &mut App) -> Pressed {
        if self.list_scroll.release(now()) || self.scroller.release(now()) {
            return Pressed::Changed;
        }
        if !std::mem::take(&mut self.selecting) {
            return Pressed::Nothing;
        }
        let (x, y) = within(at, self.room);
        match conversation_released(number, x, y) {
            Pressed::SendBack(back) => {
                self.send_back(number, &back, cx);
                Pressed::Changed
            }
            pressed => pressed,
        }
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
    /// keeps it for the session's next view. What was being said for its box is dropped, and
    /// what was being found.
    pub fn put_away(number: u64) {
        dictation_cancelled(number);
        conversation_find_end(number);
        if conversation_put_away(number) {
            // An answer of a conversation that ended is read no further.
            kit::platform::stop_speaking();
        }
    }

    // MARK: Going to the end

    /// The button that goes to the end of terminal `number`'s conversation in the screen at
    /// `frame`, in the window, while the view is far from there and no list is over the box.
    pub fn latest(&mut self, number: u64, frame: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        self.latest = conversation_latest(number).filter(|_| !self.lists());
        self.latest
            .as_ref()
            .map(|latest| placed(&latest.disc, frame))
    }

    /// Whether the button that goes to the end shows otherwise than it was placed: the view
    /// came near the end, or went far from it, as the conversation was drawn.
    pub fn latest_changed(&self, number: u64) -> bool {
        let shows = conversation_latest(number).is_some() && !self.lists();
        shows != self.latest.is_some()
    }

    /// Draws that button in the screen at `frame`: a disc with a ring and an arrow down,
    /// brighter while the pointer is over it.
    pub fn paint_latest(&self, frame: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(latest) = &self.latest else {
            return;
        };
        let disc = placed(&latest.disc, frame);
        let round = f32::from(disc.size.width) / 2.0;
        kit::draw::rounded(window, disc, color(Token::Background), round);
        if self.over == Some(Control::Latest) {
            let ground = kit::theme::mixed(Token::Foreground, 0.08);
            kit::draw::rounded(window, disc, ground, round);
        }
        let ring = kit::theme::mixed(Token::Foreground, 0.15);
        kit::draw::stroke(window, disc, ring, round, 1.0);
        let mark = placed(&latest.mark, frame);
        kit::icons::draw(window, cx, Glyph::ArrowDown, mark, color(Token::Foreground));
    }

    /// The button that goes to the end of terminal `number`'s conversation was pressed.
    pub fn to_latest(number: u64) {
        conversation_to_latest(number);
    }

    // MARK: Going back through what was said

    /// Up in the message box: lights the choice before while what the agent asks is listed;
    /// else, in an empty box or one holding what Up put there, puts in what the person said
    /// before; else lights the command before. False when it does none of these, and the box
    /// takes the key.
    pub fn up(&mut self, number: u64, cx: &mut App) -> bool {
        if self.asked && self.lists() {
            return self.step(false);
        }
        self.recall(number, true, cx) || self.step(false)
    }

    /// Down there: the same, forward, to an empty box after the last thing said.
    pub fn down(&mut self, number: u64, cx: &mut App) -> bool {
        if self.asked && self.lists() {
            return self.step(true);
        }
        self.recall(number, false, cx) || self.step(true)
    }

    /// Puts in the message box what the person said one time further back (`older`) or
    /// forward from what Up last put there. True when the key was this.
    fn recall(&mut self, number: u64, older: bool, cx: &mut App) -> bool {
        let typed = self.message.read(cx).editing.content.clone();
        let recalling = self
            .recalled
            .as_ref()
            .filter(|(_, text)| *text == typed)
            .map(|(back, _)| *back);
        let back = match (recalling, older) {
            (None, true) if typed.is_empty() => 0,
            (Some(back), true) => back + 1,
            (Some(back), false) => match back.checked_sub(1) {
                Some(back) => back,
                None => {
                    self.recalled = None;
                    self.put_typed(number, "", cx);
                    return true;
                }
            },
            (None, _) => return false,
        };
        // Past the first thing said, the box keeps what it holds.
        let Some(text) = conversation_recalled(number, back) else {
            return recalling.is_some();
        };
        self.recalled = Some((back, text.clone()));
        self.put_typed(number, &text, cx);
        true
    }

    /// Puts `text` in the message box, as what is typed in it.
    fn put_typed(&mut self, number: u64, text: &str, cx: &mut App) {
        self.message
            .update(cx, |field, cx| field.set_content(text, cx));
        self.typed(number, text);
    }

    // MARK: Finding

    /// The find field.
    pub fn finder(&self) -> &Entity<Field> {
        &self.finder
    }

    /// Whether the find field has the keys.
    pub fn finds(&self, window: &Window) -> bool {
        self.finding && self.finds.is_focused(window)
    }

    /// Opens the find field over the conversation, or brings the keys back to it, with what
    /// it holds selected to be typed over (⌘F).
    pub fn open_find(&mut self, window: &mut Window, cx: &mut App) {
        self.finding = true;
        self.finder.update(cx, |field, cx| {
            field.editing.selected = 0..field.editing.content.len();
            cx.notify();
        });
        window.focus(&self.finds, cx);
    }

    /// What is typed in the find field changed to `query`: it is found in terminal `number`'s
    /// conversation, and the field says so when it is nowhere.
    pub fn find(&mut self, number: u64, query: &str, cx: &mut App) {
        let found = conversation_find(number, query);
        self.nothing_found(!found && !query.is_empty(), cx);
    }

    /// Shows the match before the one shown (`older`, Return) or after it (⇧Return).
    pub fn find_next(&mut self, number: u64, older: bool, cx: &mut App) {
        let query = self.finder.read(cx).editing.content.clone();
        let found = conversation_find_next(number, older);
        self.nothing_found(!found && !query.is_empty(), cx);
    }

    /// Closes the find field (Escape): nothing is marked any more, and the keys go back to
    /// the message box.
    pub fn close_find(&mut self, number: u64, window: &mut Window, cx: &mut App) {
        self.finding = false;
        self.find_frame = None;
        conversation_find_end(number);
        window.focus(&self.typing, cx);
    }

    /// The find field has the warning border while what is typed in it is found `nothing`.
    fn nothing_found(&self, nothing: bool, cx: &mut App) {
        self.finder.update(cx, |field, cx| {
            field.ground = Ground::Dialog { wrong: nothing };
            cx.notify();
        });
    }

    /// Places the find field over the top right of the conversation's own part of the screen at
    /// `frame`, while it is open, and gives it to be drawn.
    pub fn place_find(&mut self, frame: Bounds<Pixels>, cx: &mut App) -> Option<Entity<Field>> {
        if !self.finding || !self.shows {
            self.find_frame = None;
            return None;
        }
        let right = if kit::core::is_empty(&self.sheet) {
            frame.right()
        } else {
            self.sheet.right()
        };
        let bounds = Bounds {
            origin: point(
                right - px(FIND_WIDTH + FIND_INSET),
                frame.origin.y + px(FIND_INSET),
            ),
            size: size(px(FIND_WIDTH), px(FIND_HEIGHT)),
        };
        self.find_frame = Some(bounds);
        self.finder.update(cx, |field, cx| {
            if field.frame != bounds {
                field.place(bounds, Field::settings(bounds), cx);
            }
        });
        Some(self.finder.clone())
    }

    /// Whether window point `at` is on the find field, whose presses are its own.
    pub fn over_find(&self, at: Point<Pixels>) -> bool {
        self.find_frame
            .is_some_and(|frame| kit::core::contains(&frame, at))
    }

    // MARK: Dictation

    /// The microphone of terminal `number`'s message box in the screen at `frame`, in the
    /// window, as the core says it shows now. On the way the microphone is started or
    /// stopped as the core says, what was heard is put in the box at the caret, and the
    /// empty box is given what it says. `None` where the app does not dictate.
    pub fn dictate(
        &mut self,
        number: u64,
        frame: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let mut shows = self.dictation(number, frame, cx)?;
        // What the core says changes with what the microphone answers: it is asked again.
        if self.follow(number, shows.hears, cx) {
            shows = self.dictation(number, frame, cx)?;
        }
        if let Some(heard) = shows.heard.take() {
            self.put_in(number, &heard.words, heard.then, window, cx);
        }
        self.message.update(cx, |field, cx| {
            let asks = Placeholder::Words(shows.asks.clone());
            if !matches!((&field.placeholder, &asks), (Placeholder::Words(was), Placeholder::Words(is)) if was == is)
            {
                field.placeholder = asks;
                cx.notify();
            }
        });
        let square = placed(&shows.square, frame);
        self.dictating = Some(shows);
        Some(square)
    }

    /// Puts the `words` heard in the message box at the caret, and says what is in the box
    /// then when that is what becomes of them (`then`).
    fn put_in(&mut self, number: u64, words: &str, then: Then, window: &mut Window, cx: &mut App) {
        if !words.is_empty() {
            self.message.update(cx, |field, cx| {
                let caret = field.editing.selected.start;
                let before = field.editing.content[..caret].chars().next_back();
                field.insert(&dictation_placed(before, words), window, cx);
            });
        }
        match then {
            Then::Wait => {}
            Then::AreSaid => {
                // The list a button opened is not what they said.
                self.menu = None;
                self.say(number, cx);
            }
        }
    }

    /// What the core says of the box's microphone, the bars as loud as the person is now.
    fn dictation(&self, number: u64, frame: Bounds<Pixels>, cx: &App) -> Option<Dictating> {
        let lines = self.message.read(cx).line_count();
        let loud = self.recording.as_ref().map_or([0.0; BARS], Recording::loud);
        conversation_dictation(number, extent(frame), lines, loud)
    }

    /// Does with the microphone what the core says for terminal `number`'s box: records,
    /// gives what it recorded, or drops it. True when the core was told something.
    fn follow(&mut self, number: u64, hears: Hears, cx: &mut App) -> bool {
        match (hears, self.recording.is_some()) {
            (Hears::Now, false) => self.record(number, cx),
            (Hears::Done, _) => {
                let said = self.recording.take().map(Recording::finish);
                dictation_given(number, said.as_deref().unwrap_or(&[]));
                true
            }
            (Hears::Nothing, true) => {
                self.recording = None;
                false
            }
            _ => false,
        }
    }

    /// Starts the microphone for terminal `number`'s box, or tells the core why it can't.
    /// True when the core was told.
    fn record(&mut self, number: u64, cx: &mut App) -> bool {
        match microphone::leave() {
            Leave::Given => {
                self.refused = false;
                self.recording = Recording::start(number);
                if self.recording.is_none() {
                    dictation_refused(number, Unrecorded::Missing);
                }
                self.recording.is_none()
            }
            // The system asks, over the app; the person presses again once they have said.
            Leave::Unasked => {
                microphone::ask(kit::wake::wake);
                dictation_cancelled(number)
            }
            Leave::Refused => {
                if std::mem::replace(&mut self.refused, true) {
                    kit::platform::open_address(microphone::SETTINGS, cx);
                }
                dictation_refused(number, Unrecorded::Blocked);
                true
            }
        }
    }

    /// Draws the microphone of the box, or the bars in its place, and the line that says
    /// how much of the speech model has come, in the screen at `frame`. Draws again each
    /// frame while the bars move.
    pub fn paint_microphone(&self, frame: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(shows) = &self.dictating else {
            return;
        };
        if let Some((glyph, at)) = &shows.glyph {
            let lit = self.over == Some(Control::Microphone);
            let square = lit.then(|| placed(&shows.square, frame));
            paint_quiet(*glyph, placed(at, frame), square, window, cx);
        }
        let ink = if shows.faint {
            Token::MutedForeground
        } else {
            Token::Foreground
        };
        for bar in shows.bars.iter().flatten() {
            kit::draw::rounded(window, placed(bar, frame), color(ink), 1.0);
        }
        if let Some(line) = &shows.line {
            kit::draw::rounded(window, placed(line, frame), color(Token::Foreground), 1.0);
        }
        if shows.hears == Hears::Now {
            window.request_animation_frame();
        }
    }

    /// The microphone of terminal `number`'s box was pressed by the pointer.
    pub fn press_microphone(number: u64) {
        dictation_pressed(number);
    }

    /// That press was let go.
    pub fn release_microphone(number: u64) {
        dictation_released(number);
    }

    /// The microphone's key went down in terminal `number`'s box. Held, the system repeats
    /// it, which is no new press.
    pub fn key_microphone(&mut self, number: u64) {
        if !std::mem::replace(&mut self.key_down, true) {
            dictation_pressed(number);
        }
    }

    /// A key came up: when it is the microphone's, its press is let go. True when it was.
    pub fn key_microphone_up(&mut self, number: u64) -> bool {
        let was_down = std::mem::take(&mut self.key_down);
        if was_down {
            dictation_released(number);
        }
        was_down
    }

    /// Return in terminal `number`'s box while the person is heard ends listening, and is
    /// not the box's to say what is typed with. False when it is.
    pub fn end_dictation(number: u64) -> bool {
        dictation_ended(number)
    }

    /// Escape there drops what was being said, and is not the agent's to stop at.
    pub fn cancel_dictation(number: u64) -> bool {
        dictation_cancelled(number)
    }

    /// The message box of terminal `number` told that what it holds changed. What it holds
    /// now is what is kept, not what it held as it told: the telling comes after the turn
    /// it was made in, and in that turn the words may have been said and the box emptied
    /// (dictation ended with Return puts the words in and says them at once).
    pub fn message_changed(&mut self, number: u64, cx: &App) {
        let typed = self.message.read(cx).editing.content.clone();
        self.typed(number, &typed);
    }

    /// What is in the message box of terminal `number` changed to `typed`: it is kept with
    /// the conversation, for the view that shows the session next, and the list of commands
    /// starts again from its first.
    pub fn typed(&mut self, number: u64, typed: &str) {
        conversation_keep_draft(number, typed);
        // Typed over, what Up put in the box is the person's own words.
        if self
            .recalled
            .as_ref()
            .is_some_and(|(_, text)| text != typed)
        {
            self.recalled = None;
        }
        self.dismissed = false;
        self.list_from_top();
        // Typing puts away a list the button opened: the list is for what is typed again.
        self.menu = None;
    }

    /// Draws the `list` of the agent's commands that what is typed in the message box could
    /// be, over the box of the screen at `screen`, its marks from `corner`: its rows cut to
    /// where they show as they scroll, with their scrollbar, which shows a moment as the list
    /// opens with more than shows, and while the rows move. Keeps where the list and its rows
    /// are.
    fn paint_commands(
        &mut self,
        list: Option<Commands>,
        screen: Bounds<Pixels>,
        corner: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.listed.clear();
        let Some(list) = list else {
            // What the agent asks next is listed from its first choice again, and a list
            // the button opened that has nothing in it is put away.
            (self.asked, self.menu) = (false, None);
            self.list_gone();
            return;
        };
        let opens = self.list_frame.is_none();
        (self.lit, self.first) = (list.lit, list.first);
        // The keys' row is in view now, and stays lit as the rows are scrolled.
        if self.lead == Lead::Keys {
            self.lead = Lead::Still;
        }
        // What the agent asks is listed from its first choice.
        if list.anew || (list.asked && !self.asked) {
            self.list_from_top();
            window.request_animation_frame();
        }
        self.asked = list.asked;
        let frame = Bounds {
            origin: corner,
            size: screen.size,
        };
        let view = placed(&list.view, frame);
        let height = extent(screen).1;
        paint_part(&list.marks(), corner, height, window, cx);
        window.with_content_mask(Some(ContentMask { bounds: view }), |window| {
            paint_part(&list.row_marks(), corner, height, window, cx);
        });
        let moment = now();
        let was = self.list_scroll.long_offset();
        self.list_scroll
            .set_long_extent(list.view.height, list.length);
        self.list_scroll.scroll_to_long(list.scrolled);
        // The keys scrolled the rows: the scrollbar shows them move, as a wheel's does.
        if opens || (list.scrolled - was).abs() > 0.01 {
            self.list_scroll.flash(moment);
        }
        if self.list_scroll.tick(moment) {
            window.request_animation_frame();
        }
        self.list_scroll.paint_bar(window, view, moment);
        self.listed = list
            .rows
            .into_iter()
            .map(|row| in_window(row, frame))
            .collect();
        (self.list_frame, self.list_view) = (Some(in_window(list.frame, frame)), view);
        self.list_corner = corner;
    }

    /// The list is listed again from its first row, unscrolled, the keys leading.
    fn list_from_top(&mut self) {
        (self.lit, self.first, self.lead, self.unpointed) = (0, 0, Lead::Keys, None);
        self.list_scroll.scroll_to_long(0.0);
    }

    /// The list no longer shows: the next one opens from its top, with its scrollbar new, and
    /// a gesture begun on this one is no longer the list's.
    fn list_gone(&mut self) {
        self.list_frame = None;
        self.list_scroll = Scroller::default();
        self.list_gesture = None;
        (self.lead, self.unpointed) = (Lead::Keys, None);
    }

    /// Whether window point `at` is on the list over the box, as last drawn.
    fn on_list(&self, at: Point<Pixels>) -> bool {
        self.list_frame
            .is_some_and(|frame| kit::core::contains(&frame, at))
    }

    /// The pointer leads the list from window point `at`, on it: the row under it is lit, and
    /// the row lit before it came on the list is kept to be lit again as it leaves.
    fn pointer_leads(&mut self, at: Point<Pixels>) {
        self.unpointed.get_or_insert(self.lit);
        let (x, y) = (at.x - self.list_corner.x, at.y - self.list_corner.y);
        self.lead = Lead::Pointer {
            x: f64::from(f32::from(x)),
            y: f64::from(f32::from(y)),
        };
    }

    /// The pointer moved to window point `at`. On the list over the box, the row under it is
    /// lit and pressed with the hand; off it, the row lit before it came is lit again. While
    /// the list's scrollbar is held, its knob follows the pointer wherever it goes. Whether the
    /// move is the list's, and whether what is drawn changed.
    fn point_list(&mut self, at: Point<Pixels>) -> (bool, bool) {
        let moment = now();
        if self.list_scroll.is_held() {
            return (true, self.list_scroll.pointer(at, self.list_view, moment));
        }
        if self.list_frame.is_none() {
            return (false, false);
        }
        let bar = self.list_scroll.pointer(at, self.list_view, moment);
        if !self.on_list(at) {
            if matches!(self.lead, Lead::Pointer { .. }) {
                self.lead = Lead::Still;
            }
            let Some(back) = self.unpointed.take() else {
                return (false, bar);
            };
            let changed = back != self.lit;
            self.lit = back;
            return (false, bar || changed);
        }
        self.pointer_leads(at);
        let row = self.listed_at(at);
        let changed =
            bar || row.is_some_and(|row| row != self.lit) || row.is_some() != self.presses;
        if let Some(row) = row {
            self.lit = row;
        }
        self.presses = row.is_some();
        (true, changed)
    }

    /// A wheel or trackpad event on the list over the box scrolls its rows, and never the
    /// conversation under it; so does the rest of a trackpad gesture begun on it, momentum and
    /// all, wherever the pointer goes, as a gesture begun elsewhere stays that view's. The row
    /// under the pointer is lit as the rows move under it. None when the event is not the
    /// list's; else whether the rows moved.
    fn wheel_list(&mut self, event: &ScrollEvent) -> Option<bool> {
        self.list_frame?;
        let over = self.on_list(event.position);
        match event.delta {
            ScrollDelta::Lines(_) => self.list_gesture = None,
            ScrollDelta::Pixels(_) if event.touch_phase == TouchPhase::Started => {
                self.list_gesture = Some(over);
            }
            ScrollDelta::Pixels(_) => {}
        }
        if !self.list_gesture.unwrap_or(over) {
            return None;
        }
        let scrolled = self.list_scroll.wheel(event, now());
        if scrolled && over {
            self.pointer_leads(event.position);
        }
        Some(scrolled)
    }

    /// Draws the tiles over the message box that show what is attached to the next thing
    /// said, their marks from `corner`, and keeps where each one's mark that takes it off is.
    fn paint_attached(
        &mut self,
        number: u64,
        screen: Bounds<Pixels>,
        corner: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lines = self.message.read(cx).line_count();
        let tiles = conversation_attached(number, extent(screen), lines);
        self.attached = tiles.map_or_else(Vec::new, |(marks, offs)| {
            paint_part(&marks, corner, extent(screen).1, window, cx);
            offs.into_iter().map(|off| in_window(off, screen)).collect()
        });
    }

    /// Draws the tray over the message box while agents the conversation's agent started work,
    /// wait on the person, or ended a moment ago (ADR-0026), its marks from `corner`. Its clocks
    /// run and a row that ended goes, so while it shows it is drawn again frame by frame.
    fn paint_tray(
        &self,
        number: u64,
        screen: Bounds<Pixels>,
        corner: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lines = self.message.read(cx).line_count();
        let Some(tray) = conversation_tray(number, extent(screen), lines) else {
            return;
        };
        paint_part(&tray.part, corner, extent(screen).1, window, cx);
        if tray.ticks {
            window.request_animation_frame();
        }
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

    /// The list for what is typed in the message box now: its commands or the files it could
    /// name, unless Escape put those away, else what the agent asks.
    fn commands(&self, number: u64, screen: Bounds<Pixels>, cx: &App) -> Option<Commands> {
        let field = self.message.read(cx);
        let lines = field.line_count();
        let typed = self.menu.as_ref().unwrap_or(&field.editing.content);
        let offers = match self.dismissed {
            true => Offers::PutAway,
            false => Offers::Listed,
        };
        let place = Place {
            lit: self.lit,
            scrolled: self.list_scroll.long_offset(),
            lead: self.lead,
        };
        conversation_commands(number, (typed, offers), place, extent(screen), lines)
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
        (self.lead, self.unpointed) = (Lead::Keys, None);
        true
    }

    /// Escape while the list of commands shows puts it away until something more is typed.
    /// False when no list shows, or it is what the agent asks, which is not put away.
    pub fn put_list_away(&mut self) -> bool {
        let listed = self.lists() && !self.asked;
        self.dismissed |= listed;
        self.menu = None;
        self.listed.clear();
        self.list_gone();
        listed
    }

    /// Tab while the list of commands shows: the row lit is typed out, with room after it
    /// for what it is given. With no list, it takes the gap check's line, which never shows
    /// under one. False when it does neither.
    pub fn complete(&mut self, number: u64, cx: &mut App) -> bool {
        let typed = self.listed_for(cx);
        match self.lit_row(number, &typed) {
            Some(row) => self.complete_row(number, &row, cx),
            None if !self.lists() => self.take_gap(number, cx),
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

    /// An agent command with input needs the actual message box. From the plus
    /// menu, keep any draft as its argument so it can still be edited.
    fn complete_row(&mut self, number: u64, row: &Listed, cx: &mut App) -> bool {
        if row.input && self.menu.take().is_some() {
            let typed = format!("{}{}", row.typed, self.message.read(cx).editing.content);
            return self.type_out(number, &typed, cx);
        }
        self.type_out(number, &row.typed, cx)
    }

    /// Puts `typed` in the message box, as a row of the list typed out; or, while the list
    /// was opened by the button, lists what follows it and leaves the box as it is.
    fn type_out(&mut self, number: u64, typed: &str, cx: &mut App) -> bool {
        if self.menu.is_some() {
            self.menu = Some(typed.to_owned());
            self.list_from_top();
            return true;
        }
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

/// Draws `glyph` at `at` as a button that is quiet until it is lit: brighter then, on a
/// ground that fills `lit`, its square.
fn paint_quiet(
    glyph: Glyph,
    at: Bounds<Pixels>,
    lit: Option<Bounds<Pixels>>,
    window: &mut Window,
    cx: &mut App,
) {
    let ink = match lit {
        Some(square) => {
            let ground = kit::theme::mixed(Token::Foreground, 0.08);
            kit::draw::rounded(window, square, ground, CONTROL_RADIUS);
            Token::Foreground
        }
        None => Token::MutedForeground,
    };
    kit::icons::draw(window, cx, glyph, at, color(ink));
}

/// Window point `at` from the top left corner of `bounds`.
fn within(at: Point<Pixels>, bounds: Bounds<Pixels>) -> (f64, f64) {
    (
        f64::from(f32::from(at.x - bounds.origin.x)),
        f64::from(f32::from(at.y - bounds.origin.y)),
    )
}
