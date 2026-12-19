use super::*;
use crate::sheets::workbook::DateSystem;
use crate::text::typeset::test_measure::sevens;
use crate::theme::contrast_ratio;

const WHITE: Oklch = Oklch {
    l: 0.99,
    c: 0.0,
    h: 0.0,
};
const NIGHT: Oklch = Oklch {
    l: 0.2,
    c: 0.0,
    h: 0.0,
};

fn light() -> Look<'static> {
    Look {
        ground: WHITE,
        mode: Mode::Light,
        unnamed: "Series {number}",
    }
}

fn series(name: Option<&str>, values: &[Option<f64>]) -> Series {
    Series {
        name: name.map(str::to_owned),
        values: values.to_vec(),
        across: Vec::new(),
        colour: None,
        point_colours: Vec::new(),
        line: false,
        markers: false,
        format: None,
    }
}

fn chart(kind: Kind, series: Vec<Series>) -> Chart {
    Chart {
        kind,
        title: Some("Sales".to_owned()),
        categories: vec!["Jan".into(), "Feb".into(), "Mar".into()],
        series,
        category_axis: Axis::default(),
        value_axis: Axis {
            gridlines: true,
            ..Axis::default()
        },
        legend: Some(Side::Right),
        vary_colours: false,
        gap: 1.0,
        first_angle: 0.0,
        blanks: Blanks::Gap,
        system: DateSystem::From1900,
    }
}

fn words(marks: &[Mark]) -> Vec<String> {
    marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Words(line) => Some(line.text.clone()),
            _ => None,
        })
        .collect()
}

/// The boxes drawn in a data colour.
fn data_boxes(marks: &[Mark]) -> Vec<(Rect, Colour)> {
    marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Fill {
                frame,
                ink: Ink::Data(colour),
            } => Some((*frame, *colour)),
            _ => None,
        })
        .collect()
}

const FRAME: Rect = Rect {
    x: 100.0,
    y: 50.0,
    width: 500.0,
    height: 300.0,
};

#[test]
fn a_column_chart_stands_its_bars_on_zero_with_its_steps_down_the_left_and_a_legend_beside() {
    let shown = chart(
        Kind::Bar(Direction::Up, Grouping::Beside),
        vec![
            series(Some("Actual"), &[Some(10.0), Some(25.0), Some(5.0)]),
            series(None, &[Some(20.0), None, Some(15.0)]),
        ],
    );
    let marks = draw(&shown, FRAME, &light(), &mut sevens);
    // The surface first: its ground, then its line.
    assert_eq!(
        marks[0],
        Mark::Fill {
            frame: FRAME,
            ink: Ink::Theme(Token::Background)
        }
    );
    let texts = words(&marks);
    assert_eq!(texts[0], "Sales");
    // The legend names the series, the second by its number.
    assert_eq!(texts[1..3], ["Actual", "Series 2"]);
    assert!(["0", "5", "10", "15", "20", "25"]
        .iter()
        .all(|step| texts.contains(&step.to_string())));
    assert!(["Jan", "Feb", "Mar"]
        .iter()
        .all(|name| texts.contains(&name.to_string())));
    // Five bars (the gap has none) after the two swatches: the first series' in blue.
    let boxes = data_boxes(&marks);
    assert_eq!(boxes.len(), 2 + 5);
    let bars = &boxes[2..];
    let blue = bars[0].1;
    assert!(bars[..3].iter().all(|(_, colour)| *colour == blue));
    assert_ne!(bars[3].1, blue);
    // Every bar stands on the same baseline, and Feb's 25 is two and a half times Jan's 10.
    let base = bars[0].0.max_y();
    assert!(bars
        .iter()
        .all(|(frame, _)| (frame.max_y() - base).abs() < 1e-9));
    assert!((bars[1].0.height / bars[0].0.height - 2.5).abs() < 1e-9);
    // Side by side in a band: Jan's second bar follows its first.
    assert!(bars[3].0.x > bars[0].0.x);
    assert!(bars
        .iter()
        .all(|(frame, _)| frame.x >= FRAME.x && frame.max_x() <= FRAME.max_x()));
}

#[test]
fn stacked_bars_stand_on_each_other_and_bars_filled_to_the_whole_are_labelled_in_shares() {
    let two = vec![
        series(Some("A"), &[Some(1.0), Some(3.0), Some(2.0)]),
        series(Some("B"), &[Some(3.0), Some(1.0), Some(2.0)]),
    ];
    let stacked = chart(Kind::Bar(Direction::Up, Grouping::Stacked), two.clone());
    let marks = draw(&stacked, FRAME, &light(), &mut sevens);
    let bars = data_boxes(&marks)[2..].to_vec();
    // B's Jan bar starts where A's ends, in the same band.
    assert!((bars[3].0.max_y() - bars[0].0.y).abs() < 1e-9);
    assert_eq!(bars[3].0.x, bars[0].0.x);
    let filled = chart(Kind::Bar(Direction::Up, Grouping::Filled), two);
    let texts = words(&draw(&filled, FRAME, &light(), &mut sevens));
    assert!(texts.contains(&"100%".to_owned()) && texts.contains(&"0%".to_owned()));
    let bars = data_boxes(&draw(&filled, FRAME, &light(), &mut sevens))[2..].to_vec();
    // Every category's stack is the whole height.
    let whole = bars[0].0.height + bars[3].0.height;
    assert!((bars[1].0.height + bars[4].0.height - whole).abs() < 1e-9);
}

#[test]
fn bars_across_put_the_first_category_at_the_bottom_unless_the_axis_runs_backwards() {
    let one = vec![series(Some("A"), &[Some(1.0), Some(2.0), Some(3.0)])];
    let mut across = chart(Kind::Bar(Direction::Across, Grouping::Beside), one);
    across.legend = None;
    let bars = data_boxes(&draw(&across, FRAME, &light(), &mut sevens));
    assert!(bars[0].0.y > bars[2].0.y);
    // They grow to the right from the same left edge.
    assert_eq!(bars[0].0.x, bars[2].0.x);
    assert!(bars[2].0.width > bars[0].0.width);
    across.category_axis.reversed = true;
    let bars = data_boxes(&draw(&across, FRAME, &light(), &mut sevens));
    assert!(bars[0].0.y < bars[2].0.y);
}

#[test]
fn a_line_breaks_at_a_gap_unless_the_chart_joins_over_gaps() {
    let mut line = series(
        Some("A"),
        &[Some(1.0), Some(2.0), None, Some(4.0), Some(5.0)],
    );
    line.line = true;
    line.markers = true;
    let mut shown = chart(Kind::Line(Grouping::Beside), vec![line]);
    let strokes = |marks: &[Mark]| {
        marks
            .iter()
            .filter_map(|mark| match mark {
                Mark::Stroke { points, .. } => Some(points.len()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let dots = |marks: &[Mark]| {
        marks
            .iter()
            .filter(|mark| matches!(mark, Mark::Dot { .. }))
            .count()
    };
    let marks = draw(&shown, FRAME, &light(), &mut sevens);
    assert_eq!((strokes(&marks), dots(&marks)), (vec![2, 2], 4));
    shown.blanks = Blanks::Span;
    assert_eq!(strokes(&draw(&shown, FRAME, &light(), &mut sevens)), [4]);
    shown.blanks = Blanks::Zero;
    assert_eq!(strokes(&draw(&shown, FRAME, &light(), &mut sevens)), [5]);
}

#[test]
fn a_line_chart_of_values_close_together_does_not_start_at_zero() {
    let close = vec![series(Some("A"), &[Some(100.0), Some(104.0), Some(102.0)])];
    let marks = draw(
        &chart(Kind::Line(Grouping::Beside), close),
        FRAME,
        &light(),
        &mut sevens,
    );
    let texts = words(&marks);
    assert!(!texts.contains(&"0".to_owned()));
    assert!(texts.contains(&"100".to_owned()) && texts.contains(&"104".to_owned()));
}

#[test]
fn an_area_runs_from_the_first_category_s_edge_to_the_last_s_down_to_zero() {
    let shown = chart(
        Kind::Area(Grouping::Beside),
        vec![series(Some("A"), &[Some(1.0), Some(2.0), Some(3.0)])],
    );
    let marks = draw(&shown, FRAME, &light(), &mut sevens);
    let shape = marks
        .iter()
        .find_map(|mark| match mark {
            Mark::Shape { points, .. } => Some(points.clone()),
            _ => None,
        })
        .expect("an area");
    assert_eq!(shape.len(), 6);
    // Its first point is at the plot's left edge and its third at the right.
    let (left, right) = (shape[0].0, shape[2].0);
    let ground = shape[3].1;
    assert!(right > left && shape[0].1 < ground && shape[2].1 < shape[0].1);
    assert_eq!((shape[3].0, shape[5].0), (right, left));
}

#[test]
fn a_pie_is_one_slice_to_a_value_round_from_the_top_each_in_its_own_colour_and_a_little_apart() {
    let mut pie = chart(
        Kind::Pie { hole: 0.0 },
        vec![series(
            Some("Share"),
            &[Some(1.0), Some(1.0), Some(2.0), Some(-3.0)],
        )],
    );
    pie.vary_colours = true;
    pie.series[0].point_colours = vec![(2, Colour::opaque(0x11, 0x88, 0x11))];
    let marks = draw(&pie, FRAME, &light(), &mut sevens);
    let slices: Vec<(&Vec<(f64, f64)>, Ink)> = marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Shape { points, ink } => Some((points, *ink)),
            _ => None,
        })
        .collect();
    // The negative value has no slice.
    assert_eq!(slices.len(), 3);
    let inks: Vec<Ink> = slices.iter().map(|(_, ink)| *ink).collect();
    assert_ne!(inks[0], inks[1]);
    // The third slice's own colour, which already stands out from white.
    assert_eq!(inks[2], Ink::Data(Colour::opaque(0x11, 0x88, 0x11)));
    // The first slice starts straight up from the centre and ends at the right: a quarter.
    let (points, _) = slices[0];
    let centre = *points.last().unwrap();
    assert!((points[0].0 - centre.0).abs() < 1e-9 && points[0].1 < centre.1);
    let end = points[points.len() - 2];
    assert!((end.1 - centre.1).abs() < 1e-9 && end.0 > centre.0);
    // Three gaps in the ground's colour between them.
    let gaps = marks
        .iter()
        .filter(|mark| {
            matches!(
                mark,
                Mark::Stroke {
                    ink: Ink::Theme(Token::Background),
                    ..
                }
            )
        })
        .count();
    assert_eq!(gaps, 3);
    // The legend names the categories, the fourth by its number as it has none.
    let texts = words(&marks);
    assert_eq!(texts[1..5], ["Jan", "Feb", "Mar", "4"]);
}

#[test]
fn a_doughnut_s_slices_go_round_its_hole() {
    let doughnut = chart(
        Kind::Pie { hole: 0.5 },
        vec![series(None, &[Some(1.0), Some(3.0)])],
    );
    let marks = draw(&doughnut, FRAME, &light(), &mut sevens);
    let first_slice = marks.iter().find_map(|mark| match mark {
        Mark::Shape { points, .. } => Some(points),
        _ => None,
    });
    let points = first_slice.expect("a slice");
    // It starts straight up on the outer edge and ends straight up on the hole's, nearer the
    // middle; no point of it is the middle, so the outer and inner edges have as many.
    let (first, last) = (points[0], *points.last().unwrap());
    assert!((first.0 - last.0).abs() < 1e-9 && last.1 > first.1);
    assert_eq!(points.len() % 2, 0);
}

#[test]
fn a_scatter_chart_places_points_by_both_numbers() {
    let mut dots = series(Some("A"), &[Some(10.0), Some(20.0)]);
    dots.across = vec![Some(1.0), Some(3.0)];
    let mut shown = chart(Kind::Scatter, vec![dots]);
    shown.legend = None;
    let marks = draw(&shown, FRAME, &light(), &mut sevens);
    let placed: Vec<Rect> = marks
        .iter()
        .filter_map(|mark| match mark {
            Mark::Dot { frame, .. } => Some(*frame),
            _ => None,
        })
        .collect();
    assert_eq!(placed.len(), 2);
    assert!(placed[1].x > placed[0].x && placed[1].y < placed[0].y);
    let texts = words(&marks);
    assert!(texts.contains(&"3".to_owned()) && texts.contains(&"20".to_owned()));
}

#[test]
fn a_data_colour_too_close_to_the_ground_is_moved_until_it_stands_out_keeping_its_hue() {
    let night = Look {
        ground: NIGHT,
        mode: Mode::Dark,
        unnamed: "Series {number}",
    };
    let navy = Colour::opaque(0x1f, 0x38, 0x64);
    let Ink::Data(moved) = standing_out(navy, &night) else {
        panic!("a data colour");
    };
    let moved_oklch = srgb8_to_oklch([moved.red, moved.green, moved.blue]);
    assert!(contrast_ratio(moved_oklch, NIGHT) >= DATA_MINIMUM_RATIO - 0.01);
    let navy_oklch = srgb8_to_oklch([navy.red, navy.green, navy.blue]);
    assert!((moved_oklch.h - navy_oklch.h).abs() < 3.0);
    // A colour that already stands out is drawn as it is.
    let blue = Colour::opaque(0x33, 0x8c, 0xed);
    assert_eq!(standing_out(blue, &night), Ink::Data(blue));
    // A dark theme takes the palette's dark steps.
    assert_eq!(palette_colour(0, &night), DARK[0]);
    assert_eq!(palette_colour(9, &light()), LIGHT[1]);
}

#[test]
fn steps_are_round_and_cover_the_values() {
    assert_eq!(round_step(0.7), 1.0);
    assert_eq!(round_step(1.3), 2.0);
    assert_eq!(round_step(3.0), 5.0);
    assert_eq!(round_step(7.0), 10.0);
    assert_eq!(round_step(230.0), 500.0);
    assert_eq!(round_step(0.0), 1.0);
    let scale = Scale::over(-3.0, 47.0, 200.0, &Axis::default());
    assert_eq!(scale.step, 10.0);
    assert_eq!((scale.least, scale.most), (-10.0, 50.0));
    assert_eq!(scale.steps().len(), 7);
    let fixed = Axis {
        least: Some(0.0),
        most: Some(30.0),
        ..Axis::default()
    };
    let scale = Scale::over(-3.0, 47.0, 200.0, &fixed);
    assert_eq!((scale.least, scale.most), (0.0, 30.0));
    // A chart of one value has room around it.
    let flat = Scale::over(5.0, 5.0, 200.0, &Axis::default());
    assert!(flat.least < 5.0 && flat.most > 5.0);
}

#[test]
fn a_chart_too_small_for_its_plot_draws_its_surface_and_title_only() {
    let shown = chart(
        Kind::Bar(Direction::Up, Grouping::Beside),
        vec![series(Some("A"), &[Some(1.0)])],
    );
    let tiny = Rect::new(0.0, 0.0, 30.0, 40.0);
    let marks = draw(&shown, tiny, &light(), &mut sevens);
    assert!(data_boxes(&marks).is_empty());
    assert_eq!(words(&marks), ["Sales"]);
}

#[test]
fn a_mark_moves_with_the_view() {
    let moved = Mark::Stroke {
        points: vec![(1.0, 2.0)],
        width: 2.0,
        ink: Ink::Theme(Token::Border),
    }
    .moved(-1.0, 3.0);
    assert_eq!(
        moved,
        Mark::Stroke {
            points: vec![(0.0, 5.0)],
            width: 2.0,
            ink: Ink::Theme(Token::Border)
        }
    );
}
