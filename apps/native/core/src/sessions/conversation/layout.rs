//! What a conversation's parts draw (ADR-0001): each part as marks from its own top left
//! corner, in a column as wide as it is given. What the person asked is in a bubble at the
//! right, under the pictures they sent with it (`sent`), what the agent said is its Markdown
//! laid out as a page lays out blocks (`page::layout::lay_out_shown`), a paragraph of pictures
//! and films it names by a path on this computer drawn as those pictures and films (`pieces`),
//! with the buttons that judge it under the receipt the agent hands in last (`Verdict`), and
//! what it did between is a line, or a line a step once opened. Under them, where the next thing
//! is said: the message box (`message_box`).

mod agents;

pub use agents::{titled, tray, tray_agent_at, tray_lines, OnTray, Tray, TRAY_LINGERS};

use crate::board::card::{plain, Font, Ink, Mark, Measure, Words};
use crate::board::Frame;
use crate::diagram::Colours;
use crate::glyph::Glyph;
use crate::highlight::Palette;
use crate::page::layout::{
    cells_copied, cut, lay_out_shown_under, CodePlaced, Diagram, Layout, Linked, PlayerPlaced,
    Sheet, Shown, TablePlaced,
};
use crate::page::media::{decode_uri_component, picture_drawn_size, ImageShows};
use crate::page::{BlockKind, Page};
use crate::sessions::history::{with_names, Part, Picture};
use crate::strings;
use crate::terminal::files::Files;
use crate::theme::Token;
use crate::workspace::{media_of_extension, Media};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// The body type, as a page's: its size and its line.
const BODY: (f64, f64) = (15.0, 24.0);
/// A step's type: smaller and muted, since it is read less than what was said.
const STEP: (f64, f64) = (13.0, 20.0);
/// The most of the column what the person asked spans, the room inside its bubble either side
/// and above and below, and the bubble's corners.
const ASKED_SHARE: f64 = 0.8;
const ASKED_IN: (f64, f64) = (12.0, 8.0);
const ASKED_RADIUS: f64 = 14.0;
/// What the person said at more length than `ASKED_WHOLE_MOST` bytes shows only its first
/// `ASKED_FOLDED`, until a press on the line under it shows it all: something pasted in can
/// be a hundred screens long, and all of it would be set and drawn to show the first.
const ASKED_WHOLE_MOST: usize = 1600;
const ASKED_FOLDED: usize = 800;
/// The room between what was said and the line under it that shows it all, or less again.
const ASKED_MORE_OVER: f64 = 4.0;
/// The pictures the person sent, over the bubble of what they asked with them (`sent`): how
/// wide and how tall one alone is at most, and each of several, large enough to tell which was
/// sent and small enough that the words stay in view, since a press shows it large; the least a
/// side of a long one is; how many pixels a side each is read at; and the room between two and
/// over the bubble.
const SENT_ALONE: (f64, f64) = (320.0, 200.0);
const SENT_EACH: (f64, f64) = (240.0, 120.0);
const SENT_LEAST: f64 = 48.0;
pub(super) const SENT_PIXELS: u32 = 1024;
const SENT_APART: f64 = 8.0;
/// The room under what was asked or said, and under steps.
const UNDER: f64 = 16.0;
const UNDER_STEPS: f64 = 10.0;
/// What a step holds, under its line: the room kept clear at either side of it, over it and
/// under it.
const HELD_SIDE: f64 = 12.0;
const HELD_OVER: f64 = 4.0;
const HELD_UNDER: f64 = 8.0;
/// The widest the column of a conversation is, and the room kept either side of it.
const COLUMN_MOST: f64 = 720.0;
const SIDE: f64 = 24.0;
/// The message box: the most lines it grows to before they scroll, the room inside it above
/// and below its words, between words across it and the buttons under them, and the room under
/// it and over it.
const MESSAGE_LINES_MOST: usize = 8;
const MESSAGE_IN: f64 = 10.0;
const LINES_UNDER: f64 = 4.0;
const MESSAGE_UNDER: f64 = 16.0;
const MESSAGE_OVER: f64 = 8.0;
/// The buttons in the box, at its last line: the one at its left that lists what the box
/// takes, the one at its right that says what is in it or stops the agent, and left of that
/// the microphone, where what is said is put in the box (ADR-0022). The square a press on is
/// a button's own, how far the outer ones are from the box's edges and its bottom, the room
/// between two, and the room between a button and the words.
pub const BUTTON: f64 = 28.0;
const BUTTON_IN: f64 = 8.0;
const BUTTONS_APART: f64 = 4.0;
const BUTTON_BESIDE: f64 = 6.0;
/// The least room what is typed has beside the words that say what the agent is set to.
const WORDS_LEAST: f64 = 200.0;
/// The gap check's line over the message box (`gap`): how tall it is and the room between it
/// and the box, its corners as a control's, its mark's side, the type of its words and of its
/// key, the room inside the ground of its command and of its key, and the room between its
/// parts and inside its right end.
const GAP: f64 = 24.0;
const GAP_OVER: f64 = 4.0;
const GAP_RADIUS: f64 = 6.0;
const GAP_GLYPH: f64 = 13.0;
const GAP_KEY_TYPE: (f64, f64) = (11.0, 16.0);
const GAP_CODE_IN: f64 = 5.0;
const GAP_KEY_IN: f64 = 5.0;
const GAP_APART: f64 = 6.0;
const GAP_RIGHT_IN: f64 = 8.0;
/// The key that takes the line, as the key cap on it names it.
const GAP_KEY: &str = "Tab";
/// The key that ends the editing of something said, as the key cap on the line that says it
/// is edited names it.
const EDIT_KEY: &str = "Esc";
/// How far left of what the person said the button that edits it is.
const EDIT_BESIDE: f64 = 6.0;
/// The tiles over the message box, one for each file attached to the next thing said: how
/// tall each is (a picture's is square), how wide a file's that is not a picture is, the room
/// between two and under the last row, their corners, the room inside a file's left of its
/// name, and how many pixels a side a picture is read at.
const TILE: f64 = 48.0;
const TILE_FILE: f64 = 168.0;
const TILES_APART: f64 = 8.0;
const TILES_UNDER: f64 = 8.0;
const TILE_RADIUS: f64 = 8.0;
const TILE_IN: f64 = 10.0;
const TILE_PIXELS: u32 = 144;
/// The mark in each tile's top right corner that takes its file off: the disc, the ring
/// round it that keeps it apart from a picture, how far the ring is from the tile's top and
/// right edges, and the square there a press takes the file off in.
const OFF_DISC: f64 = 16.0;
const OFF_RING: f64 = 20.0;
const OFF_IN: f64 = 3.0;
const OFF_PRESS: f64 = 26.0;
/// The button that copies a code block, in the block's top right corner while the pointer is
/// on the block: its square, how far that is from the block's top and right edges, and the
/// mark drawn in it.
const COPY: f64 = 24.0;
const COPY_IN: f64 = 6.0;
const COPY_MARK: f64 = 14.0;
/// How far right of the button that copies an answer the one that reads it aloud is.
const SPEAK_BESIDE: f64 = 4.0;
/// The bar along the bottom of a code block whose lines reach past it, which shows how far
/// across them it is scrolled: how tall its knob is, how far that is from the block's bottom
/// and either side, and the least it is wide.
const KNOB: f64 = 4.0;
const KNOB_UNDER: f64 = 4.0;
const KNOB_SIDE: f64 = 8.0;
const KNOB_LEAST: f64 = 24.0;
/// Under what the agent said last in a turn, the row that holds the button copying the whole
/// answer: the button is `COPY` square at the row's left, and this much room is under it.
const ANSWER_UNDER: f64 = 8.0;
/// A paragraph of pictures the agent names by a path on this computer shows as the pictures,
/// where it was said (`pieces`): this far from the words before and after, at most two to a row
/// this far apart, each on a ground with corners this round, read at most this many pixels a
/// side, and with its own words this far under it.
const PICTURES_OVER: f64 = 12.0;
const PICTURES_ACROSS: usize = 2;
const PICTURES_APART: f64 = 12.0;
const PICTURE_RADIUS: f64 = 10.0;
const PICTURE_PIXELS: u32 = 2048;
const CAPTION_OVER: f64 = 6.0;
/// A film among them is played as pictures at most this many pixels a side: it is drawn no
/// wider than half a column, and a frame read larger is only scaled down again.
const FILM_PIXELS: u32 = 1440;
/// Under a receipt the agent handed in last, while it waits on the person (`Verdict`): its two
/// buttons in a row this far under its words, each as tall as a control in the message box,
/// with corners as round, this much room inside either side of its words and between its
/// words and the key that presses it, and this far from the next button.
const VERDICT_OVER: f64 = 6.0;
const VERDICT: f64 = 28.0;
const VERDICT_RADIUS: f64 = 6.0;
const VERDICT_IN: f64 = 10.0;
const VERDICT_KEY_BESIDE: f64 = 6.0;
const VERDICTS_APART: f64 = 8.0;
/// The keys that press them while they show (`Verdict`): Return approves and Escape sends back,
/// as Return and Escape press a dialog's default button and its Cancel.
const APPROVE_KEY: &str = "↩";
const SEND_BACK_KEY: &str = "esc";
/// The button that goes to a conversation's end, over its bottom while the view is far from
/// there: its disc, the room under it, the mark on it, and how far the end must be under the
/// view's bottom for it to show.
const LATEST: f64 = 32.0;
const LATEST_UNDER: f64 = 12.0;
const LATEST_MARK: f64 = 16.0;
pub const LATEST_FAR: f64 = 120.0;

/// One part laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    /// What it draws, in order, each with the frame none of it is outside.
    pub marks: Vec<(Mark, Frame)>,
    /// The words in it that are links, by their place in `marks`.
    pub links: Vec<Linked>,
    /// The steps that each have a line of their own, in order; none while one line stands
    /// for them all, or for a part that is not steps.
    pub steps: Vec<Stepped>,
    /// The code blocks in it, in order.
    pub codes: Vec<Code>,
    /// Where what the agent said last in a turn has the button that copies the whole answer
    /// (`select::answer`): its square, under the words. None for any other part.
    pub answer: Option<Frame>,
    /// The pictures and films drawn in it (`pieces`, `sent`), each by where it is drawn and its
    /// file: a press on one opens the file (`hit::Target::Opens`).
    pub files: Vec<(Frame, String)>,
    /// Under a receipt the agent handed in last, while it waits on the person, the buttons
    /// that judge it. None for any other part.
    pub verdict: Option<Verdict>,
    /// A picture or film it names is on its way from another computer: it is laid out again
    /// once more of that one's files are here (`View::colour`).
    pub waits: bool,
    /// Its height, the room under it before the next part included.
    pub height: f64,
}

/// How the person judges a receipt the agent hands in for a finished change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judgement {
    /// It is what they wanted: the agent is told so in fixed words, and commits it.
    Approve,
    /// It is not: what they say next goes back to the agent as why.
    SendBack,
}

/// The buttons under a receipt the agent handed in last, while it waits on the person: their
/// squares from the part's corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verdict {
    pub approve: Frame,
    pub send_back: Frame,
}

impl Verdict {
    /// The button at (`x`, `y`) from the part's corner, and its square.
    pub fn at(&self, x: f64, y: f64) -> Option<(Judgement, Frame)> {
        let on = |square: &Frame| {
            (square.x..square.x + square.width).contains(&x)
                && (square.y..square.y + square.height).contains(&y)
        };
        [
            (Judgement::Approve, self.approve),
            (Judgement::SendBack, self.send_back),
        ]
        .into_iter()
        .find(|(_, square)| on(square))
    }
}

/// A code block in a part: its ground, from the part's corner, and its source as written,
/// which the button in the ground's corner copies (`copy_button`). Its lines are kept whole, as
/// a diagram drawn in text needs them: `over` is how far the longest reaches past the block,
/// which it scrolls across that far (`View::scroll_code`), with `words` the mark that draws them
/// and `knob` the mark of the bar that shows how far it is (`code_knob`), by their places in
/// `Laid::marks`. `over` is 0 and there is no knob when every line fits.
///
/// A table is one too (`page::layout::table`): what its button copies is its cells, a row a
/// line with a tab between two cells, which a sheet takes as cells; `words` are its cells'
/// marks, which all scroll across together when its columns reach past the part, each cut to
/// what of it is inside `shows`.
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub ground: Frame,
    pub source: String,
    pub words: Range<usize>,
    /// Where a table's cells show; none for a code block, whose words are cut to its ground.
    pub shows: Option<Frame>,
    pub over: f64,
    pub knob: Option<usize>,
    /// Its colours or its diagram are still being made: its part is laid out again once they
    /// are (`View::colour`).
    pub waiting: bool,
    /// How a block that names Mermaid shows, while it can be drawn: the button beside the one
    /// that copies shows the other (`source_button`).
    pub diagram: Option<Diagram>,
}

/// Where the knob of the bar along the bottom of a code block on `ground` is, its lines
/// reaching `over` past the block and scrolled `across` of that.
pub fn code_knob(ground: Frame, over: f64, across: f64) -> Frame {
    let track = ground.width - KNOB_SIDE * 2.0;
    let wide = (track * ground.width / (ground.width + over)).clamp(KNOB_LEAST.min(track), track);
    let along = if over > 0.0 { across / over } else { 0.0 };
    frame(
        ground.x + KNOB_SIDE + (track - wide) * along.clamp(0.0, 1.0),
        ground.y + ground.height - KNOB_UNDER - KNOB,
        wide,
        KNOB,
    )
}

/// The ground the bar of `code` runs along the bottom of: a code block's own, and for a table
/// as much of its ground as its rows show in, not the room beside them for its button.
fn bar_ground(code: &Code) -> Frame {
    let ground = code.ground;
    code.shows.map_or(ground, |shows| Frame {
        x: shows.x,
        width: shows.width,
        ..ground
    })
}

/// The knob's mark at `knob`.
fn knob_mark(knob: Frame) -> (Mark, Frame) {
    let mark = Mark::Fill {
        frame: knob,
        radius: KNOB / 2.0,
        ink: Ink {
            paint: Token::MutedForeground.into(),
            opacity: 0.5,
        },
    };
    (mark, knob)
}

/// Scrolls code block `code` of `laid` from `was` to `across` along its lines: its words and
/// its knob move, and nothing else is laid out again. A table's cells move together, so they
/// stay in the order they are read, and each is cut again to what of it shows.
pub fn scroll_code(laid: &mut Laid, code: usize, (was, across): (f64, f64)) {
    let Some(found) = laid.codes.get(code) else {
        return;
    };
    let (knob, ground, over) = (found.knob, bar_ground(found), found.over);
    let (words, shows) = (found.words.clone(), found.shows);
    for slot in laid.marks.get_mut(words).into_iter().flatten() {
        let (Mark::PageWords(set), bounds) = slot else {
            continue;
        };
        set.x -= across - was;
        bounds.x -= across - was;
        if let Some(shows) = shows {
            set.clip = Some(cut(*bounds, shows));
        }
    }
    if let Some(slot) = knob.and_then(|knob| laid.marks.get_mut(knob)) {
        *slot = knob_mark(code_knob(ground, over, across));
    }
}

/// The square of the button that copies the code block on `ground`, in its top right corner.
pub fn copy_button(ground: Frame) -> Frame {
    frame(
        ground.x + ground.width - COPY_IN - COPY,
        ground.y + COPY_IN,
        COPY,
        COPY,
    )
}

/// The square of the button that shows a diagram's source, or its diagram again, on the
/// block's `ground`: left of the button that copies it.
pub fn source_button(ground: Frame) -> Frame {
    let copy = copy_button(ground);
    Frame {
        x: copy.x - COPY_IN - COPY,
        ..copy
    }
}

/// The square of the button that opens a table as a sheet, on the table's `ground`: left of the
/// button that copies it, in the room the table keeps for both (`page::layout::table`).
pub fn sheet_button(ground: Frame) -> Frame {
    source_button(ground)
}

/// The square of the button that reads an answer aloud, beside the one at `copy` that copies
/// the answer: at its right.
pub fn speak_button(copy: Frame) -> Frame {
    Frame {
        x: copy.x + copy.width + SPEAK_BESIDE,
        ..copy
    }
}

/// Where the mark is drawn in that button's square, or in the square of the button that
/// copies an answer.
pub fn copy_mark(square: Frame) -> Frame {
    centred(square, COPY_MARK)
}

/// Where the button that edits what the person said goes in a part of theirs laid out as
/// `laid`: its square from the part's corner, left of the bubble and level with its first
/// line. None where the column has no room left of the bubble.
pub fn edit_button(laid: &Laid) -> Option<Frame> {
    let (_, bubble) = laid.marks.first()?;
    let x = bubble.x - EDIT_BESIDE - COPY;
    let level = bubble.y + ASKED_IN.1 + BODY.1 / 2.0;
    (x >= 0.0).then(|| frame(x, level - COPY / 2.0, COPY, COPY))
}

/// Whether part `at` of `parts` is what the agent said last in a turn: words of its, with
/// nothing after them or the person's next words. It has the button that copies the answer.
pub fn ends_turn(parts: &[Part], at: usize) -> bool {
    let said = matches!(parts.get(at), Some(Part::Said { .. }));
    let next = parts.get(at + 1);
    said && matches!(next, None | Some(Part::You { .. }))
}

/// The disc of the button that goes to the conversation's end, in a column at `left`, `across`
/// wide, over the bottom of the room the parts scroll in, `bottom` down from the view's top.
pub fn latest_button(left: f64, across: f64, bottom: f64) -> Frame {
    frame(
        left + ((across - LATEST) / 2.0).round(),
        bottom - LATEST_UNDER - LATEST,
        LATEST,
        LATEST,
    )
}

/// Where the arrow is drawn on that disc.
pub fn latest_mark(disc: Frame) -> Frame {
    centred(disc, LATEST_MARK)
}

/// One step's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stepped {
    /// Where the line is in `Laid::marks`.
    pub mark: usize,
    /// The step holds more than its line: a press on the line shows it, or puts it away.
    pub holds: bool,
}

/// How the steps of what an agent did show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Opened {
    /// Each step has its line, where one line stands for them all otherwise. For what the
    /// person said at length: all of it shows, not only how it begins.
    pub listed: bool,
    /// The steps that hold more than their line, by their place: what one holds (Markdown)
    /// while that shows under it, nothing while it is put away.
    pub holds: BTreeMap<usize, Option<String>>,
    /// For what the agent said: it is the last it said in its turn (`ends_turn`), and has the
    /// row under it with the button that copies the answer.
    pub answer: bool,
    /// For what the agent said: it is the conversation's last part, the agent's turn is over
    /// and it asks nothing. A receipt in it waits on the person, with the buttons that judge
    /// it under it (`Verdict`).
    pub awaits: bool,
    /// How its code shows, in the theme in effect; none leaves it plain and its diagrams as
    /// their source.
    pub looks: Option<Looks>,
    /// The diagrams the person asked to see as their source, by their source's key
    /// (`diagram::source_key`).
    pub sources: BTreeSet<u64>,
    /// Whose files it names.
    pub files: Files,
}

/// How code in what was said shows in a theme: its colours, and its diagrams' (`diagram`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Looks {
    pub palette: Palette,
    pub diagrams: Colours,
}

impl Looks {
    /// How code shows in `theme`.
    pub fn of(theme: &crate::theme::Theme) -> Self {
        Self {
            palette: Palette::of(theme),
            diagrams: Colours::of(theme),
        }
    }
}

impl Opened {
    /// Steps with nothing under their lines, `listed` or as one line, and code plain.
    pub fn plainly(listed: bool) -> Self {
        Self {
            listed,
            holds: BTreeMap::new(),
            answer: false,
            awaits: false,
            looks: None,
            sources: BTreeSet::new(),
            files: Files::default(),
        }
    }
}

/// Lays `part` out `width` wide, the steps of what the agent did as `opened` says.
pub fn lay_out(
    part: &Part,
    opened: &Opened,
    width: f64,
    language: &str,
    measure: &mut Measure,
) -> Laid {
    match part {
        Part::You { text, pictures } => asked((text, pictures), opened, (width, language), measure),
        Part::Said { text } => said(text, opened, (width, language), measure),
        Part::Did { steps } => did(steps, opened, width, language, measure),
        // Listed, the agents each have a line under the one that stands for them.
        Part::Agents { agents } => agents::agents(agents, opened.listed, width, language, measure),
    }
}

fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
    }
}

/// How `text` the person said at length begins: its first `ASKED_FOLDED` bytes, ended at a
/// whole word where one ends near there.
fn beginning(text: &str) -> String {
    let mut end = ASKED_FOLDED;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let begins = &text[..end];
    let word = begins.rfind(char::is_whitespace);
    let whole = word.filter(|word| end - word < ASKED_FOLDED / 8);
    format!("{}…", begins[..whole.unwrap_or(end)].trim_end())
}

/// What the person asked, as they typed it, under the `pictures` they sent with it: in a bubble
/// as wide as its longest line, at the column's right. A picture that can't be read is its name
/// under their words, and with no words at all there is no bubble. Said at length, it is how it
/// begins unless all of it is `listed`, over a line a press on changes that.
fn asked(
    (text, pictures): (&str, &[Picture]),
    opened: &Opened,
    (width, language): (f64, &str),
    measure: &mut Measure,
) -> Laid {
    let (over, unread) = sent(pictures, &opened.files, width);
    let text = &with_names(text, unread.into_iter());
    if text.is_empty() {
        return Laid {
            marks: over.marks,
            links: Vec::new(),
            steps: Vec::new(),
            codes: Vec::new(),
            answer: None,
            files: over.files,
            verdict: None,
            waits: over.waits,
            height: over.end + UNDER,
        };
    }
    let begin = match over.marks.is_empty() {
        true => 0.0,
        false => over.end + SENT_APART,
    };
    let whole = opened.listed;
    let folds = text.len() > ASKED_WHOLE_MOST;
    let begins = (folds && !whole).then(|| beginning(text));
    let text = begins.as_deref().unwrap_or(text);
    let (size, line) = BODY;
    let (side, above) = ASKED_IN;
    let font = Font::sans(size, Font::REGULAR);
    let most = (width * ASKED_SHARE - side * 2.0).max(0.0);
    let mut words = Words {
        x: 0.0,
        top: begin + above,
        width: most,
        wraps: true,
        line_height: line,
        line_font: font,
        tab_spaces: 0,
        clip: None,
        runs: plain(text, font, Token::Foreground),
    };
    let measured = measure(&words);
    // The words keep the lines they were measured in: the bubble is no narrower than them.
    words.width = measured.widest.ceil().min(most);
    words.x = width - side - words.width;
    let height = measured.lines as f64 * line;
    let bubble = frame(
        words.x - side,
        begin,
        words.width + side * 2.0,
        height + above * 2.0,
    );
    let ground = Mark::Fill {
        frame: bubble,
        radius: ASKED_RADIUS,
        ink: Ink::of(Token::Muted),
    };
    let bounds = frame(words.x, words.top, words.width, height);
    let mut marks = vec![(ground, bubble), (Mark::PageWords(words), bounds)];
    let mut height = begin + bubble.height;
    if folds {
        let key = if whole {
            strings::key::SESSIONS_AGENT_SHOW_LESS
        } else {
            strings::key::SESSIONS_AGENT_SHOW_ALL
        };
        // Under the bubble, from where its words begin.
        let more = strings::text(language, key).to_owned();
        let top = height + ASKED_MORE_OVER;
        marks.push(step_line(more, (bounds.x, top), bounds.width));
        height = top + STEP.1;
    }
    // The bubble stays the first mark: the button that edits the words is beside it.
    marks.extend(over.marks);
    Laid {
        marks,
        links: Vec::new(),
        steps: Vec::new(),
        codes: Vec::new(),
        answer: None,
        files: over.files,
        verdict: None,
        waits: over.waits,
        height: height + UNDER,
    }
}

/// The `pictures` the person sent, from the top of a column `width` wide: each at its own shape,
/// no larger than it is, in rows that end at the column's right, are no wider than a bubble and
/// have one height, so pictures of any shapes stand on one line. And the names of those that
/// can't be read, one that is on its way from another computer among them until it is here.
fn sent<'a>(pictures: &'a [Picture], files: &Files, width: f64) -> (Drawn, Vec<&'a str>) {
    let mut drawn = Drawn::at(0.0);
    let mut unread = Vec::new();
    let mut read = Vec::new();
    for picture in pictures {
        match picture_at(Path::new(&picture.path), files, &mut drawn.waits) {
            Some((path, size, _)) => read.push((path, size)),
            None => unread.push(picture.name.as_str()),
        }
    }
    let most = width * ASKED_SHARE;
    let (widest, tallest) = match read.len() {
        1 => SENT_ALONE,
        _ => SENT_EACH,
    };
    let sized = read.into_iter().map(|(path, size)| {
        let size = fitted(size, (widest.min(most), tallest));
        (path, size)
    });
    for row in rows(sized, most) {
        let top = match drawn.marks.is_empty() {
            true => 0.0,
            false => drawn.end + SENT_APART,
        };
        let foot = row
            .iter()
            .fold(top, |foot, (_, (_, tall))| foot.max(top + tall));
        let mut right = width;
        for (path, (wide, tall)) in row.into_iter().rev() {
            let shown = frame(right - wide, foot - tall, wide, tall);
            let mark = Mark::PictureAt {
                frame: shown,
                path: path.clone(),
                pixels: SENT_PIXELS,
                radius: PICTURE_RADIUS,
            };
            drawn.marks.extend(framed(mark, shown));
            drawn.files.push((shown, path));
            right -= wide + SENT_APART;
        }
        drawn.end = foot;
    }
    (drawn, unread)
}

/// A picture's path and how large it is drawn.
type Sized = (String, (f64, f64));

/// The `pictures` in rows no wider than `most`, each row holding as many as it can.
fn rows(pictures: impl Iterator<Item = Sized>, most: f64) -> Vec<Vec<Sized>> {
    let mut rows: Vec<Vec<Sized>> = Vec::new();
    let mut taken = 0.0;
    for picture in pictures {
        let (wide, _) = picture.1;
        match rows.last_mut() {
            Some(row) if taken + SENT_APART + wide <= most => {
                taken += SENT_APART + wide;
                row.push(picture);
            }
            _ => {
                taken = wide;
                rows.push(vec![picture]);
            }
        }
    }
    rows
}

/// How large a picture of `size` pixels is drawn to be at most so wide and so tall: at its own
/// shape and no larger than it is. One so long that it would be a sliver (a whole page's
/// screenshot) is wider than its shape, and shows its middle.
fn fitted((wide, tall): (u32, u32), (widest, tallest): (f64, f64)) -> (f64, f64) {
    let (wide, tall) = (f64::from(wide), f64::from(tall));
    let scale = 1.0_f64.min(widest / wide).min(tallest / tall);
    let drawn = |side: f64, most: f64| (side * scale).max(SENT_LEAST.min(side)).min(most);
    (drawn(wide, widest), drawn(tall, tallest))
}

/// What the agent said: its Markdown as blocks, across the column, with each paragraph that
/// holds only pictures and films on this computer drawn as those, where it was said
/// (`pieces`). Such a paragraph makes what was said a receipt, which has the buttons that judge
/// it under it while it `awaits` the person (`Verdict`). The last it said in a turn has the
/// button that copies the `answer` under it, beside those buttons when they show.
fn said(
    text: &str,
    opened: &Opened,
    (width, language): (f64, &str),
    measure: &mut Measure,
) -> Laid {
    let mut drawn = written(text, (0.0, 0.0), opened, (width, language), measure);
    let words = drawn.end;
    let verdict = (opened.awaits && !drawn.files.is_empty())
        .then(|| verdict_row(words + VERDICT_OVER, language, measure, &mut drawn.marks));
    let (answer, height) = answer_row(opened.answer, words, verdict);
    Laid {
        marks: drawn.marks,
        links: drawn.links,
        steps: Vec::new(),
        codes: drawn.codes,
        answer,
        files: drawn.files,
        verdict,
        waits: drawn.waits,
        height,
    }
}

/// The Markdown `text` in a column `width` wide from `top` down, `side` kept clear at either
/// side of it: its blocks, and each paragraph of pictures on this computer as those (`pieces`).
fn written(
    text: &str,
    (side, top): (f64, f64),
    opened: &Opened,
    (width, language): (f64, &str),
    measure: &mut Measure,
) -> Drawn {
    let mut drawn = Drawn::at(top);
    for piece in pieces(text, &opened.files, &mut drawn.waits) {
        let top = match drawn.marks.is_empty() {
            true => top,
            false => drawn.end + PICTURES_OVER,
        };
        let next = match piece {
            Piece::Words(words) => markdown(words, (side, top), width, opened, language, measure),
            Piece::Pictures(pictures) => pictures_drawn(&pictures, (side, top), width),
        };
        drawn.follow(next);
    }
    drawn
}

/// Where the button that copies the answer goes under words that end at `words`, when what was
/// said has one (`answer`): at the column's left, or right of the buttons that judge a receipt
/// in their row, when they show. And the height of what was said with the rows under it.
fn answer_row(answer: bool, words: f64, verdict: Option<Verdict>) -> (Option<Frame>, f64) {
    match verdict {
        Some(verdict) => {
            let row = verdict.approve.y;
            let left = verdict.send_back.x + verdict.send_back.width + VERDICTS_APART;
            let square = frame(left, row + (VERDICT - COPY) / 2.0, COPY, COPY);
            (answer.then_some(square), row + VERDICT + ANSWER_UNDER)
        }
        None if answer => (
            Some(frame(0.0, words, COPY, COPY)),
            words + COPY + ANSWER_UNDER,
        ),
        None => (None, words + UNDER),
    }
}

/// Pushes onto `marks` the buttons that judge a receipt, in a row `top` down from the column's
/// left: Approve, filled with the theme's call to action as the button that sends is, then Send
/// back, outlined; each with its words and the key that presses it.
fn verdict_row(
    top: f64,
    language: &str,
    measure: &mut Measure,
    marks: &mut Vec<(Mark, Frame)>,
) -> Verdict {
    let approve = verdict_button(Judgement::Approve, (0.0, top), (language, measure), marks);
    let after = approve.x + approve.width + VERDICTS_APART;
    let send_back = verdict_button(
        Judgement::SendBack,
        (after, top),
        (language, measure),
        marks,
    );
    Verdict { approve, send_back }
}

/// Pushes onto `marks` the button for `judgement` with its corner at (`x`, `top`), as wide as
/// its words and key need, and returns its square.
fn verdict_button(
    judgement: Judgement,
    (x, top): (f64, f64),
    (language, measure): (&str, &mut Measure),
    marks: &mut Vec<(Mark, Frame)>,
) -> Frame {
    let (key, pressed_by, filled, ink, faint) = match judgement {
        Judgement::Approve => (
            strings::key::SESSIONS_RECEIPT_APPROVE,
            APPROVE_KEY,
            Some(Token::Cta),
            Token::CtaForeground,
            Token::CtaForeground,
        ),
        Judgement::SendBack => (
            strings::key::SESSIONS_RECEIPT_SEND_BACK,
            SEND_BACK_KEY,
            None,
            Token::Foreground,
            Token::MutedForeground,
        ),
    };
    let words = strings::text(language, key);
    let font = Font::sans(STEP.0, Font::MEDIUM);
    let quiet = Font::sans(STEP.0, Font::REGULAR);
    let wide = width_of(words, font, measure);
    let key_wide = width_of(pressed_by, quiet, measure);
    let square = frame(
        x,
        top,
        VERDICT_IN * 2.0 + wide + VERDICT_KEY_BESIDE + key_wide,
        VERDICT,
    );
    let ground = match filled {
        Some(token) => Mark::Fill {
            frame: square,
            radius: VERDICT_RADIUS,
            ink: Ink::of(token),
        },
        None => Mark::Stroke {
            frame: square,
            radius: VERDICT_RADIUS,
            ink: Ink {
                paint: Token::Foreground.into(),
                opacity: 0.1,
            },
            width: 1.0,
        },
    };
    marks.push((ground, square));
    let line = top + (VERDICT - STEP.1) / 2.0;
    let (words_at, key_at) = (x + VERDICT_IN, x + VERDICT_IN + wide + VERDICT_KEY_BESIDE);
    marks.push(button_line(words, font, ink, (words_at, line), wide));
    marks.push(button_line(
        pressed_by,
        quiet,
        faint,
        (key_at, line),
        key_wide,
    ));
    square
}

/// One line of a button's words, `width` wide, its corner at (`x`, `top`).
fn button_line(
    text: &str,
    font: Font,
    ink: Token,
    (x, top): (f64, f64),
    width: f64,
) -> (Mark, Frame) {
    // A little room past the width measured, so the line is never cut for a rounding.
    let room = width.ceil() + 1.0;
    let mark = Mark::Line {
        text: text.to_owned(),
        font,
        color: ink.into(),
        x,
        top,
        line_height: STEP.1,
        max_width: room,
    };
    (mark, frame(x, top, room, STEP.1))
}

/// How wide `text` is set in `font` on one line.
fn width_of(text: &str, font: Font, measure: &mut Measure) -> f64 {
    let words = Words {
        x: 0.0,
        top: 0.0,
        width: 10_000.0,
        wraps: false,
        line_height: STEP.1,
        line_font: font,
        tab_spaces: 0,
        clip: None,
        runs: plain(text, font, Token::Foreground),
    };
    measure(&words).widest
}

/// A piece of what the agent said, in the order said.
enum Piece<'a> {
    /// Markdown, laid out as blocks.
    Words(&'a str),
    /// A paragraph that held only pictures and films on this computer.
    Pictures(Vec<Pictured>),
}

/// What the agent said, as pieces: its Markdown, cut where a paragraph at the top level holds
/// only pictures on this computer (`picture_paragraphs`), and each such paragraph as its
/// pictures. What holds no such paragraph is one piece of words, laid out whole. `waits` is set
/// when one it names is another computer's, whose `Files` these are, and is not here yet.
fn pieces<'a>(text: &'a str, files: &Files, waits: &mut bool) -> Vec<Piece<'a>> {
    let mut pieces = Vec::new();
    let mut from = 0;
    for (range, pictures) in picture_paragraphs(text, files, waits) {
        push_words(&mut pieces, &text[from..range.start]);
        pieces.push(Piece::Pictures(pictures));
        from = range.end;
    }
    push_words(&mut pieces, &text[from..]);
    if pieces.is_empty() {
        pieces.push(Piece::Words(text));
    }
    pieces
}

/// Pushes `words` onto `pieces`, unless they are only space.
fn push_words<'a>(pieces: &mut Vec<Piece<'a>>, words: &'a str) {
    if !words.trim().is_empty() {
        pieces.push(Piece::Words(words));
    }
}

/// A picture or a film the agent named by a path on this computer that the platform reads as
/// one: the file, the words it was given, its size in pixels, and whether it is a film.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Pictured {
    path: String,
    caption: String,
    size: (u32, u32),
    film: bool,
}

/// The paragraphs at the top level of the Markdown `text` that hold only pictures, each a file
/// on this computer the platform reads as a picture or plays as a film: where each paragraph is
/// written, and its pictures in order. As a board takes a paragraph that is only a picture for
/// a picture (`page::Importer::media_of`). A picture with words beside it, in a list or a
/// table, at an address on the web or at a path to no picture stays in the words, where its
/// words stand for it: nothing is fetched for a conversation.
fn picture_paragraphs(
    text: &str,
    files: &Files,
    waits: &mut bool,
) -> Vec<(Range<usize>, Vec<Pictured>)> {
    let mut found = Vec::new();
    let mut depth = 0_usize;
    let mut paragraph: Option<Gathering> = None;
    for (event, range) in Parser::new(text).into_offset_iter() {
        let outside = depth;
        depth = match &event {
            Event::Start(_) => depth + 1,
            Event::End(_) => depth.saturating_sub(1),
            _ => depth,
        };
        let ends = depth == 0 && matches!(event, Event::End(TagEnd::Paragraph));
        let starts = outside == 0 && matches!(event, Event::Start(Tag::Paragraph));
        match paragraph.as_mut() {
            Some(_) if ends => {
                let ended = paragraph.take();
                found.extend(ended.and_then(|ended| ended.pictures(files, waits)));
            }
            Some(open) => open.hear(event),
            None if starts => paragraph = Some(Gathering::at(range)),
            None => {}
        }
    }
    found
}

/// A paragraph at the top level as it is read: where it is written, the pictures in it by their
/// addresses and words, how deep in a picture's words the reading is, and whether it has held
/// anything but pictures and the space between them.
struct Gathering {
    range: Range<usize>,
    images: Vec<(String, String)>,
    inside: usize,
    others: bool,
}

impl Gathering {
    fn at(range: Range<usize>) -> Self {
        Self {
            range,
            images: Vec::new(),
            inside: 0,
            others: false,
        }
    }

    /// Takes in `event`, read inside the paragraph. Words inside a picture's are its words, a
    /// picture inside them too.
    fn hear(&mut self, event: Event<'_>) {
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                if self.inside == 0 {
                    self.images.push((dest_url.into_string(), String::new()));
                }
                self.inside += 1;
            }
            Event::End(TagEnd::Image) => self.inside = self.inside.saturating_sub(1),
            Event::Text(words) | Event::Code(words) if self.inside > 0 => {
                if let Some((_, caption)) = self.images.last_mut() {
                    caption.push_str(&words);
                }
            }
            Event::Text(words) if words.trim().is_empty() => {}
            Event::SoftBreak | Event::HardBreak => {}
            _ => self.others |= self.inside == 0,
        }
    }

    /// The paragraph's pictures, if it held nothing else and each is a picture on this computer.
    fn pictures(self, files: &Files, waits: &mut bool) -> Option<(Range<usize>, Vec<Pictured>)> {
        if self.others || self.images.is_empty() {
            return None;
        }
        let pictures = self
            .images
            .into_iter()
            .map(|(source, caption)| {
                let (path, size, film) = media_here(&source, files, waits)?;
                Some(Pictured {
                    path,
                    caption,
                    size,
                    film,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some((self.range, pictures))
    }
}

/// The picture or film `source` names, if it is a path on this computer (`/…`, `~/…`, or a
/// `file://` address, escaped or not) to one (`picture_at`).
fn media_here(source: &str, files: &Files, waits: &mut bool) -> Option<(String, (u32, u32), bool)> {
    let source = source.strip_prefix("file://").unwrap_or(source);
    let source = decode_uri_component(source).unwrap_or_else(|| source.to_owned());
    let path = match source.strip_prefix("~/") {
        Some(rest) => files.home()?.join(rest),
        None => PathBuf::from(&source),
    };
    if is_on_a_share(&path) {
        return None;
    }
    picture_at(&path, files, waits)
}

/// The file at `path`, one of `files`, if the platform reads it as a picture, or plays it as a
/// film by its name and its stream: where it is here, its size in pixels, and whether it is a
/// film. `waits` is set for one that is on its way here from another computer.
fn picture_at(path: &Path, files: &Files, waits: &mut bool) -> Option<(String, (u32, u32), bool)> {
    // One from another computer begins with `/`, which is no whole path to Windows.
    if !path.has_root() {
        return None;
    }
    let ending = path.extension()?.to_string_lossy().to_lowercase();
    let film = media_of_extension(&ending) == Some(Media::Video);
    let path = files.read(path).inspect_err(|_| *waits = true).ok()?;
    let size = match film {
        true => crate::media::probe_once(&path).dimensions?,
        false => crate::media::picture_size_once(&path)?,
    };
    Some((path.to_string_lossy().into_owned(), size, film))
}

/// Whether `path` is one on another computer to Windows, which signs in there as the person to look
/// at it. What an agent wrote, or read somewhere, must not have it do so.
fn is_on_a_share(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let on_a_drive = match path.components().next() {
        Some(Component::Prefix(prefix)) => {
            matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        }
        // Windows' own name for a share begins with `\??\`, which is no prefix to Rust.
        _ => !matches!(
            path.as_os_str().as_encoded_bytes(),
            [b'/' | b'\\', b'/' | b'\\' | b'?', ..]
        ),
    };
    cfg!(windows) && !on_a_drive
}

/// What `pictures` draw in a column `width` wide, the first row `top` down, `side` kept clear
/// at either side of them (`pictures_marks`), with each one's frame and file.
fn pictures_drawn(pictures: &[Pictured], (side, top): (f64, f64), width: f64) -> Drawn {
    let (marks, end) = pictures_marks(pictures, (side, top), width);
    let files = marks.iter().filter_map(|(mark, _)| match mark {
        Mark::PictureAt { frame, path, .. } | Mark::FilmAt { frame, path, .. } => {
            Some((*frame, path.clone()))
        }
        _ => None,
    });
    Drawn {
        files: files.collect(),
        marks,
        ..Drawn::at(end)
    }
}

/// What `pictures` draw in a column `width` wide, the first row `top` down, `side` kept clear at
/// either side of them: two to a row, so a picture or film before a change stands beside the one
/// after it, or one alone across the column; each on a ground, with its words under it. And
/// where the last row ends.
fn pictures_marks(
    pictures: &[Pictured],
    (side, top): (f64, f64),
    width: f64,
) -> (Vec<(Mark, Frame)>, f64) {
    let across = PICTURES_ACROSS.min(pictures.len()).max(1);
    let gaps = side * 2.0 + PICTURES_APART * (across - 1) as f64;
    let cell = ((width - gaps) / across as f64).max(0.0);
    let mut marks = Vec::with_capacity(pictures.len() * 4);
    let mut end = top;
    for row in pictures.chunks(across) {
        let row_top = if end > top { end + PICTURES_APART } else { top };
        for (column, picture) in row.iter().enumerate() {
            let x = side + column as f64 * (cell + PICTURES_APART);
            end = end.max(picture_marks(picture, (x, row_top), cell, &mut marks));
        }
    }
    (marks, end)
}

/// Pushes onto `marks` what `picture` draws from `corner`, at most `cell` wide and at its own
/// shape, and returns where it ends: its words, under it, or the picture where it has none. A
/// film plays there, without its sound and over again (`Mark::FilmAt`).
fn picture_marks(
    picture: &Pictured,
    (x, top): (f64, f64),
    cell: f64,
    marks: &mut Vec<(Mark, Frame)>,
) -> f64 {
    let (width, height) = picture_drawn_size(picture.size, cell);
    let shown = frame(x, top, width, height);
    let path = picture.path.clone();
    let drawn = match picture.film {
        true => Mark::FilmAt {
            frame: shown,
            path,
            pixels: FILM_PIXELS,
            radius: PICTURE_RADIUS,
        },
        false => Mark::PictureAt {
            frame: shown,
            path,
            pixels: PICTURE_PIXELS,
            radius: PICTURE_RADIUS,
        },
    };
    marks.extend(framed(drawn, shown));
    if picture.caption.is_empty() {
        return top + height;
    }
    let words = top + height + CAPTION_OVER;
    marks.push(step_line(picture.caption.clone(), (x, words), cell));
    words + STEP.1
}

/// The `picture` or film `shown` there, on the ground that shows through a clear one, and with a
/// faint line just inside its edge: a screenshot is often as white, or as dark, as the page.
fn framed(picture: Mark, shown: Frame) -> [(Mark, Frame); 3] {
    let ground = Mark::Fill {
        frame: shown,
        radius: PICTURE_RADIUS,
        ink: Ink::of(Token::Muted),
    };
    let edge = Mark::Stroke {
        frame: frame(
            shown.x + 0.5,
            shown.y + 0.5,
            shown.width - 1.0,
            shown.height - 1.0,
        ),
        radius: PICTURE_RADIUS - 0.5,
        ink: Ink {
            paint: Token::Foreground.into(),
            opacity: 0.12,
        },
        width: 1.0,
    };
    [ground, picture, edge].map(|mark| (mark, shown))
}

/// Markdown laid out as it is drawn at rest: its marks, its links among them, its code blocks,
/// its pictures and films by where each is drawn and its file, whether one is on its way from
/// another computer, and where its last block ends.
struct Drawn {
    marks: Vec<(Mark, Frame)>,
    links: Vec<Linked>,
    codes: Vec<Code>,
    files: Vec<(Frame, String)>,
    waits: bool,
    end: f64,
}

impl Drawn {
    /// Nothing drawn yet, `end` down.
    fn at(end: f64) -> Self {
        Self {
            marks: Vec::new(),
            links: Vec::new(),
            codes: Vec::new(),
            files: Vec::new(),
            waits: false,
            end,
        }
    }

    /// Puts `next`, laid out under what is drawn, after it: its marks, and its links and code
    /// blocks by the new places of their marks.
    fn follow(&mut self, next: Drawn) {
        let base = self.marks.len();
        self.links.extend(next.links.into_iter().map(|link| Linked {
            mark: link.mark + base,
            ..link
        }));
        self.codes.extend(next.codes.into_iter().map(|code| Code {
            words: code.words.start + base..code.words.end + base,
            knob: code.knob.map(|knob| knob + base),
            ..code
        }));
        self.marks.extend(next.marks);
        self.files.extend(next.files);
        self.waits |= next.waits;
        self.end = next.end;
    }
}

/// The code block `code` of `page`, laid out with its words at `places`: what its button
/// copies and what scrolls, and with it, when its lines reach past it, the knob of its bar.
fn code_block(
    page: &Page,
    code: CodePlaced,
    places: &[Option<usize>],
) -> Option<(Code, Option<(Mark, Frame)>)> {
    let source = match page.blocks.get(code.block).map(|block| &block.kind) {
        Some(BlockKind::Code { text, .. } | BlockKind::Html { text }) => text.clone(),
        _ => return None,
    };
    let words = places.get(code.words).copied().flatten()?;
    let knob = (code.over > 0.0).then(|| knob_mark(code_knob(code.ground, code.over, 0.0)));
    let code = Code {
        ground: code.ground,
        source,
        words: words..words + 1,
        shows: None,
        over: code.over,
        knob: None,
        waiting: code.waiting,
        diagram: code.diagram,
    };
    Some((code, knob))
}

/// The table `table` of `page`, laid out with its cells' words from `places` on, as a code
/// block is kept (`Code`): what its button copies and what scrolls, and with it, when its
/// columns reach past the part, the knob of its bar.
fn table_block(
    page: &Page,
    table: TablePlaced,
    places: &[Option<usize>],
) -> Option<(Code, Option<(Mark, Frame)>)> {
    let Some(BlockKind::Table { rows, .. }) = page.blocks.get(table.block).map(|block| &block.kind)
    else {
        return None;
    };
    // Every cell is drawn at rest, so they are as many marks in a row there as on the page.
    let first = places.get(table.words.start).copied().flatten()?;
    let code = Code {
        ground: table.ground,
        source: cells_copied(rows),
        words: first..first + table.words.len(),
        shows: Some(table.shows),
        over: table.over,
        knob: None,
        waiting: false,
        diagram: None,
    };
    let knob = (code.over > 0.0).then(|| knob_mark(code_knob(bar_ground(&code), code.over, 0.0)));
    Some((code, knob))
}

/// The Markdown `text` as blocks in a column `width` wide, the first `top` under its corner,
/// with `side` kept clear at either side of them. A code block whose lines reach past it has
/// the knob of the bar that scrolls them, drawn last, and so has a table whose columns do; the
/// two are kept together in the order they were said, so one keeps its place among them
/// while more is said after it. Its code shows as `opened` has it look: a
/// diagram drawn, unless the person asked for its source or its fence is still open, as the
/// agent's last words are while it writes them (`page::ends_in_open_fence`).
fn markdown(
    text: &str,
    (side, top): (f64, f64),
    width: f64,
    opened: &Opened,
    language: &str,
    measure: &mut Measure,
) -> Drawn {
    let mut blocks = 0_u32;
    let page = Page::shown(text, &mut || {
        blocks += 1;
        format!("said-{blocks}")
    });
    let writing = crate::page::ends_in_open_fence(text)
        .then(|| page.blocks.len().checked_sub(1))
        .flatten();
    let sheet = Sheet {
        title: &page.title,
        blocks: &page.blocks,
        segments: &page.segments,
        numbers: &page.numbers,
        read_only: false,
        language,
        colours: opened.looks.map(|looks| looks.palette),
        diagrams: opened.looks.map(|looks| looks.diagrams),
        sources: &opened.sources,
        writing,
    };
    // A picture in the words is not fetched or read: its words stand for it. A paragraph of
    // pictures on this computer was cut out first and is drawn as its pictures (`pieces`). A
    // player has nothing to play from, so its box is empty and its source shows as text.
    let layout = lay_out_shown_under(
        &sheet,
        (side, top),
        width,
        measure,
        &mut |block, segment| ImageShows::Missing(image_words(&page, block, segment)),
        &mut |_, top, side, _| PlayerPlaced {
            end: top,
            frame: frame(side, top, 0.0, 0.0),
            drawn: false,
        },
    );
    let placed = layout.codes.clone();
    let tables = layout.tables.clone();
    let end = layout.height;
    let AtRest {
        mut marks,
        links,
        places,
    } = at_rest(layout);
    let code_blocks = placed
        .into_iter()
        .filter_map(|code| Some((code.block, code_block(&page, code, &places)?)));
    let table_blocks = tables
        .into_iter()
        .filter_map(|table| Some((table.block, table_block(&page, table, &places)?)));
    let mut found: Vec<_> = code_blocks.chain(table_blocks).collect();
    found.sort_by_key(|(block, _)| *block);
    let mut codes = Vec::with_capacity(found.len());
    for (_, (code, knob)) in found {
        let knob = knob.map(|knob| {
            marks.push(knob);
            marks.len() - 1
        });
        codes.push(Code { knob, ..code });
    }
    Drawn {
        marks,
        links,
        codes,
        ..Drawn::at(end)
    }
}

/// What stands for the picture that is segment `segment` of `page`'s block `block`: its alt
/// text, or its address when it has none.
fn image_words(page: &Page, block: usize, segment: usize) -> String {
    let image = page
        .segments
        .get(block)
        .and_then(|segments| segments.get(segment)?.image.as_ref());
    match image {
        Some(image) if image.alt.is_empty() => image.src.clone(),
        Some(image) => image.alt.clone(),
        None => String::new(),
    }
}

/// The marks a page draws while nothing in it is typed in (`at_rest`), its links by their places
/// among those, and the place among those of each of the layout's marks that is one.
struct AtRest {
    marks: Vec<(Mark, Frame)>,
    links: Vec<Linked>,
    places: Vec<Option<usize>>,
}

/// The marks of `layout` a page draws while nothing in it is typed in.
fn at_rest(layout: Layout) -> AtRest {
    let mut marks = Vec::with_capacity(layout.marks.len());
    let mut places = Vec::with_capacity(layout.marks.len());
    for (mark, shown, bounds) in layout.marks {
        let rests = matches!(shown, Shown::Always | Shown::Resting(_));
        places.push(rests.then_some(marks.len()));
        if rests {
            marks.push((mark, bounds));
        }
    }
    let links = layout
        .links
        .into_iter()
        .filter_map(|link| {
            Some(Linked {
                mark: places[link.mark]?,
                ..link
            })
        })
        .collect();
    AtRest {
        marks,
        links,
        places,
    }
}

/// A step's line, its corner at (`x`, `top`). One too long for its `width` is cut.
fn step_line(text: String, (x, top): (f64, f64), width: f64) -> (Mark, Frame) {
    let (size, line) = STEP;
    let mark = Mark::Line {
        text,
        font: Font::sans(size, Font::REGULAR),
        color: Token::MutedForeground.into(),
        x,
        top,
        line_height: line,
        max_width: width,
    };
    (mark, frame(x, top, width, line))
}

/// What the agent did: one line that counts the steps and names the last; or, listed or
/// when there is only one, a line a step, with what a step holds under its line while that
/// shows, a picture it gave drawn there.
fn did(
    steps: &[String],
    opened: &Opened,
    width: f64,
    language: &str,
    measure: &mut Measure,
) -> Laid {
    let line = STEP.1;
    if !opened.listed && steps.len() > 1 {
        return Laid {
            marks: vec![step_line(folded(steps, language), (0.0, 0.0), width)],
            links: Vec::new(),
            steps: Vec::new(),
            codes: Vec::new(),
            answer: None,
            files: Vec::new(),
            verdict: None,
            waits: false,
            height: line + UNDER_STEPS,
        };
    }
    let mut drawn = Drawn::at(0.0);
    let mut stepped = Vec::with_capacity(steps.len());
    for (at, text) in steps.iter().enumerate() {
        let holds = opened.holds.get(&at);
        stepped.push(Stepped {
            mark: drawn.marks.len(),
            holds: holds.is_some(),
        });
        let line_of = step_line(text.clone(), (0.0, drawn.end), width);
        drawn.marks.push(line_of);
        drawn.end += line;
        if let Some(Some(held)) = holds {
            let under = (HELD_SIDE, drawn.end + HELD_OVER);
            drawn.follow(written(held, under, opened, (width, language), measure));
            drawn.end += HELD_UNDER;
        }
    }
    Laid {
        marks: drawn.marks,
        // A press on what a step holds opens a picture in it and nothing else.
        links: Vec::new(),
        steps: stepped,
        codes: drawn.codes,
        answer: None,
        files: drawn.files,
        verdict: None,
        waits: drawn.waits,
        height: drawn.end + UNDER_STEPS,
    }
}

/// The column a conversation is in, in a view `width` wide: its left edge and how wide it is.
pub fn column(width: f64) -> (f64, f64) {
    let across = (width - SIDE * 2.0).clamp(0.0, COLUMN_MOST);
    (((width - across) / 2.0).floor(), across)
}

/// Where the next thing is said, under a conversation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MessageBox {
    /// The box, from the view's top left corner.
    pub frame: Frame,
    /// Where its lines go: the top of the first and the room for those that show.
    pub words: Frame,
    /// Its type's size and its line.
    pub face: (f64, f64),
    /// The square at its left end, at its foot, of the button that lists what the box takes; and
    /// at its right end, of the one that says what is in it or stops the agent, while it has that
    /// one (`sending`).
    pub lists: Frame,
    pub says: Option<Frame>,
    /// The microphone's square left of that one, or at the right end, when the box has one.
    pub microphone: Option<Frame>,
    /// Where the words that say what the agent is set to go, left of those buttons (`options`).
    pub options: Frame,
    /// The rows of tiles over it that show what is attached, when something is.
    pub attached: Option<Frame>,
    /// The gap check's line between it and those, while the line shows (`gap`).
    pub gap: Option<Frame>,
    /// The tray over those, while agents the conversation's agent started work (ADR-0026).
    pub tray: Option<Frame>,
    /// The line under it, while a limit of the person's plan is nearly used up (`footer`).
    pub footer: Option<Frame>,
    /// The height left over it and what is over it for the conversation.
    pub over: f64,
}

impl MessageBox {
    /// The top of the box, or of what is over it: what lists something over the box ends
    /// above this.
    pub fn top(&self) -> f64 {
        let line = self.gap.map_or(self.frame.y, |gap| gap.y);
        let row = self.attached.map_or(line, |row| row.y);
        self.tray.map_or(row, |tray| tray.y)
    }

    /// The box with the gap check's line over it (`gap`), under the tiles of what is attached,
    /// which go up to make room: the line is about the words in the box, so it is next to
    /// them. The conversation ends over it.
    pub fn with_gap(self) -> Self {
        let y = (self.frame.y - GAP_OVER - GAP).max(0.0);
        let gap = frame(self.frame.x, y, self.frame.width, GAP);
        let attached = self.attached.map(|row| Frame {
            y: (y - TILES_UNDER - row.height).max(0.0),
            ..row
        });
        let over = attached.map_or(y, |row| row.y);
        Self {
            gap: Some(gap),
            attached,
            over: (over - MESSAGE_OVER).max(0.0),
            ..self
        }
    }

    /// The box with the tray of `lines` lines over it and over the tiles of what is attached,
    /// as wide as the box: the conversation ends over the tray. As it was with no lines.
    pub fn with_tray(self, lines: usize) -> Self {
        if lines == 0 {
            return self;
        }
        let height = agents::tray_height(lines);
        let y = (self.top() - TILES_UNDER - height).max(0.0);
        let tray = frame(self.frame.x, y, self.frame.width, height);
        Self {
            tray: Some(tray),
            over: (y - MESSAGE_OVER).max(0.0),
            ..self
        }
    }
}

/// How what is typed in a message box is set in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lines {
    /// On one line, between the box's buttons.
    #[default]
    Beside,
    /// In this many lines across the box, its buttons in a row under them: it did not fit on one
    /// line between them.
    Over(usize),
}

impl Lines {
    /// How a box sets words that go in so many lines at a width (`count`), where they are `wide`
    /// when set so: whether they fit between the buttons says which, so a box does not go back
    /// and forth between the two.
    pub fn of(wide: impl Fn(Self) -> f64, count: impl Fn(f64) -> usize) -> Self {
        if count(wide(Self::Beside)) <= 1 {
            return Self::Beside;
        }
        Self::Over(count(wide(Self::Over(1))))
    }
}

/// What a message box holds, which it is laid out for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Holds<'a> {
    pub lines: Lines,
    /// What is attached to what is typed.
    pub attached: &'a [Attached],
    /// It has a microphone.
    pub dictates: bool,
    /// It has the button that says what is in it or stops the agent (`sending`).
    pub says: bool,
    /// How wide the words are that say what the agent is set to (`options`); 0 with none.
    pub options: f64,
}

/// How far what is left of the button that says what is in a box goes as that button comes or goes.
pub const SAYS_MOVES: f64 = BUTTON + BUTTONS_APART;

/// How wide the words that say what the agent is set to may be in the message box of a view
/// `width` wide: what is typed keeps the room to be read in, and every button the box can have its
/// own, so the words are the same whichever it has.
pub fn options_room(width: f64, dictates: bool) -> f64 {
    let bare = message_box(
        width,
        0.0,
        Holds {
            dictates,
            says: true,
            ..Holds::default()
        },
    );
    (bare.words.width - WORDS_LEAST).max(0.0)
}

/// The message box of a view `width` × `height` that holds `holds`: as wide as the column, at
/// the bottom, as tall as its lines up to `MESSAGE_LINES_MOST`, with the tiles of what is
/// attached over it. One line is between its buttons; more are across it, over them.
pub fn message_box(width: f64, height: f64, holds: Holds) -> MessageBox {
    let (size, line) = BODY;
    let above = MESSAGE_IN;
    let (left, across) = column(width);
    let (count, under) = match holds.lines {
        Lines::Beside => (1, above),
        Lines::Over(count) => (count, LINES_UNDER + BUTTON + BUTTON_IN),
    };
    let tall = count.clamp(1, MESSAGE_LINES_MOST) as f64 * line;
    let top = (height - MESSAGE_UNDER - above - tall - under).max(0.0);
    let rows = tiles(holds.attached, across)
        .last()
        .map(|tile| tile.y + tile.height);
    let attached = rows.map(|rows| {
        let row = (top - TILES_UNDER - rows).max(0.0);
        frame(left, row, across, rows)
    });
    let over = attached.map_or(top, |row| row.y);
    let bottom = top + above + tall + under;
    let row = bottom - BUTTON_IN - BUTTON;
    let lists = frame(left + BUTTON_IN, row, BUTTON, BUTTON);
    // From the right end, each where the one before it leaves off.
    let mut end = left + across - BUTTON_IN;
    let mut take = |wide: f64| {
        let taken = frame(end - wide, row, wide, BUTTON);
        end = taken.x - BUTTONS_APART;
        taken
    };
    let says = holds.says.then(|| take(BUTTON));
    let microphone = holds.dictates.then(|| take(BUTTON));
    let options = match holds.options > 0.0 {
        true => take(holds.options),
        false => frame(end + BUTTONS_APART, row, 0.0, BUTTON),
    };
    let (from, to) = match holds.lines {
        // Between the buttons either side of them.
        Lines::Beside => (
            lists.x + lists.width + BUTTON_BESIDE,
            options.x - BUTTON_BESIDE,
        ),
        // In line with the plus under them.
        Lines::Over(_) => {
            let within = BUTTON_IN + (BUTTON - LISTS_MARK) / 2.0;
            (left + within, left + across - within)
        }
    };
    MessageBox {
        frame: frame(left, top, across, bottom - top),
        words: frame(from, top + above, (to - from).max(0.0), tall),
        face: (size, line),
        lists,
        says,
        microphone,
        options,
        attached,
        gap: None,
        tray: None,
        footer: None,
        over: (over - MESSAGE_OVER).max(0.0),
    }
}

/// The message box (`message_box`) with the line under it that tells of a limit nearly used up
/// (`footer`): the box and what is over it are higher by the room the line takes of what was
/// under the box.
pub fn message_box_over_footer(width: f64, height: f64, holds: Holds) -> MessageBox {
    let room = super::footer::OVER + super::footer::LINE + super::footer::UNDER;
    let higher = (room - MESSAGE_UNDER).max(0.0);
    let message = message_box(width, height - higher, holds);
    let under = message.frame.y + message.frame.height + super::footer::OVER;
    let line = frame(
        message.frame.x,
        under,
        message.frame.width,
        super::footer::LINE,
    );
    MessageBox {
        footer: Some(line),
        ..message
    }
}

/// What the gap check's line at `line` draws for `offer` (`gap::Offer`): from its left, at the
/// box's own mark and words, a ticked box, its words, the command in the code face on the
/// ground code has, and the words after it; at its right, the key that takes it in a key cap.
/// What has no room before the key cap where the line is narrow is cut short, or left out.
pub fn gap_line(
    offer: &super::gap::Offer,
    line: Frame,
    measure: &mut Measure,
) -> Vec<(Mark, Frame)> {
    let mut marks = vec![over_mark(Glyph::CheckSquare, line)];
    let key = key_cap(GAP_KEY, line, measure, &mut marks);
    let quiet = Font::sans(STEP.0, Font::REGULAR);
    let top = line.y + (GAP - STEP.1) / 2.0;
    let end = key.x - GAP_APART;
    let x = line.x + BUTTON_IN + BUTTON + BUTTON_BESIDE;
    let x = gap_words(&offer.lead, quiet, (x, top, end), measure, &mut marks);
    let x = gap_code(&offer.command, (x, top, end), measure, &mut marks);
    if let Some(tail) = &offer.tail {
        gap_words(tail, quiet, (x, top, end), measure, &mut marks);
    }
    marks
}

/// What the line over the box at `line` draws while something the person said is edited
/// (`OnScreen::edit`): from its left, at the box's own mark and words, a pencil and `words`,
/// which say what sending does; at its right, the key that ends the editing in a key cap.
/// Words with no room before the key cap where the line is narrow are cut short.
pub fn edit_line(words: &str, line: Frame, measure: &mut Measure) -> Vec<(Mark, Frame)> {
    let mut marks = vec![over_mark(Glyph::PencilSimple, line)];
    let key = key_cap(EDIT_KEY, line, measure, &mut marks);
    let quiet = Font::sans(STEP.0, Font::REGULAR);
    let top = line.y + (GAP - STEP.1) / 2.0;
    let x = line.x + BUTTON_IN + BUTTON + BUTTON_BESIDE;
    let end = key.x - GAP_APART;
    gap_words(words, quiet, (x, top, end), measure, &mut marks);
    marks
}

/// The mark a line over the box at `line` begins with: `icon`, over the box's own mark.
fn over_mark(icon: Glyph, line: Frame) -> (Mark, Frame) {
    let mark_x = line.x + BUTTON_IN + (BUTTON - GAP_GLYPH) / 2.0;
    let glyph = frame(
        mark_x,
        line.y + (GAP - GAP_GLYPH) / 2.0,
        GAP_GLYPH,
        GAP_GLYPH,
    );
    let mark = Mark::Glyph {
        frame: glyph,
        icon,
        color: Token::MutedForeground.into(),
    };
    (mark, glyph)
}

/// The most of `room` words may take on one line, leaving what a line set by `button_line`
/// takes past them.
fn words_room(room: f64) -> f64 {
    (room - 2.0).floor()
}

/// Pushes onto `marks` words of the gap check's line in `font`, their corner at (`x`, `top`),
/// cut short before `end`, unless there is no room for them: where what follows them begins.
fn gap_words(
    text: &str,
    font: Font,
    (x, top, end): (f64, f64, f64),
    measure: &mut Measure,
    marks: &mut Vec<(Mark, Frame)>,
) -> f64 {
    let wide = width_of(text, font, measure).min(words_room(end - x));
    if wide <= 0.0 {
        return end;
    }
    marks.push(button_line(
        text,
        font,
        Token::MutedForeground,
        (x, top),
        wide,
    ));
    x + wide + GAP_APART
}

/// Pushes onto `marks` the command of the gap check's line in the code face, on the ground
/// code has, its corner at (`x`, `top`) and cut short before `end`, unless there is no room
/// for it: where what follows it begins.
fn gap_code(
    command: &str,
    (x, top, end): (f64, f64, f64),
    measure: &mut Measure,
    marks: &mut Vec<(Mark, Frame)>,
) -> f64 {
    let code = Font::mono(STEP.0);
    let wide = width_of(command, code, measure).min(words_room(end - x - GAP_CODE_IN * 2.0));
    if wide <= 0.0 {
        return end;
    }
    let ground = frame(x, top - 1.0, wide + 1.0 + GAP_CODE_IN * 2.0, STEP.1 + 2.0);
    let ink = Ink::of(Token::Muted);
    let radius = GAP_RADIUS - 2.0;
    marks.push((
        Mark::Fill {
            frame: ground,
            radius,
            ink,
        },
        ground,
    ));
    let at = (x + GAP_CODE_IN, top);
    marks.push(button_line(command, code, Token::Foreground, at, wide));
    x + ground.width + GAP_APART
}

/// The key cap that names `key` at the right end of a line over the box at `line`, pushed
/// onto `marks`: its square.
fn key_cap(key: &str, line: Frame, measure: &mut Measure, marks: &mut Vec<(Mark, Frame)>) -> Frame {
    let (size, height) = GAP_KEY_TYPE;
    let font = Font::sans(size, Font::REGULAR);
    let wide = width_of(key, font, measure);
    let cap_wide = wide + GAP_KEY_IN * 2.0;
    let cap_tall = height + 2.0;
    let cap = frame(
        line.x + line.width - GAP_RIGHT_IN - cap_wide,
        line.y + (GAP - cap_tall) / 2.0,
        cap_wide,
        cap_tall,
    );
    let border = Ink {
        paint: Token::Foreground.into(),
        opacity: 0.1,
    };
    marks.push((
        Mark::Stroke {
            frame: cap,
            radius: GAP_RADIUS - 2.0,
            ink: border,
            width: 1.0,
        },
        cap,
    ));
    let words = Mark::Line {
        text: key.to_owned(),
        font,
        color: Token::MutedForeground.into(),
        x: cap.x + GAP_KEY_IN,
        top: cap.y + 1.0,
        line_height: height,
        max_width: wide.ceil() + 1.0,
    };
    marks.push((words, frame(cap.x + GAP_KEY_IN, cap.y + 1.0, wide, height)));
    cap
}

/// What is drawn in the button that lists what the box takes; and on the ground of the one
/// that says or stops, which fills its square, the arrow and the square that stands for
/// stopping.
const LISTS_MARK: f64 = 16.0;
const SAYS_ARROW: f64 = 14.0;
const STOPS_SQUARE: f64 = 10.0;

/// A square of `side` in the middle of `square`.
fn centred(square: Frame, side: f64) -> Frame {
    frame(
        square.x + (square.width - side) / 2.0,
        square.y + (square.height - side) / 2.0,
        side,
        side,
    )
}

/// Where the plus is drawn in the square of the button that lists what the box takes.
pub fn lists_mark(square: Frame) -> Frame {
    centred(square, LISTS_MARK)
}

/// Where the arrow is drawn on the button that says or stops while it says what is in the
/// box.
pub fn says_arrow(square: Frame) -> Frame {
    centred(square, SAYS_ARROW)
}

/// The square drawn on it while the button stops the agent.
pub fn stops_square(square: Frame) -> Frame {
    centred(square, STOPS_SQUARE)
}

/// A file attached to the next thing said, as its tile over the message box shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Attached {
    /// A picture the platform decodes, by its path: the tile shows the picture.
    Picture(String),
    /// Any other file, by its name: the tile names it.
    File(String),
}

impl Attached {
    /// How wide its tile is.
    fn width(&self) -> f64 {
        match self {
            Attached::Picture(_) => TILE,
            Attached::File(_) => TILE_FILE,
        }
    }
}

/// Where the tiles of what is `attached` go in rows `across` wide, in order, from the top
/// left corner of the first row: each where the last ended, or at the start of the next row
/// when it has no room there. Empty with nothing attached.
pub fn tiles(attached: &[Attached], across: f64) -> Vec<Frame> {
    let (mut x, mut y) = (0.0, 0.0);
    attached
        .iter()
        .map(|file| {
            let width = file.width().min(across);
            if x > 0.0 && x + width > across {
                (x, y) = (0.0, y + TILE + TILES_APART);
            }
            let tile = frame(x, y, width, TILE);
            x += width + TILES_APART;
            tile
        })
        .collect()
}

/// The tiles of the files `attached` to the next thing said, in rows `across` wide with
/// their top at `top`, from the column's left edge: their marks, and for each file in order
/// the square in its tile's top right corner that a press takes that file off by.
pub fn attached_row(
    attached: &[Attached],
    across: f64,
    top: f64,
) -> (Vec<(Mark, Frame)>, Vec<Frame>) {
    let mut marks = Vec::new();
    let offs = attached
        .iter()
        .zip(tiles(attached, across))
        .map(|(file, tile)| {
            let tile = frame(tile.x, tile.y + top, tile.width, tile.height);
            marks.extend(tile_marks(file, tile));
            let right = tile.x + tile.width;
            frame(right - OFF_PRESS, tile.y, OFF_PRESS, OFF_PRESS)
        })
        .collect();
    (marks, offs)
}

/// What the tile at `tile` draws for `file`: on its ground, the picture or the file's name,
/// and in its top right corner the mark that takes it off.
fn tile_marks(file: &Attached, tile: Frame) -> Vec<(Mark, Frame)> {
    let ground = Mark::Fill {
        frame: tile,
        radius: TILE_RADIUS,
        ink: Ink::of(Token::Muted),
    };
    let shown = match file {
        Attached::Picture(path) => {
            let picture = Mark::PictureAt {
                frame: tile,
                path: path.clone(),
                pixels: TILE_PIXELS,
                radius: TILE_RADIUS,
            };
            (picture, tile)
        }
        Attached::File(name) => {
            let (size, line) = STEP;
            let (x, top) = (tile.x + TILE_IN, tile.y + (TILE - line) / 2.0);
            let width = (tile.width - TILE_IN - OFF_RING - OFF_IN * 2.0).max(0.0);
            let words = Mark::Line {
                text: name.clone(),
                font: Font::sans(size, Font::REGULAR),
                color: Token::MutedForeground.into(),
                x,
                top,
                line_height: line,
                max_width: width,
            };
            (words, frame(x, top, width, line))
        }
    };
    let ring = frame(
        tile.x + tile.width - OFF_IN - OFF_RING,
        tile.y + OFF_IN,
        OFF_RING,
        OFF_RING,
    );
    let disc = centred(ring, OFF_DISC);
    let cross = Mark::Glyph {
        frame: disc,
        icon: Glyph::Close,
        color: Token::Background.into(),
    };
    vec![
        (ground, tile),
        shown,
        (
            Mark::Oval {
                frame: ring,
                ink: Ink::of(Token::Background),
            },
            ring,
        ),
        (
            Mark::Oval {
                frame: disc,
                ink: Ink::of(Token::Foreground),
            },
            disc,
        ),
        (cross, disc),
    ]
}

/// The line at the bottom of a column `width` wide in a view `height` tall that says what the
/// agent, at rest, `left` running in the background
/// (`sessions::jobs_words`), and how `full` its context is while that is nearly full (`Log::context_full`),
/// and the room it takes there; none while neither is so. The fullness stays in view until the
/// agent compacts its context, where the step that said it folds away with the steps around it.
/// That the agent works is the message box's to show (`kit::at_work`), not a line's.
pub fn status_line(
    width: f64,
    height: f64,
    (language, left, full): (&str, Option<&str>, Option<u64>),
) -> Option<((Mark, Frame), f64)> {
    let full = full.map(|percent| {
        let percent = percent.to_string();
        let words = [("percent", percent.as_str())];
        strings::format(language, strings::key::SESSIONS_AGENT_FULL, &words)
    });
    let text = match (left, full) {
        (None, None) => return None,
        (Some(left), None) => left.to_owned(),
        (None, Some(full)) => full,
        (Some(left), Some(full)) => strings::format(
            language,
            strings::key::SESSIONS_WORKING_AND_FULL,
            &[("working", left), ("full", &full)],
        ),
    };
    let (size, line) = STEP;
    let room = line + UNDER_STEPS;
    let top = height - room;
    let mark = Mark::Line {
        text,
        font: Font::sans(size, Font::REGULAR),
        color: Token::MutedForeground.into(),
        x: 0.0,
        top,
        line_height: line,
        max_width: width,
    };
    Some(((mark, frame(0.0, top, width, line)), room))
}

/// The one line that stands for `steps`: how many, and the last.
fn folded(steps: &[String], language: &str) -> String {
    let count = steps.len().to_string();
    let last = steps.last().map_or("", String::as_str);
    strings::format(
        language,
        strings::key::SESSIONS_STEPS,
        &[("count", &count), ("last", last)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::card::Run;
    use crate::text::typeset::measure;

    fn laid(part: &Part, open: bool) -> Laid {
        lay_out(part, &Opened::plainly(open), 600.0, "en", &mut measure)
    }

    /// The message box with `lines` lines typed in it: one beside its buttons, more over them.
    fn boxed(
        width: f64,
        height: f64,
        lines: usize,
        attached: &[Attached],
        dictates: bool,
    ) -> MessageBox {
        let lines = match lines {
            0 | 1 => Lines::Beside,
            more => Lines::Over(more),
        };
        let holds = Holds {
            lines,
            attached,
            dictates,
            says: true,
            options: 0.0,
        };
        message_box(width, height, holds)
    }

    fn words_of(laid: &Laid) -> Vec<&Words> {
        laid.marks
            .iter()
            .filter_map(|(mark, _)| match mark {
                Mark::PageWords(words) => Some(words),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn what_the_person_said_at_length_shows_how_it_begins_until_it_is_opened() {
        let lines = |laid: &Laid| -> Vec<String> {
            let line = |(mark, _): &(Mark, Frame)| match mark {
                Mark::Line { text, .. } => Some(text.clone()),
                _ => None,
            };
            laid.marks.iter().filter_map(line).collect()
        };
        let words = |laid: &Laid| -> usize {
            let length = |run: &Run| match run {
                Run::Words { text, .. } => text.len(),
                Run::Space { .. } => 0,
            };
            let runs = words_of(laid).into_iter().flat_map(|words| &words.runs);
            runs.map(length).sum()
        };
        let short = Part::You {
            text: "word ".repeat(ASKED_WHOLE_MOST / 5),
            pictures: Vec::new(),
        };
        let long = Part::You {
            text: "wörd ".repeat(ASKED_WHOLE_MOST),
            pictures: Vec::new(),
        };
        let shown = |part: &Part, whole: bool| {
            lay_out(part, &Opened::plainly(whole), 700.0, "en", &mut measure)
        };
        // Short enough, it is all there and nothing folds.
        assert!(lines(&shown(&short, false)).is_empty());
        // At length: how it begins, ended at a whole word, over the line that shows it all.
        let folded = shown(&long, false);
        assert_eq!(lines(&folded), ["Show all"]);
        assert!(words(&folded) <= ASKED_FOLDED + '…'.len_utf8());
        assert!(words(&folded) > ASKED_FOLDED / 2);
        let whole = shown(&long, true);
        assert_eq!(lines(&whole), ["Show less"]);
        assert!(words(&whole) > ASKED_WHOLE_MOST * 5);
        assert!(whole.height > folded.height * 4.0);
        // The line is under the bubble, inside the part.
        let (_, line) = folded.marks.last().expect("the line");
        let (_, bubble) = folded.marks[0];
        assert!(line.y >= bubble.y + bubble.height);
        assert!(line.y + line.height <= folded.height);
    }

    #[test]
    fn the_tray_goes_over_what_is_attached_and_the_conversation_ends_over_it() {
        let attached = [Attached::File("notes.md".to_owned())];
        let with = boxed(1000.0, 600.0, 1, &attached, false);
        assert_eq!(with.with_tray(0), with);
        let trayed = with.with_tray(3);
        let tray = trayed.tray.expect("a tray");
        let row = with.attached.expect("a row");
        assert_eq!((tray.x, tray.width), (with.frame.x, with.frame.width));
        assert_eq!(tray.y + tray.height + TILES_UNDER, row.y);
        assert_eq!(tray.height, agents::tray_height(3));
        assert_eq!((trayed.frame, trayed.attached), (with.frame, with.attached));
        // What lists something over the box, and the conversation, end over the tray.
        assert_eq!(trayed.top(), tray.y);
        assert_eq!(trayed.over, tray.y - MESSAGE_OVER);
        // With nothing attached, it is over the box itself.
        let plain = boxed(1000.0, 600.0, 1, &[], false).with_tray(1);
        let tray = plain.tray.expect("a tray");
        assert_eq!(tray.y + tray.height + TILES_UNDER, plain.frame.y);
    }

    #[test]
    fn the_gap_line_hugs_the_box_under_what_is_attached_and_the_tray() {
        let attached = [Attached::File("notes.md".to_owned())];
        let with = boxed(1000.0, 600.0, 1, &attached, true);
        let lined = with.with_gap();
        let line = lined.gap.expect("the line");
        // Nothing in the box moves.
        assert_eq!(
            (lined.frame, lined.words, lined.says),
            (with.frame, with.words, with.says)
        );
        assert_eq!(
            (line.x, line.width, line.height),
            (with.frame.x, with.frame.width, GAP)
        );
        assert_eq!(line.y + GAP + GAP_OVER, with.frame.y);
        // The tiles go up over it, the tray over them, and the conversation ends over all.
        let row = lined.attached.expect("a row");
        assert_eq!(row.height, with.attached.expect("a row").height);
        assert_eq!(row.y + row.height + TILES_UNDER, line.y);
        assert_eq!(lined.over, row.y - MESSAGE_OVER);
        let trayed = lined.with_tray(2);
        let tray = trayed.tray.expect("a tray");
        assert_eq!(tray.y + tray.height + TILES_UNDER, row.y);
        assert_eq!((trayed.top(), trayed.gap), (tray.y, Some(line)));
        // With nothing attached, what lists over the box and the conversation end over it.
        let bare = boxed(1000.0, 600.0, 1, &[], true).with_gap();
        let line = bare.gap.expect("the line");
        assert_eq!((bare.top(), bare.over), (line.y, line.y - MESSAGE_OVER));
    }

    #[test]
    fn what_was_asked_is_edited_from_a_button_at_its_left_and_a_line_over_the_box_says_so() {
        let asked = Part::You {
            text: "Sort the receipts".to_owned(),
            pictures: Vec::new(),
        };
        let laid = lay_out(&asked, &Opened::plainly(false), 600.0, "en", &mut measure);
        let bubble = laid.marks[0].1;
        // Left of the bubble, level with its first line.
        let square = edit_button(&laid).expect("a button");
        assert_eq!(square.x + square.width + EDIT_BESIDE, bubble.x);
        assert_eq!(square.y + square.height / 2.0, ASKED_IN.1 + BODY.1 / 2.0);
        // A bubble with no room at its left has none.
        let narrow = lay_out(&asked, &Opened::plainly(false), 100.0, "en", &mut measure);
        assert_eq!(edit_button(&narrow), None);

        // The line over the box: a pencil, the words where the box's begin, the key last.
        let boxed = boxed(1000.0, 600.0, 1, &[], true).with_gap();
        let line = boxed.gap.expect("the line");
        let marks = edit_line("Editing an earlier message.", line, &mut measure);
        let texts: Vec<(&str, f64)> = marks
            .iter()
            .filter_map(|(mark, frame)| match mark {
                Mark::Line { text, .. } => Some((text.as_str(), frame.x)),
                _ => None,
            })
            .collect();
        let [(key, key_x), (words, words_x)] = texts.as_slice() else {
            panic!("{texts:?}");
        };
        assert_eq!((*key, *words), (EDIT_KEY, "Editing an earlier message."));
        assert_eq!(*words_x, boxed.words.x);
        assert!(words_x < key_x);
        assert!(matches!(
            marks[0].0,
            Mark::Glyph {
                icon: Glyph::PencilSimple,
                ..
            }
        ));
    }

    #[test]
    fn the_gap_line_names_its_check_beside_the_box_s_words_with_its_key_at_its_end() {
        let offer = super::super::gap::Offer {
            lead: "Add a check:".to_owned(),
            command: "python3 bench.py".to_owned(),
            tail: Some("+ tests".to_owned()),
            adds: String::new(),
        };
        let boxed = boxed(1000.0, 600.0, 1, &[], true).with_gap();
        let line = boxed.gap.expect("the line");
        let marks = gap_line(&offer, line, &mut measure);
        let texts: Vec<(&str, f64)> = marks
            .iter()
            .filter_map(|(mark, frame)| match mark {
                Mark::Line { text, .. } => Some((text.as_str(), frame.x)),
                _ => None,
            })
            .collect();
        let at = |words: &str| {
            texts
                .iter()
                .find(|(text, _)| *text == words)
                .map(|(_, x)| *x)
        };
        // Its words begin where the box's do, then the command, the rest, and the key last.
        assert_eq!(at("Add a check:"), Some(boxed.words.x));
        let (lead, command) = (at("Add a check:").unwrap(), at("python3 bench.py").unwrap());
        let (tail, key) = (at("+ tests").unwrap(), at(GAP_KEY).unwrap());
        assert!(lead < command && command < tail && tail < key, "{texts:?}");
        assert!(marks.iter().any(|(mark, _)| matches!(
            mark,
            Mark::Glyph {
                icon: Glyph::CheckSquare,
                ..
            }
        )));
        let inside = |frame: &Frame| {
            frame.x >= line.x
                && frame.x + frame.width <= line.x + line.width + 0.5
                && frame.y >= line.y
                && frame.y + frame.height <= line.y + line.height
        };
        assert!(marks.iter().all(|(_, frame)| inside(frame)), "{marks:?}");
        // Narrow, the words are cut short before the key.
        let narrow = Frame {
            width: 220.0,
            ..line
        };
        let cut = gap_line(&offer, narrow, &mut measure);
        let key = cut
            .iter()
            .find(|(mark, _)| matches!(mark, Mark::Stroke { .. }))
            .expect("the key")
            .1;
        let words = cut
            .iter()
            .filter(|(mark, _)| matches!(mark, Mark::Line { text, .. } if text != GAP_KEY));
        assert!(
            words
                .into_iter()
                .all(|(_, frame)| frame.x + frame.width <= key.x),
            "{cut:?}"
        );
    }

    #[test]
    fn each_file_attached_is_a_tile_over_the_message_box_with_its_own_mark_to_take_it_off() {
        let plain = boxed(1000.0, 600.0, 1, &[], false);
        assert_eq!(plain.attached, None);
        let attached = [
            Attached::Picture("/shots/a.png".to_owned()),
            Attached::Picture("/shots/b.png".to_owned()),
            Attached::File("notes.md".to_owned()),
        ];
        let with = boxed(1000.0, 600.0, 1, &attached, false);
        assert_eq!(with.frame, plain.frame);
        let row = with.attached.expect("a row");
        assert_eq!(row.y + TILE + TILES_UNDER, with.frame.y);
        // The conversation, and what lists something over the box, end above the tiles.
        assert_eq!((with.top(), plain.top()), (row.y, plain.frame.y));
        assert_eq!(with.over, plain.over - TILE - TILES_UNDER);
        // Pictures are squares and a file is wider, side by side from the column's left.
        let placed = tiles(&attached, row.width);
        assert_eq!(placed[0], frame(0.0, 0.0, TILE, TILE));
        assert_eq!(placed[1], frame(TILE + TILES_APART, 0.0, TILE, TILE));
        assert_eq!(placed[2].x, (TILE + TILES_APART) * 2.0);
        assert_eq!(placed[2].width, TILE_FILE);
        let (marks, offs) = attached_row(&attached, row.width, row.y);
        // A picture shows itself; a file is named.
        let pictures: Vec<&str> = marks
            .iter()
            .filter_map(|(mark, _)| match mark {
                Mark::PictureAt { path, .. } => Some(path.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(pictures, ["/shots/a.png", "/shots/b.png"]);
        assert!(marks
            .iter()
            .any(|(mark, _)| matches!(mark, Mark::Line { text, .. } if text == "notes.md")));
        // One mark to take a file off for each, in its tile's top right corner.
        assert_eq!(offs.len(), 3);
        for (off, tile) in offs.iter().zip(&placed) {
            assert_eq!(off.y, row.y + tile.y);
            assert_eq!(off.x + off.width, tile.x + tile.width);
            assert!(off.x > tile.x);
        }
    }

    #[test]
    fn tiles_that_have_no_room_left_in_a_row_go_on_the_next() {
        let attached = vec![Attached::File("a.md".to_owned()); 3];
        let across = TILE_FILE * 2.0 + TILES_APART;
        let placed = tiles(&attached, across);
        assert_eq!(
            placed[1],
            frame(TILE_FILE + TILES_APART, 0.0, TILE_FILE, TILE)
        );
        assert_eq!(placed[2], frame(0.0, TILE + TILES_APART, TILE_FILE, TILE));
        // The box makes room for both rows.
        let width = across + SIDE * 2.0;
        let with = boxed(width, 600.0, 1, &attached, false);
        let row = with.attached.expect("a row");
        assert_eq!(row.height, TILE * 2.0 + TILES_APART);
        assert_eq!(row.y + row.height + TILES_UNDER, with.frame.y);
        // A file is never wider than the column.
        assert_eq!(tiles(&attached[..1], 100.0)[0].width, 100.0);
    }

    #[test]
    fn the_words_of_a_message_box_are_between_its_buttons() {
        let plain = boxed(1000.0, 600.0, 1, &[], false);
        let (right, bottom) = (
            plain.frame.x + plain.frame.width,
            plain.frame.y + plain.frame.height,
        );
        // One button at each end, as far from the box's bottom as from its side.
        assert_eq!(plain.lists, frame(148.0, bottom - 36.0, 28.0, 28.0));
        let says = plain.says.expect("a button to say it with");
        assert_eq!(says, frame(right - 36.0, bottom - 36.0, 28.0, 28.0));
        assert_eq!(plain.microphone, None);
        assert_eq!(plain.words.x, plain.lists.x + 28.0 + 6.0);
        assert_eq!(plain.words.x + plain.words.width, says.x - 6.0);
        // The microphone is left of the right one, and the words end before it. Nothing
        // else moves.
        let with = boxed(1000.0, 600.0, 1, &[], true);
        let square = with.microphone.expect("a microphone");
        assert_eq!((with.frame, with.over), (plain.frame, plain.over));
        assert_eq!((with.lists, with.says), (plain.lists, plain.says));
        assert_eq!(square, frame(says.x - 32.0, says.y, 28.0, 28.0));
        assert_eq!(with.words.x, plain.words.x);
        assert_eq!(with.words.x + with.words.width, square.x - 6.0);
        // In a taller box they stay at its foot, under the words.
        let tall = boxed(1000.0, 600.0, 3, &[], true);
        assert!(tall.words.y + tall.words.height <= tall.lists.y);
        let under = tall.frame.y + tall.frame.height - 8.0;
        let ends = [tall.says.expect("one"), tall.microphone.expect("one")];
        for square in ends.into_iter().chain([tall.lists]) {
            assert_eq!(square.y + square.height, under);
        }
    }

    #[test]
    fn with_nothing_to_say_the_microphone_is_at_the_box_s_end_and_the_rest_moves_up_to_it() {
        let holds = |says, dictates| Holds {
            says,
            dictates,
            options: 150.0,
            ..Holds::default()
        };
        let laid = |says, dictates| message_box(1000.0, 600.0, holds(says, dictates));
        let (rests, says) = (laid(false, true), laid(true, true));
        assert_eq!(rests.says, None);
        assert_eq!(rests.microphone, says.says, "where the button would be");
        assert_eq!(rests.options.x, says.options.x + SAYS_MOVES);
        assert_eq!(rests.words.x, says.words.x);
        assert_eq!(rests.words.width, says.words.width + SAYS_MOVES);
        assert_eq!((rests.frame, rests.lists), (says.frame, says.lists));
        // With no microphone either, what the agent is set to ends the box.
        let bare = laid(false, false);
        assert_eq!(
            bare.options.x + bare.options.width,
            bare.frame.x + bare.frame.width - BUTTON_IN
        );
        // What it is set to is cut the same with the button and without.
        assert_eq!(options_room(300.0, true), 0.0);
    }

    #[test]
    fn the_message_box_is_the_column_wide_and_grows_with_its_lines_to_a_most() {
        // A wide view: the column is its most, centred.
        assert_eq!(column(1000.0), (140.0, 720.0));
        // A narrow one: the room either side is kept.
        assert_eq!(column(400.0), (24.0, 352.0));
        let one = boxed(1000.0, 600.0, 1, &[], false);
        assert_eq!(one.frame, frame(140.0, 540.0, 720.0, 44.0));
        assert_eq!(one.words, frame(182.0, 550.0, 636.0, 24.0));
        assert_eq!(one.over, 532.0);
        // Nothing typed is one line, as one line typed is.
        assert_eq!(boxed(1000.0, 600.0, 0, &[], false), one);
        // More than one goes across the box, the buttons in a row under them, and each line
        // more makes it a line taller, upwards.
        let two = boxed(1000.0, 600.0, 2, &[], false);
        assert_eq!(two.frame, frame(140.0, 486.0, 720.0, 98.0));
        assert_eq!(two.words, frame(154.0, 496.0, 692.0, 48.0));
        let three = boxed(1000.0, 600.0, 3, &[], false);
        assert_eq!(three.frame, frame(140.0, 462.0, 720.0, 122.0));
        assert_eq!(three.words.height, 72.0);
        // What did not fit beside the buttons may fit on one line across the box.
        let over = Holds {
            lines: Lines::Over(1),
            says: true,
            ..Holds::default()
        };
        let over = message_box(1000.0, 600.0, over);
        assert_eq!((over.words.width, over.words.height), (692.0, 24.0));
        assert_eq!((over.says, over.lists), (one.says, one.lists));
        // Past the most, it stays as tall and its lines scroll.
        assert_eq!(
            boxed(1000.0, 600.0, 40, &[], false),
            boxed(1000.0, 600.0, 8, &[], false)
        );
        assert_eq!(boxed(1000.0, 600.0, 8, &[], false).words.height, 192.0);
    }

    #[test]
    fn words_are_on_one_line_between_the_buttons_or_across_the_box_over_them() {
        let holds = |lines| Holds {
            lines,
            says: true,
            options: 120.0,
            ..Holds::default()
        };
        let wide = |lines| message_box(1000.0, 600.0, holds(lines)).words.width;
        let (beside, across) = (wide(Lines::Beside), wide(Lines::Over(1)));
        assert!(across > beside + 150.0);
        // Words so long, set in lines as wide as there is room.
        let set = |long: f64| Lines::of(wide, |room| (long / room).ceil().max(1.0) as usize);
        assert_eq!(set(0.0), Lines::Beside);
        assert_eq!(set(beside), Lines::Beside);
        // Too long for between the buttons, they stay across the box though one line does there.
        assert_eq!(set(beside + 1.0), Lines::Over(1));
        assert_eq!(set(across + 1.0), Lines::Over(2));
        assert_eq!(set(across * 4.5), Lines::Over(5));
    }

    #[test]
    fn what_the_agent_is_set_to_is_in_the_box_between_the_words_and_the_buttons() {
        let holds = |lines| Holds {
            lines,
            dictates: true,
            says: true,
            options: 150.0,
            ..Holds::default()
        };
        let one = message_box(1000.0, 600.0, holds(Lines::Beside));
        let microphone = one.microphone.expect("one");
        assert_eq!(one.options.width, 150.0);
        assert_eq!(
            one.options.x + one.options.width,
            microphone.x - BUTTONS_APART
        );
        assert_eq!(one.words.x + one.words.width, one.options.x - BUTTON_BESIDE);
        assert_eq!((one.options.y, one.options.height), (one.lists.y, BUTTON));
        // The box is no taller for them, and they stay where they are as lines are added.
        assert_eq!(one.frame, boxed(1000.0, 600.0, 1, &[], true).frame);
        let more = message_box(1000.0, 600.0, holds(Lines::Over(3)));
        assert_eq!(more.options, one.options);
        assert_eq!(more.words, boxed(1000.0, 600.0, 3, &[], true).words);
        // What is typed keeps its room, and a narrow view leaves them none.
        let room = options_room(1000.0, true);
        let full = Holds {
            options: room,
            ..holds(Lines::Beside)
        };
        let words = message_box(1000.0, 600.0, full).words.width;
        assert!((words - WORDS_LEAST).abs() <= BUTTON_BESIDE, "{words}");
        assert_eq!(options_room(300.0, true), 0.0);
    }

    #[test]
    fn what_was_asked_is_in_a_bubble_at_the_right_as_wide_as_its_longest_line() {
        let short = laid(
            &Part::You {
                text: "Sort the receipts".to_owned(),
                pictures: Vec::new(),
            },
            false,
        );
        let (Mark::Fill { frame: bubble, .. }, _) = &short.marks[0] else {
            panic!("the bubble is drawn first, under its words")
        };
        let words = words_of(&short)[0];
        // One line of words, with the bubble's room around them, ending at the column's right.
        assert_eq!(bubble.x + bubble.width, 600.0);
        assert_eq!((words.x, words.top), (bubble.x + 12.0, 8.0));
        assert_eq!(bubble.height, 24.0 + 16.0);
        assert!(bubble.width < 200.0, "no wider than its words: {bubble:?}");
        assert_eq!(short.height, bubble.height + UNDER);

        // Long words wrap inside four fifths of the column, and a line end they hold is kept.
        let long = laid(
            &Part::You {
                text: format!("{}\nand one more line", "Sort every receipt. ".repeat(12)),
                pictures: Vec::new(),
            },
            false,
        );
        let (Mark::Fill { frame: bubble, .. }, _) = &long.marks[0] else {
            panic!("the bubble")
        };
        assert!(bubble.width <= 480.0 && bubble.width > 400.0, "{bubble:?}");
        assert!(bubble.height >= 3.0 * 24.0 + 16.0, "{bubble:?}");
    }

    #[test]
    fn the_last_the_agent_said_in_a_turn_has_a_row_under_it_for_copying_the_answer() {
        let words = Part::Said {
            text: "All done.".to_owned(),
        };
        let plain = laid(&words, false);
        let opened = Opened {
            answer: true,
            ..Opened::plainly(false)
        };
        let answered = lay_out(&words, &opened, 600.0, "en", &mut measure);
        let square = answered.answer.expect("a button");
        // At the column's left under the words, and the part taller by the row.
        let under_words = plain.height - UNDER;
        assert_eq!((square.x, square.y), (0.0, under_words));
        assert_eq!(answered.height, under_words + COPY + ANSWER_UNDER);
        assert_eq!(plain.answer, None);
        // What ends a turn: words of the agent's with nothing after them, or the person's.
        let you = Part::You {
            text: "Go".to_owned(),
            pictures: Vec::new(),
        };
        let did = Part::Did {
            steps: vec!["Read notes.md".to_owned()],
        };
        let parts = [you.clone(), words.clone(), did, words.clone(), you, words];
        let ends: Vec<bool> = (0..parts.len()).map(|at| ends_turn(&parts, at)).collect();
        assert_eq!(ends, [false, false, false, true, false, true]);
        // The button to the end is in the middle of the column, over the bottom given.
        let disc = latest_button(100.0, 600.0, 500.0);
        assert_eq!(disc.x + disc.width / 2.0, 400.0);
        assert_eq!(disc.y + disc.height, 500.0 - LATEST_UNDER);
        let mark = latest_mark(disc);
        assert!(mark.x > disc.x && mark.y > disc.y);
    }

    #[test]
    fn a_code_block_is_kept_with_its_source_and_its_copy_button_is_in_its_corner() {
        let part = Part::Said {
            text: "First:\n\n```\nlet a = 1;\n```\n\nThen:\n\n```rust\nfn main() {}\n```"
                .to_owned(),
        };
        let said = laid(&part, false);
        let sources: Vec<&str> = said.codes.iter().map(|code| code.source.as_str()).collect();
        assert_eq!(sources, ["let a = 1;", "fn main() {}"]);
        // Each ground is the code's own fill, across the column, the second under the first.
        let (first, second) = (said.codes[0].ground, said.codes[1].ground);
        assert!(said
            .marks
            .iter()
            .any(|(mark, frame)| matches!(mark, Mark::Fill { .. }) && *frame == first));
        assert_eq!((first.x, first.width), (0.0, 600.0));
        assert!(second.y > first.y + first.height);
        // The button is inside the ground's top right corner, its mark inside the button.
        let button = copy_button(first);
        assert_eq!(button.x + button.width, first.x + first.width - COPY_IN);
        assert_eq!(button.y, first.y + COPY_IN);
        let mark = copy_mark(button);
        assert!(mark.x > button.x && mark.x + mark.width < button.x + button.width);
        // What the person asked shows as typed: it holds no code blocks.
        let asked = Part::You {
            text: "```\nnot code\n```".to_owned(),
            pictures: Vec::new(),
        };
        assert!(laid(&asked, false).codes.is_empty());
    }

    #[test]
    fn a_diagram_in_a_code_block_keeps_its_lines_whole_and_scrolls_across_them() {
        let wide = format!("+{}+", "-".repeat(120));
        let text = format!("```\n{wide}\n| a box |\n```\n\n```\nshort\n```");
        let mut said = laid(&Part::Said { text }, false);
        let (diagram, short) = (said.codes[0].clone(), said.codes[1].clone());
        let words = |said: &Laid, code: &Code| match &said.marks[code.words.start].0 {
            Mark::PageWords(words) => words.clone(),
            _ => panic!("a code block's words"),
        };
        // Its two lines stay two lines, cut at its ground, the longest reaching past it.
        let drawn = words(&said, &diagram);
        assert!(!drawn.wraps);
        assert_eq!(drawn.clip, Some(diagram.ground));
        assert!((diagram.ground.height - (2.0 * 20.15 + 24.0)).abs() < 1e-9);
        assert!(diagram.over > 0.0);
        // The bar along its bottom starts at its left, under its last line.
        let knob = |said: &Laid| match said.marks[diagram.knob.expect("a knob")].0 {
            Mark::Fill { frame, .. } => frame,
            _ => panic!("the knob is a fill"),
        };
        let ground = diagram.ground;
        assert_eq!(knob(&said).x, ground.x + KNOB_SIDE);
        assert!(knob(&said).y > drawn.top + 2.0 * 20.15);
        assert!(knob(&said).y + KNOB <= ground.y + ground.height - KNOB_UNDER + 1e-9);
        // One that fits is neither cut nor scrolled.
        assert_eq!((short.over, short.knob), (0.0, None));
        assert_eq!(words(&said, &short).clip, None);
        // Scrolled to its end, its words move left by as far as they reach, and the knob
        // ends at the bar's right.
        scroll_code(&mut said, 0, (0.0, diagram.over));
        assert_eq!(words(&said, &diagram).x, drawn.x - diagram.over);
        let end = knob(&said);
        assert!((end.x + end.width - (ground.x + ground.width - KNOB_SIDE)).abs() < 1e-9);
        assert_eq!(words(&said, &short).x, drawn.x, "the other block stays");
    }

    #[test]
    fn a_table_is_copied_as_cells_and_scrolls_across_when_its_columns_reach_past_the_part() {
        let heads: Vec<String> = (1..=12).map(|at| format!("Column {at}")).collect();
        let cells: Vec<String> = (1..=12).map(|at| format!("**value** {at}")).collect();
        let wide = format!(
            "| {} |\n|{}\n| {} |",
            heads.join(" | "),
            "---|".repeat(12),
            cells.join(" | ")
        );
        let text = format!(
            "```\nfirst\n```\n\n{wide}\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\nlast\n```"
        );
        let mut said = laid(&Part::Said { text }, false);
        // The code blocks and the tables are kept in the order they were said.
        let sources: Vec<&str> = said.codes.iter().map(|code| code.source.as_str()).collect();
        assert_eq!(sources[0], "first");
        assert_eq!(sources[2], "a\tb\n1\t2");
        assert_eq!(sources[3], "last");
        // What a table's button copies is its cells as they read, without their marks.
        assert!(sources[1].starts_with("Column 1\tColumn 2\t"));
        assert!(sources[1].ends_with("\nvalue 1\tvalue 2\tvalue 3\tvalue 4\tvalue 5\tvalue 6\tvalue 7\tvalue 8\tvalue 9\tvalue 10\tvalue 11\tvalue 12"));
        let (table, small) = (said.codes[1].clone(), said.codes[2].clone());
        let other = |said: &Laid| match &said.marks[small.words.start] {
            (Mark::PageWords(words), _) => words.x,
            _ => panic!("a cell's words"),
        };
        let stood = other(&said);
        let shows = table.shows.expect("a table shows its cells in a frame");
        assert_eq!(table.words.len(), 24);
        assert!(table.over > 0.0, "twelve columns reach past 600 pt");
        // One that fits has no bar and does not scroll.
        assert_eq!((small.over, small.knob, small.words.len()), (0.0, None, 4));
        let cell = |said: &Laid, at: usize| match &said.marks[table.words.start + at] {
            (Mark::PageWords(words), within) => (words.clone(), *within),
            _ => panic!("a cell's words"),
        };
        // Its last column is past what shows: cut to nothing, so it is not drawn or pressed.
        let (last, last_within) = cell(&said, 11);
        assert!(last_within.x >= shows.x + shows.width);
        assert_eq!(last.clip.map(|clip| clip.width), Some(0.0));
        let (first, first_within) = cell(&said, 0);
        assert_eq!(first.clip, Some(first_within));
        // The bar is under its rows, inside its ground.
        let knob = |said: &Laid| match said.marks[table.knob.expect("a knob")].0 {
            Mark::Fill { frame, .. } => frame,
            _ => panic!("the knob is a fill"),
        };
        assert!(knob(&said).y >= shows.y + shows.height);
        assert!(knob(&said).y + KNOB <= table.ground.y + table.ground.height);
        // Scrolled to its end, every cell has moved as far, the last one's end is where what
        // shows ends, and the first is cut to nothing in its turn.
        scroll_code(&mut said, 1, (0.0, table.over));
        let (moved, moved_within) = cell(&said, 11);
        assert_eq!(moved.x, last.x - table.over);
        assert_eq!(moved_within.x, last_within.x - table.over);
        assert_eq!(moved.clip, Some(moved_within));
        assert!(moved_within.x + moved_within.width <= shows.x + shows.width);
        assert!(shows.x + shows.width - (moved_within.x + moved_within.width) <= 2.0 + 1.0);
        let (gone, _) = cell(&said, 0);
        assert_eq!(gone.x, first.x - table.over);
        assert_eq!(gone.clip.map(|clip| clip.width), Some(0.0));
        // The bar runs under the rows, not under the room for the button beside them.
        let end = knob(&said);
        assert!((end.x + end.width - (shows.x + shows.width - KNOB_SIDE)).abs() < 1e-9);
        // The cells are still read in their order: a row's from the left.
        let read = crate::sessions::conversation::select::read_words(&said);
        let from = read
            .iter()
            .position(|words| words == "Column 1")
            .expect("read");
        assert_eq!(read[from + 1], "Column 2");
        assert_eq!(read[from + 11], "Column 12");
        // The other table stayed.
        assert_eq!(other(&said), stood);
    }

    #[test]
    fn a_table_cell_shows_its_markdown_and_not_its_marks() {
        let said = laid(
            &Part::Said {
                text: "| Name | Rows |\n|---|---|\n| **Total** | `1,585` and [more](https://x.example) |\n"
                    .to_owned(),
            },
            false,
        );
        let runs: Vec<(&str, f64, bool)> = words_of(&said)
            .into_iter()
            .flat_map(|words| &words.runs)
            .filter_map(|run| match run {
                Run::Words { text, style } => {
                    Some((text.as_str(), style.font.weight, style.font.mono))
                }
                Run::Space { .. } => None,
            })
            .collect();
        assert!(runs.contains(&("Total", Font::SEMIBOLD, false)), "{runs:?}");
        assert!(runs.iter().any(|(text, _, mono)| *text == "1,585" && *mono));
        assert!(runs.iter().all(|(text, _, _)| !text.contains("**")));
        assert!(runs.iter().all(|(text, _, _)| !text.contains('`')));
        // Its link is pressed as a paragraph's is.
        assert_eq!(said.links.len(), 1);
        assert_eq!(said.links[0].href, "https://x.example");
        let (Mark::PageWords(linked), _) = &said.marks[said.links[0].mark] else {
            panic!("a link's mark is words")
        };
        let Run::Words { text, .. } = &linked.runs[said.links[0].run] else {
            panic!("a link's run is words")
        };
        assert_eq!(text, "more");
    }

    #[test]
    fn what_was_said_is_its_markdown_laid_out_across_the_column_with_its_links() {
        let said = laid(
            &Part::Said {
                text: "## Done\n\nSee [the docs](https://docs.example).\n\n- one\n- two\n\n\
                       | File | Lines |\n|---|---|\n| a.rs | 12 |\n"
                    .to_owned(),
            },
            false,
        );
        // The heading it opens with is drawn, from the top, and nothing is outside the column.
        let words = words_of(&said);
        let Run::Words { text, .. } = &words[0].runs[0] else {
            panic!("the heading's words")
        };
        assert_eq!((text.as_str(), words[0].top), ("Done", 1.0));
        assert!(said
            .marks
            .iter()
            .all(|(_, bounds)| bounds.x >= 0.0 && bounds.x + bounds.width <= 600.0 + 1.0));
        // Its link is known by the words that draw it.
        assert_eq!(said.links.len(), 1);
        let (Mark::PageWords(linked), _) = &said.marks[said.links[0].mark] else {
            panic!("a link's mark is words")
        };
        let Run::Words { text, .. } = &linked.runs[said.links[0].run] else {
            panic!("a link's run is words")
        };
        assert_eq!(
            (text.as_str(), said.links[0].href.as_str()),
            ("the docs", "https://docs.example")
        );
        // It is as tall as its blocks, with the room under it.
        let lowest = said
            .marks
            .iter()
            .map(|(_, bounds)| bounds.y + bounds.height)
            .fold(0.0, f64::max);
        assert!(said.height >= lowest + UNDER && said.height < lowest + UNDER + 12.0);
    }

    #[test]
    fn a_picture_in_what_was_said_is_its_words_and_no_file_is_looked_for() {
        let said = laid(
            &Part::Said {
                text: "Before ![a chart](chart.png) after ![](https://x.example/y.png)".to_owned(),
            },
            false,
        );
        let texts: Vec<&str> = words_of(&said)
            .into_iter()
            .flat_map(|words| &words.runs)
            .filter_map(|run| match run {
                Run::Words { text, .. } => Some(text.as_str()),
                Run::Space { .. } => None,
            })
            .collect();
        assert!(texts.contains(&"a chart"), "{texts:?}");
        assert!(texts.contains(&"https://x.example/y.png"), "{texts:?}");
        assert!(!said
            .marks
            .iter()
            .any(|(mark, _)| matches!(mark, Mark::Image { .. })));
    }

    /// A 40 × 20 and a 20 × 40 pixel PNG, for pictures said by a path.
    const WIDE_PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 40, 0, 0, 0, 20, 8,
        2, 0, 0, 0, 112, 36, 232, 236, 0, 0, 0, 36, 73, 68, 65, 84, 120, 218, 99, 8, 168, 56, 49,
        32, 136, 97, 212, 226, 81, 139, 71, 45, 30, 181, 120, 212, 226, 81, 139, 71, 45, 30, 181,
        120, 228, 88, 12, 0, 32, 160, 226, 61, 179, 109, 237, 208, 0, 0, 0, 0, 73, 69, 78, 68, 174,
        66, 96, 130,
    ];
    const TALL_PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 20, 0, 0, 0, 40, 8,
        2, 0, 0, 0, 113, 83, 77, 140, 0, 0, 0, 36, 73, 68, 65, 84, 120, 218, 99, 8, 168, 56, 65,
        54, 98, 24, 213, 60, 170, 121, 84, 243, 168, 230, 81, 205, 163, 154, 71, 53, 143, 106, 30,
        213, 76, 46, 2, 0, 247, 132, 226, 61, 235, 163, 61, 242, 0, 0, 0, 0, 73, 69, 78, 68, 174,
        66, 96, 130,
    ];

    fn pictures_in(laid: &Laid) -> Vec<(String, Frame)> {
        laid.marks
            .iter()
            .filter_map(|(mark, _)| match mark {
                Mark::PictureAt { path, frame, .. } => Some((path.clone(), *frame)),
                _ => None,
            })
            .collect()
    }

    fn lines_in(laid: &Laid) -> Vec<&str> {
        laid.marks
            .iter()
            .filter_map(|(mark, _)| match mark {
                Mark::Line { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The top of the words that hold `word`.
    fn top_of(laid: &Laid, word: &str) -> f64 {
        words_of(laid)
            .into_iter()
            .find(|words| {
                words.runs.iter().any(|run| match run {
                    Run::Words { text, .. } => text.contains(word),
                    Run::Space { .. } => false,
                })
            })
            .map(|words| words.top)
            .expect("the words")
    }

    fn texts_in(laid: &Laid) -> Vec<&str> {
        words_of(laid)
            .into_iter()
            .flat_map(|words| &words.runs)
            .filter_map(|run| match run {
                Run::Words { text, .. } => Some(text.as_str()),
                Run::Space { .. } => None,
            })
            .collect()
    }

    /// `path` as an agent writes it in Markdown, with `/` between its parts: Markdown takes a `\`
    /// before punctuation (Windows' `…\Temp\.tmp…`) for an escape, and Windows reads `/` too.
    fn written(path: &std::path::Path) -> String {
        path.display().to_string().replace('\\', "/")
    }

    #[test]
    fn a_paragraph_of_pictures_here_stands_side_by_side_where_it_was_said() {
        let folder = tempfile::tempdir().expect("folder");
        let before = folder.path().join("tabs before.png");
        let after = folder.path().join("tabs-after.png");
        std::fs::write(&before, WIDE_PNG).expect("before");
        std::fs::write(&after, TALL_PNG).expect("after");
        let text = format!(
            "The long names fade now.\n\n![Before](<{}>) ![After]({})\n\nChecked: 9 tests.",
            written(&before),
            written(&after)
        );
        let last = Opened {
            answer: true,
            ..Opened::plainly(false)
        };
        let said = lay_out(&Part::Said { text }, &last, 600.0, "en", &mut measure);
        let pictures = pictures_in(&said);
        // Compared part by part, so `/` and `\` between them are the same path on Windows.
        let paths: Vec<&std::path::Path> = pictures
            .iter()
            .map(|(path, _)| std::path::Path::new(path.as_str()))
            .collect();
        assert_eq!(paths, [before.as_path(), after.as_path()]);
        let (first, second) = (pictures[0].1, pictures[1].1);
        // Each at its own shape, the one before beside the one after.
        assert_eq!((first.width, first.height), (40.0, 20.0));
        assert_eq!((second.width, second.height), (20.0, 40.0));
        assert_eq!(first.y, second.y);
        assert_eq!(first.x, 0.0);
        assert_eq!(second.x, (600.0 - PICTURES_APART) / 2.0 + PICTURES_APART);
        // Between the words said before and after them, which no longer hold their words.
        let texts = texts_in(&said).join(" ");
        assert!(
            !texts.contains("Before") && !texts.contains("After"),
            "{texts}"
        );
        let names = top_of(&said, "names");
        let tests = top_of(&said, "tests.");
        let captions = second.y + second.height + CAPTION_OVER + STEP.1;
        assert!(names < first.y, "{names} {first:?}");
        // The next words start just past the room under the pictures, inside their first line.
        let gap = tests - captions;
        assert!(
            gap >= PICTURES_OVER && gap < PICTURES_OVER + BODY.1,
            "{gap}"
        );
        // Their words are under each, and the answer's row under the last words.
        assert_eq!(lines_in(&said), ["Before", "After"]);
        assert!(said.answer.expect("the answer's row").y > tests);
    }

    /// What the person asked, with the files at these `paths` sent as pictures.
    fn sent_with(text: &str, paths: &[&std::path::Path]) -> Part {
        let picture = |path: &&std::path::Path| Picture {
            path: path.display().to_string(),
            name: path
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned(),
        };
        Part::You {
            text: text.to_owned(),
            pictures: paths.iter().map(picture).collect(),
        }
    }

    #[test]
    fn pictures_the_person_sent_stand_over_their_words_at_the_right_and_open() {
        let folder = tempfile::tempdir().expect("folder");
        let (wide, tall) = (folder.path().join("a.png"), folder.path().join("b.png"));
        std::fs::write(&wide, WIDE_PNG).expect("wide");
        std::fs::write(&tall, TALL_PNG).expect("tall");
        let asked = sent_with("Why is this cut off?", &[&wide, &tall]);
        let shown = laid(&asked, false);
        let drawn = pictures_in(&shown);
        let (first, second) = (drawn[0].1, drawn[1].1);
        // The last of the row ends where the bubble does, each at its own shape and size.
        let mut across = [first, second];
        across.sort_by(|one, other| one.x.total_cmp(&other.x));
        assert_eq!((across[0].width, across[0].height), (40.0, 20.0));
        assert_eq!((across[1].width, across[1].height), (20.0, 40.0));
        assert_eq!(across[0].y, 20.0, "they stand on one line, over the bubble");
        assert_eq!(across[0].x + 40.0 + SENT_APART, across[1].x);
        assert_eq!(across[1].x + 20.0, 600.0);
        // The bubble is under them, first among the marks, and the words are in it.
        let (_, bubble) = shown.marks[0];
        assert_eq!(bubble.y, 40.0 + SENT_APART);
        assert_eq!(bubble.x + bubble.width, 600.0);
        assert_eq!(texts_in(&shown), ["Why is this cut off?"]);
        assert_eq!(shown.height, bubble.y + bubble.height + UNDER);
        let edit = edit_button(&shown).expect("room for the button");
        assert_eq!(
            edit.y + COPY / 2.0,
            bubble.y + ASKED_IN.1 + BODY.1 / 2.0,
            "the button is level with the words"
        );
        // A press on one opens its file; its name is nowhere, since it shows.
        for (path, frame) in &drawn {
            let on = (frame.x + 2.0, frame.y + 2.0);
            let pressed = crate::sessions::conversation::hit::target(&asked, &shown, on.0, on.1);
            assert_eq!(
                pressed,
                Some(crate::sessions::conversation::hit::Target::Opens(
                    path.clone()
                ))
            );
        }
    }

    #[test]
    fn pictures_sent_alone_have_no_bubble_and_one_that_is_gone_is_its_name() {
        let folder = tempfile::tempdir().expect("folder");
        let (here, gone) = (folder.path().join("a.png"), folder.path().join("gone.png"));
        std::fs::write(&here, WIDE_PNG).expect("here");
        let alone = laid(&sent_with("", &[&here]), false);
        assert_eq!(pictures_in(&alone).len(), 1);
        assert!(words_of(&alone).is_empty());
        assert_eq!(alone.height, 20.0 + UNDER);
        let both = laid(&sent_with("Look", &[&here, &gone]), false);
        assert_eq!(pictures_in(&both).len(), 1);
        assert_eq!(texts_in(&both), ["Look\n\ngone.png"]);
        let lost = laid(&sent_with("", &[&gone]), false);
        assert_eq!(texts_in(&lost), ["gone.png"]);
        assert_eq!(lost.marks[0].1.y, 0.0);
    }

    #[test]
    fn a_picture_sent_is_fitted_and_many_go_on_in_rows() {
        // A screenshot across a wide screen, and one of a phone: whole, and never enlarged.
        assert_eq!(fitted((2560, 1600), SENT_ALONE), (320.0, 200.0));
        assert_eq!(fitted((1200, 2400), SENT_ALONE), (100.0, 200.0));
        assert_eq!(fitted((40, 20), SENT_ALONE), (40.0, 20.0));
        // Several are as tall as each other, whatever their shapes.
        assert_eq!(fitted((2560, 1600), SENT_EACH), (192.0, 120.0));
        assert_eq!(fitted((1200, 2400), SENT_EACH), (60.0, 120.0));
        // A whole page's screenshot is no sliver, and one no wider than that is its own width.
        assert_eq!(fitted((1000, 20_000), SENT_ALONE), (SENT_LEAST, 200.0));
        assert_eq!(fitted((30, 6000), SENT_ALONE), (30.0, 200.0));
        // A phone's screenshot is whole, beside others too.
        let (wide, tall) = fitted((1179, 2556), SENT_EACH);
        assert!(tall == 120.0 && (wide - 55.4).abs() < 0.1, "{wide}");
        let folder = tempfile::tempdir().expect("folder");
        let shot = folder.path().join("a.png");
        std::fs::write(&shot, WIDE_PNG).expect("a picture");
        // 480 across a column of 600 hold ten of 40 and the room between them, not eleven.
        let shown = laid(&sent_with("", &[shot.as_path(); 11]), false);
        let mut rows: Vec<f64> = pictures_in(&shown).iter().map(|(_, at)| at.y).collect();
        rows.sort_by(f64::total_cmp);
        assert_eq!(rows[..10], [0.0; 10]);
        assert_eq!(rows[10], 20.0 + SENT_APART);
        // In a column with no room at all nothing is wider than it, and nothing fails.
        let part = sent_with("", &[&shot, &shot]);
        let narrow = lay_out(&part, &Opened::plainly(false), 10.0, "en", &mut measure);
        assert!(pictures_in(&narrow).iter().all(|(_, at)| at.width <= 8.0));
    }

    #[test]
    fn a_picture_a_step_gave_shows_under_its_line_and_opens() {
        use crate::sessions::conversation::hit::{target, Target};
        let folder = tempfile::tempdir().expect("folder");
        let shot = folder.path().join("a.png");
        std::fs::write(&shot, WIDE_PNG).expect("a picture");
        let steps = Part::Did {
            steps: vec!["Read a.png".to_owned(), "Run the sums".to_owned()],
        };
        let held = format!("```\nread\n```\n\n![]({})", written(&shot));
        let opened = Opened {
            holds: [(0, Some(held)), (1, Some("```\n41\n```".to_owned()))].into(),
            ..Opened::plainly(true)
        };
        let shown = lay_out(&steps, &opened, 600.0, "en", &mut measure);
        let (path, at) = pictures_in(&shown).remove(0);
        assert_eq!(at.x, HELD_SIDE);
        assert_eq!(
            target(&steps, &shown, at.x + 2.0, at.y + 2.0),
            Some(Target::Opens(path))
        );
        // The step after it is under it, and its code block is still its own.
        let (_, next) = shown.marks[shown.steps[1].mark];
        assert!(next.y >= at.y + at.height);
        assert_eq!(
            target(&steps, &shown, 4.0, next.y + 4.0),
            Some(Target::Step(1))
        );
        assert_eq!(shown.codes.len(), 2);
        assert_eq!(shown.codes[1].source, "41");
        assert!(shown.codes[1].ground.y > next.y);
        let of_code = &shown.marks[shown.codes[1].words.start].0;
        assert!(matches!(of_code, Mark::PageWords(_)));
    }

    #[test]
    fn a_picture_inside_a_sentence_stays_its_words() {
        let folder = tempfile::tempdir().expect("folder");
        let shot = folder.path().join("shot.png");
        std::fs::write(&shot, WIDE_PNG).expect("shot");
        let text = format!("See ![the shot]({}) for how it looks.", written(&shot));
        let said = laid(&Part::Said { text }, false);
        assert!(pictures_in(&said).is_empty());
        assert!(texts_in(&said).join(" ").contains("the shot"));
    }

    #[test]
    fn a_link_and_a_code_block_after_a_paragraph_of_pictures_keep_their_marks() {
        let folder = tempfile::tempdir().expect("folder");
        let shot = folder.path().join("shot.png");
        std::fs::write(&shot, WIDE_PNG).expect("shot");
        let text = format!(
            "![]({})\n\nSee [the plan](https://example.com).\n\n```sh\ncargo test\n```",
            written(&shot)
        );
        let said = laid(&Part::Said { text }, false);
        let link = said.links.first().expect("the link");
        assert!(matches!(said.marks[link.mark].0, Mark::PageWords(_)));
        let code = said.codes.first().expect("the code block");
        assert!(matches!(said.marks[code.words.start].0, Mark::PageWords(_)));
        assert!(code.ground.y > 20.0);
    }

    #[test]
    fn one_picture_alone_may_take_the_column() {
        let folder = tempfile::tempdir().expect("folder");
        let shot = folder.path().join("shot.png");
        std::fs::write(&shot, WIDE_PNG).expect("shot");
        let text = format!("![](file://{})", written(&shot));
        let said = laid(&Part::Said { text }, false);
        let pictures = pictures_in(&said);
        assert_eq!(pictures.len(), 1);
        // Nothing else was said, so it starts at the top; with no words, nothing is under it.
        assert_eq!((pictures[0].1.x, pictures[0].1.y), (0.0, 0.0));
        assert!(lines_in(&said).is_empty());
        assert_eq!(said.height, 20.0 + UNDER);
    }

    /// Another computer whose one picture, there at `/shots/After.png`, is here once it `came`.
    struct Elsewhere {
        here: PathBuf,
        came: std::sync::atomic::AtomicBool,
    }

    impl crate::terminal::Far for Elsewhere {
        fn input(&self, _: Vec<u8>) {}
        fn fit(&self, _: crate::terminal::cells::GridSize) {}
        fn leave(&self) {}

        fn read(&self, path: &std::path::Path) -> Option<PathBuf> {
            let came = self.came.load(std::sync::atomic::Ordering::Relaxed);
            let it = path == std::path::Path::new("/Users/ada/shots/After.png");
            (it && came).then(|| self.here.clone())
        }

        fn home(&self) -> Option<PathBuf> {
            Some(PathBuf::from("/Users/ada"))
        }
    }

    #[test]
    fn a_picture_of_another_computer_shows_once_it_is_here() {
        let folder = tempfile::tempdir().expect("folder");
        let here = folder.path().join("kept.png");
        std::fs::write(&here, WIDE_PNG).expect("its copy");
        let far = std::sync::Arc::new(Elsewhere {
            here: here.clone(),
            came: false.into(),
        });
        let opened = Opened {
            files: Files::of(far.clone()),
            ..Opened::plainly(false)
        };
        let said = Part::Said {
            text: "Done.\n\n![After](~/shots/After.png)".to_owned(),
        };
        let laid = || lay_out(&said, &opened, 600.0, "en", &mut measure);
        let before = laid();
        assert!(before.waits && pictures_in(&before).is_empty());
        assert!(texts_in(&before).join(" ").contains("After"));
        far.came.store(true, std::sync::atomic::Ordering::Relaxed);
        let after = laid();
        assert!(!after.waits);
        assert_eq!(std::path::Path::new(&pictures_in(&after)[0].0), here);
    }

    #[cfg(windows)]
    #[test]
    fn a_path_an_agent_wrote_to_another_computer_is_not_looked_at() {
        let on_a_share = |path: &str| is_on_a_share(Path::new(path));
        for share in [
            r"\\server\share\a.png",
            "//server/share/a.png",
            r"\\?\UNC\server\share\a.png",
            r"\\.\UNC\server\share\a.png",
            r"\??\UNC\server\share\a.png",
        ] {
            assert!(on_a_share(share), "{share}");
        }
        // The drive's own paths are whole ones, and another computer's begin with `/`.
        for here in [
            r"C:\a.png",
            r"\\?\C:\a.png",
            "C:/a.png",
            "/home/someone/a.png",
        ] {
            assert!(!on_a_share(here), "{here}");
        }
    }

    #[test]
    fn a_picture_at_a_path_to_no_picture_stays_its_words() {
        let folder = tempfile::tempdir().expect("folder");
        let notes = folder.path().join("notes.png");
        std::fs::write(&notes, b"not a picture").expect("notes");
        let text = format!(
            "See ![the shot](/no/such/shot.png) and ![the notes]({})",
            written(&notes)
        );
        let said = laid(&Part::Said { text }, false);
        assert!(pictures_in(&said).is_empty());
        let texts = texts_in(&said).join(" ");
        assert!(
            texts.contains("the shot") && texts.contains("the notes"),
            "{texts}"
        );
    }

    /// What the agent said: a sentence, then the pictures before and after a change at `before`
    /// and `after`, then what it checked.
    fn receipt(before: &std::path::Path, after: &std::path::Path) -> Part {
        Part::Said {
            text: format!(
                "The tabs fade now.\n\n![Before](<{}>) ![After](<{}>)\n\n**Checked:** 9 tests.",
                written(before),
                written(after)
            ),
        }
    }

    /// Laid out as the conversation's last part, the turn over, as it would wait on the person.
    fn awaiting(part: &Part) -> Laid {
        let opened = Opened {
            answer: true,
            awaits: true,
            ..Opened::plainly(false)
        };
        lay_out(part, &opened, 600.0, "en", &mut measure)
    }

    #[test]
    fn a_receipt_that_waits_on_the_person_has_approve_and_send_back_under_it() {
        let folder = tempfile::tempdir().expect("folder");
        let (before, after) = (folder.path().join("a.png"), folder.path().join("b.png"));
        std::fs::write(&before, WIDE_PNG).expect("before");
        std::fs::write(&after, TALL_PNG).expect("after");
        let part = receipt(&before, &after);
        let waits = awaiting(&part);
        let verdict = waits.verdict.expect("its buttons");
        let words = top_of(&waits, "tests.");
        // In a row under its last words, Approve first, each as tall as a control, with its key.
        assert!(verdict.approve.y > words, "{verdict:?}");
        assert_eq!(verdict.approve.y, verdict.send_back.y);
        assert_eq!((verdict.approve.x, verdict.approve.height), (0.0, VERDICT));
        assert_eq!(
            verdict.send_back.x,
            verdict.approve.x + verdict.approve.width + VERDICTS_APART
        );
        let lines = lines_in(&waits);
        for words in ["Approve", APPROVE_KEY, "Send back", SEND_BACK_KEY] {
            assert!(lines.contains(&words), "{lines:?}");
        }
        // Approve is filled with the call to action; Send back is outlined.
        assert!(waits.marks.iter().any(|(mark, frame)| matches!(mark,
            Mark::Fill { ink, .. } if *frame == verdict.approve && *ink == Ink::of(Token::Cta))));
        assert!(waits.marks.iter().any(|(mark, frame)| matches!(mark,
            Mark::Stroke { .. } if *frame == verdict.send_back)));
        // The button that copies the answer is right of them, in their row, and the part ends
        // under the row.
        let copy = waits.answer.expect("the answer's button");
        assert!(copy.x > verdict.send_back.x + verdict.send_back.width);
        assert!(copy.y > verdict.approve.y && copy.y + copy.height < verdict.approve.y + VERDICT);
        assert_eq!(waits.height, verdict.approve.y + VERDICT + ANSWER_UNDER);
        // Each button is pressed where it is drawn.
        let middle = |square: Frame| (square.x + square.width / 2.0, square.y + 4.0);
        let (x, y) = middle(verdict.approve);
        assert_eq!(
            verdict.at(x, y).map(|(judged, _)| judged),
            Some(Judgement::Approve)
        );
        let (x, y) = middle(verdict.send_back);
        assert_eq!(
            verdict.at(x, y).map(|(judged, _)| judged),
            Some(Judgement::SendBack)
        );
        assert_eq!(verdict.at(x, verdict.approve.y + VERDICT + 1.0), None);
        // A press finds them, and the pictures, before any words.
        use crate::sessions::conversation::hit::{target, Target};
        assert_eq!(
            target(&part, &waits, x, y),
            Some(Target::Judged(Judgement::SendBack))
        );
        let (shown, path) = waits.files[1].clone();
        let (x, y) = (shown.x + 2.0, shown.y + 2.0);
        assert_eq!(std::path::Path::new(&path), after.as_path());
        assert_eq!(target(&part, &waits, x, y), Some(Target::Opens(path)));
        // Not waiting, it is a receipt with no buttons, as part 1 drew it.
        let done = laid(&part, false);
        assert_eq!(done.verdict, None);
        assert_eq!(done.files.len(), 2);
    }

    #[test]
    fn words_with_no_picture_have_no_buttons_even_as_the_last_part() {
        let words = Part::Said {
            text: "All done: 9 tests pass.".to_owned(),
        };
        let waits = awaiting(&words);
        assert_eq!(waits.verdict, None);
        assert!(waits.files.is_empty());
        // As the last of a turn they are: the button that copies the answer at the left.
        assert_eq!(waits.answer.map(|square| square.x), Some(0.0));
    }

    #[test]
    fn a_picture_drawn_is_found_by_its_file_where_it_is_drawn() {
        let folder = tempfile::tempdir().expect("folder");
        let (before, after) = (folder.path().join("a.png"), folder.path().join("b.png"));
        std::fs::write(&before, WIDE_PNG).expect("before");
        std::fs::write(&after, TALL_PNG).expect("after");
        let said = laid(&receipt(&before, &after), false);
        let drawn = pictures_in(&said);
        let files: Vec<(String, Frame)> = said
            .files
            .iter()
            .map(|(frame, path)| (path.clone(), *frame))
            .collect();
        assert_eq!(files, drawn);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_film_named_among_pictures_plays_where_it_was_said_at_its_own_shape() {
        let folder = tempfile::tempdir().expect("folder");
        let (before, after) = (folder.path().join("a.png"), folder.path().join("after.mp4"));
        std::fs::write(&before, WIDE_PNG).expect("before");
        let mut film = crate::media::Recording::create(&after, (60, 40)).expect("a film");
        for frame in 0..4 {
            film.picture(&[90; 60 * 40 * 4], f64::from(frame) / 4.0)
                .expect("a picture");
        }
        film.finish(1.0).expect("the film");
        let said = laid(&receipt(&before, &after), false);
        let films: Vec<(&str, Frame, u32)> = said
            .marks
            .iter()
            .filter_map(|(mark, _)| match mark {
                Mark::FilmAt {
                    path,
                    frame,
                    pixels,
                    ..
                } => Some((path.as_str(), *frame, *pixels)),
                _ => None,
            })
            .collect();
        let after_path = after.to_string_lossy();
        assert_eq!(films.len(), 1, "{films:?}");
        let (path, shown, pixels) = films[0];
        assert_eq!((path, pixels), (after_path.as_ref(), FILM_PIXELS));
        // Beside the picture from before, at its own shape, its words under it.
        assert_eq!((shown.width, shown.height), (60.0, 40.0));
        assert_eq!(shown.x, (600.0 - PICTURES_APART) / 2.0 + PICTURES_APART);
        assert_eq!(lines_in(&said), ["Before", "After"]);
        assert_eq!(said.files.len(), 2);
        // A film's name with nothing playable in it stays its words.
        let broken = folder.path().join("broken.mp4");
        std::fs::write(&broken, b"not a film").expect("broken");
        let text = format!("![After](<{}>)", broken.display());
        let said = laid(&Part::Said { text }, false);
        assert!(said.files.is_empty());
        assert!(texts_in(&said).join(" ").contains("After"));
    }

    #[test]
    fn steps_are_one_line_that_counts_them_until_they_are_opened() {
        let steps = |count: usize| Part::Did {
            steps: (1..=count).map(|step| format!("Step {step}")).collect(),
        };
        let line = |laid: &Laid, row: usize| match &laid.marks[row].0 {
            Mark::Line { text, top, .. } => (text.clone(), *top),
            other => panic!("a step is a line: {other:?}"),
        };
        let folded = laid(&steps(3), false);
        assert_eq!(folded.marks.len(), 1);
        assert_eq!(line(&folded, 0), ("3 steps · Step 3".to_owned(), 0.0));
        assert_eq!(folded.height, 20.0 + UNDER_STEPS);
        // Opened, each step has its line.
        let open = laid(&steps(3), true);
        assert_eq!(open.marks.len(), 3);
        assert_eq!(line(&open, 2), ("Step 3".to_owned(), 40.0));
        assert_eq!(open.height, 60.0 + UNDER_STEPS);
        // One step is itself either way.
        assert_eq!(laid(&steps(1), false), laid(&steps(1), true));
        assert_eq!(line(&laid(&steps(1), false), 0).0, "Step 1");
    }
}
