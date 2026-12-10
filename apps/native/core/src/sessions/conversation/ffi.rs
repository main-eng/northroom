//! The boundary for a session shown as a conversation: what the shell draws in place of the
//! terminal, what a press on it does, and where the next thing is said. The terminal stays
//! attached under it (`nr_terminal_*`); what is said in the message box is typed into it.

use super::hit::Target;
use super::layout::message_box;
use super::screen::{self, Lent};
use crate::board::ffi::{rect, NrCardMark};
use crate::ffi::{with_shown, NrRect};
use crate::page::inline::is_safe_link;
use crate::terminal::input::{Key, Modifiers};

/// One part of a conversation in view: its marks, drawn in order from the part's top left
/// corner, which is `top` under the view's top (above it when negative), and for each mark the
/// frame none of it is outside. Lent until the conversation is next asked for.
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
    /// The line that says the agent is working, from the view's top; no marks when it is not.
    pub working: PartShown,
    /// What the scrollbar says: how much of the view's height the parts scroll in, how long
    /// the conversation is, and how far down it the view's top is. The shell's scroller is set
    /// to these, and what it says next is `wanted`.
    pub view: f64,
    pub length: f64,
    pub offset: f64,
}

/// What the terminal on screen as `number` shows in place of its grid, in a view `width` ×
/// `height` whose scroller says `wanted` (`Conversation::offset` as last told, moved by the
/// person's scrolling since). `None` when it shows its terminal (`shows`): there is no
/// conversation to read or nothing was said in it yet, its agent asks the person something,
/// or the person turned it over (`flip`).
pub fn conversation_shown(
    number: u64,
    (width, height): (f64, f64),
    wanted: f64,
) -> Option<Conversation> {
    let Some((held, shows, working)) = screen::wanted(number) else {
        screen::forget(number);
        return None;
    };
    screen::stir();
    if !shows {
        return None;
    }
    screen::with(number, held, |shown| {
        let showing = shown.show((width, height), wanted, working)?;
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
            working: showing
                .working
                .map_or(none, |lent| PartShown::of(0.0, lent)),
            view: showing.view,
            length: showing.length,
            offset: showing.offset,
        })
    })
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
    /// The height left over it, which the conversation is shown in (`conversation_shown`).
    pub over: f64,
}

/// The message box of a view `width` × `height` that shows a conversation, when what is typed
/// in it is set in `lines` lines at `Message::words`' width.
pub fn conversation_message((width, height): (f64, f64), lines: usize) -> Message {
    let message = message_box(width, height, lines);
    Message {
        frame: rect(message.frame),
        words: rect(message.words),
        size: message.face.0,
        line: message.face.1,
        over: message.over,
    }
}

/// What an empty message box says it is for, in the interface language.
pub fn conversation_message_asks() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::SESSIONS_MESSAGE,
    )
}

/// Says `text` to the agent of terminal `number`, as typing it there and pressing Return does.
/// The conversation goes to its end, where what was said shows once the agent has written it
/// down. Nothing is said of only spaces. True when it was said.
///
/// A command of the agent's own (`COMMAND`) is one it may answer with a list to pick from, so
/// the session shows its terminal for it (`conversation_command`).
pub fn conversation_say(number: u64, text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || with_shown(number, |terminal| terminal.say(text)).is_none() {
        return false;
    }
    screen::shown(number, screen::OnScreen::said);
    if text.starts_with(COMMAND) {
        screen::commands(number);
    }
    screen::stir();
    true
}

/// What begins a command of the agent's own in what the person types to it.
pub const COMMAND: &str = "/";

/// The person began a command of the agent's own in the message box of terminal `number`: the
/// mark that begins one is typed into its terminal, which the session shows from now until
/// the person next says something (`shows`), so the agent lists its commands and takes the
/// one picked as it does by itself. False when the terminal is gone.
pub fn conversation_command(number: u64) -> bool {
    let typed = with_shown(number, |terminal| terminal.input(COMMAND.as_bytes())).is_some();
    if typed {
        screen::shown(number, |shown| shown.draft.clear());
        screen::commands(number);
    }
    typed
}

/// What is typed in the message box of terminal `number` and not said yet, kept with the
/// conversation while no view shows it. Empty when there is none.
pub fn conversation_draft(number: u64) -> String {
    screen::shown(number, |shown| shown.draft.clone()).unwrap_or_default()
}

/// Keeps `text` as what is typed in the message box of terminal `number`.
pub fn conversation_keep_draft(number: u64, text: &str) {
    screen::shown(number, |shown| text.clone_into(&mut shown.draft));
}

/// Presses Escape in terminal `number`, which is how an agent is told to stop what it does.
pub fn conversation_stop(number: u64) {
    with_shown(number, |terminal| {
        terminal.key(Key::Escape, Modifiers::default())
    });
}

/// Takes the conversation of terminal `number` off screen as its view goes. It is kept for
/// the session's next view (`screen::put_away`): a tab shown again shows it as it was.
pub fn conversation_put_away(number: u64) {
    screen::put_away(number);
}

/// What a press on a conversation did.
#[derive(Debug, PartialEq, Eq)]
pub enum Pressed {
    Nothing,
    /// The conversation shows another way: the shell draws it again.
    Changed,
    /// A file it names opened in a tab: the window catches up.
    Opened,
    /// A link: the shell opens the address in the browser.
    Address(String),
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

/// The button came up at (`x`, `y`) of the conversation terminal `number` shows. A press that
/// selected nothing did what a press there does: a link opens, as does the file a word or a
/// link names, and steps are listed or folded.
pub fn conversation_released(number: u64, x: f64, y: f64) -> Pressed {
    let selects = screen::shown(number, |shown| shown.view.selected().is_some());
    if selects != Some(false) {
        return Pressed::Nothing;
    }
    let word = match target_at(number, x, y) {
        Some((part, Target::Steps)) => {
            select(number, |view, _| {
                view.toggle_steps(part);
                true
            });
            return Pressed::Changed;
        }
        Some((_, Target::Address(address))) if is_safe_link(&address) => {
            return Pressed::Address(address)
        }
        // A link an agent writes to a file is the file's name.
        Some((_, Target::Address(word) | Target::Word(word))) => word,
        None => return Pressed::Nothing,
    };
    let opened = named(number, &word).is_some_and(|path| crate::ffi::open_in_tab(&path));
    if opened {
        Pressed::Opened
    } else {
        Pressed::Nothing
    }
}

/// Whether a press at (`x`, `y`) of the conversation terminal `number` shows would do
/// something, so the pointer says so. Whether a word names a file is asked once while the
/// pointer stays on it.
pub fn conversation_presses(number: u64, x: f64, y: f64) -> bool {
    let word = match target_at(number, x, y) {
        Some((_, Target::Steps)) => return true,
        Some((_, Target::Address(address))) if is_safe_link(&address) => return true,
        Some((_, Target::Address(word) | Target::Word(word))) => word,
        None => return false,
    };
    let known = screen::shown(number, |shown| shown.named.clone()).flatten();
    if let Some((_, names)) = known.filter(|(asked, _)| *asked == word) {
        return names;
    }
    let names = named(number, &word).is_some();
    screen::shown(number, |shown| shown.named = Some((word, names)));
    names
}
