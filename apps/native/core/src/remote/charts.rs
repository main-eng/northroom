//! A workbook's charts as a device draws them (ADR-0015, ADR-0016). A sheet's head says where
//! each chart stands over its cells, as its drawing anchors it (`places`), so a device places
//! it over the same cells of its own grid, whatever their sizes there. The device then asks for
//! the chart's marks laid out at the size it stands at there (`marks`), as a page is laid out at
//! a device's width, so its title, legend and labels are placed and thinned for that size by
//! the computer's own layout (`sheets::chart::layout`), never stretched.
//!
//! A chart's title, labels, legend and rules are the device's own text, muted text, rules and
//! ground, as they are the theme's on the computer, so the chart reads in light and dark as the
//! device's grid does. Its data are in their colours for both of the device's looks, each moved
//! until it stands 3:1 from the ground the device says it draws on, as the computer moves them
//! for its own.

use crate::dialog::layout::Measure;
use crate::geometry::Rect;
use crate::sheets::chart::drawing::{Anchor, Corner, EXCEL_COLUMN_POINTS, EXCEL_ROW_POINTS};
use crate::sheets::chart::layout::{self, Ink, Look, Mark};
use crate::sheets::chart::Chart;
use crate::sheets::spreadsheet::Sheet;
use crate::theme::{Mode, Token};
use serde::Serialize;

/// The least and most a chart is laid out at for a device, in points.
const SIDE_LEAST: f64 = 40.0;
const SIDE_MOST: f64 = 4000.0;

/// A corner of a cell as a device places it: the cell's column and row, then how far into the
/// cell across and down, as shares of the cell (0 to 1), as the computer's grid places them.
pub type Cornered = [f64; 4];

/// Where a chart stands over a sheet's cells.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Place {
    /// Between two cells' corners, so it grows and shrinks with the cells between them.
    Cells { from: Cornered, to: Cornered },
    /// From a cell's corner, `size` points wide and tall.
    Sized { from: Cornered, size: [f64; 2] },
    /// At points `at` from the top-left of the sheet's first cell, `size` points wide and tall.
    Fixed { at: [f64; 2], size: [f64; 2] },
}

fn cornered(corner: &Corner) -> Cornered {
    [
        corner.column as f64,
        corner.row as f64,
        (corner.across / EXCEL_COLUMN_POINTS).clamp(0.0, 1.0),
        (corner.down / EXCEL_ROW_POINTS).clamp(0.0, 1.0),
    ]
}

impl Place {
    fn of(anchor: &Anchor) -> Self {
        match anchor {
            Anchor::Cells { from, to } => Self::Cells {
                from: cornered(from),
                to: cornered(to),
            },
            Anchor::Sized {
                from,
                width,
                height,
            } => Self::Sized {
                from: cornered(from),
                size: [*width, *height],
            },
            Anchor::Fixed {
                x,
                y,
                width,
                height,
            } => Self::Fixed {
                at: [*x, *y],
                size: [*width, *height],
            },
        }
    }
}

/// Where each of `sheet`'s charts stands, in the order they are drawn.
pub fn places(sheet: &Sheet) -> Vec<Place> {
    sheet
        .charts
        .iter()
        .map(|placed| Place::of(&placed.anchor))
        .collect()
}

/// One thing a chart draws, in points from the chart's top-left, as a device is sent it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Drawn {
    /// `fill` (a box), `dot` (a circle in a box), `stroke` (a line through points), `shape` (a
    /// filled shape through points) or `words` (a line of text).
    pub mark: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<[f64; 4]>,
    /// Points, two numbers each, across then down.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<f64>,
    /// A stroke's thickness.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// A line of text's box: its left, top and height, its text's size and weight.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// A colour of the device's own: `ground`, `rule`, `text` or `muted`; absent for data.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ink: Option<&'static str>,
    /// A data colour in each of the device's looks, `#rrggbb`; absent for the device's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dark: Option<String>,
}

impl Drawn {
    fn new(mark: &'static str) -> Self {
        Self {
            mark,
            frame: None,
            points: Vec::new(),
            width: None,
            text: None,
            x: None,
            top: None,
            height: None,
            size: None,
            weight: None,
            ink: None,
            light: None,
            dark: None,
        }
    }

    /// The mark `light` as drawn in both looks, `dark` the same mark laid out on the dark
    /// ground.
    fn of(light: &Mark, dark: &Mark) -> Self {
        let (mut drawn, inks) = match light {
            Mark::Fill { frame, ink } => (Self::framed("fill", frame), (*ink, ink_of(dark))),
            Mark::Dot { frame, ink } => (Self::framed("dot", frame), (*ink, ink_of(dark))),
            Mark::Stroke { points, width, ink } => {
                let mut drawn = Self::through("stroke", points);
                drawn.width = Some(*width);
                (drawn, (*ink, ink_of(dark)))
            }
            Mark::Shape { points, ink } => (Self::through("shape", points), (*ink, ink_of(dark))),
            Mark::Words(line) => {
                let mut drawn = Self::new("words");
                drawn.text = Some(line.text.clone());
                drawn.x = Some(line.frame.x);
                drawn.top = Some(line.frame.y);
                drawn.height = Some(line.frame.height);
                drawn.size = Some(line.font.size);
                drawn.weight = Some(line.font.weight);
                (drawn, (Ink::Theme(line.color), Ink::Theme(line.color)))
            }
        };
        match inks {
            (Ink::Data(light), Ink::Data(dark)) => {
                drawn.light = Some(hex(light));
                drawn.dark = Some(hex(dark));
            }
            (Ink::Data(light), Ink::Theme(_)) => {
                drawn.light = Some(hex(light));
                drawn.dark = Some(hex(light));
            }
            (Ink::Theme(token), _) => drawn.ink = Some(role(token)),
        }
        drawn
    }

    fn framed(mark: &'static str, frame: &Rect) -> Self {
        let mut drawn = Self::new(mark);
        drawn.frame = Some([frame.x, frame.y, frame.width, frame.height]);
        drawn
    }

    fn through(mark: &'static str, points: &[(f64, f64)]) -> Self {
        let mut drawn = Self::new(mark);
        drawn.points = points.iter().flat_map(|(x, y)| [*x, *y]).collect();
        drawn
    }
}

fn ink_of(mark: &Mark) -> Ink {
    match mark {
        Mark::Fill { ink, .. }
        | Mark::Dot { ink, .. }
        | Mark::Stroke { ink, .. }
        | Mark::Shape { ink, .. } => *ink,
        Mark::Words(line) => Ink::Theme(line.color),
    }
}

/// The device's own colour a theme colour of a chart is: its ground, its rules, its text or its
/// muted text.
fn role(token: Token) -> &'static str {
    match token {
        Token::Background => "ground",
        Token::Border => "rule",
        Token::MutedForeground => "muted",
        _ => "text",
    }
}

fn hex(colour: crate::deck::Colour) -> String {
    format!("#{:02x}{:02x}{:02x}", colour.red, colour.green, colour.blue)
}

/// What a chart is laid out against for a device: each look's ground, and the words for a
/// series with no name.
pub struct Against<'a> {
    pub light: [u8; 3],
    pub dark: [u8; 3],
    pub unnamed: &'a str,
}

/// The marks of `chart` laid out `width` × `height` points (each kept to 40 to 4,000), in the
/// order they are drawn, with its data in their colours for both looks.
pub fn marks(
    chart: &Chart,
    (width, height): (f64, f64),
    against: &Against,
    measure: &mut Measure,
) -> Vec<Drawn> {
    let side = |length: f64| {
        if length.is_finite() {
            length.clamp(SIDE_LEAST, SIDE_MOST)
        } else {
            SIDE_LEAST
        }
    };
    let frame = Rect::new(0.0, 0.0, side(width), side(height));
    let laid = |ground: [u8; 3], mode: Mode, measure: &mut Measure| {
        let look = Look {
            ground: crate::theme::srgb8_to_oklch(ground),
            mode,
            unnamed: against.unnamed,
        };
        layout::draw(chart, frame, &look, measure)
    };
    let light = laid(against.light, Mode::Light, measure);
    let dark = laid(against.dark, Mode::Dark, measure);
    // Only the data's colours differ between the looks; a mark the dark look lacks takes the
    // light look's colour.
    light
        .iter()
        .enumerate()
        .map(|(at, mark)| Drawn::of(mark, dark.get(at).unwrap_or(mark)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheets::chart::drawing::Placed;
    use crate::sheets::chart::{Axis, Blanks, Direction, Grouping, Kind, Series};
    use crate::text::typeset::test_measure::sevens;

    fn chart() -> Chart {
        Chart {
            kind: Kind::Bar(Direction::Up, Grouping::Beside),
            title: Some("Sales".to_owned()),
            categories: vec!["Q1".to_owned(), "Q2".to_owned()],
            series: vec![Series {
                name: Some("North".to_owned()),
                values: vec![Some(3.0), Some(5.0)],
                across: Vec::new(),
                colour: None,
                point_colours: Vec::new(),
                line: false,
                markers: false,
                format: None,
            }],
            category_axis: Axis::default(),
            value_axis: Axis::default(),
            legend: None,
            vary_colours: false,
            gap: 1.5,
            first_angle: 0.0,
            blanks: Blanks::Gap,
            system: crate::sheets::workbook::DateSystem::From1900,
        }
    }

    #[test]
    fn a_chart_s_place_is_its_cells_and_how_far_into_them_as_shares() {
        let corner = |column, row, across, down| Corner {
            column,
            row,
            across,
            down,
        };
        let sheet = Sheet {
            name: "Charted".to_owned(),
            column_count: 0,
            column_widths: Vec::new(),
            column_names: Vec::new(),
            rows: Vec::new(),
            first_row: 0,
            row_count: 0,
            charts: vec![
                Placed {
                    anchor: Anchor::Cells {
                        from: corner(1, 2, 24.0, 0.0),
                        to: corner(8, 17, 96.0, 7.5),
                    },
                    chart: chart(),
                },
                Placed {
                    anchor: Anchor::Fixed {
                        x: 10.0,
                        y: 20.0,
                        width: 300.0,
                        height: 200.0,
                    },
                    chart: chart(),
                },
            ],
        };
        let json = serde_json::to_string(&places(&sheet)).unwrap();
        assert_eq!(
            json,
            r#"[{"from":[1.0,2.0,0.5,0.0],"to":[8.0,17.0,1.0,0.5]},{"at":[10.0,20.0],"size":[300.0,200.0]}]"#
        );
    }

    #[test]
    fn a_chart_is_laid_out_at_the_device_s_size_with_its_data_in_both_looks() {
        let against = Against {
            light: [255, 255, 255],
            dark: [0, 0, 0],
            unnamed: "Series {number}",
        };
        let marks = marks(&chart(), (320.0, 200.0), &against, &mut sevens);
        // Its ground, and a line around it, in the device's own colours.
        assert_eq!(marks[0].mark, "fill");
        assert_eq!(marks[0].ink, Some("ground"));
        assert_eq!(marks[0].frame, Some([0.0, 0.0, 320.0, 200.0]));
        assert_eq!(marks[1].ink, Some("rule"));
        let title = marks
            .iter()
            .find(|mark| mark.text.as_deref() == Some("Sales"))
            .expect("the title");
        assert_eq!(title.ink, Some("text"));
        // The bars, each in a colour for each look, the dark one lighter.
        let bars: Vec<&Drawn> = marks
            .iter()
            .filter(|mark| mark.mark == "fill" && mark.light.is_some())
            .collect();
        assert!(bars.len() >= 2, "{bars:?}");
        assert!(bars.iter().all(|bar| bar.ink.is_none()));
        assert_ne!(bars[0].light, bars[0].dark);
        // A size past what is laid out is kept to it.
        let tiny = super::marks(&chart(), (1.0, f64::NAN), &against, &mut sevens);
        assert_eq!(tiny[0].frame, Some([0.0, 0.0, SIDE_LEAST, SIDE_LEAST]));
    }
}
