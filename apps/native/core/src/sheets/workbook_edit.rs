//! Changes one cell of an Excel workbook (`.xlsx`, `.xlsm`) by replacing that cell's element in
//! its worksheet's XML and nothing else (ADR-0015). Every other part of the package keeps its
//! bytes (`package::with_entry_replaced`), and the worksheet keeps every byte outside the cell.
//!
//! A cell that formulas read changes together with them: every formula that depends on it,
//! on any worksheet, hidden ones included, is worked out again (`recalc`) and its saved result
//! replaced, so no number in the file goes stale. A workbook takes changes only when every
//! formula in it can be read (`formula::parse`), since what a formula this cannot read depends
//! on is unknown; a change is refused when a formula in its way cannot be worked out. A cell
//! that holds a formula is not typed over, and nor is a cell of a sheet with a table or with
//! protection, or one shown as a date, whose number is not what a person would type.
//! What is typed is written as a number when it reads as one, else as text held in the cell
//! itself (an inline string), so the shared strings are never touched.

use super::formula::{self, Formula, Value};
use super::recalc::{self, Place};
use super::spreadsheet::{column_name, is_decimal, Cell, Workbook};
use super::workbook::{
    decode_escaped_characters, is_date_code, parse, read_cell_formats, read_shared_strings,
    read_string_item, shown_worksheets, worksheets,
};
use crate::package::XmlElement;
use crate::package::{
    find_relationship, read_part, read_relationships, require_part, with_entry_replaced,
    ZipArchive, PART_MAX_BYTES,
};
use crate::splice::Splice;
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

// --- A worksheet's XML, with each cell's place in it -------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TagKind {
    Open,
    Close,
    Empty,
}

/// One tag of an XML text: where it starts and ends, its name as written and its attributes.
#[derive(Clone, Copy, Debug)]
struct Tag<'a> {
    start: usize,
    end: usize,
    name: &'a str,
    attributes: &'a str,
    kind: TagKind,
}

impl<'a> Tag<'a> {
    /// The name without its namespace prefix.
    fn local(&self) -> &'a str {
        self.name.rsplit(':').next().unwrap_or(self.name)
    }

    /// The value of the attribute `name` as written, without its quotes.
    fn attribute(&self, name: &str) -> Option<&'a str> {
        let mut rest = self.attributes.trim_start();
        while !rest.is_empty() {
            let equals = rest.find('=')?;
            let key = rest[..equals].trim();
            let after = rest[equals + 1..].trim_start();
            let quote = after
                .chars()
                .next()
                .filter(|quote| matches!(quote, '"' | '\''))?;
            let close = after[1..].find(quote)? + 1;
            if key == name {
                return Some(&after[1..close]);
            }
            rest = after[close + 1..].trim_start();
        }
        None
    }
}

/// Every tag of `xml` in order, comments, CDATA sections and processing instructions passed
/// over. `None` for XML that does not close what it opens, or that declares a document type.
fn tags(xml: &str) -> Option<Vec<Tag<'_>>> {
    let mut tags = Vec::new();
    let mut at = 0;
    while let Some(found) = xml[at..].find('<') {
        let start = at + found;
        let rest = &xml[start..];
        let past = |terminator: &str| Some(start + rest.find(terminator)? + terminator.len());
        if rest.starts_with("<!--") {
            at = past("-->")?;
        } else if rest.starts_with("<![CDATA[") {
            at = past("]]>")?;
        } else if rest.starts_with("<?") {
            at = past("?>")?;
        } else if rest.starts_with("<!") {
            return None;
        } else {
            let tag = tag_at(xml, start)?;
            tags.push(tag);
            at = tag.end;
        }
    }
    Some(tags)
}

/// The tag of `xml` that starts at `start`, closed by the first `>` outside its quotes. `None`
/// for a tag that is not closed.
fn tag_at(xml: &str, start: usize) -> Option<Tag<'_>> {
    let mut quote = None;
    let close = xml[start..].bytes().position(|byte| {
        match (quote, byte) {
            (None, b'"' | b'\'') => quote = Some(byte),
            (Some(open), _) if open == byte => quote = None,
            (None, b'>') => return true,
            _ => {}
        }
        false
    })?;
    let end = start + close + 1;
    let inner = &xml[start + 1..end - 1];
    let (kind, inner) = if let Some(name) = inner.strip_prefix('/') {
        (TagKind::Close, name)
    } else if let Some(name) = inner.strip_suffix('/') {
        (TagKind::Empty, name)
    } else {
        (TagKind::Open, inner)
    };
    let name_end = inner
        .find(|character: char| character.is_ascii_whitespace())
        .unwrap_or(inner.len());
    Some(Tag {
        start,
        end,
        name: &inner[..name_end],
        attributes: &inner[name_end..],
        kind,
    })
}

/// A cell element: its column, its bytes in the worksheet, its style and type as written, and
/// the text of its value element.
#[derive(Debug)]
struct CellAt<'a> {
    column: usize,
    start: usize,
    end: usize,
    style: Option<&'a str>,
    kind: Option<&'a str>,
    value: Option<&'a str>,
    /// The cell tag's attributes as written.
    attributes: &'a str,
    formula: Option<FormulaAt>,
    /// Whether the cell holds nothing but a formula and its value.
    formula_and_value_only: bool,
}

/// A cell's formula element: its bytes in the worksheet.
#[derive(Clone, Copy, Debug)]
struct FormulaAt {
    start: usize,
    end: usize,
}

/// A row element: its zero-based number, where it starts, where its opening tag ends, where
/// its closing tag starts (for an empty-element row, where the tag ends), and its cells.
#[derive(Debug)]
struct RowAt<'a> {
    number: usize,
    name: &'a str,
    start: usize,
    open_end: usize,
    close_start: usize,
    empty: bool,
    cells: Vec<CellAt<'a>>,
}

/// A worksheet's rows and cells as placed in its XML.
#[derive(Debug)]
struct SheetAt<'a> {
    rows: Vec<RowAt<'a>>,
    /// Where the closing tag of the sheet's data starts.
    data_close: usize,
    /// The namespace prefix the sheet's elements are written with, colon included.
    prefix: &'a str,
    /// Whether the sheet has a table or is protected.
    locked: bool,
}

/// A cell reference's zero-based column: `B7` is 1.
fn column_of(reference: &str) -> Option<usize> {
    let letters = reference.bytes().take_while(u8::is_ascii_uppercase).count();
    (letters > 0).then(|| {
        reference[..letters].bytes().fold(0, |column, letter| {
            column * 26 + (letter - b'A') as usize + 1
        }) - 1
    })
}

/// The index of the tag that closes the element `tags[open]` opens.
fn closing(tags: &[Tag], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, tag) in tags.iter().enumerate().skip(open) {
        match tag.kind {
            TagKind::Open => depth += 1,
            TagKind::Close => depth -= 1,
            TagKind::Empty => {}
        }
        if depth == 0 {
            return Some(index);
        }
    }
    None
}

/// The cell whose element starts at `tags[at]`, and the index of its last tag.
fn cell_at<'a>(xml: &'a str, tags: &[Tag<'a>], at: usize) -> Option<(CellAt<'a>, usize)> {
    let tag = tags[at];
    let last = match tag.kind {
        TagKind::Empty => at,
        TagKind::Open => closing(tags, at)?,
        TagKind::Close => return None,
    };
    let value = tags[at..last]
        .windows(2)
        .find(|pair| pair[0].local() == "v" && pair[0].kind == TagKind::Open)
        .filter(|pair| pair[1].kind == TagKind::Close)
        .map(|pair| &xml[pair[0].end..pair[1].start]);
    let formula = match (at..last).find(|index| tags[*index].local() == "f") {
        None => None,
        Some(index) => {
            let open = tags[index];
            let end = match open.kind {
                TagKind::Empty => open.end,
                TagKind::Open => {
                    tags.get(index + 1)
                        .filter(|tag| tag.kind == TagKind::Close)?
                        .end
                }
                TagKind::Close => return None,
            };
            Some(FormulaAt {
                start: open.start,
                end,
            })
        }
    };
    let formula_and_value_only = tags[at + 1..last.max(at + 1)]
        .iter()
        .all(|tag| matches!(tag.local(), "f" | "v"));
    let cell = CellAt {
        column: column_of(tag.attribute("r")?)?,
        start: tag.start,
        end: tags[last].end,
        style: tag.attribute("s"),
        kind: tag.attribute("t"),
        value,
        attributes: tag.attributes,
        formula,
        formula_and_value_only,
    };
    Some((cell, last))
}

/// The rows and cells of the worksheet `xml`. `None` for a sheet this cannot place a cell in:
/// no rows at all, a row or cell without its reference, or anything but rows of cells in its
/// data.
fn sheet_at(xml: &str) -> Option<SheetAt<'_>> {
    let tags = tags(xml)?;
    let locked = tags
        .iter()
        .any(|tag| matches!(tag.local(), "tableParts" | "sheetProtection"));
    let data = tags
        .iter()
        .position(|tag| tag.local() == "sheetData" && tag.kind == TagKind::Open)?;
    let prefix = tags[data].name.strip_suffix("sheetData")?;
    let mut rows = Vec::new();
    let mut at = data + 1;
    loop {
        let tag = *tags.get(at)?;
        match (tag.local(), tag.kind) {
            ("sheetData", TagKind::Close) => {
                return Some(SheetAt {
                    rows,
                    data_close: tag.start,
                    prefix,
                    locked,
                });
            }
            ("row", TagKind::Open | TagKind::Empty) => {}
            _ => return None,
        }
        let mut row = RowAt {
            number: tag.attribute("r")?.parse::<usize>().ok()?.checked_sub(1)?,
            name: tag.name,
            start: tag.start,
            open_end: tag.end,
            close_start: tag.end,
            empty: tag.kind == TagKind::Empty,
            cells: Vec::new(),
        };
        at += 1;
        while !row.empty {
            let inner = *tags.get(at)?;
            match (inner.local(), inner.kind) {
                ("row", TagKind::Close) => {
                    row.close_start = inner.start;
                    at += 1;
                    break;
                }
                ("c", TagKind::Open | TagKind::Empty) => {
                    let (cell, last) = cell_at(xml, &tags, at)?;
                    row.cells.push(cell);
                    at = last + 1;
                }
                _ => return None,
            }
        }
        rows.push(row);
    }
}

// --- What a cell is written as ---------------------------------------------------------------

/// The number `value` is typed as, if it reads as one: a decimal, without the leading zeros of
/// a code or a postcode, that a double holds.
pub(super) fn number_of(value: &str) -> Option<f64> {
    let digits = value.trim_start_matches(['+', '-']);
    let padded =
        digits.starts_with('0') && digits[1..].starts_with(|next: char| next.is_ascii_digit());
    if !is_decimal(value) || padded {
        return None;
    }
    value
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

/// `text` as XML character data. An underscore that would start one of Excel's `_xHHHH_`
/// escapes is escaped itself, so the text reads back as typed.
fn escaped(text: &str) -> String {
    let bytes = text.as_bytes();
    let starts_escape = |at: usize| {
        bytes.len() >= at + 7
            && bytes[at + 1] == b'x'
            && bytes[at + 2..at + 6].iter().all(u8::is_ascii_hexdigit)
            && bytes[at + 6] == b'_'
    };
    let mut out = String::with_capacity(text.len());
    for (at, character) in text.char_indices() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '_' if starts_escape(at) => out.push_str("_x005F_"),
            _ => out.push(character),
        }
    }
    out
}

/// Whether XML can carry `character` as text.
fn is_carried(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r') || (' '..'\u{fffe}').contains(&character)
}

/// The element for the cell `reference` saying `value`, in the style `style`, written with the
/// namespace `prefix`: nothing for an empty cell with no style, a number, or an inline string.
/// `None` for text XML cannot carry.
fn cell_xml(prefix: &str, reference: &str, style: Option<&str>, value: &str) -> Option<String> {
    if !value.chars().all(is_carried) {
        return None;
    }
    let style = style.map_or_else(String::new, |style| format!(" s=\"{style}\""));
    Some(if value.is_empty() && style.is_empty() {
        String::new()
    } else if value.is_empty() {
        format!("<{prefix}c r=\"{reference}\"{style}/>")
    } else if let Some(number) = number_of(value) {
        format!("<{prefix}c r=\"{reference}\"{style}><{prefix}v>{number}</{prefix}v></{prefix}c>")
    } else {
        format!(
            "<{prefix}c r=\"{reference}\"{style} t=\"inlineStr\"><{prefix}is>\
             <{prefix}t xml:space=\"preserve\">{}</{prefix}t></{prefix}is></{prefix}c>",
            escaped(value)
        )
    })
}

/// The replacement in the worksheet `xml` that makes the cell at `row`, `column` say `value`.
/// A cell that is there is replaced and keeps its style; one that is not is put in its place
/// in its row, and the row made if it is not there either. `None` when the sheet takes no
/// changes, or the cell is not there and `value` is empty.
fn cell_splice(xml: &str, row: usize, column: usize, value: &str) -> Option<Splice> {
    let sheet = sheet_at(xml).filter(|sheet| !sheet.locked)?;
    let reference = format!("{}{}", column_name(column), row + 1);
    let prefix = sheet.prefix;
    let placed = |at: usize, inserted: String| Splice {
        at,
        removed: String::new(),
        inserted,
    };
    let Some(held) = sheet.rows.iter().find(|held| held.number == row) else {
        if value.is_empty() {
            return None;
        }
        let at = sheet
            .rows
            .iter()
            .find(|held| held.number > row)
            .map_or(sheet.data_close, |held| held.start);
        let cell = cell_xml(prefix, &reference, None, value)?;
        return Some(placed(
            at,
            format!("<{prefix}row r=\"{}\">{cell}</{prefix}row>", row + 1),
        ));
    };
    if let Some(cell) = held.cells.iter().find(|cell| cell.column == column) {
        return Some(Splice {
            at: cell.start,
            removed: xml[cell.start..cell.end].to_owned(),
            inserted: cell_xml(prefix, &reference, cell.style, value)?,
        });
    }
    if value.is_empty() {
        return None;
    }
    let cell = cell_xml(prefix, &reference, None, value)?;
    if held.empty {
        return Some(Splice {
            at: held.open_end - 2,
            removed: "/>".to_owned(),
            inserted: format!(">{cell}</{}>", held.name),
        });
    }
    let at = held
        .cells
        .iter()
        .find(|cell| cell.column > column)
        .map_or(held.close_start, |cell| cell.start);
    Some(placed(at, cell))
}

// --- The workbook file -----------------------------------------------------------------------

/// A workbook's parts as this needs them: the worksheets shown, every worksheet, and the styles.
struct Parts<'a> {
    archive: ZipArchive<'a>,
    shown: Vec<String>,
    /// Every worksheet's name and part.
    all: Vec<(String, String)>,
    styles: Option<String>,
    strings: Option<String>,
}

fn parts(bytes: &[u8]) -> Option<Parts<'_>> {
    let archive = ZipArchive::open(bytes).ok()?;
    if super::opendocument::is_spreadsheet(&archive) {
        return None;
    }
    let root = read_relationships(&archive, "").ok()?;
    let path = find_relationship(&root, "/officeDocument")?.to_owned();
    let workbook = require_part(&archive, &path).ok()?;
    let relationships = read_relationships(&archive, &path).ok()?;
    let owned = |path: &str| path.to_owned();
    Some(Parts {
        shown: shown_worksheets(&workbook, &relationships)
            .map(|(_, path)| owned(path))
            .collect(),
        all: worksheets(&workbook, &relationships)
            .map(|(name, path, _)| (owned(name), owned(path)))
            .collect(),
        styles: find_relationship(&relationships, "/styles").map(owned),
        strings: find_relationship(&relationships, "/sharedStrings").map(owned),
        archive,
    })
}

/// A part's XML as it is in the package: UTF-8, read exactly.
fn part_text(archive: &ZipArchive, path: &str) -> Option<String> {
    String::from_utf8(archive.read_entry(path, PART_MAX_BYTES).ok()??).ok()
}

// --- The workbook as its formulas read it ----------------------------------------------------

/// A cell reference's zero-based row: `B7` is 6.
fn row_of(reference: &str) -> Option<usize> {
    reference
        .trim_start_matches(|letter: char| letter.is_ascii_uppercase())
        .parse::<usize>()
        .ok()?
        .checked_sub(1)
}

/// What the cell element `cell` has saved as its value. `None` for a kind of value this does
/// not read exactly.
fn saved_value(cell: &XmlElement, strings: &[String]) -> Option<Value> {
    let raw = cell.child("v").map_or("", |v| v.text.as_str());
    Some(match cell.attribute("t") {
        Some("s") => Value::Text(strings.get(raw.parse::<usize>().ok()?)?.clone()),
        Some("inlineStr") => Value::Text(cell.child("is").map(read_string_item)?),
        Some("b") => Value::Bool(raw == "1"),
        Some("e") => Value::Error(formula::Wrong::named(raw)?),
        Some("str") => Value::Text(decode_escaped_characters(raw)),
        None | Some("n") if raw.is_empty() => Value::Empty,
        None | Some("n") => Value::Number(
            raw.parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())?,
        ),
        Some(_) => return None,
    })
}

/// The formula the element `written` of the cell at `at` holds. A cell that joins a shared
/// formula holds the first cell's, moved to its own place. `None` for one this cannot read:
/// an array formula, a data table, or text `formula::parse` refuses.
fn written_formula(
    written: &XmlElement,
    at: (usize, usize),
    shared: &mut HashMap<String, ((usize, usize), Formula)>,
) -> Option<Formula> {
    match written.attribute("t") {
        None | Some("normal") => formula::parse(&written.text),
        Some("shared") => {
            let group = written.attribute("si")?;
            if written.text.is_empty() {
                let (first, formula) = shared.get(group)?;
                let moved = |to: usize, from: usize| {
                    isize::try_from(to)
                        .ok()?
                        .checked_sub(isize::try_from(from).ok()?)
                };
                return formula.moved(moved(at.0, first.0)?, moved(at.1, first.1)?);
            }
            let formula = formula::parse(&written.text)?;
            if written.attribute("ref").is_some() {
                shared.insert(group.to_owned(), (at, formula.clone()));
            }
            Some(formula)
        }
        Some(_) => None,
    }
}

/// The worksheet `sheet` named `name` as its formulas are worked out from it. `None` when it
/// holds a value or a formula this does not read exactly.
fn held_sheet(name: &str, sheet: &XmlElement, strings: &[String]) -> Option<recalc::Held> {
    let mut held = recalc::Held {
        name: name.to_owned(),
        values: HashMap::new(),
        formulas: HashMap::new(),
        extent: (0, 0),
    };
    let mut shared = HashMap::new();
    let rows = sheet
        .child("sheetData")
        .into_iter()
        .flat_map(|data| data.children_named("row"));
    for cell in rows.flat_map(|row| row.children_named("c")) {
        let reference = cell.attribute("r")?;
        let at = (row_of(reference)?, column_of(reference)?);
        let value = saved_value(cell, strings)?;
        let formula = match cell.child("f") {
            Some(written) => Some(written_formula(written, at, &mut shared)?),
            None => None,
        };
        if value == Value::Empty && formula.is_none() {
            continue;
        }
        held.extent = (held.extent.0.max(at.0 + 1), held.extent.1.max(at.1 + 1));
        if value != Value::Empty {
            held.values.insert(at, value);
        }
        if let Some(formula) = formula {
            held.formulas.insert(at, formula);
        }
    }
    Some(held)
}

/// Every worksheet of the workbook as its formulas are worked out from it, hidden ones
/// included. `None` when one holds something this does not read exactly.
fn held_sheets(parts: &Parts) -> Option<Vec<recalc::Held>> {
    let strings = match &parts.strings {
        Some(path) => read_shared_strings(read_part(&parts.archive, path).ok()?.as_ref()),
        None => Vec::new(),
    };
    parts
        .all
        .iter()
        .map(|(name, path)| held_sheet(name, &require_part(&parts.archive, path).ok()?, &strings))
        .collect()
}

/// Whether cells of the workbook `bytes` can be changed: an Excel workbook in which what
/// every formula reads is known, so a change can reach each formula that depends on it.
pub fn takes_changes(bytes: &[u8]) -> bool {
    if let Some(left) = last_left(bytes) {
        return recalc::reads_known(&left.held);
    }
    parts(bytes)
        .and_then(|parts| held_sheets(&parts))
        .is_some_and(|sheets| recalc::reads_known(&sheets))
}

/// The cell at `row`, `column` among the placed rows of a worksheet.
fn placed_cell<'a, 'x>(
    placed: &'a SheetAt<'x>,
    row: usize,
    column: usize,
) -> Option<&'a CellAt<'x>> {
    placed
        .rows
        .iter()
        .find(|held| held.number == row)
        .and_then(|held| held.cells.iter().find(|cell| cell.column == column))
}

/// What the cell at `row`, `column` of shown sheet `sheet` is typed over: its number as the
/// file holds it, or for any other cell `shown`, the text the view shows. Refused when the cell
/// takes no change: its sheet has a table or protection, it holds a formula, or it is shown as
/// a date.
pub fn cell_text(
    bytes: &[u8],
    sheet: usize,
    row: usize,
    column: usize,
    shown: &str,
) -> Result<String, Refused> {
    let parts = parts(bytes).ok_or(Refused::Value)?;
    let xml = parts.shown.get(sheet);
    let xml = xml.and_then(|part| part_text(&parts.archive, part));
    let xml = xml.ok_or(Refused::Value)?;
    let placed = sheet_at(&xml).ok_or(Refused::Value)?;
    let cell = placed_cell(&placed, row, column);
    if cell.is_some_and(|cell| cell.formula.is_some()) {
        return Err(Refused::Formula);
    }
    if placed.locked {
        return Err(Refused::Value);
    }
    let number = cell
        .filter(|cell| matches!(cell.kind, None | Some("n")))
        .and_then(|cell| Some((cell.value.filter(|value| !value.is_empty())?, cell.style)));
    let Some((number, style)) = number else {
        return Ok(shown.to_owned());
    };
    let formats = match &parts.styles {
        Some(path) => {
            let styles = read_part(&parts.archive, path).map_err(|_| Refused::Value)?;
            read_cell_formats(styles.as_ref())
        }
        None => Vec::new(),
    };
    let dated = style
        .and_then(|style| formats.get(style.parse::<usize>().ok()?))
        .is_some_and(|format| is_date_code(&format.code));
    match dated {
        true => Err(Refused::Value),
        false => Ok(number.to_owned()),
    }
}

/// A change to a workbook: the replacement in the XML of each worksheet part it touches, the
/// typed cell's part first, and the whole file with it made.
#[derive(Debug)]
pub struct Change {
    pub parts: Vec<(String, Splice)>,
    pub file: Vec<u8>,
}

/// Why a cell did not take what was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The cell or the file cannot hold the value.
    Value,
    /// A formula that reads the cell cannot be worked out here, so its result would go stale.
    Formula,
    /// The file is too large to write again for one cell (`long`).
    Long,
}

fn cell_of(workbook: &Workbook, sheet: usize, row: usize, column: usize) -> Option<&Cell> {
    workbook.sheets[sheet].rows.get(row)?.get(column)?.as_ref()
}

/// Whether `after` reads as `before` did with the cell at `row`, `column` of sheet `sheet`
/// saying `value`: the same sheets by name, and every other cell as it was but the ones in
/// `worked_out`, whose formulas read the cell. A number may be shown in the cell's format, so
/// the changed cell need only be filled, or empty for no value.
fn changes_one_cell(
    before: &Workbook,
    after: &Workbook,
    (sheet, row, column): Place,
    value: &str,
    worked_out: &HashSet<Place>,
) -> bool {
    let names = |workbook: &Workbook| -> Vec<String> {
        workbook
            .sheets
            .iter()
            .map(|sheet| sheet.name.clone())
            .collect()
    };
    if names(before) != names(after) {
        return false;
    }
    (0..before.sheets.len()).all(|index| {
        let (was, now) = (&before.sheets[index], &after.sheets[index]);
        let rows = was.rows.len().max(now.rows.len());
        let columns = was.column_count.max(now.column_count);
        (0..rows).all(|at_row| {
            (0..columns).all(|at_column| {
                let at = (index, at_row, at_column);
                reads_as_changed((before, after), at, (sheet, row, column), value, worked_out)
            })
        })
    })
}

/// Whether the cell at `at` of `after` reads as it should once the cell at `changed` of
/// `before` says `value` (`changes_one_cell`): filled when its formula was worked out, the
/// value when it is the changed cell, and as it was otherwise.
fn reads_as_changed(
    (before, after): (&Workbook, &Workbook),
    at: Place,
    changed: Place,
    value: &str,
    worked_out: &HashSet<Place>,
) -> bool {
    let read = cell_of(after, at.0, at.1, at.2);
    if worked_out.contains(&at) {
        return read.is_some();
    }
    if at != changed {
        return read == cell_of(before, at.0, at.1, at.2);
    }
    match read {
        None => value.is_empty(),
        Some(cell) => !value.is_empty() && (number_of(value).is_some() || cell.text == value),
    }
}

/// The workbook `bytes` with `splice` made in the XML of its part `part`.
pub fn with_part_spliced(bytes: &[u8], part: &str, splice: &Splice) -> Option<Vec<u8>> {
    let archive = ZipArchive::open(bytes).ok()?;
    let xml = splice.applied(&part_text(&archive, part)?)?;
    with_entry_replaced(bytes, part, xml.as_bytes()).ok()
}

/// A cell tag's `attributes` without its type.
fn without_type(attributes: &str) -> Option<String> {
    let mut kept = String::new();
    let mut rest = attributes.trim_start();
    while !rest.is_empty() && rest != "/" {
        let equals = rest.find('=')?;
        let key = rest[..equals].trim();
        let after = rest[equals + 1..].trim_start();
        let quote = after
            .chars()
            .next()
            .filter(|quote| matches!(quote, '"' | '\''))?;
        let close = after[1..].find(quote)? + 1;
        if key != "t" {
            kept.push_str(&format!(" {key}={}", &after[..=close]));
        }
        rest = after[close + 1..].trim_start();
    }
    Some(kept)
}

/// The replacement in the worksheet `xml` that saves `result` as what the formula of `cell`
/// comes to: the cell keeps its formula and its style. `None` for a cell that holds more than
/// a formula and its value, and for a result XML cannot carry.
fn result_splice(xml: &str, prefix: &str, cell: &CellAt, result: &Value) -> Option<Splice> {
    let formula = cell.formula.filter(|_| cell.formula_and_value_only)?;
    let (kind, saved) = match result {
        Value::Number(number) if number.is_finite() => ("", number.to_string()),
        Value::Text(text) if text.chars().all(is_carried) => (" t=\"str\"", escaped(text)),
        Value::Bool(truth) => (" t=\"b\"", u8::from(*truth).to_string()),
        Value::Error(wrong) => (" t=\"e\"", wrong.text().to_owned()),
        Value::Number(_) | Value::Text(_) | Value::Empty => return None,
    };
    Some(Splice {
        at: cell.start,
        removed: xml[cell.start..cell.end].to_owned(),
        inserted: format!(
            "<{prefix}c{}{kind}>{}<{prefix}v>{saved}</{prefix}v></{prefix}c>",
            without_type(cell.attributes)?,
            &xml[formula.start..formula.end],
        ),
    })
}

/// One replacement that makes every one of `splices` in `xml`: from the first to the last,
/// with the text between them kept. `None` for none, or for two that overlap.
fn joined(xml: &str, mut splices: Vec<Splice>) -> Option<Splice> {
    splices.sort_by_key(|splice| splice.at);
    let start = splices.first()?.at;
    let mut inserted = String::new();
    let mut end = start;
    for splice in &splices {
        inserted.push_str(xml.get(end..splice.at)?);
        inserted.push_str(&splice.inserted);
        end = splice.at + splice.removed.len();
    }
    Some(Splice {
        at: start,
        removed: xml.get(start..end)?.to_owned(),
        inserted,
    })
}

/// The replacement in the worksheet `xml` that makes its typed cell, if it has it, say its
/// value and saves each formula's new result.
fn part_splice(
    xml: &str,
    typed: Option<((usize, usize), &str)>,
    results: &[((usize, usize), &Value)],
) -> Option<Splice> {
    let mut splices = Vec::new();
    if let Some(((row, column), value)) = typed {
        splices.push(cell_splice(xml, row, column, value)?);
    }
    if !results.is_empty() {
        let placed = sheet_at(xml)?;
        for ((row, column), result) in results {
            let cell = placed_cell(&placed, *row, *column)?;
            splices.push(result_splice(xml, placed.prefix, cell, result)?);
        }
    }
    joined(xml, splices)
}

/// What a cell saying the typed `value` holds, as a formula reads it.
fn typed_value(value: &str) -> Value {
    match number_of(value) {
        Some(number) => Value::Number(number),
        None if value.is_empty() => Value::Empty,
        None => Value::Text(value.to_owned()),
    }
}

/// A workbook as it is shown and as its formulas read it.
pub(super) struct Read {
    pub(super) workbook: Workbook,
    held: Vec<recalc::Held>,
}

thread_local! {
    /// The file the last change to a cell here made (a hash of it), read. The view reads it next
    /// and the next change starts from it, and a file of many cells takes far longer to read
    /// than to change.
    static LEFT: RefCell<Option<(u64, Rc<Read>)>> = const { RefCell::new(None) };
}

fn hash_of(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// `bytes` as they were read when the last change to a cell left them, if one did.
pub(super) fn last_left(bytes: &[u8]) -> Option<Rc<Read>> {
    let (hash, read) = LEFT.with_borrow(Clone::clone)?;
    (hash == hash_of(bytes)).then_some(read)
}

/// The workbook `bytes`, whose parts are `parts`, read.
fn read_whole(bytes: &[u8], parts: &Parts) -> Result<Read, Refused> {
    let workbook = parse(bytes).ok().ok_or(Refused::Value)?;
    let held = held_sheets(parts).ok_or(Refused::Formula)?;
    Ok(Read { workbook, held })
}

/// Whether `after` has the parts `before` has, each as it was but those in `changes`.
fn keeps_others(before: &ZipArchive, after: &ZipArchive, changes: &[(String, Splice)]) -> bool {
    before.entry_names().eq(after.entry_names())
        && before.entry_names().all(|name| {
            changes.iter().any(|(part, _)| part == name)
                || before.raw_entry(name).ok() == after.raw_entry(name).ok()
        })
}

/// The change that makes the cell at `row`, `column` of shown sheet `sheet` of the workbook
/// `bytes` say `value`, with every formula that reads the cell worked out again. Refused when
/// the workbook or the cell takes no change (`takes_changes`, `cell_text`), when the cell is
/// empty and stays so, when a formula that reads it cannot be worked out, or when the file
/// would not read back with only that cell and those formulas' results changed.
pub fn set_cell(
    bytes: &[u8],
    sheet: usize,
    row: usize,
    column: usize,
    value: &str,
) -> Result<Change, Refused> {
    // Only whether the cell takes a change is asked, and what it shows plays no part in that.
    cell_text(bytes, sheet, row, column, "").map_err(|_| Refused::Value)?;
    let parts = parts(bytes).ok_or(Refused::Value)?;
    let before = match last_left(bytes) {
        Some(left) => left,
        None => Rc::new(read_whole(bytes, &parts)?),
    };
    let part = parts.shown.get(sheet).ok_or(Refused::Value)?;
    let among_all = |part: &str| parts.all.iter().position(|(_, path)| path == part);
    let place = (among_all(part).ok_or(Refused::Value)?, row, column);
    let typed = typed_value(value);
    let results = recalc::recalculated(&before.held, place, &typed).ok_or(Refused::Formula)?;

    // The typed cell's part first, then each other part a formula's result changes in.
    let mut touched = vec![place.0];
    touched.extend(
        results
            .iter()
            .map(|((sheet, _, _), _)| *sheet)
            .filter(|sheet| *sheet != place.0),
    );
    touched.dedup();
    let mut seen = HashSet::new();
    touched.retain(|sheet| seen.insert(*sheet));
    let mut changes = Vec::new();
    let mut file = bytes.to_vec();
    for index in touched {
        let path = &parts.all[index].1;
        let xml = part_text(&parts.archive, path).ok_or(Refused::Value)?;
        let in_part: Vec<((usize, usize), &Value)> = results
            .iter()
            .filter(|((sheet, _, _), _)| *sheet == index)
            .map(|((_, row, column), result)| ((*row, *column), result))
            .collect();
        let typed_here = (index == place.0).then_some(((row, column), value));
        let refused = if typed_here.is_some() && in_part.is_empty() {
            Refused::Value
        } else {
            Refused::Formula
        };
        let splice = part_splice(&xml, typed_here, &in_part).ok_or(refused)?;
        file = with_part_spliced(&file, path, &splice).ok_or(Refused::Value)?;
        changes.push((path.clone(), splice));
    }

    let written = self::parts(&file).ok_or(Refused::Value)?;
    let after = read_whole(&file, &written).map_err(|_| Refused::Value)?;
    let others_kept = keeps_others(&parts.archive, &written.archive, &changes);
    // Read back, the cell holds what was typed and every formula holds what it comes to.
    let saved = after.held[place.0].values.get(&(row, column)).cloned();
    let holds_true = saved.unwrap_or(Value::Empty) == typed
        && recalc::recalculated(&after.held, place, &typed).is_some_and(|left| left.is_empty());
    let among_shown = |index: usize| {
        parts
            .shown
            .iter()
            .position(|path| *path == parts.all[index].1)
    };
    let worked_out: HashSet<Place> = results
        .iter()
        .filter_map(|((index, row, column), _)| Some((among_shown(*index)?, *row, *column)))
        .collect();
    let (was, now) = (&before.workbook, &after.workbook);
    let as_asked = others_kept
        && holds_true
        && changes_one_cell(was, now, (sheet, row, column), value, &worked_out);
    if !as_asked {
        return Err(Refused::Value);
    }
    LEFT.set(Some((hash_of(&file), Rc::new(after))));
    Ok(Change {
        parts: changes,
        file,
    })
}

/// The XML of the part `part` of the workbook `bytes`, for a change to it to be taken back in.
pub fn part_xml(bytes: &[u8], part: &str) -> Option<String> {
    part_text(&ZipArchive::open(bytes).ok()?, part)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "<?xml version=\"1.0\"?><worksheet><sheetData>\
        <row r=\"1\"><c r=\"A1\" t=\"s\"><v>0</v></c><c r=\"C1\" s=\"2\"><v>1.5</v></c></row>\
        <row r=\"3\" spans=\"1:3\"/>\
        <row r=\"4\"><c r=\"B4\" s=\"1\"/></row>\
        </sheetData></worksheet>";

    fn set(xml: &str, row: usize, column: usize, value: &str) -> Option<String> {
        cell_splice(xml, row, column, value).and_then(|splice| splice.applied(xml))
    }

    #[test]
    fn tags_are_found_past_comments_quotes_and_prefixes() {
        let xml = "<?xml?><!-- <c> --><x:row r=\"1\" note='a>b'><x:c r = \"B1\"/></x:row>";
        let found = tags(xml).unwrap();
        let names: Vec<(&str, TagKind)> = found.iter().map(|tag| (tag.local(), tag.kind)).collect();
        assert_eq!(
            names,
            [
                ("row", TagKind::Open),
                ("c", TagKind::Empty),
                ("row", TagKind::Close)
            ]
        );
        assert_eq!(found[0].attribute("note"), Some("a>b"));
        assert_eq!(found[1].attribute("r"), Some("B1"));
        assert_eq!(found[1].attribute("s"), None);
        assert!(tags("<a><!-- open").is_none());
        assert!(tags("<!DOCTYPE a><a/>").is_none());
        assert_eq!(
            (column_of("A1"), column_of("AB12"), column_of("7")),
            (Some(0), Some(27), None)
        );
    }

    #[test]
    fn a_cell_that_is_there_is_replaced_and_keeps_its_style() {
        let text = set(SHEET, 0, 2, "hello & <you>").unwrap();
        assert!(text.contains(
            "<c r=\"C1\" s=\"2\" t=\"inlineStr\"><is><t xml:space=\"preserve\">hello &amp; &lt;you&gt;</t></is></c></row>"
        ));
        // Everything outside the cell is as it was.
        let cell = "<c r=\"C1\" s=\"2\"><v>1.5</v></c>";
        let at = SHEET.find(cell).unwrap();
        assert!(text.starts_with(&SHEET[..at]) && text.ends_with(&SHEET[at + cell.len()..]));
        // A number is written as one; an emptied cell keeps its style, or goes if it has none.
        assert!(set(SHEET, 0, 0, "12.50")
            .unwrap()
            .contains("<row r=\"1\"><c r=\"A1\"><v>12.5</v></c><c r=\"C1\""));
        assert!(set(SHEET, 0, 2, "")
            .unwrap()
            .contains("</c><c r=\"C1\" s=\"2\"/></row>"));
        assert!(set(SHEET, 0, 0, "")
            .unwrap()
            .contains("<row r=\"1\"><c r=\"C1\""));
    }

    #[test]
    fn a_cell_that_is_not_there_is_put_in_its_place() {
        // Between its row's cells, at its row's end, in an empty-element row, and in a new row.
        assert!(set(SHEET, 0, 1, "x").unwrap().contains("</c><c r=\"B1\" t=\"inlineStr\"><is><t xml:space=\"preserve\">x</t></is></c><c r=\"C1\""));
        assert!(set(SHEET, 3, 2, "7")
            .unwrap()
            .contains("<c r=\"B4\" s=\"1\"/><c r=\"C4\"><v>7</v></c></row>"));
        assert!(set(SHEET, 2, 0, "7")
            .unwrap()
            .contains("<row r=\"3\" spans=\"1:3\"><c r=\"A3\"><v>7</v></c></row>"));
        assert!(set(SHEET, 1, 1, "7")
            .unwrap()
            .contains("</row><row r=\"2\"><c r=\"B2\"><v>7</v></c></row><row r=\"3\""));
        assert!(set(SHEET, 9, 0, "7")
            .unwrap()
            .contains("</row><row r=\"10\"><c r=\"A10\"><v>7</v></c></row></sheetData>"));
        // Emptying what is not there changes nothing.
        assert_eq!(cell_splice(SHEET, 0, 1, ""), None);
        assert_eq!(cell_splice(SHEET, 1, 1, ""), None);
    }

    #[test]
    fn what_is_typed_is_a_number_only_when_it_reads_as_one() {
        for (typed, number) in [
            ("12", 12.0),
            ("-0.5", -0.5),
            ("1e3", 1000.0),
            ("0", 0.0),
            ("0.25", 0.25),
        ] {
            assert_eq!(number_of(typed), Some(number), "{typed}");
        }
        for text in ["007", "00", "12 ", "1,5", "abc", "", "1e999", "-01"] {
            assert_eq!(number_of(text), None, "{text}");
        }
        assert_eq!(escaped("a_x0041_b & _x41_"), "a_x005F_x0041_b &amp; _x41_");
        assert_eq!(cell_xml("", "A1", None, "bell\u{7}"), None);
        assert_eq!(
            cell_xml("x:", "A1", Some("3"), "9").as_deref(),
            Some("<x:c r=\"A1\" s=\"3\"><x:v>9</x:v></x:c>")
        );
    }

    /// A workbook whose second cell adds one to its first.
    fn adding() -> Vec<u8> {
        let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let related = |kind: &str, target: &str| {
            format!(
                "<Relationships><Relationship Id=\"rId1\" Type=\"{office}/{kind}\" \
                 Target=\"{target}\"/></Relationships>"
            )
        };
        let root = related("officeDocument", "xl/workbook.xml");
        let sheets = related("worksheet", "worksheets/sheet1.xml");
        let workbook = "<workbook xmlns:r=\"r\"><sheets><sheet name=\"Data\" r:id=\"rId1\"/>\
            </sheets></workbook>";
        let sheet = "<worksheet><sheetData><row r=\"1\"><c r=\"A1\"><v>1</v></c>\
            <c r=\"B1\"><f>A1+1</f><v>2</v></c><c r=\"C1\"><v>1.5</v></c></row></sheetData>\
            </worksheet>";
        crate::package::tests::zip_of(
            &[
                ("_rels/.rels", root.as_bytes()),
                ("xl/workbook.xml", workbook.as_bytes()),
                ("xl/_rels/workbook.xml.rels", sheets.as_bytes()),
                ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
            ],
            false,
        )
    }

    #[test]
    fn the_file_a_change_left_is_read_once_and_no_other_file_is_taken_for_it() {
        let book = adding();
        let first = set_cell(&book, 0, 0, 0, "5").expect("changed");
        assert!(last_left(&book).is_none(), "the file as it was is another");
        let left = last_left(&first.file).expect("read already");
        assert_eq!(Ok(&left.workbook), parse(&first.file).as_ref());
        assert_eq!(cell_of(&left.workbook, 0, 0, 1).unwrap().text, "6");
        assert!(takes_changes(&first.file) && takes_changes(&book));
        // A change that starts from it is the change that reads the file itself makes.
        let next = set_cell(&first.file, 0, 0, 2, "7").expect("changed");
        LEFT.set(None);
        let alone = set_cell(&first.file, 0, 0, 2, "7").expect("changed");
        assert_eq!(next.file, alone.file);
        // One that is refused leaves the file it did not change.
        assert!(set_cell(&next.file, 0, 0, 1, "9").is_err(), "a formula");
        assert!(last_left(&next.file).is_some());
    }

    #[test]
    fn a_sheet_with_a_table_protection_or_unplaced_cells_takes_no_change() {
        let table = SHEET.replace("</sheetData>", "</sheetData><tableParts count=\"1\"/>");
        assert_eq!(cell_splice(&table, 0, 0, "x"), None);
        let protected = SHEET.replace("<sheetData>", "<sheetProtection sheet=\"1\"/><sheetData>");
        assert_eq!(cell_splice(&protected, 0, 0, "x"), None);
        assert_eq!(
            cell_splice(&SHEET.replace(" r=\"A1\"", ""), 0, 2, "x"),
            None
        );
        assert_eq!(
            cell_splice(&SHEET.replace("<row r=\"1\">", "<row>"), 3, 1, "x"),
            None
        );
        assert_eq!(
            cell_splice("<worksheet><sheetData/></worksheet>", 0, 0, "x"),
            None
        );
    }
}
