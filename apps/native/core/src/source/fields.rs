//! Text a file holds about itself as labelled lines (`Title: Blue Monday`): a sound's tags, a
//! font's names, a film's title. The view shows each line as a labelled field, and a change to
//! one is a replacement of that line's value in the text, which the file is written from
//! (`ffi::source_change`).

use crate::geometry::Rect;
use crate::splice::Splice;
use std::ops::Range;

/// One labelled line: its label, its value, and where the value stands in the text. A line
/// with no value has an empty place where one goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub label: String,
    pub value: String,
    at: Range<usize>,
    /// What goes before a value typed where there was none: the space a bare `Label:` lacks.
    lead: &'static str,
}

/// The labelled lines of `text`, top to bottom. `None` when a line is not a label, a colon and
/// a value, so the text is not a set of fields.
pub fn fields(text: &str) -> Option<Vec<Field>> {
    let mut found = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let said = line.trim_end_matches(['\n', '\r']);
        let line_start = start;
        start += line.len();
        if said.is_empty() {
            continue;
        }
        let (label, rest) = said.split_once(':')?;
        if label.trim().is_empty() {
            return None;
        }
        let spaced = rest.strip_prefix(' ');
        let value = spaced.unwrap_or(rest);
        let value_start = line_start + said.len() - value.len();
        found.push(Field {
            label: label.to_owned(),
            value: value.to_owned(),
            at: value_start..value_start + value.len(),
            lead: if spaced.is_none() { " " } else { "" },
        });
    }
    (!found.is_empty()).then_some(found)
}

impl Field {
    /// The replacement that makes the field say `value`. `None` when it says that already, or
    /// `value` would break the line.
    pub fn saying(&self, value: &str) -> Option<Splice> {
        if value == self.value || value.contains(['\n', '\r']) {
            return None;
        }
        Some(Splice {
            at: self.at.start,
            removed: self.value.clone(),
            inserted: format!("{}{value}", self.lead),
        })
    }
}

/// The form's measures, in points.
const TOP: f64 = 32.0;
const SIDE: f64 = 24.0;
const ROW: f64 = 30.0;
const ROW_GAP: f64 = 10.0;
const LABEL_WIDTH: f64 = 120.0;
const LABEL_GAP: f64 = 12.0;
const VALUE_WIDTH_MAX: f64 = 420.0;
const VALUE_WIDTH_MIN: f64 = 120.0;

/// Where one field's label and value sit in the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// The label's box; its text ends at the box's right edge.
    pub label: Rect,
    pub value: Rect,
}

/// Where `count` fields sit in a view `width` wide: one a row, labels in a column ending where
/// the values start, the whole form centred.
pub fn rows(width: f64, count: usize) -> Vec<Row> {
    let room = (width - 2.0 * SIDE - LABEL_WIDTH - LABEL_GAP).max(VALUE_WIDTH_MIN);
    let value_width = room.min(VALUE_WIDTH_MAX);
    let form = LABEL_WIDTH + LABEL_GAP + value_width;
    let left = ((width - form) / 2.0).max(SIDE);
    (0..count)
        .map(|index| {
            let top = TOP + index as f64 * (ROW + ROW_GAP);
            Row {
                label: Rect::new(left, top, LABEL_WIDTH, ROW),
                value: Rect::new(left + LABEL_WIDTH + LABEL_GAP, top, value_width, ROW),
            }
        })
        .collect()
}

/// How tall a form of `count` fields is, for scrolling.
pub fn height(count: usize) -> f64 {
    2.0 * TOP + count as f64 * ROW + count.saturating_sub(1) as f64 * ROW_GAP
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAGS: &str = "Title: Old Title\nArtist: Someone\nAlbum:\nYear: \n";

    #[test]
    fn each_line_is_a_label_and_a_value() {
        let found = fields(TAGS).expect("fields");
        let said: Vec<(&str, &str)> = found
            .iter()
            .map(|field| (field.label.as_str(), field.value.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                ("Title", "Old Title"),
                ("Artist", "Someone"),
                ("Album", ""),
                ("Year", "")
            ]
        );
        // A value may hold a colon; a line with no label is not a field.
        assert_eq!(fields("Title: 10:15\n").expect("one")[0].value, "10:15");
        assert_eq!(fields("just words\n"), None);
        assert_eq!(fields(": nothing\n"), None);
        assert_eq!(fields(""), None);
    }

    #[test]
    fn a_change_replaces_one_value_and_nothing_else() {
        let found = fields(TAGS).expect("fields");
        let change = |index: usize, value: &str| {
            found[index]
                .saying(value)
                .and_then(|splice| splice.applied(TAGS))
        };
        assert_eq!(
            change(0, "New").as_deref(),
            Some("Title: New\nArtist: Someone\nAlbum:\nYear: \n")
        );
        // A bare label gets the space its value stands after; one with the space keeps it.
        assert_eq!(
            change(2, "Low").as_deref(),
            Some("Title: Old Title\nArtist: Someone\nAlbum: Low\nYear: \n")
        );
        assert_eq!(
            change(3, "1977").as_deref(),
            Some("Title: Old Title\nArtist: Someone\nAlbum:\nYear: 1977\n")
        );
        assert_eq!(
            change(1, ""),
            Some("Title: Old Title\nArtist: \nAlbum:\nYear: \n".into())
        );
        // The same value, or one that breaks the line, is no change.
        assert_eq!(found[0].saying("Old Title"), None);
        assert_eq!(found[0].saying("two\nlines"), None);
    }

    #[test]
    fn the_form_is_centred_and_narrows_with_the_view() {
        let wide = rows(1000.0, 2);
        assert_eq!(wide[0].label, Rect::new(224.0, 32.0, 120.0, 30.0));
        assert_eq!(wide[0].value, Rect::new(356.0, 32.0, 420.0, 30.0));
        assert_eq!(wide[1].value.y, 72.0);
        let narrow = rows(400.0, 1);
        assert_eq!(narrow[0].label.x, 24.0);
        assert_eq!(narrow[0].value.width, 220.0);
        assert_eq!(height(2), 134.0);
    }
}
