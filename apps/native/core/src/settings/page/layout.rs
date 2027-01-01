//! Layout of the settings window's page (`Page`). A scrolling column spans the window; the page
//! sits 40 pt down in it, centred, at most 960 pt wide and at least 48 pt from the window's sides.
//! It holds the control that leads back, the title or the pages' names with a control at the right,
//! the summary, then each section's heading over a box of rows, or over the rows alone when the
//! section is open. A sheet's sections stand in two columns, each under the shorter one, and in one
//! where two are too narrow for a row. A shell builds a view for each control (`Page::controls`),
//! reports its size, and draws the boxes, lines and text at these frames, in points from the page's
//! top-left.

use super::{Control, Page, Row, Section, CONTROL_GAP};
use crate::board::card::Font;
use crate::dialog::layout::{Line, Measure, Size, UNBOUNDED};
use crate::geometry::Rect;
use crate::text::wrap::{self, Breaks};
use crate::theme::Token;

/// The page's top offset in the column, its side margin and its width limits. It is centred
/// and as wide as the column less the margins, within the limits.
const PAGE_TOP: f64 = 40.0;
const PAGE_SIDE: f64 = 48.0;
const PAGE_MAX: f64 = 960.0;
const PAGE_MIN: f64 = 200.0;
/// Under the control that leads back, and under the title and its summary.
const BACK_GAP: f64 = 8.0;
const TITLE_GAP: f64 = 24.0;
/// Between the rows of an open section.
const OPEN_GAP: f64 = 16.0;
/// Between the title's line and the control that has no room beside it.
const FLOWED_GAP: f64 = 12.0;
/// Between a sheet's columns, and how wide one is at least.
const COLUMN_GAP: f64 = 24.0;
const COLUMN_MIN: f64 = 360.0;

/// How far a page's sections and rows stand apart.
#[derive(Clone, Copy)]
struct Air {
    /// Around a box's row, above and under it together.
    row: f64,
    /// Under a section's heading, and under the section.
    heading: f64,
    section: f64,
}

const AIRY: Air = Air {
    row: 32.0,
    heading: 16.0,
    section: 40.0,
};
/// A sheet's.
const CLOSE: Air = Air {
    row: 10.0,
    heading: 8.0,
    section: 24.0,
};

const TITLE_FONT: Font = Font::sans(20.0, Font::SEMIBOLD);
const TITLE_LINE: f64 = 28.0;
/// The line of the pages' names, as tall on every page so that they stay where they are: what the
/// tallest control beside them takes.
const TABS_LINE: f64 = 36.0;
const TEXT_FONT: Font = Font::sans(14.0, Font::REGULAR);
const LABEL_FONT: Font = Font::sans(14.0, Font::MEDIUM);
const SMALL_FONT: Font = Font::sans(12.0, Font::REGULAR);
const LINE: f64 = 20.0;
const SMALL_LINE: f64 = 16.0;
/// Text alone at the right of a row sits in a line of page text, which is this tall.
const PAGE_LINE: f64 = 24.0;
/// Opacity of a section's description relative to its colour.
const QUIET: f64 = 0.7;
/// A box's inset for its rows: 16 pt of padding plus the 1 px edge.
const INSET: f64 = 17.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// The page's column, which scrolls.
    pub column: Rect,
    /// What scrolls in the column, and the page on it.
    pub document: Rect,
    pub page_frame: Rect,
    pub page: PageLayout,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageLayout {
    pub height: f64,
    /// The sections' boxes, and the lines between their rows.
    pub boxes: Vec<Rect>,
    pub dividers: Vec<Rect>,
    pub lines: Vec<Line>,
    /// Each control, in the order `Page::controls` lists them.
    pub controls: Vec<Placed>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placed {
    pub frame: Rect,
    /// Text set in a line of page text (Inter 16 on 24 px lines) rather than as a flex item, so it
    /// sits on the baseline as a lone `<span>` in a `<div>` does.
    pub page_line: bool,
}

/// How wide the page is in a window this wide, which is the room a control alone in a row of
/// an open section has.
pub fn page_width(width: f64) -> f64 {
    (width - 2.0 * PAGE_SIDE).clamp(PAGE_MIN, PAGE_MAX)
}

/// Lays out `page` in a `width` by `height` settings window, with control sizes in
/// `Page::controls` order.
pub fn window(
    page: &Page,
    width: f64,
    height: f64,
    sizes: &[Size],
    measure: &mut Measure,
) -> Window {
    let column = Rect::new(0.0, 0.0, width, height);
    let content = page_width(width);
    let page = lay_out(page, content, sizes, measure);
    Window {
        column,
        document: Rect::new(0.0, 0.0, width, page.height + 2.0 * PAGE_TOP),
        page_frame: Rect::new(
            ((width - content) / 2.0).max(0.0).round(),
            PAGE_TOP,
            content,
            page.height,
        ),
        page,
    }
}

/// Controls placed side by side, `gap` apart and centred on a common line: their combined size
/// and each one's frame from the group's top-left.
struct Group {
    size: Size,
    members: Vec<Placed>,
}

impl Group {
    fn of(controls: &[&Control], sizes: &[Size]) -> Option<Self> {
        match (controls, sizes) {
            ([], _) | (_, []) => None,
            // Text alone at the right of a row is a span in a block, not a flex item.
            ([Control::Words { .. }], [size]) => {
                let size = Size {
                    width: size.width,
                    height: PAGE_LINE,
                };
                Some(Self {
                    size,
                    members: vec![Placed {
                        frame: Rect::new(0.0, 0.0, size.width, size.height),
                        page_line: true,
                    }],
                })
            }
            _ => {
                let height = sizes.iter().map(|size| size.height).fold(0.0, f64::max);
                let mut x = 0.0;
                let members = sizes
                    .iter()
                    .map(|size| {
                        let frame = Rect::new(
                            x,
                            ((height - size.height) / 2.0).round(),
                            size.width,
                            size.height,
                        );
                        x += size.width + CONTROL_GAP;
                        Placed {
                            frame,
                            page_line: false,
                        }
                    })
                    .collect();
                Some(Self {
                    size: Size {
                        width: x - CONTROL_GAP,
                        height,
                    },
                    members,
                })
            }
        }
    }

    fn one(size: Size) -> Self {
        Self {
            size,
            members: vec![Placed {
                frame: Rect::new(0.0, 0.0, size.width, size.height),
                page_line: false,
            }],
        }
    }

    /// Writes the controls' frames into `placed` from index `first`, with the group's top-left at
    /// (`x`, `y`).
    fn put(&self, x: f64, y: f64, first: usize, placed: &mut [Placed]) {
        for (index, member) in self.members.iter().enumerate() {
            placed[first + index] = Placed {
                frame: Rect::new(
                    x + member.frame.x,
                    y + member.frame.y,
                    member.frame.width,
                    member.frame.height,
                ),
                ..*member
            };
        }
    }
}

/// The control sizes in `Page::controls` order, consumed in that order.
struct Sizes<'a> {
    sizes: &'a [Size],
    next: usize,
}

/// The size of a control the shell gave no size for.
const NO_SIZE: Size = Size {
    width: 0.0,
    height: 0.0,
};

impl Sizes<'_> {
    /// The next control: its index in page order, and its size.
    fn one(&mut self) -> (usize, Size) {
        let (first, sizes) = self.take(1);
        (first, sizes[0])
    }

    /// The next `count` controls: the first one's index in page order, and their sizes. A missing
    /// size is `NO_SIZE`.
    fn take(&mut self, count: usize) -> (usize, Vec<Size>) {
        let first = self.next;
        self.next += count;
        (
            first,
            (first..self.next)
                .map(|index| self.sizes.get(index).copied().unwrap_or(NO_SIZE))
                .collect(),
        )
    }
}

/// A row's controls as one group, if it has any, and the first one's index in page order;
/// before them the control in its label's place, with its index.
struct RowControls {
    lead: Option<(usize, Size)>,
    group: Option<Group>,
    first: usize,
}

impl RowControls {
    /// The sizes of `row`'s controls, taken in page order: its lead, then the rest.
    fn of(row: &Row, sizes: &mut Sizes) -> Self {
        let lead = row.lead.as_ref().map(|_| sizes.one());
        let (first, row_sizes) = sizes.take(row.controls.len());
        let controls: Vec<&Control> = row.controls.iter().collect();
        Self {
            lead,
            group: Group::of(&controls, &row_sizes),
            first,
        }
    }

    fn size(&self) -> Size {
        self.group.as_ref().map_or(NO_SIZE, |group| group.size)
    }

    /// The group, if there is one, with its top-left at (`x`, `y`).
    fn put(&self, x: f64, y: f64, placed: &mut [Placed]) {
        if let Some(group) = &self.group {
            group.put(x, y, self.first, placed);
        }
    }
}

/// `lines` one under another from (`x`, `top`), each `height` tall.
fn stacked<'a>(
    lines: &'a [String],
    x: f64,
    top: f64,
    width: f64,
    height: f64,
    font: Font,
    color: Token,
) -> impl Iterator<Item = Line> + 'a {
    lines.iter().enumerate().map(move |(index, line)| {
        Line::new(
            line,
            x,
            top + index as f64 * height,
            width,
            height,
            font,
            color,
        )
    })
}

/// Lays a page out top to bottom, `width` wide; `y` is where the next item goes.
struct PageWriter<'m, 'f> {
    width: f64,
    y: f64,
    air: Air,
    placed: PageLayout,
    measure: &'m mut Measure<'f>,
}

fn lay_out(page: &Page, width: f64, sizes: &[Size], measure: &mut Measure) -> PageLayout {
    let mut writer = PageWriter {
        width,
        y: 0.0,
        air: if page.sheet { CLOSE } else { AIRY },
        placed: PageLayout {
            controls: vec![Placed::default(); page.controls().count()],
            ..PageLayout::default()
        },
        measure,
    };
    let mut sizes = Sizes { sizes, next: 0 };
    writer.put_title(page, &mut sizes);
    if page.sheet && width >= 2.0 * COLUMN_MIN + COLUMN_GAP {
        writer.put_columns(&page.sections, &mut sizes);
    } else {
        for section in &page.sections {
            writer.put_section(section, &mut sizes);
        }
    }
    writer.placed.height = writer.y;
    writer.placed
}

impl PageWriter<'_, '_> {
    /// `text` wrapped per `breaks` onto lines no wider than `width` in `font`.
    fn wrap_lines(&mut self, text: &str, width: f64, breaks: Breaks, font: Font) -> Vec<String> {
        wrap::lines(text, width, breaks, &mut |line| (self.measure)(line, font))
    }

    /// The sections in two columns, each section under the shorter one.
    fn put_columns(&mut self, sections: &[Section], sizes: &mut Sizes) {
        let page = self.width;
        self.width = (page - COLUMN_GAP) / 2.0;
        let mut ends = [self.y; 2];
        for section in sections {
            let side = usize::from(ends[1] < ends[0]);
            self.y = ends[side];
            let controls = sizes.next;
            let placed = &self.placed;
            let (boxes, dividers) = (placed.boxes.len(), placed.dividers.len());
            let lines = placed.lines.len();
            self.put_section(section, sizes);
            ends[side] = self.y;
            // It was put at the page's left.
            let right = side as f64 * (self.width + COLUMN_GAP);
            let placed = &mut self.placed;
            let frames = (placed.boxes[boxes..].iter_mut())
                .chain(&mut placed.dividers[dividers..])
                .chain(placed.lines[lines..].iter_mut().map(|line| &mut line.frame))
                .chain(
                    placed.controls[controls..sizes.next]
                        .iter_mut()
                        .map(|control| &mut control.frame),
                );
            frames.for_each(|frame| frame.x += right);
        }
        self.width = page;
        self.y = ends[0].max(ends[1]);
    }

    /// The control that leads back, the title or the pages' names with a control at the right, and
    /// the summary. A control with no room beside the names is under them.
    fn put_title(&mut self, page: &Page, sizes: &mut Sizes) {
        let width = self.width;
        if page.back.is_some() {
            let (first, size) = sizes.one();
            Group::one(size).put(0.0, self.y, first, &mut self.placed.controls);
            self.y += size.height + BACK_GAP;
        }
        let tabs = page.tabs.as_ref().map(|_| sizes.one());
        let mut action = page.action.as_ref().map(|_| sizes.one());
        let mut under = None;
        if let Some((_, names)) = tabs {
            under = action.take_if(|(_, size)| names.width + 16.0 + size.width > width);
        }
        // The title's line is as tall as the control beside it, with the title centred in it.
        let line = tabs.map_or(TITLE_LINE, |_| TABS_LINE);
        let (header, room) = action.map_or((line, width), |(_, size)| {
            (line.max(size.height), width - size.width - 16.0)
        });
        if let Some((first, size)) = tabs {
            let y = self.y + (header - size.height) / 2.0;
            Group::one(size).put(0.0, y, first, &mut self.placed.controls);
        } else {
            self.placed.lines.push(Line::new(
                &page.title,
                0.0,
                self.y + (header - TITLE_LINE) / 2.0,
                room,
                TITLE_LINE,
                TITLE_FONT,
                Token::Foreground,
            ));
        }
        if let Some((first, size)) = action {
            Group::one(size).put(
                width - size.width,
                self.y + (header - size.height) / 2.0,
                first,
                &mut self.placed.controls,
            );
        }
        self.y += header;
        if let Some((first, size)) = under {
            self.y += FLOWED_GAP;
            Group::one(size).put(0.0, self.y, first, &mut self.placed.controls);
            self.y += size.height;
        }
        if let Some(summary) = &page.summary {
            self.y += 4.0;
            // The description wraps between words to the page's width.
            let lines = self.wrap_lines(summary, width, Breaks::Words, TEXT_FONT);
            self.placed.lines.extend(stacked(
                &lines,
                0.0,
                self.y,
                UNBOUNDED,
                LINE,
                TEXT_FONT,
                Token::MutedForeground,
            ));
            self.y += lines.len() as f64 * LINE;
        }
        self.y += TITLE_GAP;
    }

    /// A section's heading, when it has anything to say, then its rows: in a box, or on the
    /// page itself when the section is open.
    fn put_section(&mut self, section: &Section, sizes: &mut Sizes) {
        let action = section.action.as_ref().map(|_| sizes.one());
        let rows: Vec<RowControls> = section
            .rows
            .iter()
            .map(|row| RowControls::of(row, sizes))
            .collect();
        if !section.label.is_empty() || section.description.is_some() || action.is_some() {
            self.put_section_heading(section, action);
        }
        if section.open {
            self.put_open_rows(&section.rows, &rows);
        } else {
            self.put_boxed_rows(&section.rows, &rows);
        }
        self.y += self.air.section;
    }

    /// An open section's rows, on the page itself with a gap between them.
    fn put_open_rows(&mut self, rows: &[Row], controls: &[RowControls]) {
        for (index, (row, controls)) in rows.iter().zip(controls).enumerate() {
            if index > 0 {
                self.y += OPEN_GAP;
            }
            self.put_row(row, controls, 0.0, 0.0);
        }
    }

    /// A section's rows in its box, with a line between them.
    fn put_boxed_rows(&mut self, rows: &[Row], controls: &[RowControls]) {
        let top = self.y;
        // The box's 1 px edge is above its first row and below its last.
        self.y += 1.0;
        for (index, (row, controls)) in rows.iter().zip(controls).enumerate() {
            self.divide_from_above(index);
            self.put_row(row, controls, INSET, self.air.row);
        }
        self.y += 1.0;
        self.placed
            .boxes
            .push(Rect::new(0.0, top, self.width, self.y - top));
    }

    /// The section's label and description, and its action, `(first, size)`, at the right.
    fn put_section_heading(&mut self, section: &Section, action: Option<(usize, Size)>) {
        let width = self.width;
        // The heading is as tall as the control beside it, with the label centred in it.
        let mut header = LINE;
        if let (None, Some((_, size))) = (&section.description, &action) {
            header = header.max(size.height);
        }
        self.placed.lines.push(Line::new(
            &section.label,
            0.0,
            self.y + (header - LINE) / 2.0,
            width,
            LINE,
            LABEL_FONT,
            Token::MutedForeground,
        ));
        if let Some(description) = &section.description {
            self.placed.lines.push(Line {
                opacity: QUIET,
                ..Line::new(
                    description,
                    0.0,
                    self.y + 24.0,
                    width,
                    SMALL_LINE,
                    SMALL_FONT,
                    Token::MutedForeground,
                )
            });
            header = 40.0;
        }
        if let Some((first, size)) = action {
            Group::one(size).put(
                width - size.width,
                self.y + (header - size.height) / 2.0,
                first,
                &mut self.placed.controls,
            );
        }
        self.y += header + self.air.heading;
    }

    /// A row's divider is its own top edge and takes 1 pt of the row. The first row has none.
    fn divide_from_above(&mut self, index: usize) {
        if index > 0 {
            self.placed
                .dividers
                .push(Rect::new(1.0, self.y, self.width - 2.0, 1.0));
            self.y += 1.0;
        }
    }

    /// A row too narrow for its lead beside its controls: the lead, cut to the row's width,
    /// then the controls under it from the left, on as many lines as they need.
    fn put_flowed_row(
        &mut self,
        (lead_at, lead): (usize, Size),
        group: &Group,
        first: usize,
        inset: f64,
        around: f64,
    ) {
        let room = self.width - 2.0 * inset;
        let mut y = self.y + around / 2.0;
        let lead = Size {
            width: lead.width.min(room),
            height: lead.height,
        };
        Group::one(lead).put(inset, y, lead_at, &mut self.placed.controls);
        y += lead.height + CONTROL_GAP;
        let mut x = 0.0;
        for (index, member) in group.members.iter().enumerate() {
            let frame = member.frame;
            if x > 0.0 && x + frame.width > room {
                x = 0.0;
                y += group.size.height + CONTROL_GAP;
            }
            self.placed.controls[first + index] = Placed {
                frame: Rect::new(inset + x, y + frame.y, frame.width, frame.height),
                ..*member
            };
            x += frame.width + CONTROL_GAP;
        }
        self.y = y + group.size.height + around / 2.0;
    }

    /// A row's label, or its lead, at the left, centred on its controls at the right, `inset`
    /// from the sides. The row is `around` taller than the tallest of them.
    fn put_row(&mut self, row: &Row, controls: &RowControls, inset: f64, around: f64) {
        if let (Some(lead), Some(group)) = (controls.lead, &controls.group) {
            if lead.1.width + 16.0 + group.size.width > self.width - 2.0 * inset {
                return self.put_flowed_row(lead, group, controls.first, inset, around);
            }
        }
        let size = controls.size();
        let lead = controls.lead.map_or(NO_SIZE, |(_, size)| size);
        let said = !row.label.is_empty();
        // A box's row is never shorter than a line of its label; an open one is as short as
        // what is in it.
        let least = if said || around > 0.0 { LINE } else { 0.0 };
        let row_height = around + least.max(size.height).max(lead.height);
        if said {
            let beside = controls.group.as_ref().map_or(0.0, |_| size.width + 16.0);
            self.placed.lines.push(Line::new(
                &row.label,
                inset,
                self.y + (row_height - LINE) / 2.0,
                self.width - 2.0 * inset - beside,
                LINE,
                LABEL_FONT,
                Token::Foreground,
            ));
        }
        self.put_row_controls(controls, said, inset, row_height);
        self.y += row_height;
    }

    /// A row's lead at the left and its controls at the right, centred in `row_height`.
    fn put_row_controls(
        &mut self,
        controls: &RowControls,
        said: bool,
        inset: f64,
        row_height: f64,
    ) {
        let size = controls.size();
        if let Some((first, lead)) = controls.lead {
            Group::one(lead).put(
                inset,
                self.y + (row_height - lead.height) / 2.0,
                first,
                &mut self.placed.controls,
            );
        }
        // Controls with nothing at their left are centred: the themes' tiles.
        let x = if said || controls.lead.is_some() {
            self.width - inset - size.width
        } else {
            ((self.width - size.width) / 2.0).round()
        };
        controls.put(
            x,
            self.y + (row_height - size.height) / 2.0,
            &mut self.placed.controls,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::typeset::test_measure::sevens;

    fn size(width: f64, height: f64) -> Size {
        Size { width, height }
    }

    /// A control that hands back `action`, for a test that only places it.
    fn slider(action: &str) -> Control {
        Control::Slider {
            action: action.to_owned(),
            value: 0.0,
            most: 100.0,
        }
    }

    #[test]
    fn the_page_is_centred_at_most_960_wide_and_sits_40_down() {
        let page = Page::titled("Appearance");
        let wide = window(&page, 1400.0, 900.0, &[], &mut sevens);
        assert_eq!(wide.column, Rect::new(0.0, 0.0, 1400.0, 900.0));
        assert_eq!(wide.page_frame, Rect::new(220.0, 40.0, 960.0, 28.0 + 24.0));
        assert_eq!(wide.document, Rect::new(0.0, 0.0, 1400.0, 52.0 + 80.0));
        assert_eq!(page_width(1400.0), 960.0);
        // A narrower window keeps 48 pt either side of the page, and the page at least 200 pt wide.
        let narrow = window(&page, 600.0, 600.0, &[], &mut sevens);
        assert_eq!(
            (narrow.page_frame.x, narrow.page_frame.width),
            (48.0, 504.0)
        );
        let narrowest = window(&page, 240.0, 600.0, &[], &mut sevens);
        assert_eq!(
            (narrowest.page_frame.x, narrowest.page_frame.width),
            (20.0, 200.0)
        );
    }

    #[test]
    fn a_row_centres_its_words_and_its_controls_at_the_right_and_rows_are_divided() {
        let mut page = Page::titled("Appearance");
        page.summary = Some("word ".repeat(30));
        let mut section = Section::new("Light");
        section.action = Some(slider("reset"));
        page.sections.push(section);
        page.row(Row::new("Accent").with(slider("name")));
        page.row(
            Row::new("Contrast")
                .with(slider("a"))
                .with(Control::words("on")),
        );
        let sizes = [
            size(60.0, 26.0),
            size(192.0, 26.0),
            size(32.0, 18.4),
            size(14.0, 20.0),
        ];
        let placed = lay_out(&page, 700.0, &sizes, &mut sevens);
        // 30 words of 28 and a space: 20 on the first line of 700.
        let summary: Vec<&Line> = placed
            .lines
            .iter()
            .filter(|line| line.text.starts_with("word"))
            .collect();
        assert_eq!(summary.len(), 2);
        assert_eq!(
            (summary[1].frame.y, summary[1].frame.width),
            (32.0 + 20.0, UNBOUNDED)
        );
        // The heading is as tall as Reset, which sits at the right of it.
        let heading = 28.0 + 4.0 + 40.0 + 24.0;
        assert_eq!(
            placed.controls[0].frame,
            Rect::new(640.0, heading, 60.0, 26.0)
        );
        let label = placed
            .lines
            .iter()
            .find(|line| line.text == "Light" && line.font == LABEL_FONT)
            .expect("the heading");
        assert_eq!(label.frame.y, heading + 3.0);
        // The first row: 32 pt around its label, with its control centred on it.
        let top = heading + 26.0 + 16.0;
        assert_eq!(
            placed.controls[1].frame,
            Rect::new(700.0 - 17.0 - 192.0, top + 1.0 + 16.0, 192.0, 26.0)
        );
        let accent = placed
            .lines
            .iter()
            .find(|line| line.text == "Accent")
            .expect("the label");
        assert_eq!(
            (accent.frame.y, accent.frame.width, accent.color),
            (
                top + 1.0 + 19.0,
                700.0 - 34.0 - 192.0 - 16.0,
                Token::Foreground
            )
        );
        // The second row is under its dividing line; its controls side by side, 8 apart.
        assert_eq!(placed.dividers, [Rect::new(1.0, top + 59.0, 698.0, 1.0)]);
        let second = top + 60.0;
        assert_eq!(
            placed.controls[2].frame,
            Rect::new(700.0 - 17.0 - 54.0, second + 17.0, 32.0, 18.4)
        );
        assert_eq!(
            placed.controls[3].frame,
            Rect::new(700.0 - 17.0 - 14.0, second + 16.0, 14.0, 20.0)
        );
        assert_eq!(
            placed.boxes,
            [Rect::new(0.0, top, 700.0, 1.0 + 58.0 + 1.0 + 52.0 + 1.0)]
        );
        assert_eq!(placed.height, top + 113.0 + 40.0);
    }

    #[test]
    fn words_alone_stand_in_a_page_line() {
        let mut page = Page::titled("Appearance");
        page.sections.push(Section::new("Theme"));
        page.row(Row::new("Theme").with(Control::words("Dark")));
        let placed = lay_out(&page, 600.0, &[size(14.0, 20.0)], &mut sevens);
        let top = 28.0 + 24.0 + 20.0 + 16.0;
        assert_eq!(
            placed.controls[0],
            Placed {
                frame: Rect::new(600.0 - 17.0 - 14.0, top + 1.0 + 16.0, 14.0, 24.0),
                page_line: true
            }
        );
    }

    #[test]
    fn a_page_opened_from_another_leads_back_over_its_title_which_has_a_control_at_its_right() {
        let mut page = Page::titled("Kingdom");
        page.back = Some(slider("back"));
        page.action = Some(slider("mode"));
        let placed = lay_out(
            &page,
            900.0,
            &[size(70.0, 26.0), size(240.0, 36.0)],
            &mut sevens,
        );
        assert_eq!(placed.controls[0].frame, Rect::new(0.0, 0.0, 70.0, 26.0));
        // The title is centred in a line as tall as the control beside it, and stops short of it.
        let top = 26.0 + 8.0;
        assert_eq!(placed.controls[1].frame, Rect::new(660.0, top, 240.0, 36.0));
        let title = &placed.lines[0];
        assert_eq!(
            (title.frame.y, title.frame.width),
            (top + 4.0, 900.0 - 240.0 - 16.0)
        );
        assert_eq!(placed.height, top + 36.0 + 24.0);
    }

    #[test]
    fn the_pages_names_stand_for_the_title_and_a_control_with_no_room_beside_them_is_under() {
        let mut page = Page::titled("Appearance");
        page.tabs = Some(slider("tabs"));
        page.action = Some(slider("mode"));
        let sizes = [size(230.0, 28.0), size(390.0, 36.0)];
        let wide = lay_out(&page, 960.0, &sizes, &mut sevens);
        assert!(wide.lines.is_empty(), "the names are the title");
        assert_eq!(wide.controls[0].frame, Rect::new(0.0, 4.0, 230.0, 28.0));
        assert_eq!(wide.controls[1].frame, Rect::new(570.0, 0.0, 390.0, 36.0));
        assert_eq!(wide.height, 36.0 + 24.0);
        let narrow = lay_out(&page, 624.0, &sizes, &mut sevens);
        assert_eq!(narrow.controls[0].frame, Rect::new(0.0, 4.0, 230.0, 28.0));
        assert_eq!(narrow.controls[1].frame, Rect::new(0.0, 48.0, 390.0, 36.0));
        assert_eq!(narrow.height, 48.0 + 36.0 + 24.0);
        // A page with no control there has the names in the same place.
        page.action = None;
        let bare = lay_out(&page, 960.0, &sizes[..1], &mut sevens);
        assert_eq!(bare.controls[0].frame, wide.controls[0].frame);
    }

    #[test]
    fn a_sheet_has_two_columns_each_section_under_the_shorter_and_one_when_narrow() {
        let mut page = Page::titled("Shortcuts");
        page.sheet = true;
        for (name, rows) in [("Go", 3), ("Tabs", 1), ("Window", 1), ("App", 1)] {
            page.sections.push(Section::new(name));
            for _ in 0..rows {
                page.row(Row::new(name).with(slider("keys")));
            }
        }
        let sizes = [size(50.0, 26.0); 6];
        let placed = lay_out(&page, 960.0, &sizes, &mut sevens);
        let top = 28.0 + 24.0;
        // A heading of 20 with 8 under it, then the box: 36 a row, its edges and its dividers.
        let tall = |rows: f64| rows * 36.0 + 2.0 + (rows - 1.0);
        let second = top + 28.0 + tall(1.0) + 24.0;
        let third = second + 28.0 + tall(1.0) + 24.0;
        let boxes = [
            Rect::new(0.0, top + 28.0, 468.0, tall(3.0)),
            Rect::new(492.0, top + 28.0, 468.0, tall(1.0)),
            Rect::new(492.0, second + 28.0, 468.0, tall(1.0)),
            Rect::new(0.0, top + 28.0 + tall(3.0) + 24.0 + 28.0, 468.0, tall(1.0)),
        ];
        assert!(
            top + 28.0 + tall(3.0) + 24.0 < third,
            "the left one is shorter"
        );
        assert_eq!(placed.boxes, boxes);
        assert_eq!(placed.dividers[0].x, 1.0);
        // The keys of the right column end 17 before its edge, and its words begin 17 after it.
        assert_eq!(placed.controls[3].frame.x, 960.0 - 17.0 - 50.0);
        let label = |text: &str| {
            let mut lines = placed.lines.iter().filter(|line| line.text == text);
            (
                lines.next().expect(text).frame.x,
                lines.next().expect(text).frame.x,
            )
        };
        assert_eq!(label("Tabs"), (492.0, 492.0 + 17.0));
        assert_eq!(label("Go"), (0.0, 17.0));
        let left = top + 28.0 + tall(3.0) + 24.0 + 28.0 + tall(1.0) + 24.0;
        assert_eq!(placed.height, left, "as tall as the taller one");

        let narrow = lay_out(&page, 700.0, &sizes, &mut sevens);
        assert!(narrow
            .boxes
            .iter()
            .all(|one| (one.x, one.width) == (0.0, 700.0)));
    }

    #[test]
    fn an_open_section_lays_its_rows_on_the_page_with_no_heading_box_or_lines() {
        let mut page = Page::titled("Appearance");
        page.sections.push(Section::open());
        page.row(
            Row::led_by(slider("in use"))
                .with(Control::words("New daily"))
                .with(slider("daily")),
        );
        page.row(Row::new("").with(slider("tiles")));
        let sizes = [
            size(200.0, 46.0),
            size(60.0, 20.0),
            size(160.0, 26.0),
            size(900.0, 5000.0),
        ];
        let placed = lay_out(&page, 900.0, &sizes, &mut sevens);
        assert!(placed.boxes.is_empty() && placed.dividers.is_empty());
        assert_eq!(
            placed.lines.len(),
            1,
            "only the title: no heading, no label"
        );
        // The row is as tall as its lead, which is at the left; its controls at the right.
        let top = 28.0 + 24.0;
        assert_eq!(placed.controls[0].frame, Rect::new(0.0, top, 200.0, 46.0));
        assert_eq!(
            placed.controls[1].frame,
            Rect::new(900.0 - 228.0, top + 10.0 + 3.0, 60.0, 20.0)
        );
        assert_eq!(
            placed.controls[2].frame,
            Rect::new(900.0 - 160.0, top + 10.0, 160.0, 26.0)
        );
        // The tiles take the page's whole width, 16 pt under the row above.
        let tiles = top + 46.0 + 16.0;
        assert_eq!(
            placed.controls[3].frame,
            Rect::new(0.0, tiles, 900.0, 5000.0)
        );
        assert_eq!(placed.height, tiles + 5000.0 + 40.0);
    }

    #[test]
    fn a_row_too_narrow_for_its_lead_beside_its_controls_puts_them_under_it() {
        let mut page = Page::titled("Appearance");
        page.sections.push(Section::open());
        page.row(
            Row::led_by(slider("in use"))
                .with(Control::words("New theme daily"))
                .with(slider("daily"))
                .with(slider("customize")),
        );
        let sizes = [
            size(400.0, 46.0),
            size(100.0, 20.0),
            size(160.0, 26.0),
            size(110.0, 26.0),
        ];
        // 400 + 16 + 386 fit in 900, and not in 300, where the third control does not fit
        // beside the first two either.
        let wide = lay_out(&page, 900.0, &sizes, &mut sevens);
        assert_eq!(wide.controls[3].frame.x, 900.0 - 110.0);
        let narrow = lay_out(&page, 300.0, &sizes, &mut sevens);
        let top = 28.0 + 24.0;
        assert_eq!(narrow.controls[0].frame, Rect::new(0.0, top, 300.0, 46.0));
        let under = top + 46.0 + 8.0;
        assert_eq!(
            narrow.controls[1].frame,
            Rect::new(0.0, under + 3.0, 100.0, 20.0)
        );
        assert_eq!(
            narrow.controls[2].frame,
            Rect::new(108.0, under, 160.0, 26.0)
        );
        assert_eq!(
            narrow.controls[3].frame,
            Rect::new(0.0, under + 26.0 + 8.0, 110.0, 26.0)
        );
        assert_eq!(narrow.height, under + 26.0 + 8.0 + 26.0 + 40.0);
    }

    #[test]
    fn a_boxed_section_with_nothing_to_say_has_no_heading() {
        let mut page = Page::titled("Kingdom");
        page.sections.push(Section::new(""));
        page.row(Row::new("Picture").with(slider("picture")));
        let placed = lay_out(&page, 600.0, &[size(192.0, 26.0)], &mut sevens);
        let top = 28.0 + 24.0;
        assert_eq!(placed.boxes, [Rect::new(0.0, top, 600.0, 60.0)]);
        assert_eq!(placed.lines.len(), 2, "the title and the row's label");
    }
}
