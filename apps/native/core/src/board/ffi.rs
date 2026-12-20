//! Drawing types the boundary shares (ADR-0001): colours, points, styled text and the marks of
//! a page (`board::card`), and the layout of an opened 3D model's still (`nr_model_view`).
//! Text and shapes handed out are borrowed and stay valid until the next call that hands out
//! the same kind.

use crate::app;
use crate::board::card::{Font, Ink, Mark, Run, Words};
use crate::board::Frame;
use crate::ffi::{text_of, with_columns, NrRect, NrText};
use crate::highlight::Palette;
use crate::Relock;
use std::collections::HashMap;
use std::ffi::c_char;
use std::sync::Mutex;

const NO_TEXT: NrText = NrText {
    bytes: std::ptr::null(),
    length: 0,
};

pub(crate) fn rect(frame: Frame) -> NrRect {
    NrRect {
        x: frame.x,
        y: frame.y,
        width: frame.width,
        height: frame.height,
    }
}

fn frame(rect: NrRect) -> Frame {
    Frame {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    }
}

fn card_index(card: i64) -> Option<usize> {
    usize::try_from(card).ok()
}

// Cards.

/// A face at a size (`board::card::Font`): Inter at `weight`, or the monospace; `slanted` leans
/// the upright face 0.2 of its height forward; `tabular` sets its digits all one width.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NrCardFont {
    pub size: f64,
    pub weight: f64,
    pub mono: bool,
    pub slanted: bool,
    pub tabular: bool,
}

/// A stretch of a card's words. `color` and `underline` are theme colour names, drawn at
/// `opacity` and `underline_opacity` (`underline` empty for none). `strike` draws a line
/// through; `code` draws inline code's rounded ground behind. A `space` above 0 is empty room
/// that wide in place of words, set in `font`. `tracking` is room after each letter.
#[repr(C)]
pub struct NrCardRun {
    pub text: NrText,
    pub font: NrCardFont,
    pub color: NrText,
    pub opacity: f64,
    pub strike: bool,
    pub code: bool,
    pub underline: NrText,
    pub underline_opacity: f64,
    pub space: f64,
    pub tracking: f64,
}

/// Words set in lines from (`x`, `top`), each `line_height` tall with `line_font`'s height
/// centred in it (`board::card::Words`). `wraps` false keeps each line whole; its own line ends
/// still break. A tab is `tab_spaces` spaces of the first run's font (0: the platform's stops).
/// With `clips`, nothing is drawn outside `clip`.
#[repr(C)]
pub struct NrCardWords {
    pub x: f64,
    pub top: f64,
    pub width: f64,
    pub wraps: bool,
    pub line_height: f64,
    pub line_font: NrCardFont,
    pub tab_spaces: u32,
    pub clips: bool,
    pub clip: NrRect,
    pub runs: *const NrCardRun,
    pub run_count: usize,
}

/// Measures `text` the app's faces have no glyphs for (◦, ▪, ⌘) on one line in the platform's
/// own faces at `font`'s size.
pub type NrMeasureFallback = extern "C" fn(text: NrText, font: NrCardFont) -> f64;

/// Registers the platform's fallback measure once at startup (`typeface::set_fallback`). The
/// core sets every other word itself (`typeface`, `typeset`), so text measures the same on
/// every platform.
#[no_mangle]
pub extern "C" fn nr_set_fallback_measure(measure: NrMeasureFallback) {
    crate::text::typeface::set_fallback(Box::new(move |text, font| {
        measure(NrText::borrowing(text), nr_font(font))
    }));
}

/// What a card mark draws (`NrCardMark::kind`). A colour is a theme colour by name, or a
/// `#rrggbb`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMarkKind {
    /// The glyph named `text` (`glyph::Glyph`) in `frame`, in `color`.
    Glyph,
    /// One line of `text` in `font` and the theme colour `color`, its line box `frame.height`
    /// tall from (`frame.x`, `frame.y`), cut with an ellipsis past `frame.width`.
    Line,
    /// `words`.
    Words,
    /// `frame` filled with `color` at `opacity` of its own opacity, corners rounded `radius`
    /// (0: a plain rectangle).
    Fill,
    /// A to-do's box standing on the baseline of the `line_height` line at `line_top`, set for
    /// `line_font` (`baseline::browser`); `frame.y` is how far its top sits above that
    /// baseline. Filled with `color`, or outlined `stroke` wide when `stroke` is above 0,
    /// `inset` inside. Corners rounded `radius`.
    TodoBox,
    /// `frame` fades what is under it into `color`, clear at its top and solid at its bottom.
    Fade,
    /// The oval inside `frame` filled with `color` at `opacity` of its own opacity.
    Oval,
    /// The card's folder art (`nr_board_folder_art`) in `frame`, in `color`.
    FolderArt,
    /// The card's file as a picture (a video's first frame), at most `pixels` on a side,
    /// covering `frame` about its middle.
    Picture,
    /// The video frame `seconds` in, at most `pixels` on a side, covering `frame` about its
    /// middle.
    VideoMoment,
    /// A picture the core keeps (not a drive file) at path `text`, at most `pixels` on a side,
    /// covering `frame` about its middle.
    PictureAt,
    /// A film at path `text` (not a drive file), played muted and over again, each frame at
    /// most `pixels` on a side, covering `frame` about its middle, corners rounded `radius`; its
    /// first frame until it plays (`board::card::Mark::FilmAt`).
    FilmAt,
    /// The logo of the terminal program named `text` in `frame`, in its own colours.
    Logo,
    /// The outline of `frame` in `color` at `opacity`, `stroke` wide about its edge, corners
    /// rounded `radius` (0: a plain rectangle).
    Outline,
    /// The picture file with id `text`, at most `pixels` on a side, filling `frame` on the
    /// theme colour `color`, corners rounded `radius`.
    PictureFile,
    /// `words` set as the open page sets them (`board::card::Mark::PageWords`).
    PageWords,
    /// The system thumbnail of the card's file, at most `pixels` on a side, covering `frame`
    /// from its top edge, with an inner border so a white page keeps its edge on a light board.
    /// When a thumbnail exists the card's marks end here; while loading, or without one, the
    /// marks after it draw (`board::card::Mark::SystemPicture`).
    SystemPicture,
    /// A session's dot inside `frame` in the shape named `text` (`terminal::activity::Sign`),
    /// in `color` at `opacity` of its own opacity.
    Sign,
    /// A diagram drawn from its source, filling `frame`: the drawing named `text`, the hex of
    /// its key (`diagram::picture`).
    Diagram,
}

/// One mark of a card, drawn in order.
#[repr(C)]
pub struct NrCardMark {
    pub kind: NrMarkKind,
    pub frame: NrRect,
    pub color: NrText,
    pub opacity: f64,
    pub radius: f64,
    pub text: NrText,
    pub font: NrCardFont,
    pub line_top: f64,
    pub line_height: f64,
    pub line_font: NrCardFont,
    pub stroke: f64,
    pub inset: f64,
    pub words: NrCardWords,
    pub video: bool,
    pub pixels: u32,
    /// How far into a video its `VideoMoment` is.
    pub seconds: f64,
    /// A `Picture` or `VideoMoment` shown whole inside `frame`, on the card's ground, rather
    /// than covering it (`board::shown_whole`).
    pub whole: bool,
}

#[repr(C)]
pub struct NrCardMarks {
    pub marks: *const NrCardMark,
    pub count: usize,
}

fn nr_font(font: Font) -> NrCardFont {
    NrCardFont {
        size: font.size,
        weight: font.weight,
        mono: font.mono,
        slanted: font.slanted,
        tabular: font.tabular,
    }
}

const NO_FONT: NrCardFont = NrCardFont {
    size: 0.0,
    weight: 0.0,
    mono: false,
    slanted: false,
    tabular: false,
};

fn nr_run(run: &Run) -> NrCardRun {
    let (text, style, space) = match run {
        Run::Words { text, style } => (NrText::borrowing(text), style, 0.0),
        Run::Space { width, style } => (NO_TEXT, style, *width),
    };
    NrCardRun {
        text,
        font: nr_font(style.font),
        color: NrText::borrowing(style.color.name()),
        opacity: style.opacity,
        strike: style.strike,
        code: style.code,
        underline: style
            .underline
            .map_or(NO_TEXT, |ink| NrText::borrowing(ink.paint.name())),
        underline_opacity: style.underline.map_or(0.0, |ink| ink.opacity),
        space,
        tracking: style.tracking,
    }
}

/// `words` for the boundary, its runs in `runs` (from `nr_run`).
fn nr_words(words: &Words, runs: &[NrCardRun]) -> NrCardWords {
    NrCardWords {
        x: words.x,
        top: words.top,
        width: words.width,
        wraps: words.wraps,
        line_height: words.line_height,
        line_font: nr_font(words.line_font),
        tab_spaces: words.tab_spaces,
        clips: words.clip.is_some(),
        clip: rect(words.clip.unwrap_or(Frame {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        })),
        runs: runs.as_ptr(),
        run_count: runs.len(),
    }
}

fn no_words() -> NrCardWords {
    nr_words(
        &Words {
            x: 0.0,
            top: 0.0,
            width: 0.0,
            wraps: false,
            line_height: 0.0,
            line_font: Font::sans(0.0, 0.0),
            tab_spaces: 0,
            clip: None,
            runs: Vec::new(),
        },
        &[],
    )
}

fn nr_mark(mark: &Mark, runs: &[NrCardRun]) -> NrCardMark {
    let blank = NrCardMark {
        kind: NrMarkKind::Glyph,
        frame: rect(Frame {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        }),
        color: NO_TEXT,
        opacity: 1.0,
        radius: 0.0,
        text: NO_TEXT,
        font: NO_FONT,
        line_top: 0.0,
        line_height: 0.0,
        line_font: NO_FONT,
        stroke: 0.0,
        inset: 0.0,
        words: no_words(),
        video: false,
        pixels: 0,
        seconds: 0.0,
        whole: false,
    };
    let inked = |ink: &Ink| (NrText::borrowing(ink.paint.name()), ink.opacity);
    match mark {
        Mark::Glyph { frame, icon, color } => NrCardMark {
            kind: NrMarkKind::Glyph,
            frame: rect(*frame),
            text: NrText::borrowing(icon.name()),
            color: NrText::borrowing(color.name()),
            ..blank
        },
        Mark::Line {
            text,
            font,
            color,
            x,
            top,
            line_height,
            max_width,
        } => NrCardMark {
            kind: NrMarkKind::Line,
            frame: rect(Frame {
                x: *x,
                y: *top,
                width: *max_width,
                height: *line_height,
            }),
            text: NrText::borrowing(text),
            font: nr_font(*font),
            color: NrText::borrowing(color.name()),
            ..blank
        },
        Mark::Words(words) => NrCardMark {
            kind: NrMarkKind::Words,
            words: nr_words(words, runs),
            ..blank
        },
        Mark::PageWords(words) => NrCardMark {
            kind: NrMarkKind::PageWords,
            words: nr_words(words, runs),
            ..blank
        },
        Mark::Fill { frame, radius, ink } => {
            let (color, opacity) = inked(ink);
            NrCardMark {
                kind: NrMarkKind::Fill,
                frame: rect(*frame),
                radius: *radius,
                color,
                opacity,
                ..blank
            }
        }
        Mark::Box {
            frame,
            line_top,
            line_height,
            line_font,
            radius,
            ink,
            stroke,
            inset,
        } => {
            let (color, opacity) = inked(ink);
            NrCardMark {
                kind: NrMarkKind::TodoBox,
                frame: rect(*frame),
                line_top: *line_top,
                line_height: *line_height,
                line_font: nr_font(*line_font),
                radius: *radius,
                color,
                opacity,
                stroke: *stroke,
                inset: *inset,
                ..blank
            }
        }
        Mark::Fade { frame, token } => NrCardMark {
            kind: NrMarkKind::Fade,
            frame: rect(*frame),
            color: NrText::borrowing(token.name()),
            ..blank
        },
        Mark::Oval { frame, ink } => {
            let (color, opacity) = inked(ink);
            NrCardMark {
                kind: NrMarkKind::Oval,
                frame: rect(*frame),
                color,
                opacity,
                ..blank
            }
        }
        Mark::Sign { frame, sign, ink } => {
            let (color, opacity) = inked(ink);
            NrCardMark {
                kind: NrMarkKind::Sign,
                frame: rect(*frame),
                text: NrText::borrowing(sign.name()),
                color,
                opacity,
                ..blank
            }
        }
        Mark::Art { frame, color } => NrCardMark {
            kind: NrMarkKind::FolderArt,
            frame: rect(*frame),
            color: NrText::borrowing(color),
            ..blank
        },
        Mark::Picture {
            frame,
            video,
            pixels,
            whole,
        } => NrCardMark {
            kind: NrMarkKind::Picture,
            frame: rect(*frame),
            video: *video,
            pixels: *pixels,
            whole: *whole,
            ..blank
        },
        Mark::VideoMoment {
            frame,
            seconds,
            pixels,
            whole,
        } => NrCardMark {
            kind: NrMarkKind::VideoMoment,
            frame: rect(*frame),
            seconds: *seconds,
            pixels: *pixels,
            whole: *whole,
            ..blank
        },
        Mark::PictureAt {
            frame,
            path,
            pixels,
            radius,
        } => NrCardMark {
            kind: NrMarkKind::PictureAt,
            frame: rect(*frame),
            text: NrText::borrowing(path),
            pixels: *pixels,
            radius: *radius,
            ..blank
        },
        Mark::FilmAt {
            frame,
            path,
            pixels,
            radius,
        } => NrCardMark {
            kind: NrMarkKind::FilmAt,
            frame: rect(*frame),
            text: NrText::borrowing(path),
            pixels: *pixels,
            radius: *radius,
            ..blank
        },
        Mark::SystemPicture { frame, pixels } => NrCardMark {
            kind: NrMarkKind::SystemPicture,
            frame: rect(*frame),
            pixels: *pixels,
            ..blank
        },
        Mark::Logo { frame, name } => NrCardMark {
            kind: NrMarkKind::Logo,
            frame: rect(*frame),
            text: NrText::borrowing(name),
            ..blank
        },
        Mark::Stroke {
            frame,
            radius,
            ink,
            width,
        } => {
            let (color, opacity) = inked(ink);
            NrCardMark {
                kind: NrMarkKind::Outline,
                frame: rect(*frame),
                radius: *radius,
                color,
                opacity,
                stroke: *width,
                ..blank
            }
        }
        Mark::Diagram { frame, key } => NrCardMark {
            kind: NrMarkKind::Diagram,
            frame: rect(*frame),
            text: NrText::borrowing(key),
            ..blank
        },
        Mark::Image {
            frame,
            id,
            radius,
            ground,
            pixels,
        } => NrCardMark {
            kind: NrMarkKind::PictureFile,
            frame: rect(*frame),
            text: NrText::borrowing(id),
            radius: *radius,
            color: NrText::borrowing(ground.name()),
            pixels: *pixels,
            ..blank
        },
    }
}

/// A card's marks as last handed out, and what their pointers point into.
pub(crate) struct LentCard {
    _marks: Vec<Mark>,
    _runs: Vec<Vec<NrCardRun>>,
    lent: Vec<NrCardMark>,
}

impl LentCard {
    /// The marks as the boundary hands them out, for as long as this is kept.
    pub(crate) fn lent(&self) -> &[NrCardMark] {
        &self.lent
    }
}

// SAFETY: the pointers in `lent` and `_runs` point only into the strings and vectors this
// value owns, and are read only while the mutex holding it is not changed.
unsafe impl Send for LentCard {}

/// `marks` with the boundary's view of them, which points into them.
pub(crate) fn lent_card(marks: Vec<Mark>) -> LentCard {
    let runs: Vec<Vec<NrCardRun>> = marks
        .iter()
        .map(|mark| match mark {
            Mark::Words(words) | Mark::PageWords(words) => words.runs.iter().map(nr_run).collect(),
            _ => Vec::new(),
        })
        .collect();
    let lent: Vec<NrCardMark> = marks
        .iter()
        .zip(&runs)
        .map(|(mark, runs)| nr_mark(mark, runs))
        .collect();
    LentCard {
        _marks: marks,
        _runs: runs,
        lent,
    }
}

fn handed(held: &LentCard) -> NrCardMarks {
    NrCardMarks {
        marks: held.lent.as_ptr(),
        count: held.lent.len(),
    }
}

/// The layout of an opened model's `width` × `height` view (`model_still::view_layout`). With
/// `shows`, the still goes in `still` on `backdrop` (`#rrggbb`); otherwise the model's glyph
/// goes in `glyph` while the still renders or if it cannot.
#[repr(C)]
pub struct NrModelView {
    pub shows: bool,
    pub still: NrRect,
    pub glyph: NrRect,
    pub backdrop: NrText,
}

#[no_mangle]
pub extern "C" fn nr_model_view(width: f64, height: f64) -> NrModelView {
    let (still, glyph) = crate::model_still::view_layout(width, height);
    NrModelView {
        shows: still.is_some(),
        still: rect(still.unwrap_or(glyph)),
        glyph: rect(glyph),
        backdrop: NrText::borrowing(crate::board::face::MODEL_BACKDROP.name()),
    }
}

/// A colour in sRGB, 0 to 1.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NrRgba {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

#[repr(C)]
pub struct NrPoint {
    pub x: f64,
    pub y: f64,
}

// The open page: its layout and drawing model (`page::layout`), drawn with the cards' marks.

/// A player block as the shell placed it (`page::layout::PlayerPlaced`): where its room ends, its
/// box, and whether it is drawn as a player.
#[repr(C)]
pub struct NrPagePlayerPlaced {
    pub end: f64,
    pub frame: NrRect,
    pub drawn: bool,
}

/// How the shell places player block `block` with its box's top at `top`, in a column from
/// `side`, `column` wide.
pub type NrPlacePlayer =
    extern "C" fn(block: usize, top: f64, side: f64, column: f64) -> NrPagePlayerPlaced;

/// Where words of the open page are typed in (`page::layout::Slot`): block `block` (-1 the
/// title), its words in `frame` in `font` on `line_height` lines, `tracking` after each letter.
/// `row` and `column` name a table's cell (-1 for any other); `caption` a board media block's
/// caption field; `ground` the theme colour the words sit on when it is not the page's own
/// (empty for the page's).
#[repr(C)]
pub struct NrPageSlot {
    pub block: i64,
    pub frame: NrRect,
    pub font: NrCardFont,
    pub line_height: f64,
    pub tracking: f64,
    pub row: i64,
    pub column: i64,
    pub caption: bool,
    pub ground: NrText,
}

/// One block's room (`page::layout::Placed`): its `kind` as `page::layout::kind_code` numbers it
/// (0 paragraph, 1 heading, 2 bullet, 3 numbered, 4 to-do, 5 quote, 6 code, 7 HTML artifact,
/// 8 divider, 9 table, 10 media, 11 a player), a heading's `level`, and whether it is the
/// page's `first`.
#[repr(C)]
pub struct NrPagePlaced {
    pub frame: NrRect,
    pub kind: u32,
    pub level: u32,
    pub first: bool,
}

/// A block's part of the page: a to-do's marker, or a board media block's frame.
#[repr(C)]
pub struct NrPagePart {
    pub block: usize,
    pub frame: NrRect,
}

/// When a page mark is drawn (`page::layout::Shown`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NrMarkWhen {
    Always,
    /// While slot `slot` is not typed in.
    Resting,
    /// While it is.
    Typing,
    /// While it is and holds nothing.
    TypingEmpty,
}

/// When mark `marks[i]` is drawn, and the room it draws in.
#[repr(C)]
pub struct NrPageMarkShown {
    pub when: NrMarkWhen,
    pub slot: i64,
    pub bounds: NrRect,
}

/// The open page laid out (`page::layout`). `marks` (with `shown`, as many) are drawn in
/// order, as a card's are (`NrCardMark`); `side` is the page's side margin, `height` its whole
/// height.
#[repr(C)]
pub struct NrPageLayout {
    pub marks: *const NrCardMark,
    pub shown: *const NrPageMarkShown,
    pub mark_count: usize,
    pub slots: *const NrPageSlot,
    pub slot_count: usize,
    pub blocks: *const NrPagePlaced,
    pub block_count: usize,
    pub todos: *const NrPagePart,
    pub todo_count: usize,
    pub media: *const NrPagePart,
    pub media_count: usize,
    pub side: f64,
    pub height: f64,
}

/// The open page as last laid out, and the boundary's view of it.
struct LentPage {
    layout: crate::page::layout::Layout,
    marks: LentCard,
    shown: Vec<NrPageMarkShown>,
    slots: Vec<NrPageSlot>,
    blocks: Vec<NrPagePlaced>,
    todos: Vec<NrPagePart>,
    media: Vec<NrPagePart>,
    overlay: Option<(LentCard, LentCard)>,
    /// What its code was coloured with: the palette, and how many blocks had been coloured and
    /// diagrams drawn then (`diagram::made`).
    coloured: (Option<Palette>, u64),
}

// SAFETY: the pointers handed out point only into the strings and vectors this value owns, and
// are read only while the mutex holding it is not changed.
unsafe impl Send for LentPage {}

/// Each page view's layout, by the key the view gives (`page::layout`): a window may show
/// more than one, and each draws from its own until it lays out again or is forgotten.
static PAGES: Mutex<Option<HashMap<usize, LentPage>>> = Mutex::new(None);

fn pages<T>(action: impl FnOnce(&mut HashMap<usize, LentPage>) -> T) -> T {
    action(PAGES.relock().get_or_insert_with(HashMap::new))
}

fn lent_page(layout: crate::page::layout::Layout) -> LentPage {
    use crate::page::layout::Shown;
    let marks = lent_card(
        layout
            .marks
            .iter()
            .map(|(mark, _, _)| mark.clone())
            .collect(),
    );
    let shown = layout
        .marks
        .iter()
        .map(|(_, shown, bounds)| {
            let (when, slot) = match shown {
                Shown::Always => (NrMarkWhen::Always, -1),
                Shown::Resting(slot) => (NrMarkWhen::Resting, *slot as i64),
                Shown::Typing(slot) => (NrMarkWhen::Typing, *slot as i64),
                Shown::TypingEmpty(slot) => (NrMarkWhen::TypingEmpty, *slot as i64),
            };
            NrPageMarkShown {
                when,
                slot,
                bounds: rect(*bounds),
            }
        })
        .collect();
    let slots = layout
        .slots
        .iter()
        .map(|slot| NrPageSlot {
            block: slot.block,
            frame: rect(slot.frame),
            font: nr_font(slot.font),
            line_height: slot.line_height,
            tracking: slot.tracking,
            row: slot.cell.map_or(-1, |(row, _)| row as i64),
            column: slot.cell.map_or(-1, |(_, column)| column as i64),
            caption: slot.caption,
            ground: slot
                .ground
                .map_or(NO_TEXT, |ground| NrText::borrowing(ground.name())),
        })
        .collect();
    let blocks = layout
        .blocks
        .iter()
        .map(|placed| NrPagePlaced {
            frame: rect(placed.frame),
            kind: placed.kind,
            level: placed.level,
            first: placed.first,
        })
        .collect();
    let part = |(block, frame): &(usize, Frame)| NrPagePart {
        block: *block,
        frame: rect(*frame),
    };
    let todos = layout.todos.iter().map(part).collect();
    let media = layout.media.iter().map(part).collect();
    LentPage {
        layout,
        marks,
        shown,
        slots,
        blocks,
        todos,
        media,
        overlay: None,
        coloured: (None, 0),
    }
}

/// Whether page view `view` is to be laid out again for its code's colours: the theme in effect
/// colours code otherwise and the page has code, or more blocks have been coloured or diagrams
/// drawn and one of its waited on its colours or its diagram (`diagram::made`).
pub fn page_colours_changed(view: usize) -> bool {
    let palette = Some(Palette::of(&app().theme.relock()));
    let done = crate::diagram::made();
    pages(|pages| {
        pages.get(&view).is_some_and(|held| {
            let codes = &held.layout.codes;
            let (was, seen) = held.coloured;
            (was != palette && !codes.is_empty())
                || (seen != done && codes.iter().any(|code| code.waiting))
        })
    })
}

/// Lays out the open page for page view `view` (any number that stays stable for the view's
/// life), `width` wide, with `viewport` of it visible, in a window `window_width` wide. Returns
/// its marks and rooms, valid until the next `page::layout` or `nr_page_forget` for that view.
/// `typed` is the open field's unsaved text; the block, cell or title being edited is laid out
/// with it, so the field grows and what follows moves down while typing.
/// The core sets words (`typeset`); `place_player` places each player block and may call back
/// into the core. Empty when no page is open.
pub fn page_layout(
    view: usize,
    width: f64,
    viewport: f64,
    window_width: f64,
    place_player: NrPlacePlayer,
    typed: Option<&str>,
) -> NrPageLayout {
    use crate::page::editor::Field;
    use crate::page::layout::{lay_out, PlayerPlaced, Room, Sheet};
    use crate::page::Page;
    let empty = NrPageLayout {
        marks: std::ptr::null(),
        shown: std::ptr::null(),
        mark_count: 0,
        slots: std::ptr::null(),
        slot_count: 0,
        blocks: std::ptr::null(),
        block_count: 0,
        todos: std::ptr::null(),
        todo_count: 0,
        media: std::ptr::null(),
        media_count: 0,
        side: 0.0,
        height: viewport,
    };
    // The page is copied out: placing a player reads it again.
    let read_only = crate::ffi::page_read_only();
    let copied = app().page.relock().as_ref().map(|page| {
        (
            page.title.clone(),
            page.blocks.clone(),
            page.segments.clone(),
            page.numbers.clone(),
        )
    });
    let Some((title, blocks, segments, numbers)) = copied else {
        pages(|pages| pages.remove(&view));
        return empty;
    };
    let mut page = Page {
        title,
        blocks,
        states_title: false,
        segments,
        numbers,
        source: crate::page::PageSource::default(),
    };
    if let (Some(text), Some(field)) = (typed, crate::ffi::page_open_field()) {
        match field {
            // A title is never empty at rest: one cleared while typed in keeps its line.
            Field::Title if !text.trim().is_empty() => page.title = text.to_owned(),
            Field::Title => {}
            Field::Block(block) => {
                page.set_text(block, text);
            }
            Field::Cell { block, row, column } => {
                page.set_table_cell(block, row, column, text);
            }
            Field::Caption(block) => {
                page.set_caption(block, text);
            }
        }
    }
    // A diagram being typed in shows its source, which the field holds (`Sheet::sources`).
    let typed_in = match (typed, crate::ffi::page_open_field()) {
        (Some(text), Some(Field::Block(_))) => Some(crate::diagram::source_key(text)),
        _ => None,
    };
    let sources = typed_in.into_iter().collect();
    let Page {
        title,
        blocks,
        segments,
        numbers,
        ..
    } = page;
    let (palette, drawn_in) = {
        let theme = app().theme.relock();
        (Palette::of(&theme), crate::diagram::Colours::of(&theme))
    };
    let sheet = Sheet {
        title: &title,
        blocks: &blocks,
        segments: &segments,
        numbers: &numbers,
        read_only,
        language: crate::ffi::interface_language(),
        colours: Some(palette),
        diagrams: Some(drawn_in),
        sources: &sources,
        writing: None,
    };
    let coloured = (sheet.colours, crate::diagram::made());
    let mut show_image = |block: usize, segment: usize| {
        let image = segments[block][segment]
            .image
            .clone()
            .expect("an image segment");
        crate::ffi::open_page_image_shows(&image)
    };
    let mut place = |block: usize, top: f64, side: f64, column: f64| {
        let placed = place_player(block, top, side, column);
        PlayerPlaced {
            end: placed.end,
            frame: frame(placed.frame),
            drawn: placed.drawn,
        }
    };
    let layout = lay_out(
        &sheet,
        Room {
            width,
            viewport,
            window_width,
        },
        &mut crate::text::typeset::measure,
        &mut show_image,
        &mut place,
    );
    pages(|pages| {
        let held = pages.entry(view).insert_entry(lent_page(layout)).into_mut();
        held.coloured = coloured;
        NrPageLayout {
            marks: held.marks.lent.as_ptr(),
            shown: held.shown.as_ptr(),
            mark_count: held.shown.len(),
            slots: held.slots.as_ptr(),
            slot_count: held.slots.len(),
            blocks: held.blocks.as_ptr(),
            block_count: held.blocks.len(),
            todos: held.todos.as_ptr(),
            todo_count: held.todos.len(),
            media: held.media.as_ptr(),
            media_count: held.media.len(),
            side: held.layout.side,
            height: held.layout.height,
        }
    })
}

/// Lets go of the layout of the page view `view`, which is gone.
#[no_mangle]
pub extern "C" fn nr_page_forget(view: usize) {
    pages(|pages| pages.remove(&view));
}

/// The state of the pointer and the keys the page draws over its blocks
/// (`page::layout::Overlay`). Each block is -1 for none: `chosen_first..=chosen_last` the whole
/// blocks selected, `hovered` the block whose gutter shows with `button` lit (1 the `+`, 2 the
/// handle, 0 none), `drop` where dragged blocks would land (`drop_after` in its lower half),
/// `ringed` the media block gone to with a key. `width` is the page's.
#[repr(C)]
pub struct NrPageOverlayState {
    pub chosen_first: i64,
    pub chosen_last: i64,
    pub hovered: i64,
    pub button: u32,
    pub drop: i64,
    pub drop_after: bool,
    pub ringed: i64,
    pub width: f64,
}

/// What the page draws under its blocks and over them.
#[repr(C)]
pub struct NrPageOverlay {
    pub under: NrCardMarks,
    pub over: NrCardMarks,
}

/// What `view`'s last page layout draws under its blocks (selected rows) and over them (rings,
/// the gutter, the drop line) in `state`. Valid until the next call or `page::layout` for the
/// view.
#[no_mangle]
pub extern "C" fn nr_page_overlay(view: usize, state: NrPageOverlayState) -> NrPageOverlay {
    use crate::page::layout::Overlay;
    let block = |index: i64| card_index(index);
    pages(|pages| {
        let Some(page) = pages.get_mut(&view) else {
            let none = || NrCardMarks {
                marks: std::ptr::null(),
                count: 0,
            };
            return NrPageOverlay {
                under: none(),
                over: none(),
            };
        };
        let (under, over) = page.layout.overlay(&Overlay {
            chosen: block(state.chosen_first).zip(block(state.chosen_last)),
            hovered: block(state.hovered),
            button: state.button,
            drop: block(state.drop).map(|drop| (drop, state.drop_after)),
            ringed: block(state.ringed),
            width: state.width,
        });
        let (under, over) = page.overlay.insert((lent_card(under), lent_card(over)));
        NrPageOverlay {
            under: handed(under),
            over: handed(over),
        }
    })
}

/// What a point of the open page is on (`page::layout::Hit`); each block or slot is -1 for none.
#[repr(C)]
pub struct NrPageHit {
    pub row: i64,
    pub button: u32,
    pub block: i64,
    pub todo: i64,
    pub slot: i64,
    pub cell: i64,
    pub media: i64,
    pub player: i64,
    pub below: bool,
}

/// What the point (`x`, `y`) of the open page as `view` last laid it out is on.
#[no_mangle]
pub extern "C" fn nr_page_hit(view: usize, x: f64, y: f64) -> NrPageHit {
    use crate::page::layout::Hit;
    let hit = pages(|pages| pages.get(&view).map(|page| page.layout.hit(x, y))).unwrap_or(Hit {
        row: -1,
        button: 0,
        block: -1,
        todo: -1,
        slot: -1,
        cell: -1,
        media: -1,
        player: -1,
        below: false,
    });
    NrPageHit {
        row: hit.row,
        button: hit.button,
        block: hit.block,
        todo: hit.todo,
        slot: hit.slot,
        cell: hit.cell,
        media: hit.media,
        player: hit.player,
        below: hit.below,
    }
}

/// The link at (`x`, `y`) of the open page as `view` last laid it out, when it leads somewhere
/// safe to open (`is_safe_link`): the block its words are in, and its address.
pub(crate) fn page_link_at(view: usize, x: f64, y: f64) -> Option<(usize, String)> {
    pages(|pages| {
        let (block, address) = pages.get(&view)?.layout.link_at(x, y)?;
        crate::page::inline::is_safe_link(address).then(|| (block, address.to_owned()))
    })
}

/// Where blocks `first..=last` of `view`'s last layout would land if dropped with the pointer
/// at `y`: the block under it and whether in its lower half. `None` over no block or over the
/// dragged blocks.
pub(crate) fn page_drop_at(
    view: usize,
    y: f64,
    first: usize,
    last: usize,
) -> Option<(usize, bool)> {
    pages(|pages| {
        pages
            .get(&view)
            .and_then(|page| page.layout.drop_at(y, (first, last)))
    })
}

/// The size the picture file `id` is drawn at in a line `width` wide
/// (`page::media::picture_drawn_size`), in `drawn_width` and `drawn_height`; false when it is no
/// picture the platform reads.
///
/// # Safety
/// `id` must point to a NUL-terminated string; the two sizes to writable doubles.
#[no_mangle]
pub unsafe extern "C" fn nr_page_picture_size(
    id: *const c_char,
    width: f64,
    drawn_width: *mut f64,
    drawn_height: *mut f64,
) -> bool {
    // SAFETY: the caller passes a NUL-terminated string.
    let id = unsafe { text_of(id) };
    let Some(size) = with_columns(|columns| columns.workspace().path_of(&id).ok())
        .flatten()
        .and_then(|path| crate::media::picture_size_once(&path))
    else {
        return false;
    };
    let (shown_width, shown_height) = crate::page::media::picture_drawn_size(size, width);
    // SAFETY: the caller passes two writable doubles.
    unsafe {
        drawn_width.write(shown_width);
        drawn_height.write(shown_height);
    }
    true
}
