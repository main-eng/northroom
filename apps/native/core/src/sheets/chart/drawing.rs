//! Where a worksheet places its charts: its drawing part (`xl/drawings/drawingN.xml`, ECMA-376
//! Part 1, §20.5) anchors each chart to its cells, from one cell's corner to another's, or from
//! one corner at a size of its own, or at a place on the sheet. Pictures, shapes and charts in a
//! group are other things a drawing holds, and are left out.

use super::{read, Chart, Reading};
use crate::package::{read_part, read_relationships, XmlElement, ZipArchive};

/// English Metric Units, a drawing's unit of length, in a point.
const EMU_PER_POINT: f64 = 12_700.0;
/// A cell's size in Excel when nothing changes it, in points: 15 tall, and 8.43 characters of
/// its body face (64 pixels) wide. A distance into a cell is a share of these.
pub const EXCEL_ROW_POINTS: f64 = 15.0;
pub const EXCEL_COLUMN_POINTS: f64 = 48.0;

/// A corner of a cell and a distance into it: the cell's column and row, and the points across
/// and down from its top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub column: usize,
    pub row: usize,
    pub across: f64,
    pub down: f64,
}

/// Where a chart stands on its sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// Between two cells' corners, so it grows and shrinks with the cells between them.
    Cells { from: Corner, to: Corner },
    /// From a cell's corner, this many points wide and tall.
    Sized {
        from: Corner,
        width: f64,
        height: f64,
    },
    /// At points from the sheet's top-left, this wide and tall.
    Fixed {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
}

impl Anchor {
    /// The last row and column the anchor reaches into: its far corner's cell, or for a size of
    /// its own the cell it ends in at Excel's sizes.
    pub fn last_cell(&self) -> (usize, usize) {
        let cells = |points: f64, cell: f64| (points / cell).ceil().max(1.0) as usize - 1;
        match *self {
            Anchor::Cells { to, .. } => (to.row, to.column),
            Anchor::Sized {
                from,
                width,
                height,
            } => (
                from.row
                    .saturating_add(cells(from.down + height, EXCEL_ROW_POINTS)),
                from.column
                    .saturating_add(cells(from.across + width, EXCEL_COLUMN_POINTS)),
            ),
            Anchor::Fixed {
                x,
                y,
                width,
                height,
            } => (
                cells(y + height, EXCEL_ROW_POINTS),
                cells(x + width, EXCEL_COLUMN_POINTS),
            ),
        }
    }
}

/// A chart and where its sheet places it.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub anchor: Anchor,
    pub chart: Chart,
}

/// The charts of the worksheet at part `worksheet` whose drawing is its relationship `drawing`
/// (its `<drawing r:id>`), in the order the drawing lists them. A chart that cannot be read is
/// left out, as is a drawing that cannot be.
pub(crate) fn read_charts(
    archive: &ZipArchive,
    worksheet: &str,
    drawing: &str,
    reading: &mut Reading,
) -> Vec<Placed> {
    let Some(path) = related(archive, worksheet, drawing) else {
        return Vec::new();
    };
    let Some(root) = logged_part(archive, &path) else {
        return Vec::new();
    };
    root.children
        .iter()
        .filter_map(|anchored| {
            let anchor = anchor_of(anchored)?;
            let id = chart_id(anchored)?;
            let chart = logged_part(archive, &related(archive, &path, id)?)?;
            Some(Placed {
                anchor,
                chart: read(&chart, reading)?,
            })
        })
        .collect()
}

/// The part at `path`; `None`, said in the log, when it is damaged, and `None` when it is not
/// there.
fn logged_part(archive: &ZipArchive, path: &str) -> Option<XmlElement> {
    read_part(archive, path)
        .map_err(|failure| eprintln!("a chart's part was not read ({path}): {}", failure.0))
        .ok()
        .flatten()
}

/// The part `part`'s relationship `id` leads to.
fn related(archive: &ZipArchive, part: &str, id: &str) -> Option<String> {
    read_relationships(archive, part)
        .ok()?
        .into_iter()
        .find(|(known, _, _)| known == id)
        .map(|(_, _, path)| path)
}

/// The relationship id of the chart an anchor holds (`xdr:graphicFrame` › `a:graphic` ›
/// `a:graphicData` › `c:chart`); `None` for a picture, a shape or a group.
fn chart_id(anchored: &XmlElement) -> Option<&str> {
    anchored
        .child("graphicFrame")?
        .child("graphic")?
        .child("graphicData")?
        .child("chart")?
        .attribute("r:id")
}

fn anchor_of(anchored: &XmlElement) -> Option<Anchor> {
    match anchored.name.as_str() {
        "twoCellAnchor" => Some(Anchor::Cells {
            from: corner_of(anchored.child("from")?)?,
            to: corner_of(anchored.child("to")?)?,
        }),
        "oneCellAnchor" => {
            let (width, height) = extent_of(anchored.child("ext")?)?;
            Some(Anchor::Sized {
                from: corner_of(anchored.child("from")?)?,
                width,
                height,
            })
        }
        "absoluteAnchor" => {
            let at = anchored.child("pos")?;
            let (width, height) = extent_of(anchored.child("ext")?)?;
            Some(Anchor::Fixed {
                x: points(at.attribute("x")?)?,
                y: points(at.attribute("y")?)?,
                width,
                height,
            })
        }
        _ => None,
    }
}

/// A length in English Metric Units, as points; `None` for one that is not a number at or
/// above zero.
fn points(emu: &str) -> Option<f64> {
    let emu = emu.trim().parse::<f64>().ok()?;
    (emu.is_finite() && emu >= 0.0).then_some(emu / EMU_PER_POINT)
}

/// The width and height an `xdr:ext` gives, in points.
fn extent_of(extent: &XmlElement) -> Option<(f64, f64)> {
    Some((
        points(extent.attribute("cx")?)?,
        points(extent.attribute("cy")?)?,
    ))
}

/// A cell's corner (`xdr:from`, `xdr:to`): its zero-based column and row, and the distance into
/// it.
fn corner_of(corner: &XmlElement) -> Option<Corner> {
    let whole = |name: &str| corner.child(name)?.text.trim().parse::<usize>().ok();
    let length = |name: &str| points(&corner.child(name)?.text);
    Some(Corner {
        column: whole("col")?,
        row: whole("row")?,
        across: length("colOff").unwrap_or(0.0),
        down: length("rowOff").unwrap_or(0.0),
    })
}
