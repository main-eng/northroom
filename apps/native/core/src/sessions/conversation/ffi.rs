//! The boundary for a session shown as a conversation: what the shell draws in place of the
//! terminal, what a press on it does, and where the next thing is said. What the person says,
//! picks and sets is ordered of the bridge that runs the session's agent, through the
//! session's terminal (`Terminal::order`).

use super::gap::Settled;
use super::hit::Target;
use super::layout::{self, message_box, message_box_over_footer, Holds, Judgement, OnTray};
use super::questions::Picked;
use super::screen::{self, Lent};
use super::sending;
use crate::board::ffi::{rect, NrCardMark};
use crate::dictation::{self, Heard, Hears, State, BARS};
use crate::ffi::{paths_of, with_shown, NrRect};
use crate::glyph::Glyph;
use crate::page::inline::is_safe_link;
use crate::sessions::begin::Begins;
use northroom_bridge::order::Order;
use std::time::Instant;

/// What the list over a message box offers for what is typed (`commands::Offers`), how it is
/// lit and scrolled (`commands::Place`), and what the shell shows over the box that the gap
/// check's line gives way to (`gap::Over`).
pub use super::commands::{Lead, Offers, Place};
pub use super::gap::Over;
/// How what is typed is set in a message box (`layout::Lines`), and which of the words in it that
/// say what the agent is set to one is (`options::Which`).
pub use super::layout::Lines;
pub use super::options::Which;
pub use super::sending::{Sending, Sends};

/// A film drawn in a conversation (`board::card::Mark::FilmAt`), played as pictures on a
/// thread of the shell's own, as many at once as are drawn.
pub use crate::media::Pictures;

/// One part of a conversation in view: its marks, drawn in order from the part's top left
/// corner, which is `top` under the view's top (above it when negative), and for each mark the
/// frame none of it is outside. Lent until the conversation is next asked for.
#[derive(Clone, Copy)]
pub struct PartShown {
    pub top: f64,
    pub marks: *const NrCardMark,
    pub bounds: *const NrRect,
    pub count: usize,
}

impl PartShown {
    fn of(top: f64, lent: &Lent) -> Self {
        Self {
            top,
            marks: lent.marks().as_ptr(),
            bounds: lent.bounds().as_ptr(),
            count: lent.marks().len(),
        }
    }
}

/// A conversation as it shows in a view.
pub struct Conversation {
    /// The left edge of the column the parts are in, from the view's.
    pub left: f64,
    pub parts: Vec<PartShown>,
    /// The line at the view's bottom, from the view's top: what the agent left running, and
    /// that its context is nearly full. No marks when there is nothing to say.
    pub status: PartShown,
    /// What the scrollbar says: how much of the view's height the parts scroll in, how long
    /// the conversation is, and how far down it the view's top is. The shell's scroller is set
    /// to these, and what it says next is `wanted`.
    pub view: f64,
    pub length: f64,
    pub offset: f64,
}

/// What the terminal on screen as `number` shows in place of its grid, in a view `width` ×
/// `height` whose scroller says `wanted` (`Conversation::offset` as last told, moved by the
/// person's scrolling since). `None` when it is a terminal and nothing else: the app's
/// bridge does not run its agent.
pub fn conversation_shown(
    number: u64,
    (width, height): (f64, f64),
    wanted: f64,
) -> Option<Conversation> {
    let Some((held, working)) = screen::wanted(number) else {
        screen::forget(number);
        return None;
    };
    screen::stir();
    let left = screen::left_running(number);
    screen::with(number, held, |shown| {
        shown.left_running = left;
        let showing = shown.show((width, height), wanted, working);
        let none = PartShown {
            top: 0.0,
            marks: std::ptr::null(),
            bounds: std::ptr::null(),
            count: 0,
        };
        Some(Conversation {
            left: showing.left,
            parts: showing
                .parts
                .iter()
                .map(|(top, lent)| PartShown::of(*top, lent))
                .collect(),
            status: showing.status.map_or(none, |lent| PartShown::of(0.0, lent)),
            view: showing.view,
            length: showing.length,
            offset: showing.offset,
        })
    })
}

/// Whether the agent of terminal `number` is working, which its message box shows.
pub fn conversation_works(number: u64) -> bool {
    screen::works(number)
}

/// Where the next thing is said, under a conversation: the message box, from the view's top
/// left corner.
pub struct Message {
    pub frame: NrRect,
    /// Where its lines go: the top of the first, and the room for those that show.
    pub words: NrRect,
    /// Its type's size, and its line.
    pub size: f64,
    pub line: f64,
    /// The top of the box, or of what is over it: a menu it opens ends above that
    /// (`options::menu_top`).
    pub top: f64,
    /// The height left over it, which the conversation is shown in (`conversation_shown`).
    pub over: f64,
}

/// The message box of terminal `number` in a view `width` × `height` that shows its
/// conversation, when what is typed in it is set in `lines` at `Message::words`' width.
pub fn conversation_message(number: u64, (width, height): (f64, f64), lines: Lines) -> Message {
    let message = placed(number, width, height, lines);
    Message {
        frame: rect(message.frame),
        words: rect(message.words),
        size: message.face.0,
        line: message.face.1,
        top: message.top(),
        over: message.over,
    }
}

/// The message box of terminal `number` as it is laid out everywhere: with the gap check's
/// line over it while that shows, as last settled (`conversation_gap`), the row of what is
/// attached over that, the tray over those while agents its agent started work (ADR-0026),
/// the microphone when the app dictates (ADR-0022), the button that says what is in it as last
/// settled (`conversation_sends`), what the agent is set to (`options`), and the room of the line
/// under it that tells of a limit nearly used up (`footer`).
fn placed(number: u64, width: f64, height: f64, lines: Lines) -> super::layout::MessageBox {
    let dictates = crate::dictation::ffi::dictation_offered();
    let over = screen::shown(number, |shown| {
        let over = (shown.tiles(), shown.tray_lines(), shown.gap_shows());
        let options = shown.options(layout::options_room(width, dictates)).width;
        let says = shown.sending.does().is_some();
        (over, (options, says), shown.footer_has_room())
    });
    let ((tiles, tray, gap), (options, says), footed) = over.unwrap_or_default();
    let holds = Holds {
        lines,
        attached: &tiles,
        dictates,
        says,
        options,
    };
    let message = match footed {
        true => message_box_over_footer(width, height, holds),
        false => message_box(width, height, holds),
    };
    let message = if gap { message.with_gap() } else { message };
    message.with_tray(tray)
}

/// The line under a message box that tells how a limit of the person's plan stands once it is
/// nearly used up (`footer`). Holds the marks across the call that draws them.
pub struct Footer(Lent);

impl Footer {
    /// Draw from the view's top left corner while this line is held.
    pub fn marks(&self) -> PartShown {
        PartShown::of(0.0, &self.0)
    }
}

/// The line under the message box of terminal `number` in a view `width` × `height` whose box
/// holds `lines`. `None` while no limit presses.
pub fn conversation_footer(
    number: u64,
    (width, height): (f64, f64),
    lines: Lines,
) -> Option<Footer> {
    let line = placed(number, width, height, lines).footer?;
    let shown = screen::shown(number, |shown| shown.footer(line)).flatten()?;
    Some(Footer(shown))
}

/// One word in a message box that says what its agent is set to, which a press opens a menu on.
pub struct OptionWord {
    pub which: Which,
    /// Where it is, as the words' marks are.
    pub square: NrRect,
    /// What it says when the pointer rests on it.
    pub hint: String,
}

/// The words in a message box that say what its agent is set to (`options`).
pub struct Options {
    /// Own the marks across the call that draws them.
    marks: Lent,
    pub words: Vec<OptionWord>,
}

impl Options {
    /// Draw while the words are held.
    pub fn marks(&self) -> PartShown {
        PartShown::of(0.0, &self.marks)
    }

    fn of(laid: super::options::Options, hint: impl Fn(Which) -> String) -> Self {
        let word = |(which, square): (Which, crate::board::Frame)| OptionWord {
            which,
            square: rect(square),
            hint: hint(which),
        };
        Self {
            marks: Lent::of(&laid.marks),
            words: laid.words.into_iter().map(word).collect(),
        }
    }
}

/// The words that say what the agent of terminal `number` is set to, in its message box in a view
/// `width` × `height` whose box holds `lines`: from the view's top left corner. `None` when they
/// say nothing.
pub fn conversation_options(
    number: u64,
    (width, height): (f64, f64),
    lines: Lines,
) -> Option<Options> {
    let row = placed(number, width, height, lines).options;
    let (laid, of_model) = screen::shown(number, |shown| {
        (shown.options(row.width), shown.options_hint())
    })?;
    let of_mode = crate::strings::key::SESSIONS_OPTIONS_MODE;
    let of_mode = crate::strings::text(crate::ffi::interface_language(), of_mode);
    let hint = |which| match which {
        Which::Model => of_model.clone(),
        Which::Mode => of_mode.to_owned(),
    };
    (!laid.marks.is_empty()).then(|| Options::of(laid.at(row), hint))
}

/// The menu a press on `which` of those words of terminal `number` opens.
pub fn conversation_options_menu(number: u64, which: Which) -> Option<crate::menus::Menu> {
    screen::shown(number, |shown| shown.options_menu(which)).flatten()
}

/// Sets the agent of terminal `number` as the entry `id` of that menu says. False when the agent
/// does not list it any more, or the terminal shows no conversation.
pub fn conversation_option_picked(number: u64, id: &str) -> bool {
    let order = super::options::picked(id).and_then(|(option, value)| {
        screen::shown(number, |shown| shown.sets(option, value)).flatten()
    });
    order.is_some_and(|order| gives(number, &order))
}

/// Sets the mode of the agent of terminal `number` to the next of its values, as Shift-Tab
/// does in the agents' own programs. False when it has no mode with another value, or the
/// terminal shows no conversation.
pub fn conversation_next_mode(number: u64) -> bool {
    let order = screen::shown(number, |shown| shown.next_mode()).flatten();
    order.is_some_and(|order| gives(number, &order))
}

/// Gives the bridge of terminal `number` an `order` that sets an option. False when the terminal
/// shows no conversation.
fn gives(number: u64, order: &Order) -> bool {
    if with_shown(number, |terminal| terminal.order(order)) != Some(true) {
        return false;
    }
    screen::shown(number, |shown| shown.set());
    screen::stir();
    true
}

/// The gap check's line over a message box (`gap`), while it shows.
pub struct GapLine {
    /// Own the marks across the call that draws them.
    marks: Lent,
    /// Where it is, from the view's top left corner: a press in it adds its sentence to what
    /// is typed (`conversation_gap_take`).
    pub square: NrRect,
}

impl GapLine {
    /// Draw from the view's top left corner while this line is held.
    pub fn marks(&self) -> PartShown {
        PartShown::of(0.0, &self.marks)
    }
}

/// What the gap check's line over a message box does now.
pub struct GapShown {
    pub line: Option<GapLine>,
    /// In how many milliseconds it is to be asked for again, since it will show then though
    /// nothing else changes: the person stopped typing. 0 for no such time.
    pub again_in_ms: u32,
}

/// Settles the gap check's line over the message box of terminal `number` in a view `width` ×
/// `height` whose box holds `lines`, while the shell shows `over` over the box, and
/// lays it out: the box and what is over it are laid out with it, or without it, until this
/// is asked again. Asked once a draw, before the box is placed.
pub fn conversation_gap(
    number: u64,
    (width, height): (f64, f64),
    lines: Lines,
    over: Over,
) -> GapShown {
    let settled = screen::shown(number, |shown| shown.settle_gap(over, Instant::now()));
    if settled == Some(Settled::Look) {
        look_for_checks(number);
    }
    let again_in_ms = match settled {
        Some(Settled::Later(wait)) => u32::try_from(wait.as_millis()).unwrap_or(u32::MAX).max(1),
        Some(Settled::Nothing | Settled::Look | Settled::Shows) | None => 0,
    };
    let line = placed(number, width, height, lines).gap.and_then(|square| {
        let marks = screen::shown(number, |shown| shown.gap_marks(square)).flatten()?;
        let square = rect(square);
        Some(GapLine { marks, square })
    });
    GapShown { line, again_in_ms }
}

/// Has the reading thread look in the folder the session of terminal `number` was started in
/// for its checks, never above the drive's folder.
fn look_for_checks(number: u64) {
    know_folder(number);
    let ceiling = crate::ffi::with_columns(|columns| columns.workspace().root().to_path_buf());
    screen::shown(number, |shown| shown.look_for_checks(ceiling));
    screen::stir();
}

/// The person took the gap check's line over the message box of terminal `number`, which holds
/// `typed`: what the box holds then, all of `typed` with the line's sentence after it. `None`
/// while the line does not show.
pub fn conversation_gap_take(number: u64, typed: &str) -> Option<String> {
    screen::shown(number, |shown| shown.take_gap(typed)).flatten()
}

/// The microphone of a message box, and what the dictation does for the box now.
pub struct Dictating {
    /// The microphone's square: a press in it is the microphone's, not the box's.
    pub square: NrRect,
    /// The microphone and where it is drawn, while it is: struck through while it cannot
    /// hear, which the box says why of only while it is empty.
    pub glyph: Option<(Glyph, NrRect)>,
    /// The bars drawn in its place while the person is heard, as tall as they are loud. They
    /// are low and `faint` while the microphone is being opened, and while what was said is
    /// written down.
    pub bars: Option<[NrRect; BARS]>,
    pub faint: bool,
    /// The line along the box's bottom that says how much of the speech model has come.
    pub line: Option<NrRect>,
    /// What the box says while it is empty.
    pub asks: String,
    /// What the pointer resting on the microphone is told: what it is for, and its key.
    pub hint: String,
    /// What the shell does with the microphone.
    pub hears: Hears,
    /// What was heard for this box, given once: the shell puts the words in at the caret,
    /// and says what is in the box then when that is what becomes of them.
    pub heard: Option<Heard>,
}

/// The microphone of terminal `number`'s message box in a view `width` × `height` whose box
/// holds `lines`, while the person is as `loud` as the bars' five numbers say, each
/// from 0 to 1; it is `None` until the microphone hears. Gives `None` when the app does not
/// dictate, and the box has no microphone.
pub fn conversation_dictation(
    number: u64,
    (width, height): (f64, f64),
    lines: Lines,
    loud: Option<[f32; BARS]>,
) -> Option<Dictating> {
    let message = placed(number, width, height, lines);
    let asks = crate::strings::key::SESSIONS_MESSAGE;
    let asks = crate::strings::text(crate::ffi::interface_language(), asks);
    dictating(number, (message.frame, message.microphone?), loud, asks)
}

/// The microphone at `square` of the message box at `frame`, which dictates as `number` and
/// says it `asks` for something while it is empty and nothing is heard.
fn dictating(
    number: u64,
    (frame, square): (crate::board::Frame, crate::board::Frame),
    loud: Option<[f32; BARS]>,
    asks: &str,
) -> Option<Dictating> {
    let (state, hears, heard) = crate::dictation::ffi::shown(number);
    if heard.as_ref().is_some_and(|heard| !heard.words.is_empty()) {
        // The gap check's line shows for words heard without waiting for a pause.
        screen::shown(number, screen::OnScreen::heard);
    }
    let language = crate::ffi::interface_language();
    let says = |key| crate::strings::text(language, key).to_owned();
    let (bars, faint) = match state {
        State::Listening { .. } => {
            let bars = dictation::bars(square, loud.unwrap_or_default());
            (Some(bars), loud.is_none())
        }
        State::Working { .. } => (Some(dictation::bars(square, [0.0; BARS])), true),
        State::Idle
        | State::Fetching { .. }
        | State::Blocked
        | State::Missing
        | State::Failed
        | State::Unfit => (None, false),
    };
    let microphone = match state {
        State::Blocked | State::Missing | State::Failed | State::Unfit => Glyph::MicrophoneOff,
        State::Idle | State::Fetching { .. } | State::Listening { .. } | State::Working { .. } => {
            Glyph::Microphone
        }
    };
    let asks = match state {
        State::Idle => asks.to_owned(),
        // A wireless headset takes a second or two to open, and what is said until then is lost.
        State::Listening { .. } if loud.is_none() => asks.to_owned(),
        State::Listening { .. } | State::Working { .. } => {
            says(crate::strings::key::DICTATION_LISTENING)
        }
        State::Fetching { got, of } => crate::strings::format(
            language,
            crate::strings::key::DICTATION_FETCHING,
            &[
                ("got", &dictation::megabytes(got).to_string()),
                ("of", &dictation::megabytes(of).to_string()),
            ],
        ),
        State::Blocked => says(crate::strings::key::DICTATION_BLOCKED),
        State::Missing => says(crate::strings::key::DICTATION_MISSING),
        State::Failed => says(crate::strings::key::DICTATION_FAILED),
        State::Unfit => says(crate::strings::key::DICTATION_UNFIT),
    };
    let line = match state {
        State::Fetching { got, of } => Some(rect(dictation::fetched(frame, got, of))),
        State::Idle
        | State::Listening { .. }
        | State::Working { .. }
        | State::Blocked
        | State::Missing
        | State::Failed
        | State::Unfit => None,
    };
    Some(Dictating {
        square: rect(square),
        glyph: bars
            .is_none()
            .then(|| (microphone, rect(dictation::glyph(square)))),
        bars: bars.map(|bars| bars.map(rect)),
        faint,
        line,
        asks,
        hint: crate::strings::format(
            language,
            crate::strings::key::DICTATION_DICTATE,
            &[("key", dictation::KEY)],
        ),
        hears,
        heard,
    })
}

/// A button of a message box.
pub struct Button {
    /// Its square: a press in it is the button's, not the box's.
    pub square: NrRect,
    /// Where its mark is drawn.
    pub mark: NrRect,
    /// What the pointer resting on it is told it does.
    pub hint: String,
}

/// The buttons at either end of a message box.
pub struct Buttons {
    /// The one at the left that lists what the box takes (`commands`), marked with a plus.
    pub lists: Button,
    /// The one at the right while the box has it, whose ground fills its square: what it does,
    /// and the mark on that ground, an arrow while it says and a square while it stops.
    pub sends: Option<(Button, Sends)>,
}

/// Settles whether the message box of terminal `number` has the button that says what is in it or
/// stops the agent, while the box holds `typed`: the box is laid out with it, or without it, until
/// this is asked again. Asked once a draw, before the box is placed. In how many milliseconds it is
/// to be asked again though nothing else changes; 0 for no such time.
pub fn conversation_sends(number: u64, typed: &str) -> u32 {
    let (works, heard) = (screen::works(number), is_heard(number));
    let again = screen::shown(number, |shown| {
        let now = sending::Now {
            holds: !typed.trim().is_empty() || shown.has_files(),
            works,
            heard,
        };
        shown.sending.settle(now, Instant::now())
    });
    again.flatten().map_or(0, |wait| {
        u32::try_from(wait.as_millis()).unwrap_or(u32::MAX).max(1)
    })
}

/// Settles the same button of the start box, which `holds` something or not: no agent works there.
pub fn begin_sends(sending: &mut Sending, holds: bool) {
    let now = sending::Now {
        holds,
        works: false,
        heard: is_heard(crate::sessions::begin::NUMBER),
    };
    sending.settle(now, Instant::now());
}

/// Whether the person is heard for box `number`, or what they said there is being written down.
fn is_heard(number: u64) -> bool {
    let state = crate::dictation::ffi::state(number);
    matches!(state, State::Listening { .. } | State::Working { .. })
}

/// The buttons of terminal `number`'s message box in a view `width` × `height`, while the
/// box holds `lines`.
pub fn conversation_buttons(number: u64, (width, height): (f64, f64), lines: Lines) -> Buttons {
    let message = placed(number, width, height, lines);
    let language = crate::ffi::interface_language();
    let says = |key| crate::strings::text(language, key).to_owned();
    let does = screen::shown(number, |shown| shown.sending.does()).flatten();
    let sends = message.says.zip(does).map(|(square, does)| {
        let (mark, hint) = match does {
            Sends::Says => (
                layout::says_arrow(square),
                crate::strings::key::SESSIONS_MESSAGE_SAYS,
            ),
            Sends::Stops => (
                layout::stops_square(square),
                crate::strings::key::SESSIONS_MESSAGE_STOPS,
            ),
        };
        let button = Button {
            square: rect(square),
            mark: rect(mark),
            hint: says(hint),
        };
        (button, does)
    });
    Buttons {
        lists: Button {
            square: rect(message.lists),
            mark: rect(layout::lists_mark(message.lists)),
            hint: says(crate::strings::key::SESSIONS_MESSAGE_LISTS),
        },
        sends,
    }
}

/// What is typed in a message box to list what it takes: the mark that begins a command.
pub fn conversation_begins() -> String {
    super::commands::BEGINS.to_string()
}

/// What an empty message box says it is for, in the interface language.
pub fn conversation_message_asks() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::SESSIONS_MESSAGE,
    )
}

/// Says `text` to the agent of terminal `number`, with the files attached to it; or sets an
/// option of the agent's, when that is what `text` says (`commands::sets`). The conversation
/// goes to its end, where what was said shows once the bridge has kept it. Nothing is said of
/// only spaces unless files go with it. True when it was said.
pub fn conversation_say(number: u64, text: &str) -> bool {
    let text = text.trim();
    if screen::shown(number, |shown| shown.exports(text)) == Some(true) {
        return exported(number);
    }
    let order = screen::shown(number, |shown| {
        (!text.is_empty() || shown.has_files()).then(|| shown.order(text))
    });
    let Some(order) = order.flatten() else {
        return false;
    };
    // Words said anew are said from where the conversation was before them: the bridge is
    // ordered that first, and holds the words until the agent has gone back.
    let anew = match order {
        Order::Say { .. } => screen::shown(number, |shown| shown.edit_order()).flatten(),
        _ => None,
    };
    let ordered =
        |order: &Order| with_shown(number, |terminal| terminal.order(order)) == Some(true);
    if let Some(anew) = anew {
        if !ordered(&anew) {
            return false;
        }
        screen::shown(number, screen::OnScreen::end_edit);
    }
    if !ordered(&order) {
        return false;
    }
    screen::shown(number, |shown| shown.said(&order));
    screen::stir();
    true
}

/// Saves the conversation of terminal `number` as a Markdown file named for its session in the
/// session's folder, and opens it in a tab of its own (`export`). False when it could not be
/// saved, and what was typed stays.
fn exported(number: u64) -> bool {
    know_folder(number);
    let title = crate::ffi::with_shown(number, |terminal| terminal.title()).unwrap_or_default();
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64);
    let saved = screen::shown(number, |shown| shown.export(&title, seconds)).flatten();
    saved.is_some_and(|path| {
        crate::ffi::open_in_tab(&path);
        true
    })
}

/// Whether saying `text` in the message box of terminal `number` asks for files to attach:
/// the shell has the person pick them (`conversation_attach`), and nothing is said.
pub fn conversation_picks_files(number: u64, text: &str) -> bool {
    screen::shown(number, |shown| shown.picks_files(text)) == Some(true)
}

/// What the button of the system's file picker says while files to attach are picked.
pub fn conversation_picks_files_with() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::SESSIONS_AGENT_ATTACH_PICK,
    )
}

/// The list over a message box: what the agent takes by name that what is typed in the box
/// could be, or the choices it gives with something it asks (`commands`).
pub struct Commands {
    /// Own the marks across the call that selects the conversation to paint: the list's
    /// ground and what is asked over its rows, and its rows that show.
    marks: Lent,
    row_marks: Lent,
    /// Where the list is, from the column's left edge and the view's top: the pointer on it is
    /// the list's, and so is a wheel. Where its rows show, the same way: what they are cut to
    /// as they scroll, and what its scrollbar runs along; and how tall the rows are in all,
    /// which is more than it while they scroll.
    pub frame: NrRect,
    pub view: NrRect,
    pub length: f64,
    /// Rows that show, the same way, each cut to `view`. A press in one picks it.
    pub rows: Vec<NrRect>,
    /// The first row that shows, the one lit, if any, and how far the rows are scrolled, which
    /// the shell keeps and says again (`commands::Place`).
    pub first: usize,
    pub lit: Option<usize>,
    pub scrolled: f64,
    /// The rows are the choices the agent gives with what it asks: picking one answers it
    /// (`conversation_answer`). It asks them anew: they are listed from the first, whatever
    /// the place the shell said.
    pub asked: bool,
    pub anew: bool,
}

impl Commands {
    /// Draw from the column's left edge and the view's top while this list is held, the
    /// ground first.
    pub fn marks(&self) -> PartShown {
        PartShown::of(0.0, &self.marks)
    }

    /// The rows' marks, drawn the same way over the ground, cut to `view`.
    pub fn row_marks(&self) -> PartShown {
        PartShown::of(0.0, &self.row_marks)
    }
}

/// The list over the message box of terminal `number`, in a view `width` × `height` whose
/// box holds `typed` in `lines`, with what it `offers` for that, lit and scrolled as
/// `place` has it. `None` while no command or file's name is being typed or none is like it,
/// and the agent asks nothing.
pub fn conversation_commands(
    number: u64,
    (typed, offers): (&str, Offers),
    place: Place,
    (width, height): (f64, f64),
    lines: Lines,
) -> Option<Commands> {
    let bottom = placed(number, width, height, lines).top();
    name_from(number, typed);
    screen::shown(number, |shown| {
        let menu = shown.menu((typed, offers), place, bottom)?;
        Some(Commands {
            marks: menu.lent,
            row_marks: menu.row_lent,
            frame: rect(menu.frame),
            view: rect(menu.view),
            length: menu.length,
            rows: menu.rows.iter().map(|row| rect(*row)).collect(),
            first: menu.first,
            lit: menu.lit,
            scrolled: menu.scrolled,
            asked: menu.asked,
            anew: menu.anew,
        })
    })
    .flatten()
}

/// What picking a row of the list over a message box does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// What the message box holds once the row is typed out.
    pub typed: String,
    /// Picking it leaves that in the box, for the list to offer what follows: an option's
    /// values, or what is in a folder. Otherwise a command picked is said, and a file's
    /// name is typed out whole.
    pub goes_on: bool,
    /// It is a command or option of the agent's, and not a file's name.
    pub command: bool,
    /// The agent lists input for this command. Let the person supply it before sending.
    pub input: bool,
}

/// What picking row `index` of those listed for `typed` in the message box of terminal
/// `number` does. `None` when the list has no such row.
pub fn conversation_command(number: u64, typed: &str, index: usize) -> Option<Listed> {
    name_from(number, typed);
    let (row, named_at, input) = screen::shown(number, |shown| {
        let (found, named_at) = shown.offers(typed);
        let row = found.into_iter().nth(index)?;
        let input = named_at.is_none() && row.calls.is_none() && shown.takes_input(&row.name);
        Some((row, named_at, input))
    })??;
    Some(typed_out(&row, named_at, input, typed))
}

/// What picking `row` of the list for what is `typed` does: a command, or what is named from byte
/// `named_at` of it, which takes `input`.
fn typed_out(
    row: &super::commands::Listed,
    named_at: Option<usize>,
    input: bool,
    typed: &str,
) -> Listed {
    let calls = row.calls.as_ref().unwrap_or(&row.name);
    let typed = match named_at {
        // A file's name takes the place of what was typed of it; a folder's is left open.
        Some(at) if row.asks => format!("{}{calls}", &typed[..at]),
        Some(at) => format!("{}{calls} ", &typed[..at]),
        None => format!("{}{calls} ", super::commands::BEGINS),
    };
    Listed {
        typed,
        goes_on: row.asks,
        command: named_at.is_none(),
        input,
    }
}

/// Tells the conversation of terminal `number` the folder its session was started in when a
/// file's name is being typed in `typed`: files are named from there.
fn name_from(number: u64, typed: &str) {
    if super::mentions::being_typed(typed).is_some() {
        know_folder(number);
    }
}

/// Tells the conversation of terminal `number` the folder its session was started in, once:
/// files are named from there, and its checks are found from there (`gap`).
fn know_folder(number: u64) {
    if screen::shown(number, |shown| shown.names_from_nowhere()) != Some(true) {
        return;
    }
    let folder = with_shown(number, crate::terminal::Terminal::started_in).flatten();
    if let Some(folder) = folder {
        screen::shown(number, |shown| shown.named_from(folder));
    }
}

/// What answering the agent with a row of the list did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answered {
    /// Nothing: it asks nothing, or the list has no such row.
    Nothing,
    /// An answer was ticked, or its tick taken off: the list stays as it is.
    Ticked,
    /// It has its answer, or the next of its questions is asked: the list starts over.
    Next,
    /// The same, and what was typed in the message box was the answer: the box is emptied.
    NextInWords,
}

/// Answers what the agent of terminal `number` asks with row `index` of those the list
/// shows for it while `typed` is in the message box: a choice it gave with a request for
/// leave, or an answer to the question it asks now. `chosen` is whether the person went to
/// that row themself (`screen::OnScreen::answer`).
pub fn conversation_answer(number: u64, index: usize, typed: &str, chosen: bool) -> Answered {
    let answer = screen::shown(number, |shown| shown.answer(index, typed, chosen));
    let Some((picked, order)) = answer else {
        return Answered::Nothing;
    };
    if let Some(order) = order {
        if with_shown(number, |terminal| terminal.order(&order)) != Some(true) {
            return Answered::Nothing;
        }
    }
    screen::stir();
    match picked {
        Picked::Nothing => Answered::Nothing,
        Picked::Ticked => Answered::Ticked,
        Picked::Next { in_words: true } | Picked::Done { in_words: true, .. } => {
            Answered::NextInWords
        }
        Picked::Next { in_words: false }
        | Picked::Done {
            in_words: false, ..
        } => Answered::Next,
    }
}

/// Attaches the files at `paths` to the next thing said to the agent of terminal `number`:
/// the conversation names them over its message box, and they go with what is said. False
/// when the terminal shows no conversation.
pub fn conversation_attach(number: u64, paths: &[std::path::PathBuf]) -> bool {
    let paths: Vec<String> = paths
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    screen::shown(number, |shown| shown.attach(paths)).is_some()
}

/// The folder pasted pictures are kept in, in the app's folder for what it can make again,
/// and the endings a pasted picture's file may have.
const PASTED: &str = "pasted";
const PASTED_ENDINGS: [&str; 8] = ["png", "jpg", "webp", "gif", "svg", "bmp", "tiff", "ico"];

/// Attaches a picture the person pasted, made of `bytes`, to the next thing said to the agent
/// of terminal `number` (`keep_pasted`). False when the terminal shows no conversation or the
/// file can't be kept.
pub fn conversation_attach_picture(number: u64, bytes: &[u8], ending: &str) -> bool {
    if screen::shown(number, |_| ()).is_none() {
        return false;
    }
    keep_pasted(bytes, ending).is_some_and(|file| conversation_attach(number, &[file]))
}

/// Keeps a picture the person pasted, made of `bytes`, as a file with the `ending` of its kind,
/// which is what is attached. `None` when it can't be kept.
pub fn keep_pasted(bytes: &[u8], ending: &str) -> Option<std::path::PathBuf> {
    if !PASTED_ENDINGS.contains(&ending) {
        return None;
    }
    let folder = crate::paths::get().caches.join(PASTED);
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let stamp = since.map_or(0, |since| since.as_millis());
    let file = folder.join(format!("Pasted {stamp}.{ending}"));
    let kept = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&file, bytes));
    if let Err(error) = kept {
        eprintln!("a pasted picture was not kept: {error}");
        return None;
    }
    Some(file)
}

// MARK: The start box

/// Marks drawn from the window's top left corner while this is held.
pub struct Drawn(Lent);

impl Drawn {
    pub fn marks(&self) -> PartShown {
        PartShown::of(0.0, &self.0)
    }
}

/// The start box's microphone (`sessions::begin`), as `conversation_dictation` gives a
/// conversation's; the box says it `asks` for something while nothing is heard.
pub fn begin_dictation(
    placed: &crate::sessions::begin::Placed,
    loud: Option<[f32; BARS]>,
    asks: &str,
) -> Option<Dictating> {
    let at = (placed.frame, placed.microphone?);
    dictating(crate::sessions::begin::NUMBER, at, loud, asks)
}

/// The words in the start box as `placed`: what the next conversation of the agent it starts is
/// set to, or for one that never had a conversation, its name while another can be chosen. In the
/// window. `None` when they say nothing.
pub fn begin_options(begins: &Begins, placed: &crate::sessions::begin::Placed) -> Option<Options> {
    let laid = begins.options(placed.options.width);
    let hint = |_| begins.hint.clone();
    (!laid.marks.is_empty()).then(|| Options::of(laid.at(placed.options), hint))
}

/// What the start box offers for what is `typed` in it: the commands, options and skills of the
/// agent it starts, as a conversation's box does (`screen::OnScreen::offers`), with where in
/// `typed` a skill's name begins; and for a web address alone, the page it opens
/// (`begin::opens`).
fn begin_offers(begins: &Begins, typed: &str) -> (Vec<super::commands::Listed>, Option<usize>) {
    if super::commands::being_typed(typed).is_some() {
        return (super::commands::listed_to_begin(&begins.takes, typed), None);
    }
    match super::skills::being_typed(typed) {
        Some((at, name)) => (super::skills::matching(&begins.takes, name), Some(at)),
        None => (page_to_open(typed).into_iter().collect(), None),
    }
}

/// The row that opens the page `typed` is the address of, called by what is typed.
fn page_to_open(typed: &str) -> Option<super::commands::Listed> {
    crate::sessions::begin::opens(typed)?;
    let address = typed.trim().to_owned();
    Some(super::commands::Listed {
        name: address.clone(),
        about: crate::sessions::begin::opens_words().to_owned(),
        asks: false,
        calls: Some(address),
    })
}

/// The list over the start box while a command is being typed in it, lit and scrolled as
/// `place` has it: from the box's left edge, `across` wide, and the top of its tab, which the
/// box, or what is attached over it, is `bottom` under. `None` with nothing to list.
pub fn begin_commands(
    begins: &Begins,
    typed: &str,
    place: Place,
    (across, bottom): (f64, f64),
) -> Option<Commands> {
    let (found, _) = begin_offers(begins, typed);
    let menu = super::commands::lay_out(
        &found,
        super::commands::Lists::Commands,
        place,
        (across, bottom),
        &mut crate::text::typeset::measure,
    )?;
    Some(Commands {
        marks: Lent::of(&menu.marks),
        row_marks: Lent::of(&menu.row_marks),
        frame: rect(menu.frame),
        view: rect(menu.view),
        length: menu.length,
        rows: menu.rows.iter().map(|row| rect(*row)).collect(),
        first: menu.first,
        lit: menu.lit,
        scrolled: menu.scrolled,
        asked: false,
        anew: false,
    })
}

/// What picking row `index` of that list does, as `conversation_command` says.
pub fn begin_command(begins: &Begins, typed: &str, index: usize) -> Option<Listed> {
    let (found, named_at) = begin_offers(begins, typed);
    let row = found.into_iter().nth(index)?;
    if crate::sessions::begin::opens(typed).is_some() {
        return Some(Listed {
            typed: row.name,
            goes_on: false,
            command: true,
            input: false,
        });
    }
    let takes =
        |command: &crate::sessions::history::Command| command.name == row.name && command.input;
    // An option of the same name is listed in its place, and takes a value, not words
    // (`screen::OnScreen::takes_input`).
    let is_option = begins.takes.settings.iter().any(|one| one.id == row.name);
    let input = named_at.is_none() && !is_option && begins.takes.commands.iter().any(takes);
    Some(typed_out(&row, named_at, input, typed))
}

/// How the start box shows the files at `paths`, attached to what is said in it.
pub fn begin_tiles(paths: &[std::path::PathBuf]) -> Vec<layout::Attached> {
    let tile = |path: &std::path::PathBuf| screen::tile_of(&path.to_string_lossy());
    paths.iter().map(tile).collect()
}

/// The `tiles` of the start box in their `row`, and the square in each that a press takes its
/// file off by, in order.
pub fn begin_attached(
    tiles: &[layout::Attached],
    row: crate::board::Frame,
) -> (Drawn, Vec<crate::board::Frame>) {
    let across = |frame: crate::board::Frame| crate::board::Frame {
        x: frame.x + row.x,
        ..frame
    };
    let (marks, offs) = layout::attached_row(tiles, row.width, row.y);
    (
        Drawn(Lent::of(&marks)),
        offs.into_iter().map(across).collect(),
    )
}

/// Attaches the drive's files `ids` (`conversation_attach`).
pub fn conversation_refer(number: u64, ids: &[String]) -> bool {
    conversation_attach(number, &paths_of(ids))
}

/// Takes the file `index` among those attached to the next thing said to the agent of
/// terminal `number` off again; the others stay. True when there was one there.
pub fn conversation_detach(number: u64, index: usize) -> bool {
    screen::shown(number, |shown| shown.detach(index)) == Some(true)
}

/// The tiles over the message box of terminal `number` that show what is attached to the
/// next thing said, in a view `width` × `height` whose box holds `lines`: their marks,
/// drawn as a part's are from the column's left edge and the view's top, lent until they are
/// next asked for; and, from the view's top left corner, the square in each tile that a
/// press takes its file off by (`conversation_detach`), in order. `None` with nothing
/// attached.
pub fn conversation_attached(
    number: u64,
    (width, height): (f64, f64),
    lines: Lines,
) -> Option<(PartShown, Vec<NrRect>)> {
    let row = placed(number, width, height, lines).attached?;
    screen::shown(number, |shown| {
        let (marks, offs) = shown.attached_row(row.y, row.width);
        let offs = offs.iter().map(|off| {
            rect(crate::board::Frame {
                x: off.x + row.x,
                ..*off
            })
        });
        (PartShown::of(0.0, marks), offs.collect())
    })
}

/// What is typed in the message box of terminal `number` and not said yet, kept with the
/// conversation while no view shows it. Empty when there is none.
pub fn conversation_draft(number: u64) -> String {
    screen::shown(number, |shown| shown.draft.clone()).unwrap_or_default()
}

/// What is in the message box of terminal `number` once it has back what another computer did not
/// take of what was said in it, files too; `None` when there is nothing to give back.
pub fn conversation_given_back(number: u64) -> Option<String> {
    screen::shown(number, |_| ())?;
    let first = crate::sessions::begin::given_back_in(number)?;
    conversation_attach(number, &first.files);
    let words = first.before(&conversation_draft(number));
    conversation_keep_draft(number, &words);
    Some(words)
}

/// Keeps `text` as what is typed in the message box of terminal `number`.
pub fn conversation_keep_draft(number: u64, text: &str) {
    screen::shown(number, |shown| shown.keep_draft(text, Instant::now()));
}

/// Has the agent of terminal `number` stop what it does, and every agent it started.
pub fn conversation_stop(number: u64) {
    with_shown(number, |terminal| terminal.order(&Order::Stop));
}

/// The tray over the message box of terminal `number`, as it shows now.
pub struct TrayShown {
    /// Its marks, drawn as a part's are from the column's left edge and the view's top, lent
    /// until it is next asked for.
    pub part: PartShown,
    /// In how many milliseconds it is to be drawn again though nothing else changes: a clock in
    /// it shows its next second, or a row that ended goes. `None` for no such time.
    pub changes_in: Option<u64>,
}

/// The tray over the message box of terminal `number` in a view `width` × `height` whose box
/// holds `lines`, while agents its agent started work, wait on the person, or ended a
/// moment ago (ADR-0026). `None` with none.
pub fn conversation_tray(
    number: u64,
    (width, height): (f64, f64),
    lines: Lines,
) -> Option<TrayShown> {
    let frame = placed(number, width, height, lines).tray?;
    screen::shown(number, |shown| {
        let laid = shown.tray_at(frame);
        TrayShown {
            part: PartShown::of(0.0, laid.lent),
            changes_in: laid.changes_in,
        }
    })
}

/// Where the pointer is in the tray of terminal `number`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayPointed {
    /// It came on another row, or left the tray: the tray is drawn again.
    pub changed: bool,
    /// A press where it is would act: on the cross that stops an agent, or on the line that
    /// shows more of them.
    pub presses: bool,
}

/// The pointer is at (`x`, `y`) of the view of terminal `number`, from its top left corner.
pub fn conversation_tray_point(number: u64, x: f64, y: f64) -> TrayPointed {
    screen::shown(number, |shown| {
        let changed = shown.tray_point(x, y);
        // The cross on a row shows only once the pointer is on it: the tray is laid out again
        // here, so a press can find it before it is drawn.
        if let Some(frame) = shown.tray_frame().filter(|_| changed) {
            shown.tray_at(frame);
        }
        let presses = shown.on_tray(x, y).is_some();
        TrayPointed { changed, presses }
    })
    .unwrap_or_default()
}

/// A press at (`x`, `y`) of the view of terminal `number`, from its top left corner, on its
/// tray: on the cross on an agent's row, that agent stops; on the line under the rows, all of
/// them show, or only the first few again. True when it was on one of those.
pub fn conversation_tray_press(number: u64, x: f64, y: f64) -> bool {
    let on = screen::shown(number, |shown| shown.on_tray(x, y)).flatten();
    match on {
        Some(OnTray::Stop(id)) => {
            with_shown(number, |terminal| terminal.order(&Order::StopAgent(id)));
            true
        }
        Some(OnTray::More) => {
            screen::shown(number, screen::OnScreen::open_tray);
            true
        }
        None => false,
    }
}

/// Takes the conversation of terminal `number` off screen as its view goes. It is kept for
/// the session's next view (`screen::put_away`): a tab shown again shows it as it was. True
/// when an answer of it was being read aloud and its session ended: the voice is to stop.
pub fn conversation_put_away(number: u64) -> bool {
    screen::put_away(number)
}

/// A picture to show large (`Pressed::Looks`): its file, its size in pixels, and how many pixels
/// a side the conversation draws it at, which is there to show until all of it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    pub path: String,
    pub size: (u32, u32),
    pub drawn: u32,
}

/// What a press on a conversation did.
#[derive(Debug, PartialEq, Eq)]
pub enum Pressed {
    Nothing,
    /// The conversation shows another way: the shell draws it again.
    Changed,
    /// A file it names opened in a tab: the window catches up.
    Opened,
    /// A picture that is no file of the drive: the shell shows it large over the window.
    Looks(Looked),
    /// A link: the shell opens the address in the browser.
    Address(String),
    /// A receipt's Send back: the shell puts these words at the start of the message box, which
    /// keeps the keys, for the person to say or type why.
    SendBack(String),
    /// The shell shows this notice: a table was not saved, and why.
    Notice {
        title: &'static str,
        detail: String,
    },
}

/// What is at (`x`, `y`) of the conversation terminal `number` shows, from the view's top
/// left corner, and the part it is in.
fn target_at(number: u64, x: f64, y: f64) -> Option<(usize, Target)> {
    screen::shown(number, |shown| {
        let across = x - shown.left();
        shown
            .with_parts(|parts| shown.view.target(parts, across, y))
            .flatten()
    })
    .flatten()
}

/// The file or folder `word` names for the session of terminal `number`, as a word clicked in
/// its terminal names one.
fn named(number: u64, word: &str) -> Option<std::path::PathBuf> {
    with_shown(number, |terminal| terminal.named(word)).flatten()
}

/// Changes what is selected in the conversation terminal `number` shows. True when it changed.
fn select(number: u64, change: impl FnOnce(&mut super::view::View, usize) -> bool) -> bool {
    screen::shown(number, |shown| shown.select(change)).unwrap_or(false)
}

/// The button went down at (`x`, `y`) of the conversation terminal `number` shows, for the
/// `presses`th time in a row there: selecting begins (`View::press`), with `extend` from where
/// it last began. What a press does otherwise waits for the button to come up
/// (`conversation_released`). True when what is selected changed.
pub fn conversation_pressed(number: u64, x: f64, y: f64, presses: usize, extend: bool) -> bool {
    let left = screen::shown(number, |shown| shown.left()).unwrap_or(0.0);
    select(number, |view, _| view.press(x - left, y, presses, extend))
}

/// A right click at (`x`, `y`) of the conversation terminal `number` shows, before its menu
/// opens: what is selected stays when it is there, else the word there is selected
/// (`View::press_for_menu`). True when what is selected changed.
pub fn conversation_press_for_menu(number: u64, x: f64, y: f64) -> bool {
    let left = screen::shown(number, |shown| shown.left()).unwrap_or(0.0);
    select(number, |view, _| view.press_for_menu(x - left, y))
}

/// The address of the link at (`x`, `y`) of the conversation terminal `number` shows, for the
/// menu to copy. None for a link to a file, which has no address.
pub fn conversation_address_at(number: u64, x: f64, y: f64) -> Option<String> {
    match target_at(number, x, y) {
        Some((_, Target::Address(address))) if is_safe_link(&address) => Some(address),
        _ => None,
    }
}

/// The picture drawn at (`x`, `y`) of the conversation terminal `number` shows, by its file, for
/// the menu to copy. None on a film, which is no picture.
pub fn conversation_picture_at(number: u64, x: f64, y: f64) -> Option<String> {
    let (_, Target::Opens(path)) = target_at(number, x, y)? else {
        return None;
    };
    crate::media::picture_size_once(std::path::Path::new(&path))?;
    Some(path)
}

/// The pointer went to (`x`, `y`) with the button held: what is selected runs to there. True
/// when it changed.
pub fn conversation_dragged(number: u64, x: f64, y: f64) -> bool {
    let left = screen::shown(number, |shown| shown.left()).unwrap_or(0.0);
    select(number, |view, _| view.drag(x - left, y))
}

/// Selects the whole conversation. True when that changed what is selected.
pub fn conversation_select_all(number: u64) -> bool {
    select(number, |view, parts| view.select_all(parts))
}

/// What is selected in the conversation terminal `number` shows, as words to copy.
pub fn conversation_copied(number: u64) -> Option<String> {
    screen::shown(number, |shown| shown.copied()).flatten()
}

/// How far the conversation of a view `height` tall scrolls in `seconds` while a selection is
/// dragged with the pointer `y` from its top (`view::edge_scroll`).
pub fn conversation_edge_scroll(y: f64, height: f64, seconds: f64) -> f64 {
    super::view::edge_scroll(y, height, seconds)
}

/// A wheel or a trackpad moved `by` points across at (`x`, `y`) of the conversation terminal
/// `number` shows, from the view's top left corner: the code block there scrolls across its
/// lines, as far as they reach past it (`View::scroll_code`). True when it moved, and the
/// conversation is drawn again; false leaves the move to the conversation.
pub fn conversation_scroll_code(number: u64, x: f64, y: f64, by: f64) -> bool {
    screen::shown(number, |shown| {
        let left = shown.left();
        shown.scroll_code(x - left, y, by)
    })
    .unwrap_or(false)
}

/// A button that copies, shown while the pointer is on what it copies: a code block's, in the
/// block's corner, and an answer's, under the last the agent said in its turn.
pub struct CopyButton {
    /// Its square and where its mark is drawn, from the view's top left corner.
    pub square: NrRect,
    pub mark: NrRect,
    /// What it copies: its part, and its place among the part's code blocks, none for the
    /// answer the part ends.
    pub copies: (usize, Option<usize>),
}

/// The buttons that copy at (`x`, `y`) of the conversation terminal `number` shows, from the
/// view's top left corner: the code block's the pointer is on, and the answer's of the turn
/// it is on.
pub fn conversation_copy_buttons(number: u64, x: f64, y: f64) -> Vec<CopyButton> {
    screen::shown(number, |shown| {
        let left = shown.left();
        let across = |frame: crate::board::Frame| {
            rect(crate::board::Frame {
                x: frame.x + left,
                ..frame
            })
        };
        let buttons = shown.copy_buttons(x - left, y);
        buttons
            .into_iter()
            .map(|button| CopyButton {
                square: across(button.square),
                mark: across(layout::copy_mark(button.square)),
                copies: (button.part, button.code),
            })
            .collect()
    })
    .unwrap_or_default()
}

/// The button that reads an answer aloud, shown with the one that copies the answer, at its
/// right.
pub struct SpeakButton {
    /// Its square and where its mark is drawn, from the view's top left corner.
    pub square: NrRect,
    pub mark: NrRect,
    /// Whether its answer is the one being read aloud: it stops the voice then, and shows so.
    pub reads: bool,
}

/// What a press on the button that reads an answer aloud asks of the voice.
#[derive(Debug, PartialEq, Eq)]
pub enum Speak {
    /// To read these words, a line of the answer to a line, in place of what it reads.
    Read(String),
    /// To stop: the answer was the one being read.
    Stop,
}

/// The button that reads aloud the answer of the turn at `y` of the conversation terminal
/// `number` shows, from the view's top.
pub fn conversation_speak_button(number: u64, y: f64) -> Option<SpeakButton> {
    let (part, square) = speak_at(number, y)?;
    Some(SpeakButton {
        square: rect(square),
        mark: rect(layout::copy_mark(square)),
        reads: screen::reads_aloud(number, part),
    })
}

/// The part whose answer the button at `y` reads aloud, and the button's square from the
/// view's top left corner.
fn speak_at(number: u64, y: f64) -> Option<(usize, crate::board::Frame)> {
    screen::shown(number, |shown| {
        let left = shown.left();
        let button = shown.speak_button(y)?;
        let square = crate::board::Frame {
            x: button.square.x + left,
            ..button.square
        };
        Some((button.part, square))
    })
    .flatten()
}

/// A press at (`x`, `y`) of the conversation terminal `number` shows, from the view's top left
/// corner, on the button that reads an answer aloud: the voice is to read what is said of the
/// answer (`aloud::speakable`), and that answer is the one being read from then on; or it is
/// to stop, when that answer was the one. `None` when the press is on no such button, or the
/// answer has nothing to say.
pub fn conversation_speak(number: u64, x: f64, y: f64) -> Option<Speak> {
    let (part, square) = speak_at(number, y)?;
    let on = (square.x..square.x + square.width).contains(&x)
        && (square.y..square.y + square.height).contains(&y);
    if !on {
        return None;
    }
    if screen::reads_aloud(number, part) {
        screen::read_out();
        return Some(Speak::Stop);
    }
    let words = screen::shown(number, |shown| shown.spoken(part)).flatten()?;
    screen::read_aloud(number, part);
    Some(Speak::Read(words))
}

/// The voice read all it was given, or something else stopped it: no answer is being read
/// aloud any more.
pub fn conversation_read_out() {
    screen::read_out();
}

/// The button that edits something the person said, shown while the pointer is level with
/// those words: beside them, at their left.
pub struct EditButton {
    /// Its square and where its mark is drawn, from the view's top left corner.
    pub square: NrRect,
    pub mark: NrRect,
}

/// The button that edits what the person said at `y` of the conversation terminal `number`
/// shows, from the view's top: while the agent rests and asks nothing, beside words the
/// conversation can be as it was before (`OnScreen::edit_button`).
pub fn conversation_edit_button(number: u64, y: f64) -> Option<EditButton> {
    let working = screen::works(number);
    screen::shown(number, |shown| {
        let left = shown.left();
        let button = shown.edit_button(y, working)?;
        let square = crate::board::Frame {
            x: button.square.x + left,
            ..button.square
        };
        Some(EditButton {
            square: rect(square),
            mark: rect(layout::copy_mark(square)),
        })
    })
    .flatten()
}

/// A press at (`x`, `y`) of the conversation terminal `number` shows, from the view's top left
/// corner, on the button that edits what the person said: those words, which the message box
/// is to hold. From then on they are being said anew (`conversation_edits`): the line over
/// the box says so, and sending what the box holds has the conversation go back to before
/// them first. Every file stays as it is. `None` when the press is on no such button.
pub fn conversation_edit(number: u64, x: f64, y: f64) -> Option<String> {
    let working = screen::works(number);
    let words = screen::shown(number, |shown| {
        let left = shown.left();
        shown.edit((x - left, y), working)
    })
    .flatten()?;
    screen::stir();
    Some(words)
}

/// Whether something the person said in the conversation terminal `number` shows is being
/// said anew.
pub fn conversation_edits(number: u64) -> bool {
    screen::shown(number, |shown| shown.edits()) == Some(true)
}

/// Ends the editing of what the person said in the conversation terminal `number` shows:
/// nothing is said anew, and the conversation is as it was. True when something was edited.
pub fn conversation_end_edit(number: u64) -> bool {
    let ended = screen::shown(number, screen::OnScreen::give_up_edit) == Some(true);
    if ended {
        screen::stir();
    }
    ended
}

/// The button that shows a diagram's source, or its diagram again, while the pointer is on the
/// diagram's block: in the block's corner, beside the button that copies it.
pub struct SourceButton {
    /// Its square and where its mark is drawn, from the view's top left corner.
    pub square: NrRect,
    pub mark: NrRect,
    /// How the block shows now: as its diagram, whose button shows the source, or as its
    /// source, whose button shows the diagram.
    pub shows: crate::page::layout::Diagram,
}

/// The button at (`x`, `y`) of the conversation terminal `number` shows, from the view's top left
/// corner, that shows the diagram the pointer is on as its source, or as its diagram again.
pub fn conversation_source_button(number: u64, x: f64, y: f64) -> Option<SourceButton> {
    screen::shown(number, |shown| {
        let left = shown.left();
        let button = shown.source_button(x - left, y)?;
        let across = |frame: crate::board::Frame| {
            rect(crate::board::Frame {
                x: frame.x + left,
                ..frame
            })
        };
        Some(SourceButton {
            square: across(button.square),
            mark: across(layout::copy_mark(button.square)),
            shows: button.shows,
        })
    })
    .flatten()
}

/// The button that opens the table the pointer is on as a sheet, beside the one that copies it.
pub struct SheetButton {
    /// Its square and where its mark is drawn, from the view's top left corner.
    pub square: NrRect,
    pub mark: NrRect,
    /// What the pointer resting on it is told it does.
    pub hint: &'static str,
}

/// The button that opens the table at (`x`, `y`) of the conversation terminal `number` shows,
/// from the view's top left corner, as a sheet. None off a table.
pub fn conversation_sheet_button(number: u64, x: f64, y: f64) -> Option<SheetButton> {
    let (left, button) = screen::shown(number, |shown| {
        let left = shown.left();
        Some((left, shown.sheet_button(x - left, y)?))
    })
    .flatten()?;
    let square = crate::board::Frame {
        x: button.square.x + left,
        ..button.square
    };
    let language = crate::ffi::interface_language();
    Some(SheetButton {
        square: rect(square),
        mark: rect(layout::copy_mark(square)),
        hint: crate::strings::text(language, crate::strings::key::SESSIONS_SHEET),
    })
}

/// The table whose button that opens it as a sheet is at (`x`, `y`) of the conversation
/// terminal `number` shows: its part, and its place among the part's code blocks.
fn sheet_at(number: u64, x: f64, y: f64) -> Option<(usize, usize)> {
    screen::shown(number, |shown| {
        let across = x - shown.left();
        let button = shown.sheet_button(across, y)?;
        let square = button.square;
        let on = (square.x..square.x + square.width).contains(&across)
            && (square.y..square.y + square.height).contains(&y);
        on.then_some((button.part, button.code))
    })
    .flatten()
}

/// Saves table `code` of part `part` in the folder of terminal `number`'s session and opens it
/// in a tab of its own (`as_sheet`), or says why not.
fn opened_as_sheet(number: u64, (part, code): (usize, usize)) -> Pressed {
    let language = crate::ffi::interface_language();
    let notice = |title, detail| Pressed::Notice {
        title: crate::strings::text(language, title),
        detail,
    };
    know_folder(number);
    match screen::shown(number, |shown| shown.save_sheet(part, code)) {
        None => Pressed::Nothing,
        Some(Err(why)) => notice(crate::strings::key::SESSIONS_SHEET_FAILED, why),
        Some(Ok(path)) if crate::ffi::open_in_tab(&path) => Pressed::Opened,
        // A session's folder outside the drive has no tabs: where the table is, is said.
        Some(Ok(path)) => notice(
            crate::strings::key::SESSIONS_SHEET_SAVED,
            path.to_string_lossy().into_owned(),
        ),
    }
}

/// A press at (`x`, `y`) of the conversation terminal `number` shows, from the view's top left
/// corner: on the button beside a diagram's, it shows as its source, or as its diagram again.
/// True when it did, and the conversation is drawn again.
pub fn conversation_show_other(number: u64, x: f64, y: f64) -> bool {
    screen::shown(number, |shown| {
        let left = shown.left();
        shown.show_other(x - left, y)
    })
    .unwrap_or(false)
}

/// What the button that copies at (`x`, `y`) of the conversation terminal `number` shows
/// copies.
fn copy_at(number: u64, x: f64, y: f64) -> Option<(usize, Option<usize>)> {
    let buttons = conversation_copy_buttons(number, x, y);
    let on = |square: &NrRect| {
        (square.x..square.x + square.width).contains(&x)
            && (square.y..square.y + square.height).contains(&y)
    };
    buttons
        .into_iter()
        .find(|button| on(&button.square))
        .map(|button| button.copies)
}

/// What a press at (`x`, `y`) of the conversation terminal `number` shows copies, and which
/// button it was: a code block's source or the agent's whole answer. `None` when it is on no
/// such button.
pub fn conversation_copy(number: u64, x: f64, y: f64) -> Option<((usize, Option<usize>), String)> {
    let copies = copy_at(number, x, y)?;
    let text = screen::shown(number, |shown| shown.copy_text(copies.0, copies.1)).flatten()?;
    Some((copies, text))
}

/// What a find field in a conversation says while it is empty.
pub fn conversation_find_asks() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::SESSIONS_FIND,
    )
}

/// Finds `query` in the conversation terminal `number` shows (`find`): every place it is drawn
/// is marked, and the last of them at or above the view's bottom is shown. True when it is
/// drawn somewhere.
pub fn conversation_find(number: u64, query: &str) -> bool {
    screen::shown(number, |shown| shown.find(query)) == Some(true)
}

/// Shows the match before the one shown (`older`, up the conversation), or after it, going
/// round at the ends. True when there is one.
pub fn conversation_find_next(number: u64, older: bool) -> bool {
    screen::shown(number, |shown| shown.find_next(older)) == Some(true)
}

/// Stops finding in the conversation terminal `number` shows.
pub fn conversation_find_end(number: u64) {
    screen::shown(number, screen::OnScreen::find_end);
}

/// The button that goes to the end of the conversation terminal `number` shows, while the
/// view is far from there.
pub struct Latest {
    /// Its disc, from the view's top left corner, and where the arrow is drawn on it.
    pub disc: NrRect,
    pub mark: NrRect,
    /// What the pointer resting on it is told it does.
    pub hint: String,
}

/// The button that goes to the end of the conversation terminal `number` shows, as last
/// shown. `None` while the view is at the end or near it.
pub fn conversation_latest(number: u64) -> Option<Latest> {
    let disc = screen::shown(number, |shown| shown.latest()).flatten()?;
    let language = crate::ffi::interface_language();
    Some(Latest {
        disc: rect(disc),
        mark: rect(layout::latest_mark(disc)),
        hint: crate::strings::text(language, crate::strings::key::SESSIONS_LATEST).to_owned(),
    })
}

/// Goes to the end of the conversation terminal `number` shows, to stay there as it grows.
pub fn conversation_to_latest(number: u64) {
    screen::shown(number, |shown| shown.view.go_to_end());
}

// MARK: A receipt that waits on the person

/// Whether a receipt waits on the person in the conversation terminal `number` shows, with
/// its buttons in view and nothing attached (`OnScreen::awaits`): Return in an empty message
/// box approves it (`conversation_approve`), and Escape there sends it back
/// (`conversation_sends_back`).
pub fn conversation_awaits(number: u64) -> bool {
    screen::shown(number, |shown| shown.awaits()) == Some(true)
}

/// Approves the receipt that waits on the person in the conversation terminal `number` shows:
/// the agent is told so in fixed words, "Approved. Commit it.", which show as what the person
/// said. Nothing attached goes with them, and what is typed stays in the box. True when the
/// agent was told.
pub fn conversation_approve(number: u64) -> bool {
    let language = crate::ffi::interface_language();
    let approved = crate::strings::text(language, crate::strings::key::SESSIONS_RECEIPT_APPROVED);
    let order = Order::Say {
        text: approved.to_owned(),
        files: Vec::new(),
    };
    if with_shown(number, |terminal| terminal.order(&order)) != Some(true) {
        return false;
    }
    screen::shown(number, screen::OnScreen::approved);
    screen::stir();
    true
}

/// What the message box begins with once the person sends a receipt back, before they say
/// why: "Sent back: ". What they say then goes to the agent after it, as any words do.
pub fn conversation_sends_back() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::SESSIONS_RECEIPT_SENT_BACK,
    )
}

/// The button that judges a receipt at (`x`, `y`) of the conversation terminal `number` shows,
/// from the view's top left corner, which the pointer on it lights: its square there, and
/// whether it is filled (Approve, filled with the call to action) or outlined (Send back).
pub fn conversation_verdict_at(number: u64, x: f64, y: f64) -> Option<(NrRect, bool)> {
    screen::shown(number, |shown| {
        let left = shown.left();
        let (judgement, square) = shown.verdict_at(x - left, y)?;
        let square = rect(crate::board::Frame {
            x: square.x + left,
            ..square
        });
        Some((square, judgement == Judgement::Approve))
    })
    .flatten()
}

/// Whether the file at `path`, a picture or film drawn in a conversation, opens in a tab of
/// its own: it is one of the drive's (`Workspace::id_at` refuses any other).
fn opens_in_tab(path: &str) -> bool {
    let Ok(path) = std::fs::canonicalize(path) else {
        return false;
    };
    crate::ffi::with_columns(|columns| path.starts_with(columns.workspace().root()))
        .unwrap_or(false)
}

/// What the person said in the conversation terminal `number` shows, `back` times before the
/// last thing they said: with 0, that last thing. For Up in an empty message box.
pub fn conversation_recalled(number: u64, back: usize) -> Option<String> {
    screen::shown(number, |shown| shown.recalled(back)).flatten()
}

/// The button came up at (`x`, `y`) of the conversation terminal `number` shows. A press that
/// selected nothing did what a press there does: a table opens as a sheet, a link opens, as does the file a word or a
/// link names, and steps are listed or folded.
pub fn conversation_released(number: u64, x: f64, y: f64) -> Pressed {
    let selects = screen::shown(number, |shown| shown.view.selected().is_some());
    if selects != Some(false) {
        return Pressed::Nothing;
    }
    if let Some(table) = sheet_at(number, x, y) {
        return opened_as_sheet(number, table);
    }
    let word = match target_at(number, x, y) {
        Some((part, steps @ (Target::Steps | Target::Step(_)))) => {
            select(number, |view, _| {
                match steps {
                    Target::Step(step) => view.toggle_step(part, step),
                    _ => view.toggle_steps(part),
                }
                true
            });
            return Pressed::Changed;
        }
        Some((_, Target::Address(address))) if is_safe_link(&address) => {
            return Pressed::Address(address)
        }
        Some((_, Target::Judged(judgement))) => return judged(number, judgement),
        Some((_, Target::Opens(path))) => return drawn_opened(std::path::Path::new(&path)),
        // A link an agent writes to a file is the file's name.
        Some((_, Target::Address(word) | Target::Word(word))) => word,
        None => return Pressed::Nothing,
    };
    let path = named(number, &word);
    path.map_or(Pressed::Nothing, |path| opened_at(&path))
}

/// What a press on a receipt's button for `judgement` did, in the conversation terminal
/// `number` shows.
fn judged(number: u64, judgement: Judgement) -> Pressed {
    match judgement {
        Judgement::Approve if conversation_approve(number) => Pressed::Changed,
        Judgement::Approve => Pressed::Nothing,
        Judgement::SendBack => Pressed::SendBack(conversation_sends_back().to_owned()),
    }
}

/// Opens the file at `path` in a tab of its own, for a press on its name or on it drawn.
fn opened_at(path: &std::path::Path) -> Pressed {
    let opened = crate::ffi::open_in_tab(path);
    if opened {
        Pressed::Opened
    } else {
        Pressed::Nothing
    }
}

/// Opens the picture or film at `path`, for a press on it drawn: in a tab of its own, or large
/// over the window for a picture that is none of the drive's, as one the person sent is
/// (`Picture`).
fn drawn_opened(path: &std::path::Path) -> Pressed {
    match opened_at(path) {
        Pressed::Nothing => looks_at(path).map_or(Pressed::Nothing, Pressed::Looks),
        opened => opened,
    }
}

/// The picture at `path` as it is shown large; none when it can't be read as one.
fn looks_at(path: &std::path::Path) -> Option<Looked> {
    Some(Looked {
        path: path.to_str()?.to_owned(),
        size: crate::media::picture_size_once(path)?,
        drawn: layout::SENT_PIXELS,
    })
}

/// Whether a press at (`x`, `y`) of the conversation terminal `number` shows would do
/// something, so the pointer says so. Whether a word names a file is asked once while the
/// pointer stays on it.
pub fn conversation_presses(number: u64, x: f64, y: f64) -> bool {
    if copy_at(number, x, y).is_some() || sheet_at(number, x, y).is_some() {
        return true;
    }
    let (word, drawn) = match target_at(number, x, y) {
        Some((_, Target::Steps | Target::Step(_) | Target::Judged(_))) => return true,
        Some((_, Target::Address(address))) if is_safe_link(&address) => return true,
        Some((_, Target::Address(word) | Target::Word(word))) => (word, false),
        Some((_, Target::Opens(path))) => (path, true),
        None => return false,
    };
    let known = screen::shown(number, |shown| shown.named.clone()).flatten();
    if let Some((_, names)) = known.filter(|(asked, _)| *asked == word) {
        return names;
    }
    let names = match drawn {
        true => opens_in_tab(&word) || looks_at(std::path::Path::new(&word)).is_some(),
        false => named(number, &word).is_some(),
    };
    // Another computer that was asked for it may answer that there is one.
    let known = names || with_shown(number, |terminal| terminal.runs_here()) == Some(true);
    screen::shown(number, |shown| {
        shown.named = known.then_some((word, names));
    });
    names
}
