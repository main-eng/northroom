//! The charts a worksheet places over its cells, read for Northroom to draw itself (ADR-0015):
//! each a DrawingML chart part (ECMA-376 Part 1, §21.2) that the sheet's drawing anchors to its
//! cells (§20.5, `drawing`). Here a chart is read into its kind, title, series, axes and legend;
//! `layout` places its marks in the frame the sheet gives it, and the shell draws them.
//!
//! A series' points are what the cells its reference names hold, in the same workbook, as Excel
//! draws a chart when it opens one: a cell typed over here shows in its charts. A reference this
//! cannot follow (to another workbook, a name, a union of ranges) falls back to what the chart
//! part keeps of the cells (`c:numCache`, `c:strCache`), and so does a chart whose part keeps
//! only that. No formula is worked out: a cell's saved value is used, as the grid shows it.
//!
//! Read: bar and column, line, area, pie and doughnut, and scatter charts, side by side,
//! stacked or stacked to 100%; a 3D chart is read as its flat kind. Left out: radar, bubble,
//! stock and surface charts and Excel 2016's own kinds (waterfall, treemap), every group but the
//! first of a chart that combines kinds, a second value axis, data labels, trend lines and error
//! bars.

pub mod drawing;
pub mod layout;

pub(crate) use layout::data_colour;

use super::formula;
use super::workbook::{format_number, js_number, DateSystem};
use crate::deck::pptx::{read_paint, Paint, Palette};
use crate::deck::Colour;
use crate::package::XmlElement;

/// The most points a series is read with: Excel's own limit for a series of a flat chart.
pub const POINTS_MOST: usize = 32_000;
/// How a number with no format of its own is written.
const GENERAL_FORMAT: &str = "General";
/// A doughnut's hole when its chart gives none, as a share of its radius.
const HOLE_SHARE: f64 = 0.5;
/// The room between bars, as a share of one bar's width, when the chart gives none (`c:gapWidth`).
const GAP_SHARE: f64 = 1.5;
/// A chart writes a share as a percentage.
const PERCENT: f64 = 100.0;
/// The least and most a doughnut's hole may be, as Excel allows, as shares of its radius.
const HOLE_LEAST: f64 = 0.1;
const HOLE_MOST: f64 = 0.9;

/// Which way a bar chart's bars go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Columns standing up from the categories along the bottom.
    Up,
    /// Bars lying along from the categories down the left.
    Across,
}

/// How a chart's series share each category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grouping {
    /// Side by side, or over one another for lines and areas.
    Beside,
    /// Each on top of the ones before.
    Stacked,
    /// Stacked, each category's total the whole height.
    Filled,
}

/// What kind of chart a chart is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Bar(Direction, Grouping),
    Line(Grouping),
    Area(Grouping),
    /// A pie, or a doughnut with a hole this share of its radius.
    Pie {
        hole: f64,
    },
    /// Points placed by two numbers each.
    Scatter,
}

/// What a chart does where a series has no value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blanks {
    /// Leaves a gap.
    Gap,
    /// Draws a zero.
    Zero,
    /// Joins a line's points either side of it.
    Span,
}

/// Where a chart's legend stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Right,
    Left,
    Top,
    Bottom,
}

/// One series of a chart.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: Option<String>,
    /// Each point's value, `None` where it has none.
    pub values: Vec<Option<f64>>,
    /// A scatter series' points across, by point; empty when each point stands at its number.
    pub across: Vec<Option<f64>>,
    /// The colour the chart gives the series, when it gives one.
    pub colour: Option<Colour>,
    /// The colours the chart gives single points (a pie's slices), by point.
    pub point_colours: Vec<(usize, Colour)>,
    /// Whether a line or scatter series is drawn as a line between its points.
    pub line: bool,
    /// Whether each point is marked.
    pub markers: bool,
    /// The format code its values are written in, as its cells or the chart keep it.
    pub format: Option<String>,
}

/// One of a chart's axes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Axis {
    pub title: Option<String>,
    /// Whether the chart hides it.
    pub hidden: bool,
    /// Whether lines run across the plot at its steps.
    pub gridlines: bool,
    /// The format code of its labels, when it names its own rather than its data's.
    pub format: Option<String>,
    /// The ends the chart fixes it at, where it fixes them.
    pub least: Option<f64>,
    pub most: Option<f64>,
    /// Whether it runs from its end to its start: a bar chart's first category at the top.
    pub reversed: bool,
}

/// A chart, read.
#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub kind: Kind,
    pub title: Option<String>,
    /// The category axis' labels, from the first series that names them.
    pub categories: Vec<String>,
    pub series: Vec<Series>,
    /// The axis along the categories, or a scatter chart's across.
    pub category_axis: Axis,
    /// The axis of the values, or a scatter chart's up.
    pub value_axis: Axis,
    pub legend: Option<Side>,
    /// Whether each point of a lone series, or each slice of a pie, has a colour of its own.
    pub vary_colours: bool,
    /// The room between a bar chart's categories, as a share of one bar's width.
    pub gap: f64,
    /// Where a pie's first slice starts, in degrees clockwise from the top.
    pub first_angle: f64,
    pub blanks: Blanks,
    /// The workbook's dates' system, for labels written as dates.
    pub system: DateSystem,
}

/// What one cell holds, as a chart reads it: the number it holds, if any, its text as the grid
/// shows it, and the format code its number is written in, where it has a cell to say one.
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub number: Option<f64>,
    pub text: String,
    pub format: Option<String>,
}

/// The cells of the workbook a chart is in.
pub(crate) trait Cells {
    /// What each cell of `area` holds, row by row; `None` when the workbook has no sheet of its
    /// name.
    fn read(&mut self, area: &formula::Area) -> Option<Vec<Option<Value>>>;
}

/// What a chart is read with: the workbook's colours, its dates' system and its cells.
pub(crate) struct Reading<'a> {
    pub palette: &'a Palette,
    pub system: DateSystem,
    pub cells: &'a mut dyn Cells,
}

/// The value of `element`'s `val` attribute.
fn val(element: Option<&XmlElement>) -> Option<&str> {
    element?.attribute("val")
}

/// The yes or no of a child such as `c:delete`: an element without `val` says yes.
fn flag(element: &XmlElement, name: &str) -> Option<bool> {
    let child = element.child(name)?;
    Some(!matches!(child.attribute("val"), Some("0" | "false")))
}

fn number_of(element: Option<&XmlElement>) -> Option<f64> {
    Some(js_number(val(element)?)).filter(|number| number.is_finite())
}

/// The chart in a chart part (`c:chartSpace`); `None` when it is not one, or its first group
/// is a kind not drawn.
pub(crate) fn read(chart_space: &XmlElement, reading: &mut Reading) -> Option<Chart> {
    let chart = chart_space.child("chart")?;
    let plot = chart.child("plotArea")?;
    let (group, kind) = plot
        .children
        .iter()
        .find_map(|group| Some((group, kind_of(group)?)))?;
    let series: Vec<Series> = group
        .children_named("ser")
        .map(|series| read_series(series, kind, reading))
        .collect();
    let categories = first_categories(group, kind, reading);
    let (category_axis, value_axis) = axes_of(plot, group, reading);
    Some(Chart {
        kind,
        title: title_of(chart, &series, reading),
        categories,
        category_axis,
        value_axis,
        legend: legend_of(chart),
        vary_colours: vary_colours(group, kind, series.len()),
        gap: number_of(group.child("gapWidth")).map_or(GAP_SHARE, |gap| (gap / PERCENT).max(0.0)),
        first_angle: number_of(group.child("firstSliceAng")).unwrap_or(0.0),
        blanks: blanks_of(chart),
        system: reading.system,
        series,
    })
}

fn kind_of(group: &XmlElement) -> Option<Kind> {
    let grouping = || match val(group.child("grouping")) {
        Some("stacked") => Grouping::Stacked,
        Some("percentStacked") => Grouping::Filled,
        _ => Grouping::Beside,
    };
    Some(match group.name.as_str() {
        "barChart" | "bar3DChart" => {
            let direction = match val(group.child("barDir")) {
                Some("bar") => Direction::Across,
                _ => Direction::Up,
            };
            Kind::Bar(direction, grouping())
        }
        "lineChart" | "line3DChart" => Kind::Line(grouping()),
        "areaChart" | "area3DChart" => Kind::Area(grouping()),
        "pieChart" | "pie3DChart" => Kind::Pie { hole: 0.0 },
        "doughnutChart" => Kind::Pie {
            hole: number_of(group.child("holeSize")).map_or(HOLE_SHARE, |size| {
                (size / PERCENT).clamp(HOLE_LEAST, HOLE_MOST)
            }),
        },
        "scatterChart" => Kind::Scatter,
        _ => return None,
    })
}

/// Whether the points of `kind`'s lone series, or a pie's slices, each have their own colour:
/// a pie's do unless the chart says not, and a lone series' do where the chart says so.
fn vary_colours(group: &XmlElement, kind: Kind, series: usize) -> bool {
    let said = flag(group, "varyColors");
    match kind {
        Kind::Pie { .. } => said.unwrap_or(true),
        Kind::Bar(..) | Kind::Line(_) | Kind::Area(_) | Kind::Scatter => {
            series == 1 && said.unwrap_or(false)
        }
    }
}

fn blanks_of(chart: &XmlElement) -> Blanks {
    match val(chart.child("dispBlanksAs")) {
        Some("zero") => Blanks::Zero,
        Some("span") => Blanks::Span,
        _ => Blanks::Gap,
    }
}

fn legend_of(chart: &XmlElement) -> Option<Side> {
    let legend = chart.child("legend")?;
    Some(match val(legend.child("legendPos")) {
        Some("l") => Side::Left,
        Some("t") => Side::Top,
        Some("b") => Side::Bottom,
        _ => Side::Right,
    })
}

/// The names of a series' data elements: its categories and its values.
fn data_names(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Scatter => ("xVal", "yVal"),
        Kind::Bar(..) | Kind::Line(_) | Kind::Area(_) | Kind::Pie { .. } => ("cat", "val"),
    }
}

fn read_series(series: &XmlElement, kind: Kind, reading: &mut Reading) -> Series {
    let (across_name, values_name) = data_names(kind);
    let values = series
        .child(values_name)
        .map(|data| read_data(data, reading))
        .unwrap_or_default();
    let across = match kind {
        Kind::Scatter => series
            .child(across_name)
            .map(|data| numbers(&read_data(data, reading).points))
            .unwrap_or_default(),
        Kind::Bar(..) | Kind::Line(_) | Kind::Area(_) | Kind::Pie { .. } => Vec::new(),
    };
    let properties = series.child("spPr");
    let lined = drawn_as_line(kind);
    let line_hidden = properties
        .and_then(|properties| properties.child("ln"))
        .is_some_and(|line| line.child("noFill").is_some());
    Series {
        name: series.child("tx").and_then(|name| text_of(name, reading)),
        values: numbers(&values.points),
        across,
        colour: colour_of(properties, kind, reading.palette),
        point_colours: point_colours(series, kind, reading.palette),
        line: lined && !line_hidden,
        markers: markers_of(series, kind),
        format: values.format,
    }
}

/// Whether a series marks its points: a symbol it names other than none, and otherwise a
/// scatter chart's points are marked and a line chart's not.
fn markers_of(series: &XmlElement, kind: Kind) -> bool {
    match val(series
        .child("marker")
        .and_then(|marker| marker.child("symbol")))
    {
        Some(symbol) => symbol != "none",
        None => kind == Kind::Scatter,
    }
}

/// Whether a series of `kind` is drawn as a line between its points.
fn drawn_as_line(kind: Kind) -> bool {
    match kind {
        Kind::Line(_) | Kind::Scatter => true,
        Kind::Bar(..) | Kind::Area(_) | Kind::Pie { .. } => false,
    }
}

/// The solid colour `properties` (a `c:spPr`) give a series of `kind`: its line's first for a
/// series drawn as a line, else its fill's.
fn colour_of(properties: Option<&XmlElement>, kind: Kind, palette: &Palette) -> Option<Colour> {
    let properties = properties?;
    let solid = |paint: Paint| match paint {
        Paint::Solid(colour) => Some(colour),
        Paint::Unset | Paint::Empty => None,
    };
    let fill = || solid(read_paint(properties, palette));
    let line = || {
        properties
            .child("ln")
            .and_then(|line| solid(read_paint(line, palette)))
    };
    if drawn_as_line(kind) {
        line().or_else(fill)
    } else {
        fill().or_else(line)
    }
}

/// The colours a series gives single points (`c:dPt`), by point.
fn point_colours(series: &XmlElement, kind: Kind, palette: &Palette) -> Vec<(usize, Colour)> {
    series
        .children_named("dPt")
        .filter_map(|point| {
            let index = number_of(point.child("idx"))?;
            let colour = colour_of(point.child("spPr"), kind, palette)?;
            Some((index as usize, colour))
        })
        .collect()
}

/// The categories of the first series of `group` that names them.
fn first_categories(group: &XmlElement, kind: Kind, reading: &mut Reading) -> Vec<String> {
    if kind == Kind::Scatter {
        return Vec::new();
    }
    group
        .children_named("ser")
        .find_map(|series| series.child("cat"))
        .map(|data| {
            read_data(data, reading)
                .points
                .into_iter()
                .map(|point| point.map_or_else(String::new, |point| point.text))
                .collect()
        })
        .unwrap_or_default()
}

fn numbers(points: &[Option<Value>]) -> Vec<Option<f64>> {
    points
        .iter()
        .map(|point| point.as_ref().and_then(|point| point.number))
        .collect()
}

/// What a data element (`c:val`, `c:cat`, `c:tx`) holds: each point, and the format code its
/// values are written in: their cells', else the one the chart keeps.
#[derive(Default)]
struct Data {
    points: Vec<Option<Value>>,
    format: Option<String>,
}

/// The points of a data element: the cells its reference names, else what the chart keeps of
/// them.
fn read_data(data: &XmlElement, reading: &mut Reading) -> Data {
    let Some(source) = data.children.first() else {
        return Data::default();
    };
    let kept = ["numCache", "strCache", "multiLvlStrCache"]
        .into_iter()
        .find_map(|name| source.child(name))
        .unwrap_or(source);
    // A multi-level category's first level is the one beside the axis.
    let kept = kept.child("lvl").unwrap_or(kept);
    let kept_format = kept
        .child("formatCode")
        .map(|code| code.text.clone())
        .filter(|code| !code.is_empty());
    let from_cells = source
        .child("f")
        .and_then(|reference| area_of(&reference.text))
        .and_then(|area| reading.cells.read(&area));
    let points = match from_cells {
        Some(mut points) => {
            points.truncate(POINTS_MOST);
            points
        }
        None => kept_points(kept, kept_format.as_deref(), reading.system),
    };
    let format = points
        .iter()
        .flatten()
        .find_map(|point| point.format.clone())
        .or(kept_format);
    Data { points, format }
}

/// The one range of cells a reference such as `Sheet1!$B$2:$B$7` names; `None` for any other
/// formula.
fn area_of(reference: &str) -> Option<formula::Area> {
    let mut areas = formula::parse(reference.trim().trim_start_matches('='))?.reads()?;
    match areas.as_slice() {
        [area] if area.sheet.is_some() => areas.pop(),
        _ => None,
    }
}

/// The points a chart keeps of its cells (`c:numCache`, `c:strCache`, `c:numLit`): each one's
/// text, and its number written in `format` for a cache of numbers.
fn kept_points(kept: &XmlElement, format: Option<&str>, system: DateSystem) -> Vec<Option<Value>> {
    let count = number_of(kept.child("ptCount")).map_or(0, |count| count.max(0.0) as usize);
    let mut points = vec![None; count.min(POINTS_MOST)];
    // A cache of numbers writes them in its format; a cache of text holds no numbers.
    let numbers = (kept.name == "numCache" || kept.name == "numLit")
        .then(|| format.unwrap_or(GENERAL_FORMAT));
    for point in kept.children_named("pt") {
        let index = point.attribute("idx").map(js_number);
        let Some(index) = index
            .filter(|index| *index >= 0.0)
            .map(|index| index as usize)
        else {
            continue;
        };
        let Some(slot) = points.get_mut(index) else {
            continue;
        };
        let said = point.child("v").map_or("", |value| value.text.as_str());
        *slot = Some(kept_value(said, numbers, system));
    }
    points
}

/// A point the chart keeps, saying `said`: a number written in `numbers`, its format, in a cache
/// of numbers, else text.
fn kept_value(said: &str, numbers: Option<&str>, system: DateSystem) -> Value {
    let number = Some(js_number(said)).filter(|number| numbers.is_some() && number.is_finite());
    let text = number
        .zip(numbers)
        .and_then(|(number, code)| format_number(number, code, system).ok())
        .unwrap_or_else(|| said.to_owned());
    Value {
        number,
        text,
        format: None,
    }
}

/// The text a title's or a series' name holds: rich text written in it, a reference's first
/// cell, or a value (`c:v`).
fn text_of(holder: &XmlElement, reading: &mut Reading) -> Option<String> {
    if let Some(rich) = holder.child("rich") {
        return Some(rich_text(rich)).filter(|text| !text.is_empty());
    }
    if let Some(value) = holder.child("v") {
        return Some(value.text.clone()).filter(|text| !text.is_empty());
    }
    let data = read_data(holder, reading);
    let names: Vec<String> = data
        .points
        .into_iter()
        .flatten()
        .map(|point| point.text)
        .collect();
    Some(names.join(" ")).filter(|text| !text.is_empty())
}

/// The words of a title's rich text: its runs, a paragraph to a line.
fn rich_text(rich: &XmlElement) -> String {
    let paragraph = |paragraph: &XmlElement| -> String {
        paragraph
            .children
            .iter()
            .filter(|run| run.name == "r" || run.name == "fld")
            .filter_map(|run| run.child("t"))
            .map(|words| words.text.as_str())
            .collect()
    };
    let lines: Vec<String> = rich.children_named("p").map(paragraph).collect();
    lines.join("\n").trim().to_owned()
}

/// The chart's title: its own words, or a lone series' name when it asks for a title without
/// words; none when it has none.
fn title_of(chart: &XmlElement, series: &[Series], reading: &mut Reading) -> Option<String> {
    let title = chart.child("title")?;
    if let Some(words) = title.child("tx").and_then(|words| text_of(words, reading)) {
        return Some(words);
    }
    match series {
        [only] => only.name.clone(),
        _ => None,
    }
}

/// The axes the chart's first group is drawn on, by the ids it names: its categories' (or
/// across) first, then its values' (or up).
fn axes_of(plot: &XmlElement, group: &XmlElement, reading: &mut Reading) -> (Axis, Axis) {
    let ids: Vec<&str> = group
        .children_named("axId")
        .filter_map(|id| id.attribute("val"))
        .collect();
    let mut axis = |at: usize| {
        let id = ids.get(at).copied();
        plot.children
            .iter()
            .filter(|axis| matches!(axis.name.as_str(), "catAx" | "valAx" | "dateAx"))
            .find(|axis| id.is_some() && val(axis.child("axId")) == id)
            .map(|axis| read_axis(axis, reading))
            .unwrap_or_default()
    };
    (axis(0), axis(1))
}

fn read_axis(axis: &XmlElement, reading: &mut Reading) -> Axis {
    let scaling = axis.child("scaling");
    let format = axis
        .child("numFmt")
        .filter(|format| !matches!(format.attribute("sourceLinked"), Some("1" | "true")))
        .and_then(|format| format.attribute("formatCode"))
        .map(str::to_owned);
    Axis {
        title: axis
            .child("title")
            .and_then(|title| title.child("tx"))
            .and_then(|words| text_of(words, reading)),
        hidden: flag(axis, "delete").unwrap_or(false),
        gridlines: axis.child("majorGridlines").is_some(),
        format,
        least: number_of(scaling.and_then(|scaling| scaling.child("min"))),
        most: number_of(scaling.and_then(|scaling| scaling.child("max"))),
        reversed: val(scaling.and_then(|scaling| scaling.child("orientation"))) == Some("maxMin"),
    }
}

#[cfg(test)]
mod tests;
