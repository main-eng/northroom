//! A rule's pattern as vscode-textmate prepares it for Oniguruma (`RegExpSource`): `\z` written
//! out, the four ways `\A` and `\G` are allowed or not, back-references in an end filled in from
//! what the begin matched, and a name's `$1` from its captures.

use super::scanner::Captured;

/// What a pattern written as `\A` or `\G` is where it may not match: a letter no line holds.
const NEVER: char = '\u{FFFF}';

/// Whether `\A` (the first line's start) and `\G` (where the last match ended) may match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Anchors {
    pub start: bool,
    pub resumed: bool,
}

/// A pattern, with what is known of it.
#[derive(Clone, Debug)]
pub struct Pattern {
    pub source: String,
    /// It says `\A` or `\G`.
    pub anchored: bool,
    /// It says `\1` or another back-reference, filled in from what a begin matched.
    pub refers_back: bool,
}

impl Pattern {
    /// `written` as vscode-textmate reads it: `\z` becomes `$(?!\n)(?<!\n)`, since every line
    /// is given with its `\n`.
    pub fn of(written: &str) -> Self {
        let mut source = String::with_capacity(written.len());
        let mut anchored = false;
        let mut letters = written.chars();
        while let Some(letter) = letters.next() {
            if letter != '\\' {
                source.push(letter);
                continue;
            }
            match letters.next() {
                Some('z') => source.push_str("$(?!\\n)(?<!\\n)"),
                Some(next) => {
                    anchored |= next == 'A' || next == 'G';
                    source.push('\\');
                    source.push(next);
                }
                None => source.push('\\'),
            }
        }
        Self {
            refers_back: refers_back(&source),
            source,
            anchored,
        }
    }

    /// The same pattern saying `source` instead, as vscode-textmate's `setSource` changes a copy:
    /// whether it is anchored stays as it was.
    pub fn saying(&self, source: String) -> Self {
        Self {
            source,
            anchored: self.anchored,
            refers_back: self.refers_back,
        }
    }

    /// The pattern with `\A` and `\G` kept where `anchors` allows them and made to match
    /// nothing where it does not.
    pub fn anchored_for(&self, anchors: Anchors) -> String {
        if !self.anchored {
            return self.source.clone();
        }
        let mut out = String::with_capacity(self.source.len());
        let mut letters = self.source.chars();
        while let Some(letter) = letters.next() {
            out.push(letter);
            if letter != '\\' {
                continue;
            }
            let Some(next) = letters.next() else {
                break;
            };
            let allowed = match next {
                'A' => anchors.start,
                'G' => anchors.resumed,
                _ => true,
            };
            out.push(if allowed { next } else { NEVER });
        }
        out
    }

    /// The pattern with each back-reference (`\1`) replaced by what that group of the begin
    /// matched in `line`, escaped (`resolveBackReferences`).
    pub fn filled(&self, line: &str, captured: &Captured) -> String {
        let mut out = String::with_capacity(self.source.len());
        let mut rest = self.source.as_str();
        while let Some(at) = back_reference(rest) {
            out.push_str(&rest[..at.start]);
            let group = rest[at.start + 1..at.end].parse::<usize>().ok();
            let text = group
                .and_then(|group| captured.text(line, group))
                .unwrap_or("");
            out.push_str(&escaped(text));
            rest = &rest[at.end..];
        }
        out.push_str(rest);
        out
    }
}

/// Whether `source` holds a backslash before a digit (`/\\(\d+)/`).
fn refers_back(source: &str) -> bool {
    back_reference(source).is_some()
}

/// Where the first backslash followed by digits is in `text`, and where its digits end.
fn back_reference(text: &str) -> Option<std::ops::Range<usize>> {
    let bytes = text.as_bytes();
    let start = (0..bytes.len().saturating_sub(1))
        .find(|&at| bytes[at] == b'\\' && bytes[at + 1].is_ascii_digit())?;
    let digits = bytes[start + 1..]
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    Some(start..start + 1 + digits)
}

/// `text` with every letter a pattern reads as an operator escaped (`escapeRegExpCharacters`).
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for letter in text.chars() {
        if "-\\{}*+?|^$.,[]()#".contains(letter) || is_js_space(letter) {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

/// JavaScript's `\s`.
fn is_js_space(letter: char) -> bool {
    matches!(
        letter,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// A rule's name or content name, which may say `$1` or `${1:/downcase}` to take a capture's
/// text into it.
#[derive(Clone, Debug, Default)]
pub struct Name {
    written: Option<String>,
    takes_captures: bool,
}

impl Name {
    pub fn of(written: Option<&str>) -> Self {
        Self {
            takes_captures: written.is_some_and(|written| next_capture(written).is_some()),
            written: written.map(str::to_owned),
        }
    }

    /// The name as written, for the grammar's own scope.
    pub fn as_written(&self) -> Option<&str> {
        self.written.as_deref()
    }

    /// The name with what each capture it names matched in `line` (`replaceCaptures`): a
    /// capture's text without leading dots, lowered or raised where it says so. A capture past
    /// those the pattern has keeps its words.
    pub fn in_line(&self, line: &str, captured: &Captured) -> Option<String> {
        let written = self.written.as_deref()?;
        if !self.takes_captures {
            return Some(written.to_owned());
        }
        let mut out = String::with_capacity(written.len());
        let mut rest = written;
        while let Some((at, reference)) = next_capture(rest) {
            out.push_str(&rest[..at.start]);
            match captured.group(reference.group) {
                Some(group) => {
                    let text = captured.text_of(line, group).trim_start_matches('.');
                    out.push_str(&reference.case.applied(text));
                }
                None => out.push_str(&rest[at.clone()]),
            }
            rest = &rest[at.end..];
        }
        out.push_str(rest);
        Some(out)
    }
}

/// How a capture named in a name is written into it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    AsMatched,
    Lowered,
    Raised,
}

impl Case {
    fn applied(self, text: &str) -> String {
        match self {
            Case::AsMatched => text.to_owned(),
            Case::Lowered => text.to_lowercase(),
            Case::Raised => text.to_uppercase(),
        }
    }
}

/// A capture a name takes in: which group, and how.
#[derive(Clone, Copy, Debug)]
struct Reference {
    group: usize,
    case: Case,
}

/// The first `$1` or `${1:/downcase}` / `${1:/upcase}` in `text`: where it is and what it takes
/// (`/\$(\d+)|\${(\d+):\/(downcase|upcase)}/`).
fn next_capture(text: &str) -> Option<(std::ops::Range<usize>, Reference)> {
    let bytes = text.as_bytes();
    (0..bytes.len())
        .filter(|&at| bytes[at] == b'$')
        .find_map(|at| capture_at(text, at))
}

/// The capture written at byte `at` of `text`, a `$`, if one is.
fn capture_at(text: &str, at: usize) -> Option<(std::ops::Range<usize>, Reference)> {
    let after = &text[at + 1..];
    let digits = after.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 {
        let group = after[..digits].parse().ok()?;
        let case = Case::AsMatched;
        return Some((at..at + 1 + digits, Reference { group, case }));
    }
    let inner = after.strip_prefix('{')?;
    let digits = inner.bytes().take_while(u8::is_ascii_digit).count();
    let group = inner[..digits].parse().ok()?;
    let rest = &inner[digits..];
    let (case, length) = if rest.starts_with(":/downcase}") {
        (Case::Lowered, ":/downcase}".len())
    } else if rest.starts_with(":/upcase}") {
        (Case::Raised, ":/upcase}".len())
    } else {
        return None;
    };
    let end = at + 2 + digits + length;
    Some((at..end, Reference { group, case }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_end_of_text_is_written_out_and_anchors_are_found() {
        let pattern = Pattern::of(r"a\z|\Gb|\\A");
        assert_eq!(pattern.source, r"a$(?!\n)(?<!\n)|\Gb|\\A");
        assert!(pattern.anchored);
        assert!(!Pattern::of(r"\\G").anchored);
        assert!(Pattern::of(r"(a)\1").refers_back);
    }

    #[test]
    fn an_anchor_not_allowed_matches_no_letter_of_a_line() {
        let pattern = Pattern::of(r"\A\G\\G");
        let none = Anchors {
            start: false,
            resumed: false,
        };
        let both = Anchors {
            start: true,
            resumed: true,
        };
        assert_eq!(pattern.anchored_for(none), "\\\u{FFFF}\\\u{FFFF}\\\\G");
        assert_eq!(pattern.anchored_for(both), r"\A\G\\G");
    }

    #[test]
    fn a_name_takes_its_captures_text() {
        let captured = Captured::from_spans(vec![Some((0, 8)), Some((0, 3)), None]);
        let name = Name::of(Some("tag.$1.${1:/upcase}.$2.$5"));
        assert_eq!(
            name.in_line("div class", &captured).as_deref(),
            Some("tag.div.DIV..$5")
        );
        let dotted = Captured::from_spans(vec![Some((0, 4)), Some((0, 4))]);
        assert_eq!(
            Name::of(Some("x.$1")).in_line("..ab", &dotted).as_deref(),
            Some("x.ab")
        );
    }

    #[test]
    fn a_back_reference_is_filled_with_what_the_begin_matched_escaped() {
        let captured = Captured::from_spans(vec![Some((0, 7)), Some((2, 7))]);
        let pattern = Pattern::of(r"^\s*\1(?=\s)|\3");
        assert_eq!(pattern.filled("<<E.O F", &captured), r"^\s*E\.O\ F(?=\s)|");
    }
}
