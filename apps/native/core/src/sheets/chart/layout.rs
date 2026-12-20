//! Places a chart's marks in the frame its sheet gives it, for the shell to draw. A chart is a
//! surface over the cells, on the view's ground with a line around it. Its title, labels, legend
//! and lines are the theme's words and lines (Design rules: monochrome chrome), so it reads in
//! light and dark as the grid does; only its data are in colour.
//!
//! A series, or a pie's slice, is drawn in the colour its chart gives it, and otherwise in the
//! app's colours for charts: eight hues with a step of each for light and for dark, in an order
//! that keeps neighbours apart for eyes that see colour differently. Either is then moved in
//! lightness, its hue kept, until it stands 3:1 from the ground, as the terminal's colours are
//! (`theme::raise_contrast`): a colour picked for a white page still reads on a dark one.
//!
//! Text is never turned: the title of the axis down the left stands over its labels, and the
//! title of the axis along the bottom under its labels. Category labels that would overlap are
//! thinned to every second, third… one.

use super::{Axis, Blanks, Chart, Direction, Grouping, Kind, Series, Side};
use crate::board::card::Font;
use crate::deck::Colour;
use crate::dialog::layout::{Line, Measure};
use crate::geometry::Rect;
use crate::sheets::workbook::format_number;
use crate::theme::{oklch_to_srgb8, raise_contrast, srgb8_to_oklch, Mode, Oklch, Token};

/// The room inside a chart's line, around everything it draws.
const PADDING: f64 = 12.0;
/// The room between two parts: the title and the plot, the legend and the plot, labels and the
/// plot.
const GAP: f64 = 8.0;
const TITLE_FONT: Font = Font::sans(14.0, Font::SEMIBOLD);
const TITLE_LINE: f64 = 20.0;
const LABEL_FONT: Font = Font::sans(11.0, Font::REGULAR);
const LABEL_LINE: f64 = 14.0;
/// The least room between two labels along an axis.
const LABEL_GAP: f64 = 6.0;
const LEGEND_FONT: Font = Font::sans(12.0, Font::REGULAR);
const LEGEND_LINE: f64 = 18.0;
const SWATCH: f64 = 8.0;
const SWATCH_GAP: f64 = 6.0;
/// The room between two entries of a legend along the top or bottom.
const ENTRY_GAP: f64 = 14.0;
/// The most of a chart's width a legend at its side, or labels down its left, take.
const SIDE_SHARE_MOST: f64 = 0.35;
/// The least room between two steps of a value axis.
const STEP_ROOM: f64 = 36.0;
/// The most steps a value axis is divided into.
const STEPS_MOST: f64 = 10.0;
const LINE_WIDTH: f64 = 2.0;
const MARKER: f64 = 6.0;
/// A rule's thickness: a gridline, an axis, the chart's own line.
const RULE: f64 = 1.0;
/// The ground left between two bars of a category, and between two slices of a pie.
const BAR_GAP: f64 = 1.0;
const SLICE_GAP: f64 = 2.0;
/// The most degrees of a pie's edge one straight piece stands for.
const ARC_STEP_DEGREES: f64 = 3.0;
/// How far a data colour stands from the ground, as text's floors are counted.
const DATA_MINIMUM_RATIO: f64 = 3.0;
/// A line chart's values start at zero unless they spread over less than this share of the
/// largest, as Excel's do.
const ZERO_SPREAD_SHARE: f64 = 1.0 / 6.0;
const GENERAL: &str = "General";
/// A step's value is rounded to a billionth before it is written.
const STEP_TAIL_CUT: f64 = 1e9;
/// How a chart stacked to 100% labels its value axis.
const FILLED_FORMAT: &str = "0%";

/// The app's colours for charts, for a light ground and for a dark one: blue, orange, aqua,
/// yellow, magenta, green, violet, red.
const LIGHT: [Colour; 8] = [
    Colour::opaque(0x25, 0x7d, 0xe0),
    Colour::opaque(0xf4, 0x72, 0x30),
    Colour::opaque(0x00, 0xb8, 0x94),
    Colour::opaque(0xf2, 0xa6, 0x00),
    Colour::opaque(0xee, 0x7f, 0xac),
    Colour::opaque(0x00, 0x8a, 0x17),
    Colour::opaque(0x6a, 0x4c, 0xe2),
    Colour::opaque(0xec, 0x46, 0x47),
];
const DARK: [Colour; 8] = [
    Colour::opaque(0x33, 0x8c, 0xed),
    Colour::opaque(0xe7, 0x66, 0x24),
    Colour::opaque(0x00, 0xa8, 0x88),
    Colour::opaque(0xd2, 0x8e, 0x05),
    Colour::opaque(0xe2, 0x4d, 0x8b),
    Colour::opaque(0x0a, 0xac, 0x23),
    Colour::opaque(0x98, 0x87, 0xef),
    Colour::opaque(0xeb, 0x62, 0x63),
];

/// What a mark is drawn in: a colour of the theme (the chart's ground, rules and words), or one
/// of the chart's data colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ink {
    Theme(Token),
    Data(Colour),
}

/// One thing a chart draws, in the grid's points.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// A filled box.
    Fill {
        frame: Rect,
        ink: Ink,
    },
    /// A filled circle in a box: a point's marker.
    Dot {
        frame: Rect,
        ink: Ink,
    },
    /// A line through points, `width` thick.
    Stroke {
        points: Vec<(f64, f64)>,
        width: f64,
        ink: Ink,
    },
    /// A filled shape whose edge runs through points: an area, a slice.
    Shape {
        points: Vec<(f64, f64)>,
        ink: Ink,
    },
    Words(Line),
}

impl Mark {
    /// The mark moved `x` across and `y` down.
    pub fn moved(mut self, x: f64, y: f64) -> Self {
        let shift = |points: &mut Vec<(f64, f64)>| {
            for point in points {
                *point = (point.0 + x, point.1 + y);
            }
        };
        match &mut self {
            Mark::Fill { frame, .. } | Mark::Dot { frame, .. } => {
                *frame = Rect::new(frame.x + x, frame.y + y, frame.width, frame.height);
            }
            Mark::Stroke { points, .. } | Mark::Shape { points, .. } => shift(points),
            Mark::Words(line) => {
                line.frame = Rect::new(
                    line.frame.x + x,
                    line.frame.y + y,
                    line.frame.width,
                    line.frame.height,
                );
            }
        }
        self
    }
}

/// What a chart is drawn against: the ground under it, which its data colours stand out from,
/// the theme's mode, and the words for a series with no name, with `{number}` for its
/// number.
#[derive(Clone, Copy, Debug)]
pub struct Look<'a> {
    pub ground: Oklch,
    pub mode: Mode,
    pub unnamed: &'a str,
}

/// The marks of `chart` drawn in `frame`, in the order they are drawn.
pub fn draw(chart: &Chart, frame: Rect, look: &Look, measure: &mut Measure) -> Vec<Mark> {
    let mut marks = surface(frame);
    let mut room = inset(frame, PADDING);
    if let Some(title) = &chart.title {
        let words = (TITLE_FONT, Token::Foreground);
        marks.push(centred(title, room, words, TITLE_LINE, measure));
        room = below(room, TITLE_LINE + GAP);
    }
    let entries = legend_entries(chart, look);
    if let Some(side) = chart.legend.filter(|_| !entries.is_empty()) {
        room = legend(&entries, side, room, measure, &mut marks);
    }
    if room.width < 1.0 || room.height < 1.0 {
        return marks;
    }
    match chart.kind {
        Kind::Pie { hole } => pie(chart, hole, room, look, &mut marks),
        Kind::Scatter => scatter(chart, room, look, measure, &mut marks),
        Kind::Bar(direction, grouping) => {
            let plot = categorical(chart, (direction, grouping), room, measure, &mut marks);
            bars(chart, &plot, grouping, look, &mut marks);
        }
        Kind::Line(grouping) => {
            let plot = categorical(chart, (Direction::Up, grouping), room, measure, &mut marks);
            lines(chart, &plot, grouping, look, &mut marks);
        }
        Kind::Area(grouping) => {
            let plot = categorical(chart, (Direction::Up, grouping), room, measure, &mut marks);
            areas(chart, &plot, grouping, look, &mut marks);
        }
    }
    marks
}

// --- The surface, the title and the legend --------------------------------------------------

/// The chart's ground and the line around it, inside its frame as a cell's lines are.
fn surface(frame: Rect) -> Vec<Mark> {
    let line = |frame: Rect| Mark::Fill {
        frame,
        ink: Ink::Theme(Token::Border),
    };
    vec![
        Mark::Fill {
            frame,
            ink: Ink::Theme(Token::Background),
        },
        line(Rect::new(frame.x, frame.y, frame.width, RULE)),
        line(Rect::new(frame.x, frame.max_y() - RULE, frame.width, RULE)),
        line(Rect::new(frame.x, frame.y, RULE, frame.height)),
        line(Rect::new(frame.max_x() - RULE, frame.y, RULE, frame.height)),
    ]
}

fn inset(frame: Rect, by: f64) -> Rect {
    Rect::new(
        frame.x + by,
        frame.y + by,
        (frame.width - 2.0 * by).max(0.0),
        (frame.height - 2.0 * by).max(0.0),
    )
}

/// What is left of `room` under its top `taken` points.
fn below(room: Rect, taken: f64) -> Rect {
    Rect::new(
        room.x,
        room.y + taken,
        room.width,
        (room.height - taken).max(0.0),
    )
}

/// What is left of `room` over its bottom `taken` points.
fn above(room: Rect, taken: f64) -> Rect {
    Rect::new(room.x, room.y, room.width, (room.height - taken).max(0.0))
}

/// `text` on one line centred across the top of `room` in `words` (a font and a colour), as
/// wide as it is or the room.
fn centred(text: &str, room: Rect, words: (Font, Token), line: f64, measure: &mut Measure) -> Mark {
    let (font, colour) = words;
    let wide = measure(text, font).min(room.width);
    Mark::Words(Line::new(
        text,
        room.x + (room.width - wide) / 2.0,
        room.y,
        room.width,
        line,
        font,
        colour,
    ))
}

/// The legend's entries: the lone series' points where they have colours of their own, else
/// the series, each with its name and colour.
fn legend_entries(chart: &Chart, look: &Look) -> Vec<(String, Ink)> {
    if chart.vary_colours {
        let Some(series) = chart.series.first() else {
            return Vec::new();
        };
        return (0..category_count(chart))
            .map(|point| (category_name(chart, point), point_ink(series, point, look)))
            .collect();
    }
    chart
        .series
        .iter()
        .enumerate()
        .map(|(index, series)| {
            (
                series_name(series, index, look),
                series_ink(series, index, look),
            )
        })
        .collect()
}

/// Category `at`'s name: what the chart names it, else its number, as Excel numbers them.
fn category_name(chart: &Chart, at: usize) -> String {
    chart
        .categories
        .get(at)
        .cloned()
        .unwrap_or_else(|| (at + 1).to_string())
}

fn series_name(series: &Series, index: usize, look: &Look) -> String {
    series.name.clone().unwrap_or_else(|| {
        crate::strings::fill(look.unnamed, &[("number", &(index + 1).to_string())])
    })
}

/// Lays the legend out at `side` of `room`; what is left of the room is the plot's.
fn legend(
    entries: &[(String, Ink)],
    side: Side,
    room: Rect,
    measure: &mut Measure,
    marks: &mut Vec<Mark>,
) -> Rect {
    let widths: Vec<f64> = entries
        .iter()
        .map(|(name, _)| SWATCH + SWATCH_GAP + measure(name, LEGEND_FONT).ceil())
        .collect();
    match side {
        Side::Right | Side::Left => legend_beside(entries, &widths, side, room, marks),
        Side::Top | Side::Bottom => legend_along(entries, &widths, side, room, marks),
    }
}

/// A legend down the right or left of `room`, its entries one under another, centred.
fn legend_beside(
    entries: &[(String, Ink)],
    widths: &[f64],
    side: Side,
    room: Rect,
    marks: &mut Vec<Mark>,
) -> Rect {
    let width = widths
        .iter()
        .copied()
        .fold(0.0, f64::max)
        .min(room.width * SIDE_SHARE_MOST);
    let shown = ((room.height / LEGEND_LINE).floor() as usize).min(entries.len());
    let top = room.y + (room.height - shown as f64 * LEGEND_LINE) / 2.0;
    let x = match side {
        Side::Left => room.x,
        Side::Right | Side::Top | Side::Bottom => room.max_x() - width,
    };
    for (index, (name, ink)) in entries.iter().take(shown).enumerate() {
        entry(
            name,
            *ink,
            (x, top + index as f64 * LEGEND_LINE),
            width,
            marks,
        );
    }
    let left = room.width - width - GAP;
    match side {
        Side::Left => Rect::new(room.x + width + GAP, room.y, left.max(0.0), room.height),
        Side::Right | Side::Top | Side::Bottom => {
            Rect::new(room.x, room.y, left.max(0.0), room.height)
        }
    }
}

/// A legend along the top or bottom of `room`, its entries side by side in centred lines.
fn legend_along(
    entries: &[(String, Ink)],
    widths: &[f64],
    side: Side,
    room: Rect,
    marks: &mut Vec<Mark>,
) -> Rect {
    let lines = broken_into_lines(widths, room.width);
    let height = lines.len() as f64 * LEGEND_LINE;
    let top = match side {
        Side::Top => room.y,
        Side::Bottom | Side::Left | Side::Right => room.max_y() - height,
    };
    for (number, line) in lines.iter().enumerate() {
        let wide: f64 = line.clone().map(|at| widths[at]).sum::<f64>()
            + ENTRY_GAP * line.len().saturating_sub(1) as f64;
        let mut x = room.x + ((room.width - wide) / 2.0).max(0.0);
        for at in line.clone() {
            let width = widths[at].min(room.width);
            let (name, ink) = &entries[at];
            entry(
                name,
                *ink,
                (x, top + number as f64 * LEGEND_LINE),
                width,
                marks,
            );
            x += width + ENTRY_GAP;
        }
    }
    match side {
        Side::Top => below(room, height + GAP),
        Side::Bottom | Side::Left | Side::Right => above(room, height + GAP),
    }
}

/// Entries `widths` wide, broken into lines no wider than `room` where they can be.
fn broken_into_lines(widths: &[f64], room: f64) -> Vec<std::ops::Range<usize>> {
    let mut lines = Vec::new();
    let (mut start, mut wide) = (0, 0.0);
    for (at, width) in widths.iter().enumerate() {
        let needed = if at == start {
            *width
        } else {
            wide + ENTRY_GAP + width
        };
        if needed > room && at > start {
            lines.push(start..at);
            (start, wide) = (at, *width);
        } else {
            wide = needed;
        }
    }
    if start < widths.len() {
        lines.push(start..widths.len());
    }
    lines
}

/// One legend entry with its top-left at `at`, `width` wide: its colour's swatch and its name.
fn entry(name: &str, ink: Ink, at: (f64, f64), width: f64, marks: &mut Vec<Mark>) {
    let (x, y) = at;
    marks.push(Mark::Fill {
        frame: Rect::new(x, y + (LEGEND_LINE - SWATCH) / 2.0, SWATCH, SWATCH),
        ink,
    });
    let room = (width - SWATCH - SWATCH_GAP).max(0.0);
    marks.push(Mark::Words(Line::new(
        name,
        x + SWATCH + SWATCH_GAP,
        y,
        room,
        LEGEND_LINE,
        LEGEND_FONT,
        Token::MutedForeground,
    )));
}

// --- Colours ---------------------------------------------------------------------------------

/// `colour` moved in lightness until it stands out from the ground; as it is where it does.
fn standing_out(colour: Colour, look: &Look) -> Ink {
    Ink::Data(stood_out(colour, look))
}

/// `colour` moved in lightness until it stands out from the look's ground.
fn stood_out(colour: Colour, look: &Look) -> Colour {
    let given = srgb8_to_oklch([colour.red, colour.green, colour.blue]);
    let (raised, moved) = raise_contrast(given, &[look.ground], DATA_MINIMUM_RATIO);
    if !moved {
        return colour;
    }
    let [red, green, blue] = oklch_to_srgb8(raised);
    Colour {
        red,
        green,
        blue,
        alpha: colour.alpha,
    }
}

/// The app's colour for charts at `index` in `mode`, standing out from `ground` as a series
/// does: what tells a diagram's data apart too (`diagram`).
pub(crate) fn data_colour(index: usize, mode: Mode, ground: [u8; 3]) -> [u8; 3] {
    let look = Look {
        ground: srgb8_to_oklch(ground),
        mode,
        unnamed: "",
    };
    let colour = stood_out(palette_colour(index, &look), &look);
    [colour.red, colour.green, colour.blue]
}

/// The app's colour for the series or point at `index`, for the look's ground.
fn palette_colour(index: usize, look: &Look) -> Colour {
    let palette = match look.mode {
        Mode::Dark => &DARK,
        Mode::Light => &LIGHT,
    };
    palette[index % palette.len()]
}

fn series_ink(series: &Series, index: usize, look: &Look) -> Ink {
    standing_out(
        series.colour.unwrap_or_else(|| palette_colour(index, look)),
        look,
    )
}

/// The colour of point `point` of a series whose points each have their own.
fn point_ink(series: &Series, point: usize, look: &Look) -> Ink {
    let own = series
        .point_colours
        .iter()
        .find(|(at, _)| *at == point)
        .map(|(_, colour)| *colour);
    standing_out(own.unwrap_or_else(|| palette_colour(point, look)), look)
}

/// The colour of a series' point `point`: its own, or the series' unless each point has one.
fn ink_at(chart: &Chart, index: usize, point: usize, look: &Look) -> Ink {
    let series = &chart.series[index];
    let own = series.point_colours.iter().any(|(at, _)| *at == point);
    if chart.vary_colours || own {
        point_ink(series, point, look)
    } else {
        series_ink(series, index, look)
    }
}

// --- Scales ----------------------------------------------------------------------------------

/// A value axis: where it starts and ends, and its step.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    least: f64,
    most: f64,
    step: f64,
}

impl Scale {
    /// A scale over `least` to `most` with steps at least `STEP_ROOM` apart along `room`
    /// points, at the ends `axis` fixes where it fixes them.
    fn over(least: f64, most: f64, room: f64, axis: &Axis) -> Self {
        let (least, most) = (axis.least.unwrap_or(least), axis.most.unwrap_or(most));
        let (least, most) = if most > least {
            (least, most)
        } else {
            (least - 1.0, least + 1.0)
        };
        let steps = (room / STEP_ROOM).floor().clamp(1.0, STEPS_MOST);
        let step = round_step((most - least) / steps);
        let start = axis.least.unwrap_or((least / step).floor() * step);
        let end = axis.most.unwrap_or((most / step).ceil() * step);
        Scale {
            least: start,
            most: if end > start { end } else { start + step },
            step,
        }
    }

    /// The share of the way along the axis `value` stands.
    fn share(&self, value: f64) -> f64 {
        (value - self.least) / (self.most - self.least)
    }

    /// Each step's value, from the start to the end.
    fn steps(&self) -> Vec<f64> {
        let count = ((self.most - self.least) / self.step).round().max(0.0) as usize;
        (0..=count)
            .map(|at| self.least + at as f64 * self.step)
            .collect()
    }
}

/// The round step nearest above `raw`: 1, 2 or 5 times a power of ten.
fn round_step(raw: f64) -> f64 {
    if !(raw.is_finite() && raw > 0.0) {
        return 1.0;
    }
    let power = 10f64.powf(raw.log10().floor());
    let share = raw / power;
    let round = match share {
        share if share <= 1.0 => 1.0,
        share if share <= 2.0 => 2.0,
        share if share <= 5.0 => 5.0,
        _ => 10.0,
    };
    round * power
}

/// `value` written in format code `format`.
fn written(value: f64, format: &str, chart: &Chart) -> String {
    // Steps added up carry a tail of binary fractions that no format means to show.
    let value = (value * STEP_TAIL_CUT).round() / STEP_TAIL_CUT;
    format_number(value, format, chart.system)
        .or_else(|_| format_number(value, GENERAL, chart.system))
        .unwrap_or_default()
}

/// The format code a chart's value axis labels are written in.
fn value_format(chart: &Chart, grouping: Grouping) -> String {
    match grouping {
        Grouping::Filled => FILLED_FORMAT.to_owned(),
        Grouping::Beside | Grouping::Stacked => chart
            .value_axis
            .format
            .clone()
            .or_else(|| chart.series.iter().find_map(|series| series.format.clone()))
            .unwrap_or_else(|| GENERAL.to_owned()),
    }
}

// --- Charts along categories -----------------------------------------------------------------

/// A plot with categories along one axis and values along the other.
struct Plot {
    frame: Rect,
    direction: Direction,
    /// Whether the categories run from the far end: from the right, or from the top.
    reversed: bool,
    categories: usize,
    scale: Scale,
}

impl Plot {
    /// The category axis' length, and the value axis'.
    fn lengths(&self) -> (f64, f64) {
        match self.direction {
            Direction::Up => (self.frame.width, self.frame.height),
            Direction::Across => (self.frame.height, self.frame.width),
        }
    }

    /// How far along the category axis category `at`'s band starts, and its width.
    fn band(&self, at: usize) -> (f64, f64) {
        let width = self.lengths().0 / self.categories.max(1) as f64;
        let slot = if self.reversed {
            self.categories - 1 - at
        } else {
            at
        };
        (slot as f64 * width, width)
    }

    /// How far along the value axis `value` stands, clamped to the plot.
    fn reach(&self, value: f64) -> f64 {
        self.scale.share(value).clamp(0.0, 1.0) * self.lengths().1
    }

    /// The point `along` the category axis at `value`.
    fn point(&self, along: f64, value: f64) -> (f64, f64) {
        let reach = self.reach(value);
        match self.direction {
            Direction::Up => (self.frame.x + along, self.frame.max_y() - reach),
            Direction::Across => (self.frame.x + reach, self.frame.max_y() - along),
        }
    }

    /// The box from `along` the category axis, `width` wide, between values `from` and `to`.
    fn bar(&self, along: f64, width: f64, from: f64, to: f64) -> Rect {
        let (start, end) = (self.reach(from.min(to)), self.reach(from.max(to)));
        match self.direction {
            Direction::Up => Rect::new(
                self.frame.x + along,
                self.frame.max_y() - end,
                width,
                end - start,
            ),
            Direction::Across => Rect::new(
                self.frame.x + start,
                self.frame.max_y() - along - width,
                end - start,
                width,
            ),
        }
    }

    /// Where category `at`'s points stand along the category axis: its band's middle.
    fn middle(&self, at: usize) -> f64 {
        let (start, width) = self.band(at);
        start + width / 2.0
    }

    /// Where category `at`'s point of an area stands along the category axis: an area runs from
    /// the first category's edge to the last's, so a point stands at its share of the whole.
    fn edge_to_edge(&self, at: usize) -> f64 {
        if self.categories < 2 {
            return self.middle(at);
        }
        let slot = if self.reversed {
            self.categories - 1 - at
        } else {
            at
        };
        slot as f64 / (self.categories - 1) as f64 * self.lengths().0
    }
}

/// How many categories a chart has: as many as it names, or as its longest series has points.
fn category_count(chart: &Chart) -> usize {
    chart
        .series
        .iter()
        .map(|series| series.values.len())
        .fold(chart.categories.len(), usize::max)
}

/// A series' value at category `at`, as the chart treats a blank.
fn value_at(chart: &Chart, series: &Series, at: usize) -> Option<f64> {
    match (series.values.get(at).copied().flatten(), chart.blanks) {
        (Some(value), _) => Some(value),
        (None, Blanks::Zero) => Some(0.0),
        (None, Blanks::Gap | Blanks::Span) => None,
    }
}

/// Where each series' point at each category runs from and to along the value axis: from zero,
/// or stacked on the series before it, as a share of the category's whole where it fills.
fn spans(chart: &Chart, grouping: Grouping, categories: usize) -> Vec<Vec<Option<(f64, f64)>>> {
    let wholes: Vec<f64> = (0..categories)
        .map(|at| {
            chart
                .series
                .iter()
                .filter_map(|series| value_at(chart, series, at))
                .map(f64::abs)
                .sum()
        })
        .collect();
    let mut heights = vec![(0.0, 0.0); categories];
    let mut spans = Vec::with_capacity(chart.series.len());
    for series in &chart.series {
        let row = (0..categories)
            .map(|at| {
                let value = value_at(chart, series, at)?;
                Some(stacked(value, grouping, wholes[at], &mut heights[at]))
            })
            .collect();
        spans.push(row);
    }
    spans
}

/// A point's span: from zero to `value` side by side, else on the stack so far (`heights`, its
/// tops above and below zero), and as a share of the category's `whole` where it fills.
fn stacked(value: f64, grouping: Grouping, whole: f64, heights: &mut (f64, f64)) -> (f64, f64) {
    let value = match grouping {
        Grouping::Filled if whole > 0.0 => value / whole,
        Grouping::Filled => 0.0,
        Grouping::Beside | Grouping::Stacked => value,
    };
    if grouping == Grouping::Beside {
        return (0.0, value);
    }
    let top = if value >= 0.0 {
        &mut heights.0
    } else {
        &mut heights.1
    };
    let from = *top;
    *top += value;
    (from, *top)
}

/// The least and most of `spans`, with zero among them unless the chart is of lines whose
/// values spread over a small share of their size.
fn extent(spans: &[Vec<Option<(f64, f64)>>], kind: Kind) -> (f64, f64) {
    // A line side by side is drawn at its values alone; everything else from where it starts.
    let lines_beside = matches!(kind, Kind::Line(Grouping::Beside));
    let ends = spans
        .iter()
        .flatten()
        .flatten()
        .flat_map(|(from, to)| [(!lines_beside).then_some(*from), Some(*to)])
        .flatten();
    let (least, most) = ends.fold((f64::INFINITY, f64::NEG_INFINITY), |(least, most), end| {
        (least.min(end), most.max(end))
    });
    if !least.is_finite() {
        return (0.0, 1.0);
    }
    let lines_apart = lines_beside && {
        let size = least.abs().max(most.abs());
        (most - least) < size * ZERO_SPREAD_SHARE && least.signum() == most.signum()
    };
    if lines_apart {
        (least, most)
    } else {
        (least.min(0.0), most.max(0.0))
    }
}

/// Lays out the axes, labels and rules of a chart along categories in `room`, and gives the plot
/// its series are drawn in.
fn categorical(
    chart: &Chart,
    shape: (Direction, Grouping),
    room: Rect,
    measure: &mut Measure,
    marks: &mut Vec<Mark>,
) -> Plot {
    let (direction, grouping) = shape;
    let categories = category_count(chart);
    let extent = extent(&spans(chart, grouping, categories), chart.kind);
    let (left_axis, bottom_axis) = match direction {
        Direction::Up => (&chart.value_axis, &chart.category_axis),
        Direction::Across => (&chart.category_axis, &chart.value_axis),
    };
    let room = axis_titles(left_axis, bottom_axis, room, measure, marks);
    let plot = Plot {
        frame: room,
        direction,
        reversed: chart.category_axis.reversed,
        categories,
        scale: Scale::over(extent.0, extent.1, 0.0, &chart.value_axis),
    };
    let format = value_format(chart, grouping);
    match direction {
        Direction::Up => columns_plot(chart, plot, extent, &format, measure, marks),
        Direction::Across => bars_plot(chart, plot, extent, &format, measure, marks),
    }
}

/// A plot whose values go up: its value labels down the left, its categories along the bottom.
/// `plot` holds the room it may take.
fn columns_plot(
    chart: &Chart,
    plot: Plot,
    extent: (f64, f64),
    format: &str,
    measure: &mut Measure,
    marks: &mut Vec<Mark>,
) -> Plot {
    let room = plot.frame;
    let bottom = labels_height(&chart.category_axis);
    let scale = Scale::over(extent.0, extent.1, room.height - bottom, &chart.value_axis);
    let labels = value_labels(&scale, format, chart, measure);
    let widest = labels.iter().map(|(wide, _)| *wide).fold(0.0, f64::max);
    let left = labels_width(widest, &chart.value_axis, room.width);
    let plot = Plot {
        frame: Rect::new(
            room.x + left,
            room.y,
            (room.width - left).max(1.0),
            (room.height - bottom).max(1.0),
        ),
        scale,
        ..plot
    };
    values_down_left(&plot, &labels, &chart.value_axis, marks);
    categories_along_bottom(chart, &plot, measure, marks);
    plot
}

/// A plot whose values go across: its categories down the left, its value labels along the
/// bottom. `plot` holds the room it may take.
fn bars_plot(
    chart: &Chart,
    plot: Plot,
    extent: (f64, f64),
    format: &str,
    measure: &mut Measure,
    marks: &mut Vec<Mark>,
) -> Plot {
    let room = plot.frame;
    let widest = (0..plot.categories)
        .map(|at| measure(&category_name(chart, at), LABEL_FONT).ceil())
        .fold(0.0, f64::max);
    let left = labels_width(widest, &chart.category_axis, room.width);
    let bottom = labels_height(&chart.value_axis);
    let width = (room.width - left).max(1.0);
    let plot = Plot {
        frame: Rect::new(
            room.x + left,
            room.y,
            width,
            (room.height - bottom).max(1.0),
        ),
        scale: Scale::over(extent.0, extent.1, width, &chart.value_axis),
        ..plot
    };
    let labels = value_labels(&plot.scale, format, chart, measure);
    values_along_bottom(&plot, &labels, &chart.value_axis, marks);
    categories_down_left(chart, &plot, left - LABEL_GAP, measure, marks);
    plot
}

/// The titles of the axis down the left (over its labels) and along the bottom (under its
/// labels), and the room they leave.
fn axis_titles(
    left: &Axis,
    bottom: &Axis,
    room: Rect,
    measure: &mut Measure,
    marks: &mut Vec<Mark>,
) -> Rect {
    let mut room = room;
    if let Some(title) = left.title.as_deref().filter(|_| !left.hidden) {
        marks.push(Mark::Words(Line::new(
            title,
            room.x,
            room.y,
            room.width,
            LABEL_LINE,
            LABEL_FONT,
            Token::MutedForeground,
        )));
        room = below(room, LABEL_LINE + LABEL_GAP);
    }
    if let Some(title) = bottom.title.as_deref().filter(|_| !bottom.hidden) {
        let line = Rect::new(room.x, room.max_y() - LABEL_LINE, room.width, LABEL_LINE);
        let words = (LABEL_FONT, Token::MutedForeground);
        marks.push(centred(title, line, words, LABEL_LINE, measure));
        room = above(room, LABEL_LINE + LABEL_GAP);
    }
    room
}

/// The height a row of labels along the bottom takes, with its gap; none for a hidden axis.
fn labels_height(axis: &Axis) -> f64 {
    if axis.hidden {
        0.0
    } else {
        LABEL_LINE + LABEL_GAP
    }
}

/// The width labels down the left, the widest `widest` wide, take with their gap: at most a
/// share of `room`, and none for a hidden axis.
fn labels_width(widest: f64, axis: &Axis, room: f64) -> f64 {
    if axis.hidden {
        return 0.0;
    }
    (widest + LABEL_GAP).min(room * SIDE_SHARE_MOST)
}

/// Each step of `scale` with its label and the label's width.
fn value_labels(
    scale: &Scale,
    format: &str,
    chart: &Chart,
    measure: &mut Measure,
) -> Vec<(f64, String)> {
    scale
        .steps()
        .into_iter()
        .map(|step| {
            let text = written(step, format, chart);
            (measure(&text, LABEL_FONT.tabular()).ceil(), text)
        })
        .collect()
}

/// A value axis down the left of `plot`: its labels at each step, and a gridline across at
/// each where the axis has them.
fn values_down_left(plot: &Plot, labels: &[(f64, String)], axis: &Axis, marks: &mut Vec<Mark>) {
    let frame = plot.frame;
    for (step, (wide, text)) in plot.scale.steps().into_iter().zip(labels) {
        let (_, y) = plot.point(0.0, step);
        if axis.gridlines {
            marks.push(rule(Rect::new(
                frame.x,
                y.min(frame.max_y() - RULE),
                frame.width,
                RULE,
            )));
        }
        if !axis.hidden {
            let at = (frame.x - LABEL_GAP - wide, y - LABEL_LINE / 2.0);
            marks.push(label(text, at, *wide, LABEL_FONT.tabular()));
        }
    }
    let (_, zero) = plot.point(0.0, 0.0);
    marks.push(rule(Rect::new(
        frame.x,
        zero.min(frame.max_y() - RULE),
        frame.width,
        RULE,
    )));
}

/// A value axis along the bottom of `plot`: its labels at each step, each that has room after
/// the one before, and a gridline down at each step where the axis has them.
fn values_along_bottom(plot: &Plot, labels: &[(f64, String)], axis: &Axis, marks: &mut Vec<Mark>) {
    let frame = plot.frame;
    let mut free_from = f64::NEG_INFINITY;
    for (step, (wide, text)) in plot.scale.steps().into_iter().zip(labels) {
        let (x, _) = plot.point(0.0, step);
        if axis.gridlines {
            marks.push(rule(Rect::new(
                x.min(frame.max_x() - RULE),
                frame.y,
                RULE,
                frame.height,
            )));
        }
        let left = x - wide / 2.0;
        if !axis.hidden && left >= free_from {
            let at = (left, frame.max_y() + LABEL_GAP);
            marks.push(label(text, at, *wide, LABEL_FONT.tabular()));
            free_from = left + wide + LABEL_GAP;
        }
    }
    let (zero, _) = plot.point(0.0, 0.0);
    marks.push(rule(Rect::new(
        zero.min(frame.max_x() - RULE),
        frame.y,
        RULE,
        frame.height,
    )));
}

/// How many categories a label stands for when labels `widest` wide (or tall) share bands
/// `band` wide: one, or enough that labels never overlap.
fn thinning(widest: f64, band: f64) -> usize {
    if band <= 0.0 {
        return usize::MAX;
    }
    ((widest + LABEL_GAP) / band)
        .ceil()
        .clamp(1.0, usize::MAX as f64) as usize
}

/// The categories' labels along the bottom of `plot`, each centred under its band.
fn categories_along_bottom(
    chart: &Chart,
    plot: &Plot,
    measure: &mut Measure,
    marks: &mut Vec<Mark>,
) {
    if chart.category_axis.hidden || plot.categories == 0 {
        return;
    }
    let names: Vec<(String, f64)> = (0..plot.categories)
        .map(|at| {
            let name = category_name(chart, at);
            let wide = measure(&name, LABEL_FONT).ceil();
            (name, wide)
        })
        .collect();
    let (_, band) = plot.band(0);
    let widest = names.iter().map(|(_, wide)| *wide).fold(0.0, f64::max);
    let every = thinning(widest, band);
    let room = band * every.min(plot.categories) as f64;
    let area = matches!(chart.kind, Kind::Area(_));
    for (at, (name, wide)) in names.iter().enumerate().step_by(every) {
        let wide = wide.min(room);
        let along = if area {
            plot.edge_to_edge(at)
        } else {
            plot.middle(at)
        };
        let middle = plot.frame.x + along;
        let at = (middle - wide / 2.0, plot.frame.max_y() + LABEL_GAP);
        marks.push(label(name, at, wide, LABEL_FONT));
    }
}

/// The categories' labels down the left of `plot`, in a column `width` wide, each ending at
/// the plot beside its band.
fn categories_down_left(
    chart: &Chart,
    plot: &Plot,
    width: f64,
    measure: &mut Measure,
    marks: &mut Vec<Mark>,
) {
    if chart.category_axis.hidden || plot.categories == 0 || width <= 0.0 {
        return;
    }
    let (_, band) = plot.band(0);
    for at in (0..plot.categories).step_by(thinning(LABEL_LINE, band)) {
        let name = category_name(chart, at);
        let wide = measure(&name, LABEL_FONT).ceil().min(width);
        let (start, band) = plot.band(at);
        let middle = plot.frame.max_y() - start - band / 2.0;
        let at = (plot.frame.x - LABEL_GAP - wide, middle - LABEL_LINE / 2.0);
        marks.push(label(&name, at, wide, LABEL_FONT));
    }
}

fn rule(frame: Rect) -> Mark {
    Mark::Fill {
        frame,
        ink: Ink::Theme(Token::Border),
    }
}

/// A label in `font` with its top-left at `at`, `wide` wide, in the muted text colour.
fn label(text: &str, at: (f64, f64), wide: f64, font: Font) -> Mark {
    Mark::Words(Line::new(
        text,
        at.0,
        at.1,
        wide,
        LABEL_LINE,
        font,
        Token::MutedForeground,
    ))
}

/// The bars of a bar chart: side by side in each category's band, or one stack to a band.
fn bars(chart: &Chart, plot: &Plot, grouping: Grouping, look: &Look, marks: &mut Vec<Mark>) {
    let spans = spans(chart, grouping, plot.categories);
    let lanes = match grouping {
        Grouping::Beside => chart.series.len().max(1),
        Grouping::Stacked | Grouping::Filled => 1,
    };
    for (index, row) in spans.iter().enumerate() {
        let lane = if lanes > 1 { index } else { 0 };
        for (at, span) in row.iter().enumerate() {
            let Some((from, to)) = *span else {
                continue;
            };
            marks.push(Mark::Fill {
                frame: bar_frame(plot, (lane, lanes), at, chart.gap, (from, to)),
                ink: ink_at(chart, index, at, look),
            });
        }
    }
}

/// Where the bar in lane `lane` of `lanes` at category `at` stands, from and to the values of
/// `span`, with room `gap` (a share of a bar's width) around a category's bars and the ground
/// left between two of them.
fn bar_frame(plot: &Plot, lanes: (usize, usize), at: usize, gap: f64, span: (f64, f64)) -> Rect {
    let (lane, count) = lanes;
    let (start, band) = plot.band(at);
    let width = band / (count as f64 + gap);
    let along = start + width * gap / 2.0 + lane as f64 * width;
    let apart = if count > 1 { BAR_GAP } else { 0.0 };
    plot.bar(along, (width - apart).max(RULE), span.0, span.1)
}

/// The lines of a line chart, each broken at a gap unless the chart joins over gaps, with its
/// markers.
fn lines(chart: &Chart, plot: &Plot, grouping: Grouping, look: &Look, marks: &mut Vec<Mark>) {
    let spans = spans(chart, grouping, plot.categories);
    for (index, row) in spans.iter().enumerate() {
        let series = &chart.series[index];
        let ink = series_ink(series, index, look);
        let points: Vec<Option<(f64, f64)>> = row
            .iter()
            .enumerate()
            .map(|(at, span)| Some(plot.point(plot.middle(at), span.as_ref()?.1)))
            .collect();
        if series.line {
            strokes(&points, chart.blanks, ink, marks);
        }
        if series.markers {
            dots(&points, ink, marks);
        }
    }
}

/// A line through `points`, broken at each missing one unless blanks are joined over.
fn strokes(points: &[Option<(f64, f64)>], blanks: Blanks, ink: Ink, marks: &mut Vec<Mark>) {
    let runs: Vec<Vec<(f64, f64)>> = match blanks {
        Blanks::Span => vec![points.iter().flatten().copied().collect()],
        Blanks::Gap | Blanks::Zero => points
            .split(Option::is_none)
            .map(|run| run.iter().flatten().copied().collect())
            .collect(),
    };
    for run in runs.into_iter().filter(|run| run.len() > 1) {
        marks.push(Mark::Stroke {
            points: run,
            width: LINE_WIDTH,
            ink,
        });
    }
}

fn dots(points: &[Option<(f64, f64)>], ink: Ink, marks: &mut Vec<Mark>) {
    for (x, y) in points.iter().flatten() {
        marks.push(Mark::Dot {
            frame: Rect::new(x - MARKER / 2.0, y - MARKER / 2.0, MARKER, MARKER),
            ink,
        });
    }
}

/// The areas of an area chart, each filled down to the one under it or to zero, from the first
/// category's edge to the last's.
fn areas(chart: &Chart, plot: &Plot, grouping: Grouping, look: &Look, marks: &mut Vec<Mark>) {
    let spans = spans(chart, grouping, plot.categories);
    for (index, row) in spans.iter().enumerate() {
        let filled: Vec<(usize, (f64, f64))> = row
            .iter()
            .enumerate()
            .map(|(at, span)| (at, span.unwrap_or((0.0, 0.0))))
            .collect();
        let along = |at: usize| plot.edge_to_edge(at);
        let mut points: Vec<(f64, f64)> = filled
            .iter()
            .map(|(at, (_, to))| plot.point(along(*at), *to))
            .collect();
        points.extend(
            filled
                .iter()
                .rev()
                .map(|(at, (from, _))| plot.point(along(*at), *from)),
        );
        if points.len() > 2 {
            marks.push(Mark::Shape {
                points,
                ink: series_ink(&chart.series[index], index, look),
            });
        }
    }
}

// --- Scatter charts --------------------------------------------------------------------------

/// A scatter chart: each series' points placed by their two numbers, joined where the series
/// is drawn as a line.
fn scatter(chart: &Chart, room: Rect, look: &Look, measure: &mut Measure, marks: &mut Vec<Mark>) {
    let points: Vec<Vec<Option<(f64, f64)>>> = chart
        .series
        .iter()
        .map(|series| {
            series
                .values
                .iter()
                .enumerate()
                .map(|(at, value)| {
                    let across = if series.across.is_empty() {
                        Some(at as f64 + 1.0)
                    } else {
                        series.across.get(at).copied().flatten()
                    };
                    Some((across?, (*value)?))
                })
                .collect()
        })
        .collect();
    let (xs, ys) = spread(&points);
    let room = axis_titles(
        &chart.value_axis,
        &chart.category_axis,
        room,
        measure,
        marks,
    );
    let bottom = labels_height(&chart.category_axis);
    let up = Scale::over(ys.0, ys.1, room.height - bottom, &chart.value_axis);
    let up_format = value_format(chart, Grouping::Beside);
    let up_labels = value_labels(&up, &up_format, chart, measure);
    let widest = up_labels.iter().map(|(wide, _)| *wide).fold(0.0, f64::max);
    let left = labels_width(widest, &chart.value_axis, room.width);
    let frame = Rect::new(
        room.x + left,
        room.y,
        (room.width - left).max(1.0),
        (room.height - bottom).max(1.0),
    );
    let across = Scale::over(xs.0, xs.1, frame.width, &chart.category_axis);
    let across_format = chart
        .category_axis
        .format
        .clone()
        .unwrap_or_else(|| GENERAL.to_owned());
    let across_labels = value_labels(&across, &across_format, chart, measure);
    let up_plot = scatter_plot(frame, up, Direction::Up);
    let across_plot = scatter_plot(frame, across, Direction::Across);
    values_down_left(&up_plot, &up_labels, &chart.value_axis, marks);
    values_along_bottom(&across_plot, &across_labels, &chart.category_axis, marks);
    let place = |(x, y): (f64, f64)| (across_plot.point(0.0, x).0, up_plot.point(0.0, y).1);
    for (index, row) in points.iter().enumerate() {
        let series = &chart.series[index];
        let ink = series_ink(series, index, look);
        let placed: Vec<Option<(f64, f64)>> = row.iter().map(|point| point.map(place)).collect();
        if series.line {
            strokes(&placed, chart.blanks, ink, marks);
        }
        if series.markers || !series.line {
            dots(&placed, ink, marks);
        }
    }
}

/// A plot of one value axis, for a scatter chart's rules and labels.
fn scatter_plot(frame: Rect, scale: Scale, direction: Direction) -> Plot {
    Plot {
        frame,
        direction,
        reversed: false,
        categories: 0,
        scale,
    }
}

/// The least and most across and up of the points, with zero up among them.
fn spread(points: &[Vec<Option<(f64, f64)>>]) -> ((f64, f64), (f64, f64)) {
    let all = points.iter().flatten().flatten();
    let (mut xs, mut ys) = (
        (f64::INFINITY, f64::NEG_INFINITY),
        (0.0f64, f64::NEG_INFINITY),
    );
    for (x, y) in all {
        xs = (xs.0.min(*x), xs.1.max(*x));
        ys = (ys.0.min(*y), ys.1.max(*y));
    }
    if !xs.0.is_finite() {
        xs = (0.0, 1.0);
    }
    if !ys.1.is_finite() {
        ys = (0.0, 1.0);
    }
    (xs, ys)
}

// --- Pies ------------------------------------------------------------------------------------

/// A pie, or a doughnut with a hole `hole` of its radius, of the first series' positive values,
/// clockwise from the chart's first angle, each slice a little apart from the next.
fn pie(chart: &Chart, hole: f64, room: Rect, look: &Look, marks: &mut Vec<Mark>) {
    let Some(series) = chart.series.first() else {
        return;
    };
    let shares: Vec<(usize, f64)> = series
        .values
        .iter()
        .enumerate()
        .filter_map(|(at, value)| Some((at, (*value).filter(|value| *value > 0.0)?)))
        .collect();
    let whole: f64 = shares.iter().map(|(_, value)| value).sum();
    if whole <= 0.0 {
        return;
    }
    let centre = (room.mid_x(), room.mid_y());
    let radius = room.width.min(room.height) / 2.0;
    let radii = (radius, radius * hole);
    let mut angle = chart.first_angle;
    let mut edges = Vec::with_capacity(shares.len());
    for (at, value) in shares {
        let sweep = value / whole * 360.0;
        marks.push(Mark::Shape {
            points: slice(centre, radii, angle, sweep),
            ink: ink_at(chart, 0, at, look),
        });
        edges.push(angle);
        angle += sweep;
    }
    if edges.len() > 1 {
        for edge in edges {
            let inner = spoke(centre, radii.1, edge);
            let outer = spoke(centre, radius + SLICE_GAP, edge);
            marks.push(Mark::Stroke {
                points: vec![inner, outer],
                width: SLICE_GAP,
                ink: Ink::Theme(Token::Background),
            });
        }
    }
}

/// The point `radius` from `centre` at `degrees` clockwise from the top.
fn spoke(centre: (f64, f64), radius: f64, degrees: f64) -> (f64, f64) {
    let turned = degrees.to_radians();
    (
        centre.0 + radius * turned.sin(),
        centre.1 - radius * turned.cos(),
    )
}

/// A slice's edge: along the outer radius from `start` through `sweep` degrees, then back along
/// the inner radius, or to the centre when there is no hole.
fn slice(centre: (f64, f64), radii: (f64, f64), start: f64, sweep: f64) -> Vec<(f64, f64)> {
    let pieces = (sweep / ARC_STEP_DEGREES).ceil().max(1.0) as usize;
    let along = |radius: f64, piece: usize| {
        spoke(centre, radius, start + sweep * piece as f64 / pieces as f64)
    };
    let mut points: Vec<(f64, f64)> = (0..=pieces).map(|piece| along(radii.0, piece)).collect();
    if radii.1 > 0.0 {
        points.extend((0..=pieces).rev().map(|piece| along(radii.1, piece)));
    } else {
        points.push(centre);
    }
    points
}

#[cfg(test)]
mod tests;
