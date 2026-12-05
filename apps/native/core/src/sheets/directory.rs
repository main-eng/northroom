//! Reads contacts (vCard, `.vcf`) and calendar events (iCalendar, `.ics`) as a table: a row
//! for each contact or event, a column for each field any of them has. Both formats are lines of
//! `NAME;PARAMETERS:value`, a line that starts with a space or tab continuing the one before.
//!
//! Left out: photos and other binary values, alarms (they belong to events but are not shown),
//! recurrence (an event that repeats shows once, at its first time) and time zones (a time is
//! shown as written, with `UTC` when it is in UTC).

use crate::sheets::spreadsheet::{self, Alignment, Cell, Sheet, Workbook};
use crate::splice::Splice;
use std::ops::Range;

/// Whether a file name is a contacts or calendar file.
pub fn is_directory_name(extension: &str) -> bool {
    matches!(extension, "vcf" | "vcard" | "ics" | "ical")
}

/// One content line: its name in capitals, what stands before its colon and its value, both
/// as written, and its bytes of the text, through every line that continues it.
struct Line {
    name: String,
    head: String,
    value: String,
    at: Range<usize>,
}

/// The lines of `text`, with continued lines joined, each with its bytes of the text.
fn unfold(text: &str) -> Vec<(String, Range<usize>)> {
    let mut lines: Vec<(String, Range<usize>)> = Vec::new();
    let mut offset = 0;
    for piece in text.split_inclusive('\n') {
        let start = offset;
        offset += piece.len();
        let raw = piece.strip_suffix('\n').unwrap_or(piece);
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let end = start + raw.len();
        match (raw.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some((last, at))) => {
                last.push_str(rest);
                at.end = end;
            }
            _ => lines.push((raw.to_owned(), start..end)),
        }
    }
    lines
}

/// A value with `\n`, `\,`, `\;` and `\\` undone.
fn unescape(value: &str) -> String {
    let mut plain = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            plain.push(character);
            continue;
        }
        match characters.next() {
            Some('n' | 'N') => plain.push('\n'),
            Some(other) => plain.push(other),
            None => {}
        }
    }
    plain
}

fn parse_line((line, at): &(String, Range<usize>)) -> Option<Line> {
    let colon = line.find(':')?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let name = head.split(';').next().unwrap_or(head);
    // A grouped name (`item1.EMAIL`) is the name after its group.
    let name = name.rsplit('.').next().unwrap_or(name);
    Some(Line {
        name: name.to_ascii_uppercase(),
        head: head.to_owned(),
        value: value.to_owned(),
        at: at.clone(),
    })
}

/// The components of `kind` (`VCARD`, `VEVENT`) in the text, each as its lines. Lines of a
/// component nested in one (an alarm in an event) are left out.
fn components(text: &str, kind: &str) -> Vec<Vec<Line>> {
    let mut found = Vec::new();
    let mut current: Option<Vec<Line>> = None;
    let mut depth = 0usize;
    for line in unfold(text).iter().filter_map(parse_line) {
        let value = line.value.trim().to_ascii_uppercase();
        match (line.name.as_str(), current.as_mut()) {
            ("BEGIN", None) if value == kind => current = Some(Vec::new()),
            ("BEGIN", Some(_)) => depth += 1,
            ("END", Some(_)) if depth > 0 => depth -= 1,
            ("END", Some(_)) => found.extend(current.take()),
            (_, Some(lines)) if depth == 0 => lines.push(line),
            _ => {}
        }
    }
    found
}

/// How a line's value is written.
#[derive(Clone, Copy, PartialEq)]
enum Written {
    /// Text, with `\`, `,`, `;` and a line break escaped.
    Text(&'static str),
    /// An address, a number or a link, written as it is.
    Plain(&'static str),
}

/// A field shown as a column: its heading and how its text is made from a component's lines.
struct Field {
    heading: &'static str,
    /// The line whose value is the field's text and nothing else, so that typing over the
    /// field is a change to that line alone (`set_cell`). `None` for a field made from several
    /// lines or parts, a time, and a contact's name, which a card also holds in parts.
    line: Option<Written>,
    read: fn(&[Line]) -> Option<String>,
    alignment: Alignment,
}

fn first(lines: &[Line], name: &str) -> Option<String> {
    lines
        .iter()
        .find(|line| line.name == name)
        .map(|line| unescape(&line.value))
        .filter(|value| !value.trim().is_empty())
}

/// Every line named `name`, one a line.
fn every(lines: &[Line], name: &str) -> Option<String> {
    let values: Vec<String> = lines
        .iter()
        .filter(|line| line.name == name)
        .map(|line| unescape(&line.value))
        .filter(|value| !value.trim().is_empty())
        .collect();
    (!values.is_empty()).then(|| values.join("\n"))
}

/// The parts of a structured value, split at unescaped `;`.
fn parts(value: &str) -> Vec<String> {
    let mut found = vec![String::new()];
    let mut escaped = false;
    for character in value.chars() {
        match (escaped, character) {
            (false, '\\') => escaped = true,
            (false, ';') => found.push(String::new()),
            _ => {
                escaped = false;
                found.last_mut().expect("a part").push(character);
            }
        }
    }
    found.into_iter().map(|part| unescape(&part)).collect()
}

fn contact_name(lines: &[Line]) -> Option<String> {
    first(lines, "FN").or_else(|| {
        let name = lines.iter().find(|line| line.name == "N")?;
        let parts = parts(&name.value);
        // Family; given; additional; prefix; suffix.
        let order = [3, 1, 2, 0, 4];
        let shown: Vec<&str> = order
            .iter()
            .filter_map(|&at| parts.get(at).map(|part| part.trim()))
            .filter(|part| !part.is_empty())
            .collect();
        (!shown.is_empty()).then(|| shown.join(" "))
    })
}

fn address(lines: &[Line]) -> Option<String> {
    let written: Vec<String> = lines
        .iter()
        .filter(|line| line.name == "ADR")
        .map(|line| {
            let kept: Vec<String> = parts(&line.value)
                .into_iter()
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect();
            kept.join(", ")
        })
        .filter(|address| !address.is_empty())
        .collect();
    (!written.is_empty()).then(|| written.join("\n"))
}

fn organisation(lines: &[Line]) -> Option<String> {
    let organisation = first(lines, "ORG")?;
    let kept: Vec<String> = parts(&organisation)
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect();
    Some(kept.join(", "))
}

/// A date or date-time as written in a calendar (`20260401`, `20260401T130000Z`), shown as
/// `2026-04-01` or `2026-04-01 13:00 UTC`; anything else as written.
fn when(value: &str) -> String {
    let value = value.trim();
    let digits = |range: std::ops::Range<usize>| {
        value
            .get(range)
            .filter(|part| part.bytes().all(|b| b.is_ascii_digit()))
    };
    let (Some(year), Some(month), Some(day)) = (digits(0..4), digits(4..6), digits(6..8)) else {
        return value.to_owned();
    };
    let date = format!("{year}-{month}-{day}");
    if value.len() == 8 {
        return date;
    }
    let (Some(hour), Some(minute)) = (digits(9..11), digits(11..13)) else {
        return value.to_owned();
    };
    let zone = if value.ends_with('Z') { " UTC" } else { "" };
    format!("{date} {hour}:{minute}{zone}")
}

fn time_of(lines: &[Line], name: &str) -> Option<String> {
    lines
        .iter()
        .find(|line| line.name == name)
        .map(|line| when(&line.value))
}

const CONTACT_FIELDS: [Field; 9] = [
    Field {
        heading: "Name",
        line: None,
        read: contact_name,
        alignment: Alignment::Start,
    },
    Field {
        heading: "Organisation",
        line: None,
        read: organisation,
        alignment: Alignment::Start,
    },
    Field {
        heading: "Title",
        line: Some(Written::Text("TITLE")),
        read: |lines| first(lines, "TITLE"),
        alignment: Alignment::Start,
    },
    Field {
        heading: "Email",
        line: Some(Written::Plain("EMAIL")),
        read: |lines| every(lines, "EMAIL"),
        alignment: Alignment::Start,
    },
    Field {
        heading: "Phone",
        line: Some(Written::Plain("TEL")),
        read: |lines| every(lines, "TEL"),
        alignment: Alignment::Start,
    },
    Field {
        heading: "Address",
        line: None,
        read: address,
        alignment: Alignment::Start,
    },
    Field {
        heading: "Website",
        line: Some(Written::Plain("URL")),
        read: |lines| every(lines, "URL"),
        alignment: Alignment::Start,
    },
    Field {
        heading: "Birthday",
        line: None,
        read: |lines| time_of(lines, "BDAY"),
        alignment: Alignment::End,
    },
    Field {
        heading: "Note",
        line: Some(Written::Text("NOTE")),
        read: |lines| first(lines, "NOTE"),
        alignment: Alignment::Start,
    },
];

const EVENT_FIELDS: [Field; 6] = [
    Field {
        heading: "Event",
        line: Some(Written::Text("SUMMARY")),
        read: |lines| first(lines, "SUMMARY"),
        alignment: Alignment::Start,
    },
    Field {
        heading: "Starts",
        line: None,
        read: |lines| time_of(lines, "DTSTART"),
        alignment: Alignment::End,
    },
    Field {
        heading: "Ends",
        line: None,
        read: |lines| time_of(lines, "DTEND"),
        alignment: Alignment::End,
    },
    Field {
        heading: "Location",
        line: Some(Written::Text("LOCATION")),
        read: |lines| first(lines, "LOCATION"),
        alignment: Alignment::Start,
    },
    Field {
        heading: "Organizer",
        line: None,
        read: |lines| {
            first(lines, "ORGANIZER").map(|who| who.trim_start_matches("mailto:").to_owned())
        },
        alignment: Alignment::Start,
    },
    Field {
        heading: "Description",
        line: Some(Written::Text("DESCRIPTION")),
        read: |lines| first(lines, "DESCRIPTION"),
        alignment: Alignment::Start,
    },
];

/// The fields any of the components has, which are the columns shown.
fn shown_fields(found: &[Vec<Line>], fields: &[Field]) -> Vec<usize> {
    (0..fields.len())
        .filter(|&field| {
            found
                .iter()
                .any(|lines| (fields[field].read)(lines).is_some())
        })
        .collect()
}

/// The components as a sheet named `name`, with a column for each field any of them has.
fn sheet_of(name: &str, found: &[Vec<Line>], fields: &[Field]) -> Sheet {
    let table: Vec<Vec<Option<String>>> = found
        .iter()
        .map(|lines| fields.iter().map(|field| (field.read)(lines)).collect())
        .collect();
    let shown = shown_fields(found, fields);
    let rows: Vec<Vec<Option<Cell>>> = table
        .into_iter()
        .map(|row| {
            shown
                .iter()
                .map(|&column| {
                    row[column].clone().map(|text| Cell {
                        text,
                        alignment: fields[column].alignment,
                        bold: false,
                    })
                })
                .collect()
        })
        .collect();
    let widths = spreadsheet::measure_column_widths(&rows, shown.len());
    let mut sheet = spreadsheet::sheet(name, rows, shown.len(), widths);
    sheet.column_names = shown
        .iter()
        .map(|&column| fields[column].heading.to_owned())
        .collect();
    sheet
}

/// What a file of `extension` holds: its sheet's name, its components' kind and their fields.
fn held(extension: &str) -> (&'static str, &'static str, &'static [Field]) {
    if matches!(extension, "ics" | "ical") {
        ("Events", "VEVENT", &EVENT_FIELDS)
    } else {
        ("Contacts", "VCARD", &CONTACT_FIELDS)
    }
}

/// Reads contacts or events by the file's extension (`vcf`, `ics`) from its text.
pub fn read(extension: &str, text: &str) -> Workbook {
    let (name, kind, fields) = held(extension);
    Workbook {
        sheets: vec![sheet_of(name, &components(text, kind), fields)],
    }
}

/// The longest a line is written, in bytes; a longer one goes on in lines that start with a
/// space.
const LINE_MAX_BYTES: usize = 75;
/// Words before a line's colon that say its value is not written as plain text.
const ENCODINGS: [&str; 4] = ["ENCODING=", "CHARSET=", "QUOTED-PRINTABLE", "BASE64"];

/// The line that holds the cell at `row`, `column` and how it is written, when typing over the
/// cell is a change to that line alone (ADR-0015): the field is one line's value
/// (`Field::line`), the contact or event has one such line, and the line is plain text.
fn cell_line(extension: &str, text: &str, row: usize, column: usize) -> Option<(Line, Written)> {
    let (_, kind, fields) = held(extension);
    let mut found = components(text, kind);
    let field = &fields[*shown_fields(&found, fields).get(column)?];
    let written = field.line?;
    let (Written::Text(name) | Written::Plain(name)) = written;
    if row >= found.len() {
        return None;
    }
    let lines = found.swap_remove(row);
    let shown = (field.read)(&lines)?;
    let mut named = lines.into_iter().filter(|line| line.name == name);
    let (line, None) = (named.next()?, named.next()) else {
        return None;
    };
    let head = line.head.to_ascii_uppercase();
    let plain = !ENCODINGS.iter().any(|word| head.contains(word));
    (plain && unescape(&line.value) == shown).then_some((line, written))
}

/// Whether the cell at `row`, `column` can be typed over (`cell_line`).
pub fn takes_change(extension: &str, text: &str, row: usize, column: usize) -> bool {
    cell_line(extension, text, row, column).is_some()
}

/// `line` in lines of at most `LINE_MAX_BYTES`, each after the first starting with a space,
/// ended as the file ends its lines (`end`).
fn folded(line: &str, end: &str) -> String {
    let mut written = String::new();
    let mut length = 0;
    for character in line.chars() {
        if length + character.len_utf8() > LINE_MAX_BYTES {
            written.push_str(end);
            written.push(' ');
            length = 1;
        }
        written.push(character);
        length += character.len_utf8();
    }
    written
}

/// The replacement that makes the cell at `row`, `column` say `value`. `None` when nothing
/// changes: the cell cannot be typed over (`cell_line`), it already says it, the value cannot
/// be written there (a line break in an address, number or link, a control character, or in a
/// vCard 2.1 file a character that format has no escape for), or the file would not read back
/// as the same table with that one cell changed.
pub fn set_cell(
    extension: &str,
    text: &str,
    row: usize,
    column: usize,
    value: &str,
) -> Option<Splice> {
    let (line, written) = cell_line(extension, text, row, column)?;
    let control = |character: char| character.is_control() && character != '\n';
    if unescape(&line.value) == value || value.chars().any(control) {
        return None;
    }
    let old = text.contains("VERSION:2.1");
    let value_written = value_written(written, value, old)?;
    let after_line = &text[line.at.end..];
    let end = if after_line.starts_with("\r\n") || (after_line.is_empty() && text.contains("\r\n"))
    {
        "\r\n"
    } else {
        "\n"
    };
    let splice = Splice {
        at: line.at.start,
        removed: text[line.at.clone()].to_owned(),
        inserted: folded(&format!("{}:{value_written}", line.head), end),
    };
    let after = splice.applied(text)?;
    let (before, after) = (read(extension, text), read(extension, &after));
    let (before, after) = (before.sheets.first()?, after.sheets.first()?);
    changes_one_cell(before, after, (row, column), value).then_some(splice)
}

/// `value` as a line of the kind `written` says it: escaped as text, or as it is. `old` is
/// whether the file is vCard 2.1, which has no escapes. `None` when the value cannot be
/// written there.
fn value_written(written: Written, value: &str, old: bool) -> Option<String> {
    const ESCAPED: [char; 4] = ['\\', ',', ';', '\n'];
    Some(match written {
        Written::Text(_) if !old => {
            let mut escaped = String::new();
            for character in value.chars() {
                match character {
                    '\n' => escaped.push_str("\\n"),
                    '\\' | ',' | ';' => escaped.extend(['\\', character]),
                    _ => escaped.push(character),
                }
            }
            escaped
        }
        Written::Text(_) if value.contains(ESCAPED) => return None,
        Written::Plain(_) if value.contains(['\\', '\n']) => return None,
        Written::Text(_) | Written::Plain(_) => value.to_owned(),
    })
}

/// Whether `after` reads as `before` did with the cell at `row`, `column` saying `value`: the
/// same columns and as many rows, and every other cell as it was.
fn changes_one_cell(
    before: &Sheet,
    after: &Sheet,
    (row, column): (usize, usize),
    value: &str,
) -> bool {
    let same_shape =
        before.column_names == after.column_names && before.rows.len() == after.rows.len();
    let said = |sheet: &Sheet, at_row: usize, at_column: usize| {
        sheet.rows[at_row]
            .get(at_column)
            .and_then(Option::as_ref)
            .map(|cell| cell.text.clone())
    };
    same_shape
        && (0..before.rows.len()).all(|at_row| {
            (0..before.column_names.len()).all(|at_column| {
                let now = said(after, at_row, at_column);
                if (at_row, at_column) == (row, column) {
                    now.as_deref() == Some(value)
                } else {
                    now == said(before, at_row, at_column)
                }
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cell_that_is_one_lines_value_is_typed_over_and_the_rest_stays() {
        let cards = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ada Lovelace\r\nN:Lovelace;Ada;;;\r\n\
            item1.EMAIL;TYPE=work:ada@example.com\r\nTEL:1\r\nTEL:2\r\nNOTE:Likes\\, in\r\n  order\\; engines\r\nEND:VCARD\r\n";
        let columns = read("vcf", cards).sheets[0].column_names.clone();
        let column = |name: &str| columns.iter().position(|held| held == name).expect("shown");
        // A name is also held in parts, and two numbers are two lines.
        assert!(!takes_change("vcf", cards, 0, column("Name")));
        assert!(!takes_change("vcf", cards, 0, column("Phone")));
        let email = set_cell("vcf", cards, 0, column("Email"), "ada@analytical.org").expect("set");
        assert_eq!(
            email.applied(cards).expect("made"),
            cards.replace("ada@example.com", "ada@analytical.org")
        );
        assert!(set_cell("vcf", cards, 0, column("Email"), "a\nb").is_none());
        // A folded line is written whole, escaped, and folded again when it is long.
        let long = "Engines; and, at length, ".repeat(4);
        let note = set_cell("vcf", cards, 0, column("Note"), long.trim_end()).expect("set");
        let after = note.applied(cards).expect("made");
        assert!(after.lines().all(|line| line.len() <= LINE_MAX_BYTES));
        assert!(after.contains("NOTE:Engines\\; and\\, at length\\, Engines"));
        assert!(after.starts_with("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ada Lovelace\r\nN:Lovelace;Ada;;;\r\nitem1.EMAIL;TYPE=work:ada@example.com\r\nTEL:1\r\nTEL:2\r\nNOTE:"));
        assert!(after.ends_with("\r\nEND:VCARD\r\n"));
        assert_eq!(
            read("vcf", &after).sheets[0].rows[0][column("Note")]
                .as_ref()
                .map(|cell| cell.text.as_str()),
            Some(long.trim_end())
        );

        let events = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Stand-up\nDTSTART:20261203T090000Z\nEND:VEVENT\nEND:VCALENDAR\n";
        let summary = set_cell("ics", events, 0, 0, "Stand-up, daily").expect("set");
        assert_eq!(
            summary.applied(events).expect("made"),
            events.replace("Stand-up", "Stand-up\\, daily")
        );
        // A time is shown, not typed over.
        assert!(!takes_change("ics", events, 0, 1));
        // A value in another encoding is not plain text.
        let old =
            "BEGIN:VCARD\nVERSION:2.1\nNOTE;ENCODING=QUOTED-PRINTABLE:a=20b\nTITLE:Dr\nEND:VCARD\n";
        let columns = read("vcf", old).sheets[0].column_names.clone();
        let column = |name: &str| columns.iter().position(|held| held == name).expect("shown");
        assert!(!takes_change("vcf", old, 0, column("Note")));
        assert!(set_cell("vcf", old, 0, column("Title"), "Dr, Prof").is_none());
        assert!(set_cell("vcf", old, 0, column("Title"), "Prof").is_some());
    }

    fn texts(sheet: &Sheet) -> Vec<Vec<&str>> {
        sheet
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| cell.as_ref().map_or("", |cell| cell.text.as_str()))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn contacts_are_rows_with_a_column_for_each_field_any_has() {
        let text = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Ellis;Maya;;;\r\nFN:Maya Ellis\r\nORG:Harbor Coffee;Roastery\r\nEMAIL;TYPE=WORK:hello@harbor\r\n .example\r\nitem1.TEL:+1 207\r\nADR:;;48 Commercial St;Portland;ME;04101;\r\nPHOTO;ENCODING=b:AAAA\r\nEND:VCARD\r\nBEGIN:VCARD\r\nN:Laurent;Jess;;;\r\nNOTE:Likes\\, a lot\\nof beans\r\nEND:VCARD\r\n";
        let workbook = read("vcf", text);
        let sheet = &workbook.sheets[0];
        assert_eq!(
            sheet.column_names,
            ["Name", "Organisation", "Email", "Phone", "Address", "Note"]
        );
        assert_eq!(
            texts(sheet),
            [
                vec![
                    "Maya Ellis",
                    "Harbor Coffee, Roastery",
                    "hello@harbor.example",
                    "+1 207",
                    "48 Commercial St, Portland, ME, 04101",
                    ""
                ],
                vec!["Jess Laurent", "", "", "", "", "Likes, a lot\nof beans"]
            ]
        );
    }

    #[test]
    fn events_show_their_times_and_leave_their_alarms_out() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20260401T130000Z\nDTEND;VALUE=DATE:20260402\nSUMMARY:Boxes ship\nBEGIN:VALARM\nDESCRIPTION:Alarm\nEND:VALARM\nDESCRIPTION:Real\nEND:VEVENT\nEND:VCALENDAR\n";
        let sheet = &read("ics", text).sheets[0];
        assert_eq!(
            sheet.column_names,
            ["Event", "Starts", "Ends", "Description"]
        );
        assert_eq!(
            texts(sheet),
            [["Boxes ship", "2026-04-01 13:00 UTC", "2026-04-02", "Real"]]
        );
        assert_eq!(when("not a date"), "not a date");
    }
}
