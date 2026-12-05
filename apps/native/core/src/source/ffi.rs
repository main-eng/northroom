//! The boundary for typing in the open source file. The view makes each change as a `Splice` of
//! the file's text; it is written to the file at once, and can be taken back while the file
//! still says what the last change left.

use crate::splice::{History, Splice};
use crate::Relock;
use std::ops::Range;
use std::sync::Mutex;

/// What was selected before a change and after it, as bytes of the file.
type Selections = (Range<usize>, Range<usize>);

/// The file last typed in here: its id, what it said after the last change, and the changes.
struct Edited {
    id: String,
    text: String,
    history: History<Selections>,
}

static EDITED: Mutex<Option<Edited>> = Mutex::new(None);

/// Changes the open source file: `change` gets its text and the changes made to it so far, and
/// gives the new text. The new text is written to the file. The changes are forgotten when
/// another file is open, when the file no longer says what the last change left (something
/// else wrote it), and when the write fails.
fn change_source<T>(
    change: impl FnOnce(&str, &mut History<Selections>) -> Option<(String, T)>,
) -> Option<T> {
    let (id, text) = crate::ffi::opened_source()?;
    let mut edited = EDITED.relock();
    if !edited
        .as_ref()
        .is_some_and(|edited| edited.id == id && edited.text == text)
    {
        *edited = Some(Edited {
            id: id.clone(),
            text: text.clone(),
            history: History::default(),
        });
    }
    let state = edited.as_mut()?;
    let (after, result) = change(&text, &mut state.history)?;
    if crate::ffi::write_text_file(&id, &after) {
        state.text = after;
        Some(result)
    } else {
        *edited = None;
        None
    }
}

/// Whether `next`, typed after `last`, belongs to the same change: it adds text right where
/// `last` added its own, neither removes anything or breaks a line, and it does not start a new
/// word (a space after a letter starts one; the letters after a space do not).
fn continues(last: &Splice, next: &Splice) -> bool {
    let plain = |splice: &Splice| splice.removed.is_empty() && !splice.inserted.contains('\n');
    let starts_word = next.inserted.starts_with(char::is_whitespace)
        && !last.inserted.ends_with(char::is_whitespace);
    plain(last) && plain(next) && next.at == last.at + last.inserted.len() && !starts_word
}

/// Whether the open file's long lines are wrapped to the view: it is writing, not code
/// (`TextForm::Prose`).
pub fn source_wraps() -> bool {
    crate::ffi::opened_text_form() == Some(crate::workspace::TextForm::Prose)
}

/// Whether the open file's text can be typed in: a file shown as its text is open.
pub fn source_takes_changes() -> bool {
    crate::ffi::opened_source().is_some()
}

/// Makes `splice` in the open source file and writes the file. `before` and `after` are what
/// was selected before the change and what is after it. False when the file does not hold what
/// the splice removes, or was not written.
pub fn source_change(splice: &Splice, before: Range<usize>, after: Range<usize>) -> bool {
    change_source(|text, history| {
        let changed = splice.applied(text)?;
        match history.last_mut() {
            Some((last, selections)) if continues(last, splice) => {
                last.inserted.push_str(&splice.inserted);
                selections.1 = after;
            }
            _ => history.record(splice.clone(), (before, after)),
        }
        Some((changed, ()))
    })
    .is_some()
}

/// The open file's text as labelled fields, when the file is one that holds such text about
/// itself (a sound's tags, a font's names, a film's title) and is shown as its text.
pub fn source_fields() -> Option<Vec<super::fields::Field>> {
    if !crate::ffi::opened_holds_fields() {
        return None;
    }
    super::fields::fields(&crate::ffi::opened_source()?.1)
}

/// What the form says under a value the open file could not take, in the interface language.
pub fn source_field_refusal() -> &'static str {
    crate::ffi::opened_field_refusal()
}

/// Makes field `index` of the open file say `value` and writes the file. False when the file
/// cannot hold that there (a film's title has only the room it was given), or nothing changed.
pub fn source_field_set(index: usize, value: &str) -> bool {
    let Some(splice) =
        source_fields().and_then(|fields| fields.get(index).and_then(|field| field.saying(value)))
    else {
        return false;
    };
    let at = splice.at..splice.at;
    source_change(&splice, at.clone(), at)
}

/// Takes back the last change to the open source file and writes the file: the replacement that
/// took it back and what to select, which is what was selected before the change.
pub fn source_undo() -> Option<(Splice, Range<usize>)> {
    change_source(|text, history| {
        let (before, back, selections) = history.undo(text)?;
        Some((before, (back, selections.0)))
    })
}

/// Makes the change last taken back again and writes the file: the replacement and what to
/// select, which is what was selected after the change.
pub fn source_redo() -> Option<(Splice, Range<usize>)> {
    change_source(|text, history| {
        let (after, made, selections) = history.redo(text)?;
        Some((after, (made, selections.1)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(at: usize, inserted: &str) -> Splice {
        Splice {
            at,
            removed: String::new(),
            inserted: inserted.into(),
        }
    }

    #[test]
    fn letters_typed_in_a_row_are_one_change_and_a_new_word_starts_another() {
        assert!(continues(&typed(0, "he"), &typed(2, "l")));
        // A space after a letter starts a change, and the next word joins that space.
        assert!(!continues(&typed(0, "hello"), &typed(5, " ")));
        assert!(continues(&typed(5, " "), &typed(6, "w")));
        assert!(continues(&typed(5, " "), &typed(6, " ")));
        // Typing somewhere else, a line break, and anything that removes text do not join.
        assert!(!continues(&typed(0, "he"), &typed(5, "l")));
        assert!(!continues(&typed(0, "he"), &typed(2, "\n")));
        assert!(!continues(&typed(0, "a\n"), &typed(2, "b")));
        let replaced = Splice {
            at: 2,
            removed: "x".into(),
            inserted: "y".into(),
        };
        assert!(!continues(&typed(0, "he"), &replaced));
    }
}
