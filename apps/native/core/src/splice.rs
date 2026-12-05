//! A change to a file's text as a replacement of bytes, and the changes made to one file so
//! that each can be taken back exactly (ADR-0015). A view that changes its file makes every
//! change as a `Splice`, so the rest of the file is never rewritten.

/// How many changes to one file can be taken back.
const HISTORY_STEPS: usize = 200;

/// One replacement in a file's text: at byte `at`, `removed` gives way to `inserted`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Splice {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

impl Splice {
    /// `text` with the replacement made; `None` when `text` does not hold `removed` at `at`.
    pub fn applied(&self, text: &str) -> Option<String> {
        let end = self.at.checked_add(self.removed.len())?;
        if text.get(self.at..end)? != self.removed {
            return None;
        }
        Some([&text[..self.at], &self.inserted, &text[end..]].concat())
    }

    /// The replacement that takes this one back.
    pub fn reversed(&self) -> Self {
        Self {
            at: self.at,
            removed: self.inserted.clone(),
            inserted: self.removed.clone(),
        }
    }
}

/// The changes made to one file, newest last, and the ones taken back. Each carries a `Mark`
/// of the view's own: the cell it changed, or where the caret was. A change taken back puts the
/// file's bytes back exactly.
pub struct History<Mark> {
    done: Vec<(Splice, Mark)>,
    undone: Vec<(Splice, Mark)>,
}

impl<Mark> Default for History<Mark> {
    fn default() -> Self {
        Self {
            done: Vec::new(),
            undone: Vec::new(),
        }
    }
}

impl<Mark: Clone> History<Mark> {
    /// Records a change just made. Nothing taken back before it can be made again.
    pub fn record(&mut self, splice: Splice, mark: Mark) {
        self.done.push((splice, mark));
        if self.done.len() > HISTORY_STEPS {
            self.done.remove(0);
        }
        self.undone.clear();
    }

    /// The last change made, for a view that joins the next one to it (a word typed letter by
    /// letter is one change). `None` once a change was taken back.
    pub fn last_mut(&mut self) -> Option<&mut (Splice, Mark)> {
        if self.undone.is_empty() {
            self.done.last_mut()
        } else {
            None
        }
    }

    /// The mark of the change `undo` would take back.
    pub fn last_done(&self) -> Option<&Mark> {
        self.done.last().map(|(_, mark)| mark)
    }

    /// The mark of the change `redo` would make again.
    pub fn last_undone(&self) -> Option<&Mark> {
        self.undone.last().map(|(_, mark)| mark)
    }

    /// Takes the last change back in `text`: the text without it, the replacement that took it
    /// back, and its mark. `None` when there is none, or `text` is not what that change left.
    pub fn undo(&mut self, text: &str) -> Option<(String, Splice, Mark)> {
        let (splice, mark) = self.done.pop()?;
        let back = splice.reversed();
        let before = back.applied(text)?;
        self.undone.push((splice, mark.clone()));
        Some((before, back, mark))
    }

    /// Makes the change last taken back again in `text`: the text with it, the replacement, and
    /// its mark.
    pub fn redo(&mut self, text: &str) -> Option<(String, Splice, Mark)> {
        let (splice, mark) = self.undone.pop()?;
        let after = splice.applied(text)?;
        self.done.push((splice.clone(), mark.clone()));
        Some((after, splice, mark))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn splice(at: usize, removed: &str, inserted: &str) -> Splice {
        Splice {
            at,
            removed: removed.into(),
            inserted: inserted.into(),
        }
    }

    #[test]
    fn a_replacement_applies_only_where_the_text_holds_what_it_removes() {
        let change = splice(2, "cd", "X");
        assert_eq!(change.applied("abcdef").as_deref(), Some("abXef"));
        assert_eq!(change.applied("abxxef"), None);
        assert_eq!(change.applied("ab"), None);
        assert_eq!(
            change.reversed().applied("abXef").as_deref(),
            Some("abcdef")
        );
    }

    #[test]
    fn changes_are_taken_back_newest_first_and_made_again() {
        let mut history = History::default();
        history.record(splice(0, "a", "x"), 1);
        history.record(splice(1, "b", "yy"), 2);
        let (once, back, mark) = history.undo("xyyc").unwrap();
        assert_eq!(
            (once.as_str(), back, mark),
            ("xbc", splice(1, "yy", "b"), 2)
        );
        // A change taken back cannot be joined to.
        assert!(history.last_mut().is_none());
        let (text, _, mark) = history.undo(&once).unwrap();
        assert_eq!((text.as_str(), mark), ("abc", 1));
        assert!(history.undo("abc").is_none());
        let (again, made, mark) = history.redo("abc").unwrap();
        assert_eq!(
            (again.as_str(), made, mark),
            ("xbc", splice(0, "a", "x"), 1)
        );
        // A new change ends what could be made again.
        history.record(splice(2, "c", "z"), 3);
        assert!(history.redo("xbz").is_none());
        assert_eq!(history.last_mut().map(|(_, mark)| *mark), Some(3));
        // A change does not apply to text it was not made in.
        assert!(history.undo("something else").is_none());
    }
}
