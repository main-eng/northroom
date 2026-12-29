//! Layout of a drawn menu's rows. The popover surface has a 1 px border and 4 pt padding; rows
//! are 24 pt tall, 2 pt apart, in 12 pt type. The menu is as wide as its widest row (each capped
//! at 256 pt) and at least 112 pt. An item may have a scale to slide along (`menus::Slide`) under
//! its text and what it is at: it is then 72 pt tall, and the scale 28. A shell draws each row's text, glyph, tick, shortcut, scale and
//! submenu caret at these frames, in points from the menu's top-left; text is measured by the
//! core's typesetter (`typeset`).

use crate::board::card::Font;
use crate::board::Frame;

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Does something when chosen, or opens its submenu.
    Item,
    /// Text that cannot be chosen.
    Label,
    Separator,
}

/// A row as the menu lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: Kind,
    pub title: String,
    /// The shortcut as written beside the text; empty for none.
    pub shortcut: String,
    /// A glyph or image goes before the text.
    pub image: bool,
    /// Shows its tick, or a dash.
    pub ticked: bool,
    pub submenu: bool,
    pub enabled: bool,
    /// It follows the row above with no gap.
    pub tight: bool,
    /// What an item that is slid along a scale can be at (`menus::Slide::names`); empty for one
    /// that is not.
    pub slides: Vec<String>,
    /// Muted text on a second line under an item's own; empty for none.
    pub detail: String,
}

/// How a menu is set beyond its rows (`menus::Menu`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// Minimum width; 0 to fit the rows.
    pub min_width: f64,
    /// Maximum height, beyond which the rows scroll; 0 for no limit.
    pub max_height: f64,
    /// The size of the glyphs before the text, and the gap from a glyph to its text.
    pub icon_size: f64,
    pub icon_gap: f64,
    /// Labels are small and muted headings over the rows under them, and shortcuts are set in
    /// monospace, as in the page's block menu.
    pub quiet_labels: bool,
}

/// The default style: 14 pt glyphs, 6 pt from their text.
pub const PLAIN: Style = Style {
    min_width: 0.0,
    max_height: 0.0,
    icon_size: 14.0,
    icon_gap: 6.0,
    quiet_labels: false,
};

/// Where one row's parts go. A part the row lacks is an empty frame at its row's top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub frame: Frame,
    /// The pointer highlights it and the keys reach it.
    pub selectable: bool,
    /// The tick or dash, 12 pt square.
    pub check: Frame,
    /// The glyph or image before the text.
    pub icon: Frame,
    /// A submenu's caret.
    pub caret: Frame,
    /// The text's line box: its top, height and maximum width.
    pub words: Frame,
    pub words_font: Font,
    /// The shortcut's line box, with text starting at its left; what a slid item is at is aligned
    /// to its right edge instead, so it stays there as it changes.
    pub keys: Frame,
    pub keys_font: Font,
    /// The line box of an item's second line, as wide as the row inside its padding.
    pub detail: Frame,
    /// The scale an item is slid along, which is as round at its ends as it is tall (`step_x`).
    pub track: Frame,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub width: f64,
    /// Drawn height, and the full height of the rows.
    pub height: f64,
    pub content_height: f64,
    pub places: Vec<Place>,
}

const FONT: Font = Font::sans(12.0, Font::REGULAR);
const LABEL_FONT: Font = Font::sans(12.0, Font::MEDIUM);
const QUIET_LABEL_FONT: Font = Font::sans(11.0, Font::MEDIUM);
const KEYS_FONT: Font = Font::sans(11.0, Font::REGULAR);
const QUIET_KEYS_FONT: Font = Font::mono(11.0);
/// An item's second line.
pub const DETAIL_FONT: Font = Font::sans(11.0, Font::REGULAR);

const MIN_WIDTH: f64 = 112.0;
/// The most a row's content adds to the menu's width.
const CONTENT_CAP: f64 = 256.0;
/// The 1 px border plus 4 pt padding, shared with the slash menu.
pub(crate) const INSET: f64 = 5.0;
const ROW: f64 = 24.0;
/// An item with a second line: its first line where a normal row's is, the second 14 pt tall
/// under it.
const DETAIL_ROW: f64 = 40.0;
const DETAIL_TOP: f64 = 21.0;
const DETAIL_LINE: f64 = 14.0;
const GAP: f64 = 2.0;
/// Text sits 6 pt in from a row's edge; the tick's slot and the room it takes.
const ROW_PADDING: f64 = 6.0;
const CHECK: f64 = 12.0;
const CHECK_SLOT: f64 = 22.0;
/// A submenu caret's size, and the gap before it.
const CARET: f64 = 12.0;
const CARET_GAP: f64 = 6.0;
/// The least room between a row's text and the shortcut at its far edge.
const KEYS_GAP: f64 = 12.0;
/// The least a scale is across, how tall it is, and the round handle on it, which fills it from
/// edge to edge. The handle's middle is on a step, and half of it past the first and the last.
const TRACK: f64 = 224.0;
const TRACK_HEIGHT: f64 = 28.0;
pub const HANDLE: f64 = TRACK_HEIGHT;
/// An item with a scale: its line of text, the scale under it, and what is round both.
const SLID_ROW: f64 = 72.0;
const SLID_LINE_TOP: f64 = 8.0;
const SLID_TRACK_TOP: f64 = 32.0;
const SLID_PADDING: f64 = 10.0;
/// What a slid item is at.
const NOW_FONT: Font = Font::sans(12.0, Font::MEDIUM);

fn rect(x: f64, y: f64, width: f64, height: f64) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
    }
}

/// Lays out `rows` in `style`, with `measure` giving the width of text in a font.
pub fn layout(rows: &[Row], style: &Style, measure: &mut dyn FnMut(&str, Font) -> f64) -> Layout {
    // If any row is ticked, every item reserves room for the tick.
    let checkable = rows.iter().any(|row| row.ticked);
    let tick_room = if checkable { CHECK_SLOT } else { 0.0 };
    let keys_font = style.keys_font();
    let content = rows
        .iter()
        .filter(|row| row.kind != Kind::Separator)
        .map(|row| content_width(row, tick_room, style, keys_font, measure).min(CONTENT_CAP))
        .fold(0.0, f64::max);
    // Round to the device pixel, as a browser paints a box of that width.
    let width = MIN_WIDTH
        .max(style.min_width)
        .max(((content + 2.0 * ROW_PADDING + 2.0 * (INSET - 1.0) + 2.0) * 2.0).round() / 2.0);
    let mut y = INSET;
    let mut places = Vec::with_capacity(rows.len());
    for row in rows {
        if row.tight {
            y -= GAP;
        }
        let height = row.height();
        let frame = match row.kind {
            // 1 px, with the row gap above and below, extending 2 pt past the rows on each side.
            Kind::Separator => rect(INSET - 2.0, y, width - 2.0 * (INSET - 2.0), 1.0),
            _ => rect(INSET, y, width - 2.0 * INSET, height),
        };
        places.push(place(row, frame, checkable, style, keys_font, measure));
        y += height + GAP;
    }
    let content_height = y - GAP + INSET;
    let height = if style.max_height > 0.0 {
        content_height.min(style.max_height)
    } else {
        content_height
    };
    Layout {
        width,
        height,
        content_height,
        places,
    }
}

/// Where the handle's middle is on a scale from `left`, `wide` across, at step `at` of its
/// `count`.
pub fn step_x((left, wide): (f64, f64), count: usize, at: usize) -> f64 {
    let apart = (wide - HANDLE) / count.saturating_sub(1).max(1) as f64;
    left + HANDLE / 2.0 + apart * at as f64
}

/// How far along that scale `x` is, 0 at the first step and before it to 1 at the last.
pub fn along((left, wide): (f64, f64), x: f64) -> f64 {
    ((x - left - HANDLE / 2.0) / (wide - HANDLE).max(1.0)).clamp(0.0, 1.0)
}

/// The step of that scale nearest `x`: the first or the last for one past its ends.
pub fn step_at(scale: (f64, f64), count: usize, x: f64) -> usize {
    let last = count.saturating_sub(1);
    (along(scale, x) * last as f64).round() as usize
}

impl Style {
    /// The shortcut font: monospace when labels are muted.
    fn keys_font(&self) -> Font {
        if self.quiet_labels {
            QUIET_KEYS_FONT
        } else {
            KEYS_FONT
        }
    }
}

impl Row {
    fn has_detail(&self) -> bool {
        self.kind == Kind::Item && !self.detail.is_empty() && !self.is_slid()
    }

    fn is_slid(&self) -> bool {
        self.kind == Kind::Item && !self.slides.is_empty()
    }

    fn height(&self) -> f64 {
        match self.kind {
            Kind::Separator => 1.0,
            Kind::Item if self.is_slid() => SLID_ROW,
            Kind::Item if self.has_detail() => DETAIL_ROW,
            Kind::Item | Kind::Label => ROW,
        }
    }

    /// The room its image takes before its words, with the gap after it.
    fn image_room(&self, style: &Style) -> f64 {
        if self.image {
            style.icon_size + style.icon_gap
        } else {
            0.0
        }
    }
}

/// A row's content width: its text plus the room for its image, tick (`tick_room` for an
/// item), shortcut and caret; for a slid one, its scale or the line over it.
fn content_width(
    row: &Row,
    tick_room: f64,
    style: &Style,
    keys_font: Font,
    measure: &mut dyn FnMut(&str, Font) -> f64,
) -> f64 {
    if row.is_slid() {
        let line = measure(&row.title, FONT) + KEYS_GAP + widest(&row.slides, measure);
        return line.max(TRACK) + 2.0 * (SLID_PADDING - ROW_PADDING);
    }
    let item = row.kind == Kind::Item;
    let mut width = measure(&row.title, if item { FONT } else { LABEL_FONT });
    width += row.image_room(style);
    if item {
        width += tick_room;
    }
    if !row.shortcut.is_empty() {
        width += KEYS_GAP + measure(&row.shortcut, keys_font);
    }
    if row.submenu {
        width += CARET_GAP + CARET;
    }
    if row.has_detail() {
        let before = tick_room + row.image_room(style);
        width = width.max(before + measure(&row.detail, DETAIL_FONT));
    }
    width
}

/// How wide the widest of what a slid item can be at is.
fn widest(names: &[String], measure: &mut dyn FnMut(&str, Font) -> f64) -> f64 {
    names
        .iter()
        .map(|name| measure(name, NOW_FONT))
        .fold(0.0, f64::max)
}

fn place(
    row: &Row,
    frame: Frame,
    checkable: bool,
    style: &Style,
    keys_font: Font,
    measure: &mut dyn FnMut(&str, Font) -> f64,
) -> Place {
    let corner = rect(frame.x, frame.y, 0.0, 0.0);
    let mut place = Place {
        frame,
        selectable: row.kind == Kind::Item && row.enabled,
        check: corner,
        icon: corner,
        caret: corner,
        words: corner,
        words_font: FONT,
        keys: corner,
        keys_font,
        detail: corner,
        track: corner,
    };
    if row.is_slid() {
        place.put_scale(row, measure);
        return place;
    }
    let mut x = frame.x + ROW_PADDING;
    // Only an item has a tick.
    if checkable && row.kind == Kind::Item {
        place.check = rect(x, frame.y + 6.0, CHECK, CHECK);
        x += CHECK_SLOT;
    }
    if row.kind != Kind::Separator {
        place.put_words(row, x, style, measure);
    }
    place
}

impl Place {
    /// Places what a slid item has: its words and, at the far edge of the same line, what it is
    /// at, and the scale under them from edge to edge.
    fn put_scale(&mut self, row: &Row, measure: &mut dyn FnMut(&str, Font) -> f64) {
        let left = self.frame.x + SLID_PADDING;
        let room = self.frame.width - 2.0 * SLID_PADDING;
        let top = self.frame.y + SLID_LINE_TOP;
        // Room for the longest of what it can be at, so nothing shifts as it is slid.
        let now = widest(&row.slides, measure);
        let words = (room - now - KEYS_GAP).max(0.0) + 0.5;
        self.words = rect(left, top, words, 16.0);
        self.keys = rect(left + room - now, top, now + 1.0, 16.0);
        self.keys_font = NOW_FONT;
        self.track = rect(left, self.frame.y + SLID_TRACK_TOP, room, TRACK_HEIGHT);
    }

    /// Places what an item or a heading has from `x` on: its image, its words and their second
    /// line, and what stands at its far edge.
    fn put_words(
        &mut self,
        row: &Row,
        mut x: f64,
        style: &Style,
        measure: &mut dyn FnMut(&str, Font) -> f64,
    ) {
        let frame = self.frame;
        if row.image {
            // Beside the row's own line, whether or not a second one follows it.
            let top = frame.y + (ROW - style.icon_size) / 2.0;
            self.icon = rect(x, top, style.icon_size, style.icon_size);
            x += row.image_room(style);
        }
        if row.has_detail() {
            let room = frame.x + frame.width - ROW_PADDING - x;
            self.detail = rect(x, frame.y + DETAIL_TOP, room.max(0.0), DETAIL_LINE);
        }
        let trailing = self.put_caret_and_keys(row, measure);
        let (top, font) = match row.kind {
            Kind::Label if style.quiet_labels => (6.0, QUIET_LABEL_FONT),
            Kind::Label => (4.0, LABEL_FONT),
            _ => (4.0, FONT),
        };
        let room = (trailing - x).max(0.0) + 0.5;
        self.words = rect(x, frame.y + top, room, 16.0);
        self.words_font = font;
    }

    /// Places the submenu caret and the shortcut, working in from the row's far edge. Returns
    /// where the space left for the text ends.
    fn put_caret_and_keys(&mut self, row: &Row, measure: &mut dyn FnMut(&str, Font) -> f64) -> f64 {
        let frame = self.frame;
        let mut trailing = frame.x + frame.width - ROW_PADDING;
        if row.submenu {
            self.caret = rect(trailing - CARET, frame.y + 6.0, CARET, CARET);
            trailing -= CARET + CARET_GAP;
        }
        if !row.shortcut.is_empty() {
            let width = measure(&row.shortcut, self.keys_font);
            self.keys = rect(trailing - width, frame.y + 4.0, width + 1.0, 16.0);
            trailing -= width + KEYS_GAP;
        }
        trailing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measures every character as 6 pt wide in any font.
    fn sixes(text: &str, _: Font) -> f64 {
        text.chars().count() as f64 * 6.0
    }

    fn row(kind: Kind, title: &str) -> Row {
        Row {
            kind,
            title: title.to_owned(),
            shortcut: String::new(),
            image: false,
            ticked: false,
            submenu: false,
            enabled: true,
            tight: false,
            slides: Vec::new(),
            detail: String::new(),
        }
    }

    #[test]
    fn the_widest_rows_text_fits_beside_its_shortcut() {
        let widest = Row {
            shortcut: "⌘⇧T".to_owned(),
            ..row(Kind::Item, "Reopen closed tab, the widest")
        };
        let rows = [row(Kind::Item, "Copy"), widest];
        let laid = layout(&rows, &PLAIN, &mut sixes);
        for (place, row) in laid.places.iter().zip(&rows) {
            assert!(
                place.words.width >= sixes(&row.title, FONT),
                "{}",
                row.title
            );
        }
    }

    #[test]
    fn a_scale_is_under_its_title_and_what_it_is_at_from_edge_to_edge() {
        let mut opus = row(Kind::Item, "Opus");
        opus.ticked = true;
        let mut effort = row(Kind::Item, "Effort");
        effort.slides = ["Low", "Medium", "High"].map(str::to_owned).to_vec();
        let laid = layout(&[opus, effort], &PLAIN, &mut sixes);
        // The scale, 10 in from the row's edges, which are 5 in from the menu's.
        assert_eq!(laid.width, TRACK + 30.0);
        let [opus, effort] = laid.places[..] else {
            panic!("{:?}", laid.places);
        };
        assert!(effort.selectable && opus.track.width == 0.0);
        assert_eq!(effort.frame, rect(5.0, 31.0, TRACK + 20.0, 72.0));
        assert_eq!(laid.content_height, 31.0 + 72.0 + 5.0);
        assert_eq!(effort.track, rect(15.0, 63.0, TRACK, 28.0));
        // 36 of "Medium", the widest, whatever it is at now.
        assert_eq!(effort.keys, rect(15.0 + TRACK - 36.0, 39.0, 37.0, 16.0));
        assert_eq!((effort.words.x, effort.words.y), (15.0, 39.0));
        assert!(effort.words.x + effort.words.width < effort.keys.x);
        // In a wider menu the scale is longer, as it is over names that need more room.
        let mut effort = row(Kind::Item, "Effort");
        effort.slides = vec!["x".repeat(40), "High".to_owned()];
        let named = layout(&[effort.clone()], &PLAIN, &mut sixes);
        assert_eq!(named.places[0].track.width, 256.0 - 8.0, "held to the cap");
        let style = Style {
            min_width: 300.0,
            ..PLAIN
        };
        effort.slides = vec!["Low".to_owned(), "High".to_owned()];
        let wide = layout(&[effort], &style, &mut sixes).places[0];
        assert_eq!(wide.track.width, 300.0 - 30.0);
    }

    #[test]
    fn the_pointer_is_at_the_step_nearest_it_and_past_an_end_at_the_last() {
        let scale = (50.0, 128.0);
        let steps: Vec<f64> = (0..5).map(|at| step_x(scale, 5, at)).collect();
        assert_eq!(steps, [64.0, 89.0, 114.0, 139.0, 164.0]);
        for (at, x) in steps.iter().enumerate() {
            assert_eq!(step_at(scale, 5, *x), at);
            assert_eq!(step_at(scale, 5, x + 12.0), at);
            assert_eq!(step_at(scale, 5, x - 12.0), at);
        }
        assert_eq!(step_at(scale, 5, -900.0), 0);
        assert_eq!(step_at(scale, 5, 900.0), 4);
        // Two are a switch, and one or none is nowhere to go.
        assert_eq!((step_at(scale, 2, 110.0), step_at(scale, 2, 118.0)), (0, 1));
        assert_eq!((step_at(scale, 1, 900.0), step_at(scale, 0, 900.0)), (0, 0));
    }

    #[test]
    fn an_item_with_a_second_line_is_taller_and_as_wide_as_that_line() {
        let mut session = row(Kind::Item, "Outreach");
        session.image = true;
        session.detail = "Sales / Q4 leads · Drafting emails".into();
        let placed = layout(
            &[
                row(Kind::Label, "Needs you"),
                session,
                row(Kind::Item, "Next"),
            ],
            &PLAIN,
            &mut sixes,
        );
        // 34 letters of second line after the glyph's 20, and 22 around the row.
        assert_eq!(placed.width, 34.0 * 6.0 + 20.0 + 22.0);
        let tops: Vec<f64> = placed.places.iter().map(|place| place.frame.y).collect();
        assert_eq!(tops, [5.0, 31.0, 73.0], "40 tall, then the gap of 2");
        let second = placed.places[1];
        assert_eq!(second.frame.height, 40.0);
        assert_eq!(
            second.icon,
            rect(11.0, 36.0, 14.0, 14.0),
            "beside the first line"
        );
        assert_eq!(second.words.y, 35.0);
        assert_eq!(
            second.detail,
            rect(31.0, 52.0, placed.width - 11.0 - 31.0, 14.0)
        );
        // A label's second line is not drawn, and a row without one has no box for it.
        let mut label = row(Kind::Label, "Idle");
        label.detail = "ignored".into();
        let plain = layout(&[label], &PLAIN, &mut sixes);
        assert_eq!(plain.places[0].frame.height, 24.0);
        assert_eq!(plain.places[0].detail, rect(5.0, 5.0, 0.0, 0.0));
    }

    #[test]
    fn a_menu_is_as_wide_as_its_widest_row_and_never_under_112() {
        let short = layout(&[row(Kind::Item, "Open")], &PLAIN, &mut sixes);
        assert_eq!((short.width, short.height), (112.0, 5.0 + 24.0 + 5.0));
        let long = layout(&[row(Kind::Item, &"x".repeat(20))], &PLAIN, &mut sixes);
        assert_eq!(long.width, 120.0 + 22.0);
        // A row counts as at most 256 pt wide.
        let capped = layout(&[row(Kind::Item, &"x".repeat(100))], &PLAIN, &mut sixes);
        assert_eq!(capped.width, 256.0 + 22.0);
        let wide = layout(
            &[row(Kind::Item, "Open")],
            &Style {
                min_width: 224.0,
                ..PLAIN
            },
            &mut sixes,
        );
        assert_eq!(wide.width, 224.0);
    }

    #[test]
    fn the_glyph_tick_shortcut_and_caret_each_take_their_room() {
        let mut item = row(Kind::Item, "Rename");
        item.image = true;
        item.shortcut = "⌘R".into();
        item.submenu = true;
        let mut ticked = row(Kind::Item, "Tagged");
        ticked.ticked = true;
        let placed = layout(&[item, ticked], &PLAIN, &mut sixes);
        // 36 of words, 20 of glyph, 22 of tick, 12 + 12 of shortcut, 18 of caret.
        assert_eq!(placed.width, 36.0 + 20.0 + 22.0 + 24.0 + 18.0 + 22.0);
        let first = placed.places[0];
        assert_eq!(first.check, rect(11.0, 11.0, 12.0, 12.0));
        assert_eq!(first.icon, rect(33.0, 10.0, 14.0, 14.0));
        assert_eq!(
            first.caret,
            rect(placed.width - 5.0 - 6.0 - 12.0, 11.0, 12.0, 12.0)
        );
        assert_eq!(
            first.keys,
            rect(placed.width - 5.0 - 6.0 - 18.0 - 12.0, 9.0, 13.0, 16.0)
        );
        assert_eq!(first.words.x, 53.0);
        assert_eq!(first.words.width, first.keys.x - 12.0 - 53.0 + 0.5);
    }

    #[test]
    fn rows_stack_two_apart_and_a_tight_row_closes_the_gap() {
        let mut tight = row(Kind::Item, "Billing");
        tight.tight = true;
        let rows = [
            row(Kind::Label, "Ada"),
            row(Kind::Separator, ""),
            row(Kind::Item, "Account"),
            tight,
        ];
        let placed = layout(&rows, &PLAIN, &mut sixes);
        let tops: Vec<f64> = placed.places.iter().map(|place| place.frame.y).collect();
        assert_eq!(tops, [5.0, 31.0, 34.0, 58.0]);
        assert_eq!(placed.places[1].frame, rect(3.0, 31.0, 112.0 - 6.0, 1.0));
        assert_eq!(placed.content_height, 58.0 + 24.0 + 5.0);
        let selectable: Vec<bool> = placed.places.iter().map(|place| place.selectable).collect();
        assert_eq!(selectable, [false, false, true, true]);
    }

    #[test]
    fn a_tall_menu_is_cut_to_its_most_and_scrolls() {
        let rows: Vec<Row> = (0..20).map(|_| row(Kind::Item, "Row")).collect();
        let placed = layout(
            &rows,
            &Style {
                max_height: 200.0,
                ..PLAIN
            },
            &mut sixes,
        );
        assert_eq!(
            (placed.height, placed.content_height),
            (200.0, 5.0 + 20.0 * 26.0 - 2.0 + 5.0)
        );
    }

    #[test]
    fn quiet_labels_are_small_and_shortcuts_monospaced() {
        let mut item = row(Kind::Item, "Text");
        item.shortcut = "/".into();
        let placed = layout(
            &[row(Kind::Label, "Turn into"), item],
            &Style {
                quiet_labels: true,
                ..PLAIN
            },
            &mut sixes,
        );
        assert_eq!(
            (placed.places[0].words.y, placed.places[0].words_font),
            (11.0, QUIET_LABEL_FONT)
        );
        assert_eq!(placed.places[1].keys_font, QUIET_KEYS_FONT);
    }
}
