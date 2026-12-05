//! Changing a cell of a real workbook: the file reads back with that cell changed and every
//! other cell, and every other part of the package, as it was (ADR-0015).

use northroom_core::package::ZipArchive;
use northroom_core::sheets::spreadsheet::Workbook;
use northroom_core::sheets::workbook::parse;
use northroom_core::sheets::workbook_edit::{
    cell_text, part_xml, set_cell, takes_changes, with_part_spliced,
};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/tests/fixtures/workbooks/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(path).unwrap()
}

fn text_at(bytes: &[u8], sheet: usize, row: usize, column: usize) -> String {
    parse(bytes).unwrap().sheets[sheet]
        .rows
        .get(row)
        .and_then(|cells| cells.get(column))
        .and_then(Option::as_ref)
        .map_or_else(String::new, |cell| cell.text.clone())
}

#[test]
fn a_workbook_takes_changes_when_every_formula_in_it_can_be_read() {
    for name in [
        "Budget.xlsx",
        "numbers.xlsx",
        "stored.xlsx",
        "level-1.xlsx",
        "sample-orders.xlsx",
    ] {
        assert!(takes_changes(&fixture(name)), "{name}");
    }
    // A file that is not an Excel workbook.
    let bytes = fixture("refused-not-a-zip.xlsx");
    assert!(!takes_changes(&bytes));
    assert!(set_cell(&bytes, 0, 0, 0, "x").is_err());
}

/// Checks one change of the workbook named `name`: the cell at `sheet`, `row`, `column` set to
/// `value` reads back so, every other part keeps its bytes, and taking the change back gives
/// the workbook, which reads as `before`, back. A refused change must be one that may be
/// refused.
fn check_change(
    name: &str,
    (bytes, before): (&[u8], &Workbook),
    (sheet, row, column): (usize, usize, usize),
    value: &str,
) {
    let archive = ZipArchive::open(bytes).unwrap();
    let was = text_at(bytes, sheet, row, column);
    let Ok(change) = set_cell(bytes, sheet, row, column, value) else {
        // Only a cell that is empty and stays so, or one that takes no
        // change, is refused.
        assert!(
            (was.is_empty() && value.is_empty())
                || cell_text(bytes, sheet, row, column, &was).is_none(),
            "{name} {sheet} {row} {column} {value:?}"
        );
        return;
    };
    if value != "42.5" {
        assert_eq!(text_at(&change.file, sheet, row, column), value);
    }
    // Every other part keeps its bytes, packed as it was.
    let read = ZipArchive::open(&change.file).unwrap();
    let [(part, splice)] = &change.parts[..] else {
        panic!("{name}: a workbook without formulas changes in one part");
    };
    for part in archive.entry_names().filter(|name| name != part) {
        assert_eq!(
            archive.raw_entry(part).unwrap(),
            read.raw_entry(part).unwrap()
        );
    }
    // Taking the change back gives the worksheet its XML back exactly.
    let back = with_part_spliced(&change.file, part, &splice.reversed()).unwrap();
    assert_eq!(part_xml(&back, part), part_xml(bytes, part));
    assert_eq!(&parse(&back).unwrap(), before);
}

/// Checks every change of every cell of the sheet at `sheet` of the workbook named `name`,
/// which reads as `before`.
fn check_sheet(name: &str, (bytes, before): (&[u8], &Workbook), sheet: usize) {
    let shown = &before.sheets[sheet];
    for row in 0..shown.rows.len() {
        for column in 0..shown.column_count {
            for value in ["", "words & <marks>", "42.5", "007"] {
                check_change(name, (bytes, before), (sheet, row, column), value);
            }
        }
    }
}

#[test]
fn every_cell_of_a_workbook_can_be_changed_alone() {
    for name in ["Budget.xlsx", "stored.xlsx", "level-1.xlsx"] {
        let bytes = fixture(name);
        let before = parse(&bytes).unwrap();
        for sheet in 0..before.sheets.len() {
            check_sheet(name, (&bytes, &before), sheet);
        }
    }
}

#[test]
fn a_number_is_typed_over_as_the_file_holds_it_and_a_date_is_left_alone() {
    let numbers = fixture("numbers.xlsx");
    let sheet = &parse(&numbers).unwrap().sheets[0];
    let mut typed = 0;
    for (row, cells) in sheet.rows.iter().enumerate().take(4) {
        for (column, cell) in cells.iter().enumerate() {
            let Some(cell) = cell else { continue };
            if cell_text(&numbers, 0, row, column, &cell.text).is_none() {
                continue;
            }
            // A changed number keeps its cell's format, so it reads as some text. A format that
            // would show the new number as nothing refuses the change.
            if let Ok(change) = set_cell(&numbers, 0, row, column, "3") {
                assert!(!text_at(&change.file, 0, row, column).is_empty());
                typed += 1;
            }
        }
    }
    assert!(typed > 0);
    // Cells shown as dates take no change: their numbers are not what a person types.
    let dates = fixture("dates.xlsx");
    let sheet = &parse(&dates).unwrap().sheets[0];
    let refused = sheet
        .rows
        .iter()
        .enumerate()
        .flat_map(|(row, cells)| {
            cells
                .iter()
                .enumerate()
                .map(move |(column, cell)| (row, column, cell))
        })
        .filter_map(|(row, column, cell)| Some((row, column, cell.as_ref()?)))
        .filter(|(row, column, cell)| cell_text(&dates, 0, *row, *column, &cell.text).is_none())
        .count();
    assert!(refused > 0);
}

/// The numbers a sheet's cells read as, by cell, for cells that say a plain number.
fn shown(bytes: &[u8], sheet: usize, row: usize, column: usize) -> String {
    text_at(bytes, sheet, row, column)
}

#[test]
fn a_cell_formulas_read_changes_with_every_formula_that_depends_on_it() {
    // Orders: quantity in E, unit price in F, their product in G, the status in H. Summary
    // counts and sums the orders by status and by customer, and totals those.
    let bytes = fixture("sample-orders.xlsx");
    let before = parse(&bytes).unwrap();
    assert_eq!(shown(&bytes, 0, 1, 6), "$582.00");
    let quantity: f64 = shown(&bytes, 0, 1, 4).parse().unwrap();
    let doubled = (quantity * 2.0).to_string();
    let change = set_cell(&bytes, 0, 1, 4, &doubled).expect("the quantity changes");
    // The order's total doubles, and the summary on the other sheet follows it.
    assert_eq!(shown(&change.file, 0, 1, 6), "$1,164.00");
    let parts: Vec<&str> = change.parts.iter().map(|(part, _)| part.as_str()).collect();
    assert_eq!(
        parts,
        ["xl/worksheets/sheet1.xml", "xl/worksheets/sheet2.xml"]
    );
    let after = parse(&change.file).unwrap();
    let differing = |sheet: usize| {
        let (was, now) = (&before.sheets[sheet], &after.sheets[sheet]);
        (0..was.rows.len())
            .flat_map(|row| (0..was.column_count).map(move |column| (row, column)))
            .filter(|(row, column)| was.rows[*row].get(*column) != now.rows[*row].get(*column))
            .collect::<Vec<_>>()
    };
    // The quantity and its total, and the sums of both under the orders.
    assert_eq!(differing(0), [(1, 4), (1, 6), (13, 4), (13, 6)]);
    // A status's sum and a customer's sum, and the total under each: 582 more each.
    let summary = differing(1);
    assert_eq!(summary, [(4, 2), (8, 2), (12, 2), (17, 2)]);
    for (row, column) in summary {
        let number = |bytes: &[u8]| -> f64 {
            shown(bytes, 1, row, column)
                .replace(['$', ','], "")
                .parse()
                .unwrap()
        };
        assert!((number(&change.file) - number(&bytes) - 582.0).abs() < 1e-9);
    }
    // Every other part keeps its bytes.
    let (archive, read) = (
        ZipArchive::open(&bytes).unwrap(),
        ZipArchive::open(&change.file).unwrap(),
    );
    for part in archive.entry_names().filter(|part| !parts.contains(part)) {
        assert_eq!(
            archive.raw_entry(part).unwrap(),
            read.raw_entry(part).unwrap()
        );
    }
    // Taking the change back, last part first, gives the file its worksheets back exactly.
    let mut back = change.file.clone();
    for (part, splice) in change.parts.iter().rev() {
        back = with_part_spliced(&back, part, &splice.reversed()).unwrap();
        assert_eq!(part_xml(&back, part), part_xml(&bytes, part));
    }
    assert_eq!(parse(&back).unwrap(), before);
}

#[test]
fn a_formula_is_not_typed_over_and_text_reaches_the_formulas_that_test_it() {
    let bytes = fixture("sample-orders.xlsx");
    // The total is worked out by a formula.
    assert!(northroom_core::sheets::workbook_edit::holds_formula(
        &bytes, 0, 1, 6
    ));
    assert_eq!(cell_text(&bytes, 0, 1, 6, "$582.00"), None);
    assert!(set_cell(&bytes, 0, 1, 6, "1").is_err());
    // A status typed over moves its order from one count to another.
    let status = shown(&bytes, 0, 1, 7);
    let other = (2..13)
        .map(|row| shown(&bytes, 0, row, 7))
        .find(|other| *other != status)
        .unwrap();
    let change = set_cell(&bytes, 0, 1, 7, &other).expect("the status changes");
    assert_eq!(shown(&change.file, 0, 1, 7), other);
    let count_of = |bytes: &[u8], status: &str| -> f64 {
        let row = (4..8)
            .find(|row| shown(bytes, 1, *row, 0) == status)
            .unwrap();
        shown(bytes, 1, row, 1).parse().unwrap()
    };
    assert_eq!(
        count_of(&change.file, &status),
        count_of(&bytes, &status) - 1.0
    );
    assert_eq!(
        count_of(&change.file, &other),
        count_of(&bytes, &other) + 1.0
    );
}
