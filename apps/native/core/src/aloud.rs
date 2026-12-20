//! What a voice says of an answer written in Markdown, when it is read aloud (DECISIONS.md,
//! "An answer is read aloud"): one line a heading, a paragraph, a list item, a table and a code
//! block, in the answer's order, each ending as a sentence so the voice stops a moment there.
//!
//! The rule is the app's, whichever voice says the lines. Every voice measured (2026-12-20)
//! read what a programmer writes differently and several wrongly: `--add-dir` as "adhere",
//! `40x` as "forty bucks", `v1.13.0` with no "point".
//!
//! 1. A code block is not read: "There's a code block here." is said in its place.
//! 2. A table is not read cell by cell: its columns are named.
//! 3. A list's marker is not said, and what ends with no full stop gets one.
//! 4. A link is read as its words, a bare address as its host, a picture as its words.
//! 5. Code among the words is read as its words. A path is read as its last name, without a
//!    line number after it. A commit's hash is not read.
//! 6. Emphasis, quote marks at a line's start, tags and rules are not said.
//! 7. A sign a voice has no word for is given one (`line`).
//! 8. What a programmer writes one way and says another is written as it is said (`names`).
//!
//! The words are English, as the app is (ADR-0001). A second language brings its own `names`.

mod line;
mod names;

#[cfg(test)]
mod tests;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::strings::{self, key};

/// What ends a line as a sentence already, and what may close it after that.
const ENDS: [char; 5] = ['.', '!', '?', ':', ';'];
const CLOSES: [char; 5] = ['"', ')', '\'', '”', '’'];

/// The lines a voice says of the answer `markdown`, in `language`.
pub fn speakable(markdown: &str, language: &str) -> Vec<String> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
    let mut heard = Heard {
        language,
        lines: Vec::new(),
        words: String::new(),
        columns: Vec::new(),
        within: Within::Words,
    };
    for event in Parser::new_ext(markdown, options) {
        heard.take(event);
    }
    heard.end_line();
    heard.lines
}

/// Where in the answer the reader is: among words that are said, in a code block, in a
/// table's first row, whose cells name its columns, or in its other rows.
#[derive(Clone, Copy, PartialEq)]
enum Within {
    Words,
    Code,
    Columns,
    Rows,
}

/// An answer as it is read: the lines so far, the words of the line being read, and the
/// columns of the table being read.
struct Heard<'a> {
    language: &'a str,
    lines: Vec<String>,
    words: String,
    columns: Vec<String>,
    within: Within,
}

impl Heard<'_> {
    fn take(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.begin(&tag),
            Event::End(tag) => self.end(tag),
            Event::Text(words) | Event::Code(words) => self.hear(&words),
            Event::SoftBreak | Event::HardBreak => self.hear(" "),
            Event::Rule => self.end_line(),
            // Tags, a task's box and a footnote's number are not said.
            _ => {}
        }
    }

    fn hear(&mut self, words: &str) {
        if matches!(self.within, Within::Words | Within::Columns) {
            self.words.push_str(words);
        }
    }

    fn begin(&mut self, tag: &Tag<'_>) {
        match tag {
            Tag::CodeBlock(_) => {
                self.end_line();
                self.within = Within::Code;
            }
            Tag::Table(_) => {
                self.end_line();
                self.within = Within::Columns;
            }
            Tag::Paragraph | Tag::Heading { .. } | Tag::Item | Tag::List(_) => self.end_line(),
            // Emphasis, a link and a picture are read as their words.
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::CodeBlock => {
                self.within = Within::Words;
                let code = strings::text(self.language, key::ALOUD_CODE);
                self.lines.push(code.to_owned());
            }
            TagEnd::TableCell => self.end_cell(),
            TagEnd::TableHead => self.within = Within::Rows,
            TagEnd::Table => self.end_table(),
            TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::List(_) => {
                self.end_line()
            }
            _ => {}
        }
    }

    /// A cell of the table's first row names a column.
    fn end_cell(&mut self) {
        let column = line::said(&std::mem::take(&mut self.words));
        if !column.is_empty() {
            self.columns.push(column);
        }
    }

    fn end_table(&mut self) {
        self.within = Within::Words;
        let columns = std::mem::take(&mut self.columns).join(", ");
        let table = if columns.is_empty() {
            strings::text(self.language, key::ALOUD_TABLE_BARE).to_owned()
        } else {
            strings::format(self.language, key::ALOUD_TABLE, &[("columns", &columns)])
        };
        self.lines.push(table);
    }

    /// The words read so far are a line, when a letter or a number is among them.
    fn end_line(&mut self) {
        let said = line::said(&std::mem::take(&mut self.words));
        if said.chars().any(char::is_alphanumeric) {
            self.lines.push(ended(said));
        }
    }
}

/// `line` as a sentence: with a full stop where it ends in none, so the voice stops there.
fn ended(mut line: String) -> String {
    let last = line.trim_end_matches(CLOSES).chars().next_back();
    if !last.is_some_and(|last| ENDS.contains(&last)) {
        line.push('.');
    }
    line
}
