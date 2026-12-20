//! Several patterns searched at once, as vscode-oniguruma's scanner searches them: the match that
//! starts first wins, and of two that start at one place, the pattern listed first. Each pattern
//! is compiled by Oniguruma, the engine the grammars are written for and the one shiki runs, with
//! every group capturing (`ONIG_OPTION_CAPTURE_GROUP`) in its default syntax, on UTF-8.

use onig::{MatchParam, Regex, RegexOptions, Region, SearchOptions, Syntax};
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

/// What a match's groups matched: each group's span in bytes of the line, or `None` for a group
/// that took no part in the match. Group 0 is the whole match.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Captured {
    spans: Vec<Option<(usize, usize)>>,
}

impl Captured {
    #[cfg(test)]
    pub fn from_spans(spans: Vec<Option<(usize, usize)>>) -> Self {
        Self { spans }
    }

    fn of(region: &Region) -> Self {
        Self {
            spans: (0..region.len()).map(|group| region.pos(group)).collect(),
        }
    }

    /// Where the whole match starts and ends.
    pub fn whole(&self) -> (usize, usize) {
        self.spans.first().copied().flatten().unwrap_or((0, 0))
    }

    pub fn count(&self) -> usize {
        self.spans.len()
    }

    /// Group `group`, when the pattern has one by that number: its span, or `None` when it took
    /// no part.
    pub fn group(&self, group: usize) -> Option<Option<(usize, usize)>> {
        self.spans.get(group).copied()
    }

    /// What `group` matched in `line`, empty for a group that took no part.
    pub fn text_of<'a>(&self, line: &'a str, group: Option<(usize, usize)>) -> &'a str {
        group.map_or("", |(start, end)| &line[start..end])
    }

    /// What group `group` matched in `line`; `None` when the pattern has no such group.
    pub fn text<'a>(&self, line: &'a str, group: usize) -> Option<&'a str> {
        self.group(group).map(|span| self.text_of(line, span))
    }
}

/// A pattern Oniguruma would not compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uncompiled {
    pub pattern: String,
    pub why: String,
}

impl fmt::Display for Uncompiled {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(
            formatter,
            "the pattern {:?} does not compile: {}",
            self.pattern, self.why
        )
    }
}

impl std::error::Error for Uncompiled {}

/// A line being matched, and which: each line, and each capture tokenized again, is another,
/// so a pattern's last search of one is used again only for that one. Ids are never given twice
/// in a run of the app, since a scanner is kept from one text coloured to the next.
#[derive(Clone, Copy, Debug)]
pub struct Line<'a> {
    pub text: &'a str,
    pub id: u64,
}

impl<'a> Line<'a> {
    /// `text`, as a text never matched before.
    pub fn of(text: &'a str) -> Self {
        static GIVEN: AtomicU64 = AtomicU64::new(0);
        Self {
            text,
            id: GIVEN.fetch_add(1, Ordering::Relaxed) + 1,
        }
    }
}

/// A pattern's last search: of which line, from where, and the first match it found.
#[derive(Clone, Debug)]
struct Searched {
    line: u64,
    from: usize,
    found: Option<(usize, Rc<Captured>)>,
}

impl Searched {
    /// What this search says of a search of the same line from `from`, when it says anything:
    /// a match at or after `from` is still the first, and no match is still none.
    fn answers(&self, from: usize) -> Option<Option<(usize, Rc<Captured>)>> {
        if from < self.from {
            return None;
        }
        match &self.found {
            Some((start, captured)) if *start >= from => Some(Some((*start, Rc::clone(captured)))),
            Some(_) => None,
            None => Some(None),
        }
    }
}

/// A pattern of a scanner: compiled, what it stands for, and whether it says `\G`, whose match
/// depends on where the search starts.
struct Compiled<T> {
    regex: Regex,
    meaning: T,
    resumes: bool,
}

/// Patterns searched together, each standing for what its match means to the tokenizer. Each
/// pattern's last search is kept, as vscode-oniguruma keeps it: searched again further along the
/// same line, a pattern that found nothing still finds nothing, and one that found a match at or
/// after the new place finds that match, so a long line is not searched again to its end for
/// every token.
pub struct Scanner<T> {
    patterns: Vec<Compiled<T>>,
    searched: RefCell<Vec<Option<Searched>>>,
}

impl<T> fmt::Debug for Scanner<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "Scanner of {} patterns", self.patterns.len())
    }
}

impl<T: Copy> Scanner<T> {
    pub fn new(patterns: Vec<(String, T)>) -> Result<Self, Uncompiled> {
        let patterns: Vec<Compiled<T>> = patterns
            .into_iter()
            .map(|(source, meaning)| {
                Ok(Compiled {
                    regex: compile(&source)?,
                    meaning,
                    resumes: says_resumed(&source),
                })
            })
            .collect::<Result<_, Uncompiled>>()?;
        let searched = RefCell::new(vec![None; patterns.len()]);
        Ok(Self { patterns, searched })
    }

    /// The first match in `line` at or after byte `from`: what its pattern stands for and what
    /// its groups matched. Of two that start at one place, the pattern listed first wins. The
    /// patterns see all of the line, so a look behind reaches before `from`. A pattern whose
    /// search fails (it backtracks past Oniguruma's limit) matches nothing, as in
    /// vscode-oniguruma.
    pub fn find(&self, line: Line, from: usize) -> Option<(T, Rc<Captured>)> {
        let mut best: Option<(usize, T, Rc<Captured>)> = None;
        let mut region = Region::new();
        for (index, pattern) in self.patterns.iter().enumerate() {
            let Some((start, captured)) = self.search_kept(index, line, from, &mut region) else {
                continue;
            };
            if best
                .as_ref()
                .is_some_and(|(earliest, _, _)| *earliest <= start)
            {
                continue;
            }
            best = Some((start, pattern.meaning, captured));
            if start == from {
                break;
            }
        }
        best.map(|(_, meaning, captured)| (meaning, captured))
    }

    /// Pattern `index`'s first match in `line` at or after `from`, from its last search where
    /// that one still answers.
    fn search_kept(
        &self,
        index: usize,
        line: Line,
        from: usize,
        region: &mut Region,
    ) -> Option<(usize, Rc<Captured>)> {
        let pattern = &self.patterns[index];
        let mut searched = self.searched.borrow_mut();
        let kept = searched[index]
            .as_ref()
            .filter(|kept| !pattern.resumes && kept.line == line.id)
            .and_then(|kept| kept.answers(from));
        if let Some(answer) = kept {
            return answer;
        }
        region.clear();
        let found = search(&pattern.regex, line.text, from, region)
            .map(|start| (start, Rc::new(Captured::of(region))));
        searched[index] = Some(Searched {
            line: line.id,
            from,
            found: found.clone(),
        });
        found
    }
}

/// Whether `source` says `\G` (not an escaped backslash before a `G`).
fn says_resumed(source: &str) -> bool {
    let mut letters = source.chars();
    while let Some(letter) = letters.next() {
        if letter == '\\' && letters.next() == Some('G') {
            return true;
        }
    }
    false
}

/// Where `regex` first matches in `line` at or after `from`, its groups in `region`.
fn search(regex: &Regex, line: &str, from: usize, region: &mut Region) -> Option<usize> {
    let options = SearchOptions::SEARCH_OPTION_NONE;
    let param = MatchParam::default();
    let found = regex.search_with_param(line, from, line.len(), options, Some(region), param);
    found.ok().flatten()
}

fn compile(source: &str) -> Result<Regex, Uncompiled> {
    Regex::with_options(
        source,
        RegexOptions::REGEX_OPTION_CAPTURE_GROUP,
        Syntax::default(),
    )
    .map_err(|error| Uncompiled {
        pattern: source.to_owned(),
        why: error.description().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_match_that_starts_first_wins_and_a_tie_goes_to_the_first_listed() {
        let scanner = Scanner::new(vec![
            ("b+".to_owned(), 0),
            ("ab".to_owned(), 1),
            ("a".to_owned(), 2),
        ])
        .expect("patterns");
        let line = |text, id| Line { text, id };
        let (which, captured) = scanner.find(line("xab", 1), 0).expect("a match");
        assert_eq!((which, captured.whole()), (1, (1, 3)));
        assert_eq!(
            scanner.find(line("xab", 1), 2).map(|(which, _)| which),
            Some(0)
        );
        assert!(scanner.find(line("xyz", 2), 0).is_none());
    }

    #[test]
    fn a_look_behind_sees_before_the_search_starts_and_an_unmatched_group_is_none() {
        let scanner = Scanner::new(vec![("(?<=a)b(c)?".to_owned(), 0)]).expect("pattern");
        let (_, captured) = scanner
            .find(Line { text: "ab", id: 1 }, 1)
            .expect("a match");
        assert_eq!(captured.whole(), (1, 2));
        assert_eq!(captured.group(1), Some(None));
        assert_eq!(captured.group(2), None);
        assert_eq!(captured.text("ab", 1), Some(""));
    }

    #[test]
    fn a_search_kept_answers_further_along_its_line_but_not_another_or_one_that_resumes() {
        let scanner =
            Scanner::new(vec![("b".to_owned(), 0), ("\\Ga".to_owned(), 1)]).expect("patterns");
        let first = Line { text: "aab", id: 1 };
        assert_eq!(
            scanner
                .find(first, 0)
                .map(|(which, captured)| (which, captured.whole())),
            Some((1, (0, 1)))
        );
        // Further along the line, `b` answers from its kept search, and `\G` is searched again.
        assert_eq!(
            scanner
                .find(first, 1)
                .map(|(which, captured)| (which, captured.whole())),
            Some((1, (1, 2)))
        );
        assert_eq!(
            scanner
                .find(first, 2)
                .map(|(which, captured)| (which, captured.whole())),
            Some((0, (2, 3)))
        );
        // Another line of the same length is searched anew.
        let second = Line { text: "abb", id: 2 };
        assert_eq!(
            scanner
                .find(second, 1)
                .map(|(which, captured)| (which, captured.whole())),
            Some((0, (1, 2)))
        );
        assert!(says_resumed("\\G") && !says_resumed("\\\\G"));
    }

    #[test]
    fn a_pattern_oniguruma_refuses_says_which() {
        let refused = Scanner::new(vec![("(".to_owned(), 0)]).expect_err("refused");
        assert_eq!(refused.pattern, "(");
    }
}
