//! Checks the chart reader (`sheets::chart`) against workbooks two other programs wrote
//! (`fixtures/charts/make_charts.py`): XlsxWriter keeps each series' values in the chart as Excel
//! does and anchors charts between cells; openpyxl keeps only references and anchors a chart
//! from one cell at a size of its own.

use northroom_core::sheets::chart::drawing::{Anchor, Corner};
use northroom_core::sheets::chart::{Direction, Grouping, Kind, Side};
use northroom_core::sheets::spreadsheet::Workbook;
use northroom_core::sheets::workbook;
use std::path::PathBuf;

fn read(name: &str) -> Workbook {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/charts")
        .join(name);
    workbook::read(&path).expect("the fixture reads")
}

#[test]
fn xlsxwriter_s_charts_stand_between_their_cells_with_the_values_their_cells_hold() {
    let workbook = read("xlsxwriter.xlsx");
    let summary = &workbook.sheets[0];
    let kinds: Vec<Kind> = summary
        .charts
        .iter()
        .map(|placed| placed.chart.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            Kind::Line(Grouping::Beside),
            Kind::Bar(Direction::Up, Grouping::Beside),
            Kind::Pie { hole: 0.0 }
        ]
    );
    let line = &summary.charts[0];
    let corner = |column, row| Corner {
        column,
        row,
        across: 0.0,
        down: 0.0,
    };
    assert_eq!(
        line.anchor,
        Anchor::Cells {
            from: corner(5, 0),
            to: corner(12, 11)
        }
    );
    let chart = &line.chart;
    assert_eq!(chart.title.as_deref(), Some("Revenue and costs"));
    assert_eq!(chart.legend, Some(Side::Bottom));
    assert_eq!(chart.categories.len(), 12);
    assert_eq!(chart.categories[0], "Jan");
    let names: Vec<Option<&str>> = chart
        .series
        .iter()
        .map(|series| series.name.as_deref())
        .collect();
    assert_eq!(names, [Some("Revenue"), Some("Costs")]);
    assert_eq!(chart.series[0].values[11], Some(333_000.0));
    assert_eq!(chart.value_axis.format.as_deref(), Some("$#,##0"));
    assert!(chart.value_axis.gridlines);
    // The profit column holds formulas: their saved results are what the chart draws.
    let profit = &summary.charts[1].chart;
    assert_eq!(profit.series[0].values[0], Some(32_000.0));
    assert!(profit.series[0].colour.is_some());
    assert_eq!(profit.legend, None);
    let pie = &summary.charts[2].chart;
    assert_eq!(
        pie.categories,
        ["Clinics", "Hospitals", "Pharmacies", "Labs"]
    );
    assert!(pie.vary_colours);
    // The sheet reaches the column chart's last row and the pie's last column.
    assert_eq!((summary.row_count, summary.column_count), (24, 19));

    let more = &workbook.sheets[1];
    let kinds: Vec<Kind> = more.charts.iter().map(|placed| placed.chart.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Area(Grouping::Stacked),
            Kind::Bar(Direction::Across, Grouping::Beside),
            Kind::Pie { hole: 0.5 },
            Kind::Scatter
        ]
    );
    let scatter = &more.charts[3].chart;
    assert_eq!(scatter.series[0].across[0], Some(1.2));
    assert_eq!(scatter.series[0].values[5], Some(410.0));
    assert_eq!(
        scatter.category_axis.title.as_deref(),
        Some("Ad spend ($k)")
    );
}

#[test]
fn openpyxl_s_charts_keep_no_values_so_their_cells_give_them() {
    let workbook = read("openpyxl.xlsx");
    let sales = &workbook.sheets[0];
    assert_eq!(sales.charts.len(), 3);
    let first = &sales.charts[0];
    let Anchor::Sized {
        from,
        width,
        height,
    } = first.anchor
    else {
        panic!("anchored from one cell at its own size");
    };
    assert_eq!((from.column, from.row), (4, 1));
    assert!((width - 5_400_000.0 / 12_700.0).abs() < 1e-9);
    assert!((height - 2_700_000.0 / 12_700.0).abs() < 1e-9);
    let chart = &first.chart;
    assert_eq!(chart.kind, Kind::Bar(Direction::Up, Grouping::Beside));
    assert_eq!(chart.categories, ["Jan", "Feb", "Mar", "Apr", "May", "Jun"]);
    let names: Vec<Option<&str>> = chart
        .series
        .iter()
        .map(|series| series.name.as_deref())
        .collect();
    assert_eq!(names, [Some("North"), Some("South")]);
    assert_eq!(
        chart.series[1].values,
        [
            Some(9.0),
            Some(11.0),
            Some(13.0),
            Some(12.0),
            Some(16.0),
            Some(15.0)
        ]
    );
    // No colour is named, so the app's colours draw them.
    assert!(chart.series.iter().all(|series| series.colour.is_none()));
    assert_eq!(
        sales.charts[1].chart.kind,
        Kind::Bar(Direction::Up, Grouping::Stacked)
    );
    assert_eq!(sales.charts[2].chart.kind, Kind::Line(Grouping::Beside));
}
