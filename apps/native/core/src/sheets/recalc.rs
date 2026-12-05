//! Works out again the formulas that read a changed cell, directly or through other formulas,
//! so a workbook with formulas takes a change and every saved result in it stays true
//! (ADR-0015). Nothing is worked out when a formula in the way cannot be: the change is then
//! refused (`workbook_edit::set_cell`).

use super::formula::{Cells, Formula, Value};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;

/// A cell of a workbook: its sheet among every worksheet, its row and its column.
pub(super) type Place = (usize, usize, usize);

/// A worksheet as its formulas are worked out from it: each cell's saved value, each formula,
/// and how many rows and columns it holds.
pub(super) struct Held {
    pub name: String,
    pub values: HashMap<(usize, usize), Value>,
    pub formulas: HashMap<(usize, usize), Formula>,
    pub extent: (usize, usize),
}

/// The most cells an area a formula reads is listed cell by cell; a larger one is kept as an
/// area and asked whether it holds a cell.
const LISTED_AREA_CELLS: usize = 64;
/// The most formulas one change may have worked out again.
const DEPENDENTS_MAX: usize = 50_000;
/// The most steps finding and working out the formulas may take, so one keystroke never
/// holds the app.
const STEPS_MAX: usize = 20_000_000;

/// An area a formula reads that is too large to list: its sheet, its rows and columns, and
/// the formula.
struct Wide {
    sheet: usize,
    rows: RangeInclusive<usize>,
    columns: RangeInclusive<usize>,
    reader: Place,
}

/// Which formulas read which cells.
#[derive(Default)]
struct Readers {
    of_cell: HashMap<Place, Vec<Place>>,
    wide: Vec<Wide>,
}

impl Readers {
    /// Notes that the formula at `reader` reads the area of `rows` and `columns` on the sheet
    /// at `sheet`: cell by cell, or as an area when it is too large to list.
    fn note(
        &mut self,
        sheet: usize,
        (rows, columns): (RangeInclusive<usize>, RangeInclusive<usize>),
        reader: Place,
    ) {
        let cells = rows.clone().count().saturating_mul(columns.clone().count());
        if cells > LISTED_AREA_CELLS {
            self.wide.push(Wide {
                sheet,
                rows,
                columns,
                reader,
            });
            return;
        }
        for at_row in rows {
            for at_column in columns.clone() {
                self.of_cell
                    .entry((sheet, at_row, at_column))
                    .or_default()
                    .push(reader);
            }
        }
    }

    /// The formulas that read `cell`, by a listed cell first and then by a large area.
    fn of(&self, cell: Place) -> impl Iterator<Item = Place> + '_ {
        let listed = self.of_cell.get(&cell).into_iter().flatten().copied();
        let wide = self
            .wide
            .iter()
            .filter(move |area| {
                area.sheet == cell.0
                    && area.rows.contains(&cell.1)
                    && area.columns.contains(&cell.2)
            })
            .map(|area| area.reader);
        listed.chain(wide)
    }
}

/// The sheet named `name` among `sheets`, as Excel matches names: whatever the case.
fn sheet_named(sheets: &[Held], name: &str) -> Option<usize> {
    sheets
        .iter()
        .position(|sheet| sheet.name.to_lowercase() == name.to_lowercase())
}

/// Which formulas of `sheets` read which cells. `None` when a formula can read cells its text
/// does not name, so what reads a cell cannot be known.
fn readers(sheets: &[Held]) -> Option<Readers> {
    let mut found = Readers::default();
    for (index, sheet) in sheets.iter().enumerate() {
        for (&(row, column), formula) in &sheet.formulas {
            let reader = (index, row, column);
            for area in formula.reads()? {
                let Some(read) = area
                    .sheet
                    .as_deref()
                    .map_or(Some(index), |name| sheet_named(sheets, name))
                else {
                    continue;
                };
                found.note(read, (area.rows, area.columns), reader);
            }
        }
    }
    Some(found)
}

/// Whether what every formula of `sheets` reads is known from its text.
pub(super) fn reads_known(sheets: &[Held]) -> bool {
    readers(sheets).is_some()
}

/// Every formula that reads `changed`, directly or through other formulas. `None` when there
/// are too many to work out at a keystroke.
fn dependents(readers: &Readers, changed: Place) -> Option<Vec<Place>> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut waiting = vec![changed];
    let mut steps = 0usize;
    while let Some(cell) = waiting.pop() {
        steps = steps.saturating_add(readers.wide.len() + 1);
        if steps > STEPS_MAX {
            return None;
        }
        for reader in readers.of(cell) {
            if seen.insert(reader) {
                found.push(reader);
                waiting.push(reader);
            }
        }
        if found.len() > DEPENDENTS_MAX {
            return None;
        }
    }
    Some(found)
}

/// The workbook as one formula reads it while the dependents are worked out: the changed cell
/// says its new value, a dependent already worked out says its new result, and one not yet
/// worked out is noted as needed.
struct Reading<'a> {
    sheets: &'a [Held],
    /// The sheet the formula being worked out is on.
    own: usize,
    changed: (Place, &'a Value),
    dependents: &'a HashSet<Place>,
    worked_out: &'a RefCell<HashMap<Place, Value>>,
    needed: &'a RefCell<Vec<Place>>,
}

impl Reading<'_> {
    fn sheet(&self, name: Option<&str>) -> Option<usize> {
        name.map_or(Some(self.own), |name| sheet_named(self.sheets, name))
    }
}

impl Cells for Reading<'_> {
    fn value(&self, sheet: Option<&str>, row: usize, column: usize) -> Value {
        let Some(sheet) = self.sheet(sheet) else {
            return Value::Empty;
        };
        let place = (sheet, row, column);
        if place == self.changed.0 {
            return self.changed.1.clone();
        }
        if self.dependents.contains(&place) {
            if let Some(value) = self.worked_out.borrow().get(&place) {
                return value.clone();
            }
            // Its result is not known yet; the formula is worked out again once it is.
            self.needed.borrow_mut().push(place);
            return Value::Empty;
        }
        self.sheets[sheet]
            .values
            .get(&(row, column))
            .cloned()
            .unwrap_or(Value::Empty)
    }

    fn extent(&self, sheet: Option<&str>) -> Option<(usize, usize)> {
        let sheet = &self.sheets[self.sheet(sheet)?];
        // The changed cell may be a new one past the sheet's last row or column.
        let (place, _) = self.changed;
        let own = std::ptr::eq(sheet, &self.sheets[place.0]);
        Some(if own {
            (
                sheet.extent.0.max(place.1 + 1),
                sheet.extent.1.max(place.2 + 1),
            )
        } else {
            sheet.extent
        })
    }
}

/// What every formula that reads the cell `changed` comes to once that cell says `value`:
/// each formula whose result changes, with its new result. `None` when one of them cannot be
/// worked out here (a function this does not calculate, formulas that read each other in a
/// ring, more of them than a keystroke should wait for), so the change must not be made.
pub(super) fn recalculated(
    sheets: &[Held],
    changed: Place,
    value: &Value,
) -> Option<Vec<(Place, Value)>> {
    let order = dependents(&readers(sheets)?, changed)?;
    let dependents: HashSet<Place> = order.iter().copied().collect();
    let worked_out = RefCell::new(HashMap::new());
    let needed = RefCell::new(Vec::new());
    // Formulas waiting for the result of one they read; reading one of these back is a ring.
    let mut held_up: HashSet<Place> = HashSet::new();
    let mut waiting: Vec<Place> = order.iter().rev().copied().collect();
    let mut steps = 0usize;
    while let Some(place) = waiting.pop() {
        steps += 1;
        if steps > STEPS_MAX {
            return None;
        }
        if worked_out.borrow().contains_key(&place) {
            continue;
        }
        let formula = sheets[place.0].formulas.get(&(place.1, place.2))?;
        needed.borrow_mut().clear();
        let reading = Reading {
            sheets,
            own: place.0,
            changed: (changed, value),
            dependents: &dependents,
            worked_out: &worked_out,
            needed: &needed,
        };
        let result = formula.value(&reading);
        let needs = std::mem::take(&mut *needed.borrow_mut());
        if needs.is_empty() {
            worked_out.borrow_mut().insert(place, result?);
            held_up.remove(&place);
            continue;
        }
        if needs.iter().any(|need| held_up.contains(need)) {
            return None;
        }
        held_up.insert(place);
        waiting.push(place);
        waiting.extend(needs);
    }
    let worked_out = worked_out.into_inner();
    Some(
        order
            .into_iter()
            .filter_map(|place| {
                let result = worked_out.get(&place)?.clone();
                let saved = sheets[place.0].values.get(&(place.1, place.2));
                (saved != Some(&result)).then_some((place, result))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::super::formula::parse;
    use super::*;

    /// A sheet from its cells: a number, or a formula written with `=` and its saved result.
    fn sheet(name: &str, cells: &[((usize, usize), &str, f64)]) -> Held {
        let mut held = Held {
            name: name.to_owned(),
            values: HashMap::new(),
            formulas: HashMap::new(),
            extent: (0, 0),
        };
        for &(at, formula, saved) in cells {
            held.values.insert(at, Value::Number(saved));
            if let Some(text) = formula.strip_prefix('=') {
                held.formulas.insert(at, parse(text).expect("a formula"));
            }
            held.extent = (held.extent.0.max(at.0 + 1), held.extent.1.max(at.1 + 1));
        }
        held
    }

    /// Quantity, price and their product in rows 0 and 1, the products' sum under them, and a
    /// second sheet that reads the sum.
    fn orders() -> Vec<Held> {
        vec![
            sheet(
                "Orders",
                &[
                    ((0, 0), "", 2.0),
                    ((0, 1), "", 10.0),
                    ((0, 2), "=A1*B1", 20.0),
                    ((1, 0), "", 3.0),
                    ((1, 1), "", 5.0),
                    ((1, 2), "=A2*B2", 15.0),
                    ((2, 2), "=SUM(C1:C2)", 35.0),
                ],
            ),
            sheet("Summary", &[((0, 0), "=orders!C3/2", 17.5)]),
        ]
    }

    fn sorted(mut found: Vec<(Place, Value)>) -> Vec<(Place, f64)> {
        found.sort_by_key(|(place, _)| *place);
        found
            .into_iter()
            .map(|(place, value)| match value {
                Value::Number(number) => (place, number),
                other => panic!("{other:?} is not a number"),
            })
            .collect()
    }

    #[test]
    fn a_change_reaches_every_formula_that_reads_it_through_others_and_across_sheets() {
        let found = recalculated(&orders(), (0, 0, 0), &Value::Number(4.0)).expect("worked out");
        assert_eq!(
            sorted(found),
            [((0, 0, 2), 40.0), ((0, 2, 2), 55.0), ((1, 0, 0), 27.5)]
        );
    }

    #[test]
    fn a_cell_no_formula_reads_changes_alone_and_an_equal_result_is_left() {
        let sheets = orders();
        assert_eq!(
            recalculated(&sheets, (0, 5, 5), &Value::Text("note".into())),
            Some(Vec::new())
        );
        // The same number again: every formula comes to what it has saved.
        assert_eq!(
            recalculated(&sheets, (0, 0, 0), &Value::Number(2.0)),
            Some(Vec::new())
        );
    }

    #[test]
    fn a_long_chain_is_worked_out_without_nesting() {
        // Each row adds one to the row above: 20,000 formulas read in a line.
        let rows = 20_000;
        let mut cells = vec![((0, 0), String::new(), 1.0)];
        for row in 1..rows {
            cells.push(((row, 0), format!("=A{row}+1"), row as f64 + 1.0));
        }
        let cells: Vec<((usize, usize), &str, f64)> = cells
            .iter()
            .map(|(at, formula, saved)| (*at, formula.as_str(), *saved))
            .collect();
        let sheets = [sheet("Chain", &cells)];
        let found = recalculated(&sheets, (0, 0, 0), &Value::Number(11.0)).expect("worked out");
        assert_eq!(found.len(), rows - 1);
        let last = found
            .iter()
            .find(|(place, _)| *place == (0, rows - 1, 0))
            .expect("the last");
        assert_eq!(last.1, Value::Number(rows as f64 + 10.0));
    }

    #[test]
    fn what_cannot_be_worked_out_refuses_the_change() {
        // A function this does not calculate, in the way of the change and out of it.
        let unknown = [sheet(
            "S",
            &[
                ((0, 0), "", 1.0),
                ((0, 1), "=NPV(A1,1)", 0.5),
                ((1, 1), "=NPV(D1,1)", 0.5),
            ],
        )];
        assert_eq!(recalculated(&unknown, (0, 0, 0), &Value::Number(2.0)), None);
        assert_eq!(
            recalculated(&unknown, (0, 4, 4), &Value::Number(2.0)),
            Some(Vec::new())
        );
        // Formulas that read each other in a ring.
        let ring = [sheet(
            "S",
            &[
                ((0, 0), "", 1.0),
                ((0, 1), "=A1+C1", 1.0),
                ((0, 2), "=B1", 1.0),
            ],
        )];
        assert_eq!(recalculated(&ring, (0, 0, 0), &Value::Number(2.0)), None);
        // A formula that can read any cell.
        let anywhere = [sheet(
            "S",
            &[((0, 0), "", 1.0), ((0, 1), "=INDIRECT(\"A1\")", 1.0)],
        )];
        assert_eq!(
            recalculated(&anywhere, (0, 3, 3), &Value::Number(2.0)),
            None
        );
    }
}
