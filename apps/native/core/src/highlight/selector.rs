//! Scope selectors, as an injection names the scopes it reaches (`R:text.html - comment`): read
//! as vscode-textmate's `createMatchers` reads them, token by token, and matched against the
//! scopes a place in a line is in, outermost first.

/// Which of two matches at one place wins: an injection's (`L:`), the grammar's own, or the
/// grammar's over an injection's (`R:`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    Left = -1,
    Normal = 0,
    Right = 1,
}

/// A selector's test of the scopes a place is in.
#[derive(Clone, Debug, PartialEq)]
pub enum Matcher {
    /// These scopes in this order, each where the one before it left off.
    Names(Vec<String>),
    /// Not what it holds; a negation of nothing never matches.
    Not(Option<Box<Matcher>>),
    /// Every one of them (true when there are none).
    All(Vec<Matcher>),
    /// Any one of them.
    Any(Vec<Matcher>),
}

impl Matcher {
    pub fn matches(&self, scopes: &[&str]) -> bool {
        match self {
            Matcher::Names(names) => names_match(names, scopes),
            Matcher::Not(inner) => inner.as_ref().is_some_and(|inner| !inner.matches(scopes)),
            Matcher::All(all) => all.iter().all(|matcher| matcher.matches(scopes)),
            Matcher::Any(any) => any.iter().any(|matcher| matcher.matches(scopes)),
        }
    }
}

/// Each selector of `text`, as its matcher and priority (`createMatchers`).
pub fn parse_selector(text: &str) -> Vec<(Matcher, Priority)> {
    let mut reader = Reader {
        tokens: tokens(text),
        at: 0,
    };
    let mut selectors = Vec::new();
    while reader.peek().is_some() {
        let priority = reader.priority();
        selectors.push((reader.conjunction(), priority));
        if reader.peek() != Some(",") {
            break;
        }
        reader.next();
    }
    selectors
}

struct Reader {
    tokens: Vec<String>,
    at: usize,
}

impl Reader {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).map(String::as_str)
    }

    fn next(&mut self) {
        self.at += 1;
    }

    /// An `L:` or `R:` before a selector, taken; any other two letters ending in a colon are
    /// taken and count for nothing.
    fn priority(&mut self) -> Priority {
        let Some(token) = self.peek() else {
            return Priority::Normal;
        };
        if token.len() != 2 || !token.ends_with(':') {
            return Priority::Normal;
        }
        let priority = match token {
            "R:" => Priority::Right,
            "L:" => Priority::Left,
            _ => Priority::Normal,
        };
        self.next();
        priority
    }

    fn operand(&mut self) -> Option<Matcher> {
        match self.peek()? {
            "-" => {
                self.next();
                Some(Matcher::Not(self.operand().map(Box::new)))
            }
            "(" => {
                self.next();
                let inner = self.inner();
                if self.peek() == Some(")") {
                    self.next();
                }
                Some(inner)
            }
            token if is_identifier(token) => {
                let mut names = Vec::new();
                while let Some(token) = self.peek().filter(|token| is_identifier(token)) {
                    names.push(token.to_owned());
                    self.next();
                }
                Some(Matcher::Names(names))
            }
            _ => None,
        }
    }

    fn conjunction(&mut self) -> Matcher {
        let mut all = Vec::new();
        while let Some(matcher) = self.operand() {
            all.push(matcher);
        }
        Matcher::All(all)
    }

    fn inner(&mut self) -> Matcher {
        let mut any = vec![self.conjunction()];
        while matches!(self.peek(), Some("|" | ",")) {
            while matches!(self.peek(), Some("|" | ",")) {
                self.next();
            }
            any.push(self.conjunction());
        }
        Matcher::Any(any)
    }
}

/// A token holds a letter, a digit, `_`, `.` or `:` (`/[\w\.:]+/`).
fn is_identifier(token: &str) -> bool {
    token.chars().any(is_name_letter)
}

fn is_name_letter(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, '_' | '.' | ':')
}

/// The selector's tokens (`/([LR]:|[\w\.:][\w\.:\-]*|[\,\|\-\(\)])/g`): letters that are none of
/// these are passed over.
fn tokens(text: &str) -> Vec<String> {
    let letters: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        let letter = letters[at];
        let length = if matches!(letter, 'L' | 'R') && letters.get(at + 1) == Some(&':') {
            2
        } else if is_name_letter(letter) {
            1 + letters[at + 1..]
                .iter()
                .take_while(|&&next| is_name_letter(next) || next == '-')
                .count()
        } else if ",|-()".contains(letter) {
            1
        } else {
            at += 1;
            continue;
        };
        tokens.push(letters[at..at + length].iter().collect());
        at += length;
    }
    tokens
}

/// Whether `scopes` hold each of `names` in order (`nameMatcher`).
fn names_match(names: &[String], scopes: &[&str]) -> bool {
    if scopes.len() < names.len() {
        return false;
    }
    let mut from = 0;
    names.iter().all(|name| {
        let found = (from..scopes.len()).find(|&at| scope_is(scopes[at], name));
        found.inspect(|at| from = at + 1).is_some()
    })
}

/// Whether `scope` is `name` or a scope under it (`source.js` under `source`).
fn scope_is(scope: &str, name: &str) -> bool {
    !scope.is_empty()
        && (scope == name
            || (scope.len() > name.len()
                && scope.starts_with(name)
                && scope.as_bytes()[name.len()] == b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_html_pages_injection_reads_as_its_grammar_reads_it() {
        let selector = "R:text.html - (comment.block, text.html meta.embedded, meta.tag.*.*.html)";
        let read = parse_selector(selector);
        assert_eq!(read.len(), 1);
        let (matcher, priority) = &read[0];
        assert_eq!(*priority, Priority::Right);
        assert!(matcher.matches(&["text.html.basic", "meta.tag.structure.div.html"]));
        assert!(!matcher.matches(&["text.html.basic", "comment.block.html"]));
        assert!(!matcher.matches(&[
            "text.html.basic",
            "source.js.embedded.html",
            "meta.embedded.block.html"
        ]));
        assert!(!matcher.matches(&["source.css"]));
    }

    #[test]
    fn a_star_is_passed_over_and_selectors_split_at_commas() {
        assert_eq!(tokens("meta.tag.*.*.html"), ["meta.tag.", ".", ".html"]);
        let read = parse_selector("L:a, b");
        assert_eq!(
            read.iter()
                .map(|(_, priority)| *priority)
                .collect::<Vec<_>>(),
            [Priority::Left, Priority::Normal]
        );
        assert!(read[1].0.matches(&["b.c"]));
        assert!(!read[1].0.matches(&["bc"]));
    }
}
