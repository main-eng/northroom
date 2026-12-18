//! What a conversation's parts draw (ADR-0001): each part as marks from its own top left
//! corner, in a column as wide as it is given. What the person asked is in a bubble at the
//! right, what the agent said is its Markdown laid out as a page lays out blocks
//! (`page::layout::lay_out_shown`), and what it did between is a line, or a line a step once
//! opened. Under them, where the next thing is said: the message box (`message_box`).

mod agents;

pub use agents::{titled, tray, tray_lines, tray_row_at, OnTray, Tray, TRAY_LINGERS};

use crate::board::card::{plain, Font, Ink, Mark, Measure, Words};
use crate::board::Frame;
use crate::glyph::Glyph;
use crate::page::layout::{lay_out_shown_under, Layout, Linked, PlayerPlaced, Sheet, Shown};
use crate::page::media::ImageShows;
use crate::page::{BlockKind, Page};
use crate::sessions::history::Part;
use crate::strings;
use crate::theme::Token;
use std::collections::BTreeMap;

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
/// and below its words, and the room under it and over it.
const MESSAGE_LINES_MOST: usize = 8;
const MESSAGE_IN: f64 = 10.0;
const MESSAGE_UNDER: f64 = 16.0;
const MESSAGE_OVER: f64 = 8.0;
/// The buttons in the box, at its last line: the one at its left that lists what the box
/// takes, the one at its right that says what is in it or stops the agent, and left of that
/// the microphone, where what is said is put in the box (ADR-0022). The square a press on is
/// a button's own, how far the outer ones are from the box's edges and its bottom, the room
/// between two, and the room between a button and the words.
const BUTTON: f64 = 28.0;
const BUTTON_IN: f64 = 8.0;
const BUTTONS_APART: f64 = 4.0;
const BUTTON_BESIDE: f64 = 6.0;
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
    /// Its height, the room under it before the next part included.
    pub height: f64,
}

/// A code block in a part: its ground, from the part's corner, and its source as written,
/// which the button in the ground's corner copies (`copy_button`). Its lines are kept whole, as
/// a diagram drawn in text needs them: `over` is how far the longest reaches past the block,
/// which it scrolls across that far (`View::scroll_code`), with `words` the mark that draws them
/// and `knob` the mark of the bar that shows how far it is (`code_knob`), by their places in
/// `Laid::marks`. `over` is 0 and there is no knob when every line fits.
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub ground: Frame,
    pub source: String,
    pub words: usize,
    pub over: f64,
    pub knob: Option<usize>,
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
/// its knob move, and nothing else is laid out again.
pub fn scroll_code(laid: &mut Laid, code: usize, (was, across): (f64, f64)) {
    let Some(found) = laid.codes.get(code) else {
        return;
    };
    let (words, knob, ground, over) = (found.words, found.knob, found.ground, found.over);
    if let Some((Mark::PageWords(set), bounds)) = laid.marks.get_mut(words) {
        set.x -= across - was;
        bounds.x -= across - was;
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

/// Where the mark is drawn in that button's square, or in the square of the button that
/// copies an answer.
pub fn copy_mark(square: Frame) -> Frame {
    centred(square, COPY_MARK)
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
}

impl Opened {
    /// Steps with nothing under their lines, `listed` or as one line.
    pub fn plainly(listed: bool) -> Self {
        Self {
            listed,
            holds: BTreeMap::new(),
            answer: false,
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
        Part::You { text } => asked(text, opened.listed, (width, language), measure),
        Part::Said { text } => said(text, opened.answer, (width, language), measure),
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

/// What the person asked, as they typed it: in a bubble as wide as its longest line, at the
/// column's right. Said at length, it is how it begins unless it shows `whole`, over a line
/// a press on changes that.
fn asked(text: &str, whole: bool, (width, language): (f64, &str), measure: &mut Measure) -> Laid {
    let folds = text.len() > ASKED_WHOLE_MOST;
    let begins = (folds && !whole).then(|| beginning(text));
    let text = begins.as_deref().unwrap_or(text);
    let (size, line) = BODY;
    let (side, above) = ASKED_IN;
    let font = Font::sans(size, Font::REGULAR);
    let most = (width * ASKED_SHARE - side * 2.0).max(0.0);
    let mut words = Words {
        x: 0.0,
        top: above,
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
        0.0,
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
    let mut height = bubble.height;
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
    Laid {
        marks,
        links: Vec::new(),
        steps: Vec::new(),
        codes: Vec::new(),
        answer: None,
        height: height + UNDER,
    }
}

/// What the agent said: its Markdown as blocks, across the column. The last it said in a turn
/// has the row under it with the button that copies the `answer`.
fn said(text: &str, answer: bool, (width, language): (f64, &str), measure: &mut Measure) -> Laid {
    let Drawn {
        marks,
        links,
        codes,
        end: words,
    } = markdown(text, (0.0, 0.0), width, language, measure);
    let (answer, height) = match answer {
        true => (
            Some(frame(0.0, words, COPY, COPY)),
            words + COPY + ANSWER_UNDER,
        ),
        false => (None, words + UNDER),
    };
    Laid {
        marks,
        links,
        steps: Vec::new(),
        codes,
        answer,
        height,
    }
}

/// Markdown laid out as it is drawn at rest: its marks, its links among them, its code blocks,
/// and where its last block ends.
struct Drawn {
    marks: Vec<(Mark, Frame)>,
    links: Vec<Linked>,
    codes: Vec<Code>,
    end: f64,
}

/// The Markdown `text` as blocks in a column `width` wide, the first `top` under its corner,
/// with `side` kept clear at either side of them. A code block whose lines reach past it has
/// the knob of the bar that scrolls them, drawn last.
fn markdown(
    text: &str,
    (side, top): (f64, f64),
    width: f64,
    language: &str,
    measure: &mut Measure,
) -> Drawn {
    let mut blocks = 0_u32;
    let page = Page::shown(text, &mut || {
        blocks += 1;
        format!("said-{blocks}")
    });
    let sheet = Sheet {
        title: &page.title,
        blocks: &page.blocks,
        segments: &page.segments,
        numbers: &page.numbers,
        read_only: false,
        language,
    };
    // A picture is not fetched or read for a conversation: its words stand for it. A player has
    // nothing to play from, so its box is empty and its source shows as text.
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
    let end = layout.height;
    let AtRest {
        mut marks,
        links,
        places,
    } = at_rest(layout);
    let mut codes = Vec::with_capacity(placed.len());
    for code in placed {
        let source = match page.blocks.get(code.block).map(|block| &block.kind) {
            Some(BlockKind::Code { text, .. } | BlockKind::Html { text }) => text.clone(),
            _ => continue,
        };
        let Some(words) = places.get(code.words).copied().flatten() else {
            continue;
        };
        let knob = (code.over > 0.0).then(|| {
            marks.push(knob_mark(code_knob(code.ground, code.over, 0.0)));
            marks.len() - 1
        });
        codes.push(Code {
            ground: code.ground,
            source,
            words,
            over: code.over,
            knob,
        });
    }
    Drawn {
        marks,
        links,
        codes,
        end,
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
/// shows.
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
            height: line + UNDER_STEPS,
        };
    }
    let mut marks = Vec::with_capacity(steps.len());
    let mut stepped = Vec::with_capacity(steps.len());
    let mut codes = Vec::new();
    let mut top = 0.0;
    for (at, text) in steps.iter().enumerate() {
        let holds = opened.holds.get(&at);
        stepped.push(Stepped {
            mark: marks.len(),
            holds: holds.is_some(),
        });
        marks.push(step_line(text.clone(), (0.0, top), width));
        top += line;
        if let Some(Some(held)) = holds {
            let under = (HELD_SIDE, top + HELD_OVER);
            let drawn = markdown(held, under, width, language, measure);
            top = drawn.end + HELD_UNDER;
            // Its marks follow those before them: a code block's places move on with them.
            let before = marks.len();
            codes.extend(drawn.codes.into_iter().map(|code| Code {
                words: code.words + before,
                knob: code.knob.map(|knob| knob + before),
                ..code
            }));
            marks.extend(drawn.marks);
        }
    }
    Laid {
        marks,
        links: Vec::new(),
        steps: stepped,
        codes,
        answer: None,
        height: top + UNDER_STEPS,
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
    /// The square at its left end, at the last line, of the button that lists what the box
    /// takes; and at its right end, of the one that says what is in it or stops the agent.
    pub lists: Frame,
    pub says: Frame,
    /// The microphone's square left of that one, when the box has one.
    pub microphone: Option<Frame>,
    /// The rows of tiles over it that show what is attached, when something is.
    pub attached: Option<Frame>,
    /// The tray over those, while agents the conversation's agent started work (ADR-0026).
    pub tray: Option<Frame>,
    /// The height left over it and what is over it for the conversation.
    pub over: f64,
}

impl MessageBox {
    /// The top of the box, or of what is over it: what lists something over the box ends
    /// above this.
    pub fn top(&self) -> f64 {
        let row = self.attached.map_or(self.frame.y, |row| row.y);
        self.tray.map_or(row, |tray| tray.y)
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

/// The message box of a view `width` × `height` when what is typed in it is set in `lines`
/// lines: as wide as the column, at the bottom, as tall as its lines up to
/// `MESSAGE_LINES_MOST`; with the tiles of what is `attached` over it, and its words between
/// its buttons, the microphone among them when it has one (`dictates`).
pub fn message_box(
    width: f64,
    height: f64,
    lines: usize,
    attached: &[Attached],
    dictates: bool,
) -> MessageBox {
    let (size, line) = BODY;
    let above = MESSAGE_IN;
    let (left, across) = column(width);
    let tall = lines.clamp(1, MESSAGE_LINES_MOST) as f64 * line;
    let top = (height - MESSAGE_UNDER - tall - above * 2.0).max(0.0);
    let rows = tiles(attached, across)
        .last()
        .map(|tile| tile.y + tile.height);
    let attached = rows.map(|rows| {
        let row = (top - TILES_UNDER - rows).max(0.0);
        frame(left, row, across, rows)
    });
    let over = attached.map_or(top, |row| row.y);
    let bottom = top + tall + above * 2.0;
    let button = |x: f64| frame(x, bottom - BUTTON_IN - BUTTON, BUTTON, BUTTON);
    let lists = button(left + BUTTON_IN);
    let says = button(left + across - BUTTON_IN - BUTTON);
    let microphone = dictates.then(|| button(says.x - BUTTONS_APART - BUTTON));
    // The words are between the buttons either side of them.
    let from = lists.x + lists.width + BUTTON_BESIDE;
    let to = microphone.map_or(says.x, |square| square.x) - BUTTON_BESIDE;
    MessageBox {
        frame: frame(left, top, across, tall + above * 2.0),
        words: frame(from, top + above, (to - from).max(0.0), tall),
        face: (size, line),
        lists,
        says,
        microphone,
        attached,
        tray: None,
        over: (over - MESSAGE_OVER).max(0.0),
    }
}

/// What is drawn in the button that lists what the box takes; and in the one that says or
/// stops, the disc, the arrow on it, and the square that stands for stopping.
const LISTS_MARK: f64 = 16.0;
const SAYS_DISC: f64 = 24.0;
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

/// The disc drawn in the square of the button that says or stops.
pub fn says_disc(square: Frame) -> Frame {
    centred(square, SAYS_DISC)
}

/// Where the arrow is drawn on that disc while the button says what is in the box.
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

/// The line that says the agent is working, at the bottom of a column `width` wide in a view
/// `height` tall, and the room it takes there.
pub fn working_line(width: f64, height: f64, language: &str) -> ((Mark, Frame), f64) {
    let (size, line) = STEP;
    let room = line + UNDER_STEPS;
    let top = height - room;
    let mark = Mark::Line {
        text: strings::text(language, strings::key::TERMINAL_ACTIVITY_WORKING).to_owned(),
        font: Font::sans(size, Font::REGULAR),
        color: Token::MutedForeground.into(),
        x: 0.0,
        top,
        line_height: line,
        max_width: width,
    };
    ((mark, frame(0.0, top, width, line)), room)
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
        };
        let long = Part::You {
            text: "wörd ".repeat(ASKED_WHOLE_MOST),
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
        let with = message_box(1000.0, 600.0, 1, &attached, false);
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
        let plain = message_box(1000.0, 600.0, 1, &[], false).with_tray(1);
        let tray = plain.tray.expect("a tray");
        assert_eq!(tray.y + tray.height + TILES_UNDER, plain.frame.y);
    }

    #[test]
    fn each_file_attached_is_a_tile_over_the_message_box_with_its_own_mark_to_take_it_off() {
        let plain = message_box(1000.0, 600.0, 1, &[], false);
        assert_eq!(plain.attached, None);
        let attached = [
            Attached::Picture("/shots/a.png".to_owned()),
            Attached::Picture("/shots/b.png".to_owned()),
            Attached::File("notes.md".to_owned()),
        ];
        let with = message_box(1000.0, 600.0, 1, &attached, false);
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
        let with = message_box(width, 600.0, 1, &attached, false);
        let row = with.attached.expect("a row");
        assert_eq!(row.height, TILE * 2.0 + TILES_APART);
        assert_eq!(row.y + row.height + TILES_UNDER, with.frame.y);
        // A file is never wider than the column.
        assert_eq!(tiles(&attached[..1], 100.0)[0].width, 100.0);
    }

    #[test]
    fn the_words_of_a_message_box_are_between_its_buttons() {
        let plain = message_box(1000.0, 600.0, 1, &[], false);
        let (right, bottom) = (
            plain.frame.x + plain.frame.width,
            plain.frame.y + plain.frame.height,
        );
        // One button at each end, as far from the box's bottom as from its side.
        assert_eq!(plain.lists, frame(148.0, bottom - 36.0, 28.0, 28.0));
        assert_eq!(plain.says, frame(right - 36.0, bottom - 36.0, 28.0, 28.0));
        assert_eq!(plain.microphone, None);
        assert_eq!(plain.words.x, plain.lists.x + 28.0 + 6.0);
        assert_eq!(plain.words.x + plain.words.width, plain.says.x - 6.0);
        // The microphone is left of the right one, and the words end before it. Nothing
        // else moves.
        let with = message_box(1000.0, 600.0, 1, &[], true);
        let square = with.microphone.expect("a microphone");
        assert_eq!((with.frame, with.over), (plain.frame, plain.over));
        assert_eq!((with.lists, with.says), (plain.lists, plain.says));
        assert_eq!(square, frame(with.says.x - 32.0, with.says.y, 28.0, 28.0));
        assert_eq!(with.words.x, plain.words.x);
        assert_eq!(with.words.x + with.words.width, square.x - 6.0);
        // In a taller box they stay at the last line.
        let tall = message_box(1000.0, 600.0, 3, &[], true);
        let under = tall.frame.y + tall.frame.height - 8.0;
        for square in [tall.lists, tall.says, tall.microphone.expect("one")] {
            assert_eq!(square.y + square.height, under);
        }
    }

    #[test]
    fn the_message_box_is_the_column_wide_and_grows_with_its_lines_to_a_most() {
        // A wide view: the column is its most, centred.
        assert_eq!(column(1000.0), (140.0, 720.0));
        // A narrow one: the room either side is kept.
        assert_eq!(column(400.0), (24.0, 352.0));
        let one = message_box(1000.0, 600.0, 1, &[], false);
        assert_eq!(one.frame, frame(140.0, 540.0, 720.0, 44.0));
        assert_eq!(one.words, frame(182.0, 550.0, 636.0, 24.0));
        assert_eq!(one.over, 532.0);
        // Nothing typed is one line, as one line typed is.
        assert_eq!(message_box(1000.0, 600.0, 0, &[], false), one);
        // Each line more makes it a line taller, upwards.
        let three = message_box(1000.0, 600.0, 3, &[], false);
        assert_eq!(three.frame, frame(140.0, 492.0, 720.0, 92.0));
        assert_eq!(three.words.height, 72.0);
        // Past the most, it stays as tall and its lines scroll.
        assert_eq!(
            message_box(1000.0, 600.0, 40, &[], false),
            message_box(1000.0, 600.0, 8, &[], false)
        );
        assert_eq!(
            message_box(1000.0, 600.0, 8, &[], false).words.height,
            192.0
        );
    }

    #[test]
    fn what_was_asked_is_in_a_bubble_at_the_right_as_wide_as_its_longest_line() {
        let short = laid(
            &Part::You {
                text: "Sort the receipts".to_owned(),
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
        };
        assert!(laid(&asked, false).codes.is_empty());
    }

    #[test]
    fn a_diagram_in_a_code_block_keeps_its_lines_whole_and_scrolls_across_them() {
        let wide = format!("+{}+", "-".repeat(120));
        let text = format!("```\n{wide}\n| a box |\n```\n\n```\nshort\n```");
        let mut said = laid(&Part::Said { text }, false);
        let (diagram, short) = (said.codes[0].clone(), said.codes[1].clone());
        let words = |said: &Laid, code: &Code| match &said.marks[code.words].0 {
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
