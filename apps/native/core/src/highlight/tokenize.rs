//! Lines into tokens, as vscode-textmate's `_tokenizeString` makes them and shiki reads them
//! (`_tokenizeWithTheme`): each line given with its `\n`, matched rule by rule from where the last
//! match ended, its tokens merged where their attributes agree, and the state carried to the next
//! line. An empty line is passed over with the state as it was, as shiki passes it over.

use super::rules::{Broken, CaptureRule, Grammar, Kind, Meaning, RuleId};
use super::scanner::{Captured, Line};
use super::selector::Priority;
use super::source::Anchors;
use super::stack::{font_style_of, foreground_of, Attributes, Pushed, Scopes, State, Styler};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long one line is tokenized before the rest of it is left as one token, as shiki leaves
/// it (`tokenizeTimeLimit`).
const LINE_TIME_LIMIT: Duration = Duration::from_millis(500);

/// A token of a line: its bytes in the code, and the theme's colour and font style for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub start: usize,
    pub end: usize,
    /// The colour's number in the theme (`Theme::color`).
    pub color: u32,
    pub font_style: u32,
}

/// Each line of `code`, split at `\n` or `\r\n`, as its tokens. A line still being tokenized
/// after `LINE_TIME_LIMIT` by `now` ends in one token, as shiki ends it.
pub fn tokenize(
    code: &str,
    grammar: &Grammar,
    styler: &mut Styler,
    now: &dyn Fn() -> Instant,
) -> Result<Vec<Vec<Token>>, Broken> {
    let mut tokenizer = Tokenizer {
        grammar,
        styler,
        now,
        line_started: now(),
    };
    let mut state: Option<Rc<State>> = None;
    let mut lines = Vec::new();
    for (start, line) in lines_of(code) {
        if line.is_empty() {
            lines.push(Vec::new());
            continue;
        }
        tokenizer.line_started = now();
        let (tokens, next) = tokenizer.line(line, state.take())?;
        lines.push(tokens_of(&tokens, start, line.len()));
        state = Some(next);
    }
    Ok(lines)
}

/// The lines of `code` with where each starts: split at `\n`, a `\r` before it left out.
fn lines_of(code: &str) -> Vec<(usize, &str)> {
    let mut lines = Vec::new();
    let mut start = 0;
    for piece in code.split('\n') {
        let end = start + piece.len();
        let ends_line = end < code.len();
        let line = if ends_line {
            piece.strip_suffix('\r').unwrap_or(piece)
        } else {
            piece
        };
        lines.push((start, line));
        start = end + 1;
    }
    lines
}

/// A line's tokens with their bytes in the code, from where each starts in the line to where
/// the next does, the last to the line's end; a token of nothing is left out.
fn tokens_of(tokens: &[(usize, Attributes)], line_start: usize, line_length: usize) -> Vec<Token> {
    let ends = tokens
        .iter()
        .skip(1)
        .map(|(start, _)| *start)
        .chain([line_length]);
    tokens
        .iter()
        .zip(ends)
        .filter(|((start, _), end)| start < end)
        .map(|((start, attributes), end)| Token {
            start: line_start + start,
            end: line_start + end,
            color: foreground_of(*attributes),
            font_style: font_style_of(*attributes),
        })
        .collect()
}

/// A line's tokens, each where it starts in the line, with its attributes.
type LineTokenStarts = Vec<(usize, Attributes)>;

/// The tokens of one line as they are made (`LineTokens`): each where it starts, with its
/// attributes.
struct LineTokens {
    tokens: Vec<(usize, Attributes)>,
    last_end: usize,
}

impl LineTokens {
    fn produce(&mut self, state: &State, end: usize) {
        self.produce_from(&state.contents, end);
    }

    fn produce_from(&mut self, scopes: &Scopes, end: usize) {
        if self.last_end >= end {
            return;
        }
        let attributes = scopes.attributes;
        if self.tokens.last().map(|(_, last)| *last) != Some(attributes) {
            self.tokens.push((self.last_end, attributes));
        }
        self.last_end = end;
    }

    /// The tokens, without the last when it holds only the line's `\n`, and one for the whole
    /// line when there are none (`getBinaryResult`).
    fn finished(mut self, state: &State, line_length: usize) -> Vec<(usize, Attributes)> {
        if self
            .tokens
            .last()
            .is_some_and(|(start, _)| *start == line_length - 1)
        {
            self.tokens.pop();
        }
        if self.tokens.is_empty() {
            self.tokens.push((0, state.contents.attributes));
        }
        self.tokens
    }
}

/// Where a line's matching is.
struct Scan<'l> {
    line: &'l str,
    /// Which text `line` is, for the patterns' kept searches.
    text: Line<'l>,
    first: bool,
    pos: usize,
    state: Rc<State>,
    /// Where `\G` matches: the end of the last begin, or -1.
    anchor: isize,
}

impl Scan<'_> {
    fn text(&self) -> Line<'_> {
        self.text
    }

    fn anchors(&self) -> Anchors {
        Anchors {
            start: self.first,
            resumed: self.pos as isize == self.anchor,
        }
    }

    fn advance_to(&mut self, end: usize) {
        if end > self.pos {
            self.pos = end;
            self.first = false;
        }
    }
}

/// Whether matching goes on along the line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    On,
    Stop,
}

/// A match: what it means, and what its groups matched.
struct Found {
    meaning: Meaning,
    captured: Rc<Captured>,
}

struct Tokenizer<'g, 's, 't> {
    grammar: &'g Grammar,
    styler: &'s mut Styler<'t>,
    now: &'s dyn Fn() -> Instant,
    line_started: Instant,
}

impl Tokenizer<'_, '_, '_> {
    /// One line's tokens and the state after it (`_tokenize`), from `state`, or from the
    /// grammar's start for the first line.
    fn line(
        &mut self,
        line: &str,
        state: Option<Rc<State>>,
    ) -> Result<(LineTokenStarts, Rc<State>), Broken> {
        let first = state.is_none();
        let state = match state {
            Some(state) => {
                state.reset();
                state
            }
            None => self.start(),
        };
        let text = format!("{line}\n");
        let mut tokens = LineTokens {
            tokens: Vec::new(),
            last_end: 0,
        };
        let state = self.string(&text, first, 0, state, &mut tokens, Checks::While)?;
        Ok((tokens.finished(&state, text.len()), state))
    }

    /// The state the grammar starts in: its root rule, under its scope.
    fn start(&mut self) -> Rc<State> {
        let root = self.grammar.root;
        let scope = self
            .grammar
            .rule(root)
            .name
            .as_written()
            .unwrap_or("unknown")
            .to_owned();
        let scopes = self.styler.root(&scope);
        State::root(root, scopes)
    }

    /// Tokenizes `line` from `pos` in `state` (`_tokenizeString`), checking the while rules it is
    /// inside first, and stopping in time, for a whole line; a capture tokenized again is neither.
    fn string(
        &mut self,
        line: &str,
        first: bool,
        pos: usize,
        state: Rc<State>,
        tokens: &mut LineTokens,
        checks: Checks,
    ) -> Result<Rc<State>, Broken> {
        let mut scan = Scan {
            line,
            text: Line::of(line),
            first,
            pos,
            state,
            anchor: -1,
        };
        if checks == Checks::While {
            self.check_whiles(&mut scan, tokens)?;
        }
        loop {
            if checks == Checks::While && (self.now)() - self.line_started > LINE_TIME_LIMIT {
                return Ok(scan.state);
            }
            if self.next(&mut scan, tokens)? == Step::Stop {
                return Ok(scan.state);
            }
        }
    }

    /// The next match and what it does (`scanNext`).
    fn next(&mut self, scan: &mut Scan, tokens: &mut LineTokens) -> Result<Step, Broken> {
        let Some(found) = self.match_rule_or_injections(scan)? else {
            tokens.produce(&scan.state, scan.line.len());
            return Ok(Step::Stop);
        };
        let (_, end) = found.captured.whole();
        let advanced = found.captured.count() > 0 && end > scan.pos;
        let step = match found.meaning {
            Meaning::End => self.ended(scan, tokens, &found.captured, advanced)?,
            Meaning::Rule(rule) => self.entered(scan, tokens, rule, &found.captured, advanced)?,
            Meaning::While => {
                tokens.produce(&scan.state, scan.line.len());
                Step::Stop
            }
        };
        if step == Step::On {
            scan.advance_to(end);
        }
        Ok(step)
    }

    /// The rule the state is in ended: its end's captures are scoped and it is left. One that
    /// ends where it began without taking a letter would begin again forever: the line ends
    /// there.
    fn ended(
        &mut self,
        scan: &mut Scan,
        tokens: &mut LineTokens,
        captured: &Captured,
        advanced: bool,
    ) -> Result<Step, Broken> {
        let (start, end) = captured.whole();
        tokens.produce(&scan.state, start);
        let state = scan.state.with_contents(Rc::clone(&scan.state.names));
        let rule = self.grammar.rule(state.rule);
        if let Kind::BeginEnd { end_captures, .. } = &rule.kind {
            self.captures(
                scan.line,
                scan.first,
                &state,
                tokens,
                end_captures,
                captured,
            )?;
        }
        tokens.produce(&state, end);
        let Some(parent) = state.parent.clone() else {
            scan.state = state;
            tokens.produce(&scan.state, scan.line.len());
            return Ok(Step::Stop);
        };
        scan.anchor = state.anchor();
        if !advanced && state.enter() == scan.pos as isize {
            scan.state = state;
            tokens.produce(&scan.state, scan.line.len());
            return Ok(Step::Stop);
        }
        scan.state = parent;
        Ok(Step::On)
    }

    /// Rule `rule` matched: a match is scoped and done with, a begin is entered.
    fn entered(
        &mut self,
        scan: &mut Scan,
        tokens: &mut LineTokens,
        rule: RuleId,
        captured: &Captured,
        advanced: bool,
    ) -> Result<Step, Broken> {
        let (start, end) = captured.whole();
        tokens.produce(&scan.state, start);
        let before = Rc::clone(&scan.state);
        let compiled = self.grammar.rule(rule);
        let name = compiled.name.in_line(scan.line, captured);
        let names = self.styler.pushed(&scan.state.contents, name.as_deref());
        scan.state = scan.state.push(Pushed {
            rule,
            enter: scan.pos as isize,
            anchor: scan.anchor,
            captured_eol: end == scan.line.len(),
            names: Rc::clone(&names),
            contents: names,
        });
        match &compiled.kind {
            Kind::BeginEnd { begin_captures, .. } | Kind::BeginWhile { begin_captures, .. } => self
                .begun(
                    scan,
                    tokens,
                    rule,
                    captured,
                    begin_captures,
                    (&before, advanced),
                ),
            Kind::Match { captures, .. } => {
                self.matched(scan, tokens, captures, captured, advanced)
            }
            Kind::IncludeOnly { .. } => self.matched(scan, tokens, &[], captured, advanced),
        }
    }

    /// A begin matched: its captures are scoped, its content name taken, its end filled in from
    /// what it matched. Entering the rule the state was already entered at here, without taking a
    /// letter, would go round forever: the line ends there.
    fn begun(
        &mut self,
        scan: &mut Scan,
        tokens: &mut LineTokens,
        rule: RuleId,
        captured: &Captured,
        begin_captures: &[Option<CaptureRule>],
        (before, advanced): (&Rc<State>, bool),
    ) -> Result<Step, Broken> {
        let (_, end) = captured.whole();
        self.captures(
            scan.line,
            scan.first,
            &scan.state,
            tokens,
            begin_captures,
            captured,
        )?;
        tokens.produce(&scan.state, end);
        scan.anchor = end as isize;
        let compiled = self.grammar.rule(rule);
        let content_name = compiled.content_name.in_line(scan.line, captured);
        let contents = self
            .styler
            .pushed(&scan.state.names, content_name.as_deref());
        scan.state = scan.state.with_contents(contents);
        if let Some(filled) = compiled.end_filled(scan.line, captured) {
            scan.state = scan.state.with_end_rule(filled);
        }
        if !advanced && before.has_same_rule_as(&scan.state) {
            scan.state = Rc::clone(before);
            tokens.produce(&scan.state, scan.line.len());
            return Ok(Step::Stop);
        }
        Ok(Step::On)
    }

    /// A match matched: its captures are scoped and it is left at once. One that took no letter
    /// would match again forever: the line ends there.
    fn matched(
        &mut self,
        scan: &mut Scan,
        tokens: &mut LineTokens,
        captures: &[Option<CaptureRule>],
        captured: &Captured,
        advanced: bool,
    ) -> Result<Step, Broken> {
        let (_, end) = captured.whole();
        self.captures(
            scan.line,
            scan.first,
            &scan.state,
            tokens,
            captures,
            captured,
        )?;
        tokens.produce(&scan.state, end);
        if let Some(parent) = scan.state.parent.clone() {
            scan.state = parent;
        }
        if !advanced {
            if let Some(parent) = scan.state.parent.clone() {
                scan.state = parent;
            }
            tokens.produce(&scan.state, scan.line.len());
            return Ok(Step::Stop);
        }
        Ok(Step::On)
    }

    /// Each while rule the state is inside, outermost first, must match again at the line's start
    /// or be left with all inside it (`_checkWhileConditions`).
    fn check_whiles(&mut self, scan: &mut Scan, tokens: &mut LineTokens) -> Result<(), Broken> {
        scan.anchor = if scan.state.captured_eol { 0 } else { -1 };
        for state in self.whiles_around(&scan.state).iter().rev() {
            let end_rule = state.end_rule.as_deref();
            let anchors = scan.anchors();
            let Some(scanner) = self.grammar.while_scanner(state.rule, end_rule, anchors)? else {
                continue;
            };
            let Some((_, captured)) = scanner.find(scan.text(), scan.pos) else {
                if let Some(parent) = state.parent.clone() {
                    scan.state = parent;
                }
                break;
            };
            self.kept_while(scan, tokens, state, &captured)?;
        }
        Ok(())
    }

    /// The states of begin-while rules `state` is, or is inside, innermost first.
    fn whiles_around(&self, state: &Rc<State>) -> Vec<Rc<State>> {
        let mut whiles = Vec::new();
        let mut at = Some(Rc::clone(state));
        while let Some(state) = at {
            if let Kind::BeginWhile { .. } = self.grammar.rule(state.rule).kind {
                whiles.push(Rc::clone(&state));
            }
            at = state.parent.clone();
        }
        whiles
    }

    /// A while rule matched again on this line: its captures are scoped, and matching goes on
    /// after them.
    fn kept_while(
        &mut self,
        scan: &mut Scan,
        tokens: &mut LineTokens,
        state: &Rc<State>,
        captured: &Captured,
    ) -> Result<(), Broken> {
        if captured.count() == 0 {
            return Ok(());
        }
        let (start, end) = captured.whole();
        tokens.produce(state, start);
        if let Kind::BeginWhile { while_captures, .. } = &self.grammar.rule(state.rule).kind {
            self.captures(
                scan.line,
                scan.first,
                state,
                tokens,
                while_captures,
                captured,
            )?;
        }
        tokens.produce(state, end);
        scan.anchor = end as isize;
        scan.advance_to(end);
        Ok(())
    }

    /// The earliest match of the state's rule or of an injection that reaches the scopes there;
    /// at one place the rule's wins, unless the injection is `L:` (`matchRuleOrInjections`).
    fn match_rule_or_injections(&mut self, scan: &Scan) -> Result<Option<Found>, Broken> {
        let anchors = scan.anchors();
        let end_rule = scan.state.end_rule.as_deref();
        let scanner = self.grammar.scanner(scan.state.rule, end_rule, anchors)?;
        let own = scanner
            .find(scan.text(), scan.pos)
            .map(|(meaning, captured)| Found { meaning, captured });
        if self.grammar.injections.is_empty() {
            return Ok(own);
        }
        let Some((injected, priority)) = self.match_injections(scan, anchors)? else {
            return Ok(own);
        };
        let Some(own) = own else {
            return Ok(Some(injected));
        };
        let (injected_at, own_at) = (injected.captured.whole().0, own.captured.whole().0);
        let wins = injected_at < own_at || (priority == Priority::Left && injected_at == own_at);
        Ok(Some(if wins { injected } else { own }))
    }

    /// The earliest match of an injection that reaches the scopes the state is in
    /// (`matchInjections`).
    fn match_injections(
        &mut self,
        scan: &Scan,
        anchors: Anchors,
    ) -> Result<Option<(Found, Priority)>, Broken> {
        let names = scan.state.contents.path.names();
        let scopes: Vec<&str> = names.iter().map(|name| &**name).collect();
        let mut best: Option<(usize, Found, Priority)> = None;
        for injection in &self.grammar.injections {
            if !injection.matcher.matches(&scopes) {
                continue;
            }
            let scanner = self.grammar.scanner(injection.rule, None, anchors)?;
            let Some((meaning, captured)) = scanner.find(scan.text(), scan.pos) else {
                continue;
            };
            let at = captured.whole().0;
            if best.as_ref().is_some_and(|(best_at, _, _)| at >= *best_at) {
                continue;
            }
            best = Some((at, Found { meaning, captured }, injection.priority));
            if at == scan.pos {
                break;
            }
        }
        Ok(best.map(|(_, found, priority)| (found, priority)))
    }

    /// Scopes what a match's groups matched by `captures` (`handleCaptures`): each group inside
    /// the groups around it, and a group with patterns of its own tokenized again with them.
    fn captures(
        &mut self,
        line: &str,
        first: bool,
        state: &Rc<State>,
        tokens: &mut LineTokens,
        captures: &[Option<CaptureRule>],
        captured: &Captured,
    ) -> Result<(), Broken> {
        let at = Capturing {
            line,
            first,
            state,
            captured,
        };
        let mut open: Vec<(Rc<Scopes>, usize)> = Vec::new();
        for (rule, span) in scoped(captures, captured) {
            self.capture(&at, tokens, &mut open, (rule, span))?;
        }
        close_until(&mut open, tokens, usize::MAX);
        Ok(())
    }

    /// Scopes one group's span by its `rule`, inside the groups still `open` around it.
    fn capture(
        &mut self,
        at: &Capturing,
        tokens: &mut LineTokens,
        open: &mut Vec<(Rc<Scopes>, usize)>,
        (rule, (start, end)): (&CaptureRule, (usize, usize)),
    ) -> Result<(), Broken> {
        close_until(open, tokens, start);
        match open.last() {
            Some((scopes, _)) => tokens.produce_from(scopes, start),
            None => tokens.produce(at.state, start),
        }
        if let Some(again) = rule.retokenize {
            let pushed = self.retokenizing(at.line, at.state, rule, again, at.captured, start);
            let first = at.first && start == 0;
            self.string(&at.line[..end], first, start, pushed, tokens, Checks::None)?;
            return Ok(());
        }
        if let Some(name) = rule.name.in_line(at.line, at.captured) {
            let around = open.last().map_or(&at.state.contents, |(scopes, _)| scopes);
            let scopes = self.styler.pushed(&Rc::clone(around), Some(&name));
            open.push((scopes, end));
        }
        Ok(())
    }

    /// The state a capture's text is tokenized again in, with rule `again` entered at `start`
    /// under the capture's name and content name; its line ends where the capture does.
    fn retokenizing(
        &mut self,
        line: &str,
        state: &Rc<State>,
        rule: &CaptureRule,
        again: RuleId,
        captured: &Captured,
        start: usize,
    ) -> Rc<State> {
        let name = rule.name.in_line(line, captured);
        let names = self.styler.pushed(&state.contents, name.as_deref());
        let content_name = rule.content_name.in_line(line, captured);
        let contents = self.styler.pushed(&names, content_name.as_deref());
        state.push(Pushed {
            rule: again,
            enter: start as isize,
            anchor: -1,
            captured_eol: false,
            names,
            contents,
        })
    }
}

/// The match whose groups are being scoped: in which line, whether it is the first, and in
/// which state.
struct Capturing<'a> {
    line: &'a str,
    first: bool,
    state: &'a Rc<State>,
    captured: &'a Captured,
}

/// The groups of a match that `captures` scope: each with a rule and a span that holds
/// something, up to the first that starts after the match ends (a look ahead's).
fn scoped<'r>(
    captures: &'r [Option<CaptureRule>],
    captured: &'r Captured,
) -> impl Iterator<Item = (&'r CaptureRule, (usize, usize))> + 'r {
    let (_, whole_end) = captured.whole();
    let count = captures.len().min(captured.count());
    captures
        .iter()
        .take(count)
        .enumerate()
        .filter_map(|(index, rule)| Some((rule.as_ref()?, captured.group(index)??)))
        .filter(|(_, (start, end))| start != end)
        .take_while(move |(_, (start, _))| *start <= whole_end)
}

/// Whether a run of matching checks the while rules it is inside and its time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Checks {
    While,
    None,
}

/// Ends each open capture that ends at or before `at`, innermost first.
fn close_until(open: &mut Vec<(Rc<Scopes>, usize)>, tokens: &mut LineTokens, at: usize) {
    while let Some((scopes, end)) = open.last() {
        if *end > at {
            break;
        }
        tokens.produce_from(scopes, *end);
        open.pop();
    }
}
