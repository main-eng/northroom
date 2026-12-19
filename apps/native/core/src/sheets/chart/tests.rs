use super::drawing::{Anchor, Corner};
use super::*;
use crate::package::parse_xml;
use crate::package::tests::zip_of;

/// Cells that hold `held` for every area of a sheet named `Data`, a workbook with no such sheet
/// when `held` is none, and count what is asked.
struct Held {
    held: Option<Vec<Option<Value>>>,
    asked: usize,
}

impl Cells for Held {
    fn read(&mut self, area: &formula::Area) -> Option<Vec<Option<Value>>> {
        self.asked += 1;
        self.held
            .clone()
            .filter(|_| area.sheet.as_deref() == Some("Data"))
    }
}

fn number(value: f64) -> Option<Value> {
    Some(Value {
        number: Some(value),
        text: value.to_string(),
        format: Some("0.0".to_owned()),
    })
}

/// The first chart of a chart part, read against `cells` with Excel's default theme's first
/// accent.
fn chart_of(xml: &str, cells: &mut dyn Cells) -> Option<Chart> {
    let theme = parse_xml(
        r#"<a:theme><a:themeElements><a:clrScheme>
             <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>
             <a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
             <a:accent1><a:srgbClr val="4472C4"/></a:accent1>
           </a:clrScheme></a:themeElements></a:theme>"#,
    )
    .unwrap();
    let palette = Palette::of_workbook(Some(&theme));
    let mut reading = Reading {
        palette: &palette,
        system: DateSystem::From1900,
        cells,
    };
    read(&parse_xml(xml).unwrap(), &mut reading)
}

fn nowhere() -> Held {
    Held {
        held: None,
        asked: 0,
    }
}

/// A column chart as Excel writes one: each series names its cells and keeps what they held.
const COLUMNS: &str = r#"<c:chartSpace xmlns:c="c" xmlns:a="a"><c:chart>
  <c:title><c:tx><c:rich><a:p><a:r><a:t>Revenue </a:t></a:r><a:r><a:t>by quarter</a:t></a:r></a:p></c:rich></c:tx></c:title>
  <c:autoTitleDeleted val="0"/>
  <c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>
    <c:ser><c:idx val="0"/><c:order val="0"/>
      <c:tx><c:strRef><c:f>Data!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>2025</c:v></c:pt></c:strCache></c:strRef></c:tx>
      <c:spPr><a:solidFill><a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr></a:solidFill></c:spPr>
      <c:cat><c:strRef><c:f>Data!$A$2:$A$4</c:f><c:strCache><c:ptCount val="3"/><c:pt idx="0"><c:v>Q1</c:v></c:pt><c:pt idx="1"><c:v>Q2</c:v></c:pt><c:pt idx="2"><c:v>Q3</c:v></c:pt></c:strCache></c:strRef></c:cat>
      <c:val><c:numRef><c:f>Data!$B$2:$B$4</c:f><c:numCache><c:formatCode>#,##0</c:formatCode><c:ptCount val="3"/><c:pt idx="0"><c:v>1200</c:v></c:pt><c:pt idx="2"><c:v>1500.5</c:v></c:pt></c:numCache></c:numRef></c:val>
    </c:ser>
    <c:ser><c:idx val="1"/><c:order val="1"/>
      <c:tx><c:v>Plan</c:v></c:tx>
      <c:val><c:numLit><c:ptCount val="3"/><c:pt idx="0"><c:v>1000</c:v></c:pt><c:pt idx="1"><c:v>1100</c:v></c:pt><c:pt idx="2"><c:v>1300</c:v></c:pt></c:numLit></c:val>
    </c:ser>
    <c:gapWidth val="219"/><c:axId val="10"/><c:axId val="20"/>
  </c:barChart>
  <c:valAx><c:axId val="20"/><c:scaling><c:orientation val="minMax"/><c:min val="0"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="$#,##0" sourceLinked="0"/></c:valAx>
  <c:catAx><c:axId val="10"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/>
    <c:title><c:tx><c:rich><a:p><a:r><a:t>Quarter</a:t></a:r></a:p></c:rich></c:tx></c:title></c:catAx>
  </c:plotArea>
  <c:legend><c:legendPos val="b"/></c:legend><c:dispBlanksAs val="gap"/>
</c:chart></c:chartSpace>"#;

#[test]
fn a_column_chart_reads_its_kind_title_series_axes_and_legend() {
    let mut cells = nowhere();
    let chart = chart_of(COLUMNS, &mut cells).expect("a column chart");
    assert_eq!(chart.kind, Kind::Bar(Direction::Up, Grouping::Beside));
    assert_eq!(chart.title.as_deref(), Some("Revenue by quarter"));
    assert_eq!(chart.categories, ["Q1", "Q2", "Q3"]);
    assert_eq!(chart.legend, Some(Side::Bottom));
    assert_eq!((chart.gap, chart.blanks), (2.19, Blanks::Gap));
    assert!(!chart.vary_colours);
    let [actual, plan] = chart.series.as_slice() else {
        panic!("two series");
    };
    // No sheet named Data here, so each reference falls back to what the chart keeps.
    assert_eq!(actual.name.as_deref(), Some("2025"));
    assert_eq!(actual.values, [Some(1200.0), None, Some(1500.5)]);
    assert_eq!(actual.format.as_deref(), Some("#,##0"));
    // Accent 1 at three quarters of its lightness.
    assert_eq!(actual.colour, Some(Colour::opaque(0x2f, 0x55, 0x97)));
    assert_eq!(plan.name.as_deref(), Some("Plan"));
    assert_eq!(plan.values, [Some(1000.0), Some(1100.0), Some(1300.0)]);
    assert_eq!(plan.colour, None);
    assert_eq!(
        chart.value_axis,
        Axis {
            title: None,
            hidden: false,
            gridlines: true,
            format: Some("$#,##0".to_owned()),
            least: Some(0.0),
            most: None,
            reversed: false,
        }
    );
    assert_eq!(chart.category_axis.title.as_deref(), Some("Quarter"));
    assert!(!chart.category_axis.gridlines);
}

#[test]
fn a_series_shows_what_its_cells_hold_now_and_what_the_chart_kept_where_they_cannot_be_read() {
    let mut cells = Held {
        held: Some(vec![number(5.0), None, number(7.0)]),
        asked: 0,
    };
    let chart = chart_of(COLUMNS, &mut cells).expect("a column chart");
    // The cells were typed over since the chart was saved: the chart follows them, and writes
    // them as they are written.
    assert_eq!(chart.series[0].values, [Some(5.0), None, Some(7.0)]);
    assert_eq!(chart.series[0].format.as_deref(), Some("0.0"));
    // The first series' name, values and categories were each asked for; the second series'
    // name and values are written in the chart and ask for nothing.
    assert_eq!(cells.asked, 3);
    // A reference to another workbook or a union of ranges is not followed.
    for reference in ["[1]Data!$B$2:$B$4", "(Data!$B$2,Data!$B$4)", "Total"] {
        let xml = COLUMNS.replace("Data!$B$2:$B$4", reference);
        let chart = chart_of(&xml, &mut cells).expect("a column chart");
        assert_eq!(
            chart.series[0].values,
            [Some(1200.0), None, Some(1500.5)],
            "{reference}"
        );
    }
}

#[test]
fn a_pie_gives_each_slice_a_colour_and_a_doughnut_its_hole() {
    let pie = r#"<c:chartSpace><c:chart><c:title/><c:plotArea><c:pieChart>
      <c:ser><c:tx><c:v>Share</c:v></c:tx>
        <c:dPt><c:idx val="1"/><c:spPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></c:spPr></c:dPt>
        <c:cat><c:strLit><c:ptCount val="2"/><c:pt idx="0"><c:v>Ours</c:v></c:pt><c:pt idx="1"><c:v>Theirs</c:v></c:pt></c:strLit></c:cat>
        <c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt><c:pt idx="1"><c:v>1</c:v></c:pt></c:numLit></c:val>
      </c:ser><c:firstSliceAng val="90"/></c:pieChart></c:plotArea></c:chart></c:chartSpace>"#;
    let chart = chart_of(pie, &mut nowhere()).expect("a pie");
    assert_eq!(chart.kind, Kind::Pie { hole: 0.0 });
    // A title with no words of its own is the lone series' name.
    assert_eq!(chart.title.as_deref(), Some("Share"));
    assert!(chart.vary_colours);
    assert_eq!(chart.first_angle, 90.0);
    assert_eq!(chart.legend, None);
    assert_eq!(
        chart.series[0].point_colours,
        [(1, Colour::opaque(255, 0, 0))]
    );
    let doughnut = pie
        .replace("pieChart>", "doughnutChart>")
        .replace("<c:firstSliceAng val=\"90\"/>", "<c:holeSize val=\"60\"/>");
    assert_eq!(
        chart_of(&doughnut, &mut nowhere()).map(|chart| chart.kind),
        Some(Kind::Pie { hole: 0.6 })
    );
}

#[test]
fn a_scatter_series_has_its_numbers_across_and_up_and_marks_its_points_when_it_has_no_line() {
    let scatter = r#"<c:chartSpace><c:chart><c:plotArea><c:scatterChart>
      <c:ser><c:spPr><a:ln><a:noFill/></a:ln></c:spPr>
        <c:xVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>1.5</c:v></c:pt><c:pt idx="1"><c:v>3</c:v></c:pt></c:numLit></c:xVal>
        <c:yVal><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>10</c:v></c:pt><c:pt idx="1"><c:v>20</c:v></c:pt></c:numLit></c:yVal>
      </c:ser></c:scatterChart></c:plotArea></c:chart></c:chartSpace>"#;
    let chart = chart_of(scatter, &mut nowhere()).expect("a scatter chart");
    assert_eq!(chart.kind, Kind::Scatter);
    let series = &chart.series[0];
    assert_eq!(series.across, [Some(1.5), Some(3.0)]);
    assert_eq!(series.values, [Some(10.0), Some(20.0)]);
    assert!(!series.line && series.markers);
    assert!(chart.categories.is_empty());
}

#[test]
fn a_line_marks_its_points_only_where_it_names_a_symbol_and_a_kind_not_drawn_is_none() {
    let line = |marker: &str| {
        format!(
            r#"<c:chartSpace><c:chart><c:plotArea><c:lineChart><c:grouping val="percentStacked"/>
              <c:ser>{marker}<c:val><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>1</c:v></c:pt></c:numLit></c:val></c:ser>
            </c:lineChart></c:plotArea></c:chart></c:chartSpace>"#
        )
    };
    let plain = chart_of(&line(""), &mut nowhere()).expect("a line chart");
    assert_eq!(plain.kind, Kind::Line(Grouping::Filled));
    assert!(plain.series[0].line && !plain.series[0].markers);
    let marked = r#"<c:marker><c:symbol val="circle"/></c:marker>"#;
    assert!(chart_of(&line(marked), &mut nowhere()).unwrap().series[0].markers);
    let none = r#"<c:marker><c:symbol val="none"/></c:marker>"#;
    assert!(!chart_of(&line(none), &mut nowhere()).unwrap().series[0].markers);
    // Without a title element there is no title, even for one series.
    assert_eq!(plain.title, None);
    let radar = line("").replace("lineChart>", "radarChart>");
    assert_eq!(chart_of(&radar, &mut nowhere()), None);
    // A 3D chart is read as its flat kind.
    let flat = line("").replace("lineChart>", "line3DChart>");
    assert_eq!(
        chart_of(&flat, &mut nowhere()).map(|chart| chart.kind),
        Some(Kind::Line(Grouping::Filled))
    );
}

#[test]
fn kept_numbers_are_written_in_their_format_for_labels() {
    let dates = r#"<c:numCache><c:formatCode>mmm\-yy</c:formatCode><c:ptCount val="2"/>
      <c:pt idx="0"><c:v>45658</c:v></c:pt><c:pt idx="1"><c:v>45689</c:v></c:pt><c:pt idx="7"><c:v>1</c:v></c:pt></c:numCache>"#;
    let kept = parse_xml(dates).unwrap();
    let points = kept_points(&kept, Some("mmm\\-yy"), DateSystem::From1900);
    let texts: Vec<&str> = points
        .iter()
        .flatten()
        .map(|point| point.text.as_str())
        .collect();
    // A point past the count is left out.
    assert_eq!(texts, ["Jan-25", "Feb-25"]);
    assert_eq!(
        points[0].as_ref().and_then(|point| point.number),
        Some(45658.0)
    );
}

/// A workbook of one sheet with numbers in A1:B4 and the chart part `chart`, anchored from C2
/// to H12, and a picture's anchor before it.
fn workbook_with(chart: &str) -> Vec<u8> {
    let workbook =
        br#"<workbook xmlns:r="r"><sheets><sheet name="Data" r:id="rId1"/></sheets></workbook>"#;
    let workbook_rels = br#"<Relationships>
      <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
    </Relationships>"#;
    let root_rels = br#"<Relationships><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    let sheet = br#"<worksheet xmlns:r="r"><sheetData>
      <row r="1"><c r="A1" t="inlineStr"><is><t>Month</t></is></c><c r="B1" t="inlineStr"><is><t>Sales</t></is></c></row>
      <row r="2"><c r="A2" t="inlineStr"><is><t>Jan</t></is></c><c r="B2"><v>3</v></c></row>
      <row r="3"><c r="A3" t="inlineStr"><is><t>Feb</t></is></c><c r="B3"><v>4.5</v></c></row>
      <row r="4"><c r="A4" t="inlineStr"><is><t>Mar</t></is></c><c r="B4"><v>6</v></c></row>
    </sheetData><drawing r:id="rId7"/></worksheet>"#;
    let sheet_rels = br#"<Relationships><Relationship Id="rId7" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing" Target="../drawings/drawing1.xml"/></Relationships>"#;
    let drawing = br#"<xdr:wsDr xmlns:xdr="x" xmlns:a="a" xmlns:c="c" xmlns:r="r">
      <xdr:oneCellAnchor><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>8</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx="12700" cy="12700"/><xdr:pic/></xdr:oneCellAnchor>
      <xdr:twoCellAnchor><xdr:from><xdr:col>2</xdr:col><xdr:colOff>76200</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
        <xdr:to><xdr:col>7</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>11</xdr:row><xdr:rowOff>95250</xdr:rowOff></xdr:to>
        <xdr:graphicFrame><a:graphic><a:graphicData uri="chart"><c:chart r:id="rId1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor>
    </xdr:wsDr>"#;
    let drawing_rels = br#"<Relationships><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/chart" Target="../charts/chart1.xml"/></Relationships>"#;
    zip_of(
        &[
            ("_rels/.rels", root_rels),
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", workbook_rels),
            ("xl/worksheets/sheet1.xml", sheet),
            ("xl/worksheets/_rels/sheet1.xml.rels", sheet_rels),
            ("xl/drawings/drawing1.xml", drawing),
            ("xl/drawings/_rels/drawing1.xml.rels", drawing_rels),
            ("xl/charts/chart1.xml", chart.as_bytes()),
        ],
        false,
    )
}

#[test]
fn a_workbook_s_sheet_holds_its_charts_where_its_drawing_anchors_them_and_reaches_as_far() {
    // As openpyxl writes a chart: references and no values kept.
    let chart = r#"<c:chartSpace><c:chart><c:plotArea><c:lineChart>
      <c:ser><c:tx><c:strRef><c:f>'Data'!$B$1</c:f></c:strRef></c:tx>
        <c:cat><c:strRef><c:f>Data!$A$2:$A$4</c:f></c:strRef></c:cat>
        <c:val><c:numRef><c:f>data!$B$2:$B$4</c:f></c:numRef></c:val></c:ser>
    </c:lineChart></c:plotArea><c:legend/></c:chart></c:chartSpace>"#;
    let workbook = crate::sheets::workbook::parse(&workbook_with(chart)).expect("a workbook");
    let sheet = &workbook.sheets[0];
    let [placed] = sheet.charts.as_slice() else {
        panic!("one chart, and no picture");
    };
    assert_eq!(
        placed.anchor,
        Anchor::Cells {
            from: Corner {
                column: 2,
                row: 1,
                across: 6.0,
                down: 0.0
            },
            to: Corner {
                column: 7,
                row: 11,
                across: 0.0,
                down: 7.5
            },
        }
    );
    let chart = &placed.chart;
    assert_eq!(chart.series[0].name.as_deref(), Some("Sales"));
    assert_eq!(chart.categories, ["Jan", "Feb", "Mar"]);
    assert_eq!(chart.series[0].values, [Some(3.0), Some(4.5), Some(6.0)]);
    assert_eq!(chart.legend, Some(Side::Right));
    // The sheet reaches the chart's last row and column, past its own cells.
    assert_eq!((sheet.row_count, sheet.column_count), (12, 8));
    assert_eq!(sheet.column_names[7], "H");
}

#[test]
fn an_anchor_reaches_into_the_cell_its_far_corner_is_in_at_excel_s_sizes() {
    let from = Corner {
        column: 2,
        row: 1,
        across: 0.0,
        down: 7.5,
    };
    // 425.2 by 212.6 points from 7.5 down into C2 end in its ninth column at 48 points a
    // column (K) and its fifteenth row at 15 points a row (16).
    let sized = Anchor::Sized {
        from,
        width: 425.2,
        height: 212.6,
    };
    assert_eq!(sized.last_cell(), (15, 10));
    let fixed = Anchor::Fixed {
        x: 96.0,
        y: 30.0,
        width: 48.0,
        height: 15.0,
    };
    assert_eq!(fixed.last_cell(), (2, 2));
    let cells = Anchor::Cells { from, to: from };
    assert_eq!(cells.last_cell(), (1, 2));
}

#[test]
fn a_chart_that_cannot_be_read_is_left_out_and_its_sheet_still_shows() {
    for chart in [
        "<c:chartSpace/>",
        "not xml",
        "<c:chartSpace><c:chart><c:plotArea><c:radarChart/></c:plotArea></c:chart></c:chartSpace>",
    ] {
        let workbook = crate::sheets::workbook::parse(&workbook_with(chart)).expect("a workbook");
        let sheet = &workbook.sheets[0];
        assert!(sheet.charts.is_empty(), "{chart}");
        assert_eq!((sheet.row_count, sheet.column_count), (4, 2), "{chart}");
    }
}
