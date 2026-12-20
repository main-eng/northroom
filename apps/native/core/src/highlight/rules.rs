//! A grammar compiled for tokenizing, as vscode-textmate's `RuleFactory` compiles it: every rule
//! its root reaches, through includes of its own repository (`#name`), of itself (`$self`), of
//! the grammar that included it (`$base`) and of other grammars (`source.js`,
//! `source.js#expression`), numbered once each. The patterns a rule searches for are put
//! together, and compiled by Oniguruma, only when the tokenizer first asks for them.

use super::raw::{RawGrammar, RawId, RawRule, SELF};
use super::scanner::{Captured, Scanner, Uncompiled};
use super::selector::{parse_selector, Matcher, Priority};
use super::source::{Anchors, Name, Pattern};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A compiled rule's number; numbers start at 1.
pub type RuleId = usize;

/// What a match of a rule's patterns means: one of its rules matched, its end did, or the while
/// of a rule that lasts while a pattern matches each line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meaning {
    Rule(RuleId),
    End,
    While,
}

/// How a capture is scoped, and the rule its text is tokenized again with, if any.
#[derive(Debug)]
pub struct CaptureRule {
    pub name: Name,
    pub content_name: Name,
    pub retokenize: Option<RuleId>,
}

/// Captures by their group's number; a group with no rule is `None`.
pub type CaptureRules = Vec<Option<CaptureRule>>;

/// The rules a rule holds, and whether some it named were not found.
#[derive(Debug, Default)]
pub struct Patterns {
    pub ids: Vec<RuleId>,
    pub missing: bool,
}

#[derive(Debug)]
pub enum Kind {
    Match {
        pattern: Pattern,
        captures: CaptureRules,
    },
    IncludeOnly {
        patterns: Patterns,
    },
    BeginEnd {
        begin: Pattern,
        begin_captures: CaptureRules,
        end: Pattern,
        end_captures: CaptureRules,
        end_last: bool,
        patterns: Patterns,
    },
    BeginWhile {
        begin: Pattern,
        begin_captures: CaptureRules,
        continues: Pattern,
        while_captures: CaptureRules,
        patterns: Patterns,
    },
}

#[derive(Debug)]
pub struct Rule {
    pub name: Name,
    pub content_name: Name,
    pub kind: Kind,
    /// The patterns it searches for, put together and compiled at first use.
    searched: RefCell<Option<List>>,
    /// A begin-while rule's while pattern, alone.
    continued: RefCell<Option<List>>,
}

impl Rule {
    fn new(name: Name, content_name: Name, kind: Kind) -> Self {
        Self {
            name,
            content_name,
            kind,
            searched: RefCell::new(None),
            continued: RefCell::new(None),
        }
    }

    /// The rules it holds, for a rule that holds any.
    fn patterns(&self) -> Option<&Patterns> {
        match &self.kind {
            Kind::Match { .. } => None,
            Kind::IncludeOnly { patterns }
            | Kind::BeginEnd { patterns, .. }
            | Kind::BeginWhile { patterns, .. } => Some(patterns),
        }
    }

    /// An include of it is left out: it holds nothing because everything it named was missing.
    fn is_empty_for_missing(&self) -> bool {
        self.patterns()
            .is_some_and(|patterns| patterns.missing && patterns.ids.is_empty())
    }

    /// The end of a begin-end rule, or the while of a begin-while rule, with its
    /// back-references filled in from what its begin matched in `line`; `None` when it has
    /// none, or the rule is neither.
    pub fn end_filled(&self, line: &str, captured: &Captured) -> Option<String> {
        let end = match &self.kind {
            Kind::BeginEnd { end, .. } => end,
            Kind::BeginWhile { continues, .. } => continues,
            Kind::Match { .. } | Kind::IncludeOnly { .. } => return None,
        };
        end.refers_back.then(|| end.filled(line, captured))
    }
}

/// Patterns searched together, compiled once for each way the anchors may be allowed.
#[derive(Debug)]
struct List {
    items: Vec<(Pattern, Meaning)>,
    anchored: bool,
    compiled: HashMap<Option<Anchors>, Rc<Scanner<Meaning>>>,
}

impl List {
    fn new(items: Vec<(Pattern, Meaning)>) -> Self {
        Self {
            anchored: items.iter().any(|(pattern, _)| pattern.anchored),
            items,
            compiled: HashMap::new(),
        }
    }

    /// Item `index` says `source` instead (`setSource`): what was compiled goes.
    fn set_source(&mut self, index: usize, source: &str) {
        let pattern = &mut self.items[index].0;
        if pattern.source != source {
            *pattern = pattern.saying(source.to_owned());
            self.compiled.clear();
        }
    }

    fn scanner(&mut self, anchors: Anchors) -> Result<Rc<Scanner<Meaning>>, Uncompiled> {
        let key = self.anchored.then_some(anchors);
        if let Some(scanner) = self.compiled.get(&key) {
            return Ok(Rc::clone(scanner));
        }
        let patterns = self
            .items
            .iter()
            .map(|(pattern, meaning)| (pattern.anchored_for(anchors), *meaning))
            .collect();
        let scanner = Rc::new(Scanner::new(patterns)?);
        self.compiled.insert(key, Rc::clone(&scanner));
        Ok(scanner)
    }
}

/// An injection: the scopes it reaches, its rule and its priority.
#[derive(Debug)]
pub struct Injection {
    pub matcher: Matcher,
    pub rule: RuleId,
    pub priority: Priority,
}

/// A grammar's rules, compiled from its root.
#[derive(Debug)]
pub struct Grammar {
    rules: Vec<Option<Rule>>,
    pub root: RuleId,
    pub injections: Vec<Injection>,
}

/// Why a grammar can not tokenize: a rule includes itself with nothing between, or a pattern
/// does not compile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Broken {
    Endless(RuleId),
    Pattern(Uncompiled),
}

impl std::fmt::Display for Broken {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Broken::Endless(rule) => write!(formatter, "rule {rule} includes itself"),
            Broken::Pattern(uncompiled) => uncompiled.fmt(formatter),
        }
    }
}

impl std::error::Error for Broken {}

impl From<Uncompiled> for Broken {
    fn from(uncompiled: Uncompiled) -> Self {
        Broken::Pattern(uncompiled)
    }
}

impl Grammar {
    /// Compiles the grammar for `root` (`scope`), finding the grammars it includes with
    /// `lookup`.
    pub fn compile(
        root: Arc<RawGrammar>,
        lookup: &dyn Fn(&str) -> Option<Arc<RawGrammar>>,
    ) -> Self {
        let mut factory = Factory {
            lookup,
            grammars: Vec::new(),
            external: HashMap::new(),
            ids: HashMap::new(),
            rules: vec![None],
        };
        let root_slot = factory.init(root, None);
        let repository = Rc::clone(&factory.grammars[root_slot].repository);
        let root_rule = factory.compile_rule(RuleRef::new(root_slot, SELF), &repository);
        let injections = factory.injections(root_slot);
        Self {
            rules: factory.rules,
            root: root_rule,
            injections,
        }
    }

    pub fn rule(&self, id: RuleId) -> &Rule {
        self.rules[id].as_ref().expect("every rule is compiled")
    }

    /// What rule `id` searches for, with the anchors `anchors` allows, and a back-referring end
    /// filled in as `end` (`compileAG`).
    pub fn scanner(
        &self,
        id: RuleId,
        end: Option<&str>,
        anchors: Anchors,
    ) -> Result<Rc<Scanner<Meaning>>, Broken> {
        let rule = self.rule(id);
        let mut searched = rule.searched.borrow_mut();
        let list = match &mut *searched {
            Some(list) => list,
            empty @ None => empty.insert(self.list_of(id)?),
        };
        if let Kind::BeginEnd {
            end: own, end_last, ..
        } = &rule.kind
        {
            if own.refers_back {
                let at = if *end_last { list.items.len() - 1 } else { 0 };
                list.set_source(at, end.unwrap_or(&own.source));
            }
        }
        Ok(list.scanner(anchors)?)
    }

    /// The while pattern of begin-while rule `id`, a back-reference filled in as `end`
    /// (`compileWhileAG`); `None` for a rule of another kind.
    pub fn while_scanner(
        &self,
        id: RuleId,
        end: Option<&str>,
        anchors: Anchors,
    ) -> Result<Option<Rc<Scanner<Meaning>>>, Broken> {
        let rule = self.rule(id);
        let Kind::BeginWhile { continues, .. } = &rule.kind else {
            return Ok(None);
        };
        let mut continued = rule.continued.borrow_mut();
        let list =
            continued.get_or_insert_with(|| List::new(vec![(continues.clone(), Meaning::While)]));
        if continues.refers_back {
            list.set_source(0, end.unwrap_or("\u{FFFF}"));
        }
        Ok(Some(list.scanner(anchors)?))
    }

    /// The patterns rule `id` searches for: those of the rules it holds, and its end before them
    /// or, when it asks to be last, after (`_getCachedCompiledPatterns`).
    fn list_of(&self, id: RuleId) -> Result<List, Broken> {
        let rule = self.rule(id);
        let mut items = Vec::new();
        match &rule.kind {
            Kind::Match { .. } => self.collect(id, &mut items, &mut Vec::new())?,
            Kind::IncludeOnly { patterns } | Kind::BeginWhile { patterns, .. } => {
                self.collect_all(&patterns.ids, &mut items, &mut vec![id])?;
            }
            Kind::BeginEnd {
                end,
                end_last,
                patterns,
                ..
            } => {
                self.collect_all(&patterns.ids, &mut items, &mut vec![id])?;
                let end = (end.clone(), Meaning::End);
                if *end_last {
                    items.push(end);
                } else {
                    items.insert(0, end);
                }
            }
        }
        Ok(List::new(items))
    }

    fn collect_all(
        &self,
        ids: &[RuleId],
        into: &mut Vec<(Pattern, Meaning)>,
        path: &mut Vec<RuleId>,
    ) -> Result<(), Broken> {
        for &id in ids {
            self.collect(id, into, path)?;
        }
        Ok(())
    }

    /// The patterns rule `id` adds to a list it is in (`collectPatterns`): its match or begin,
    /// or for patterns alone, theirs. `path` holds the rules on the way, so one that includes
    /// itself is found instead of recursing forever.
    fn collect(
        &self,
        id: RuleId,
        into: &mut Vec<(Pattern, Meaning)>,
        path: &mut Vec<RuleId>,
    ) -> Result<(), Broken> {
        match &self.rule(id).kind {
            Kind::Match { pattern, .. } => into.push((pattern.clone(), Meaning::Rule(id))),
            Kind::BeginEnd { begin, .. } | Kind::BeginWhile { begin, .. } => {
                into.push((begin.clone(), Meaning::Rule(id)));
            }
            Kind::IncludeOnly { patterns } => {
                if path.contains(&id) {
                    return Err(Broken::Endless(id));
                }
                path.push(id);
                self.collect_all(&patterns.ids, into, path)?;
                path.pop();
            }
        }
        Ok(())
    }
}

/// A raw rule of one of the grammars being compiled: which grammar, by its place, and which
/// rule of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RuleRef {
    grammar: usize,
    raw: RawId,
}

impl RuleRef {
    fn new(grammar: usize, raw: RawId) -> Self {
        Self { grammar, raw }
    }
}

/// Names a rule can be included by, and the names of the rule around them.
#[derive(Debug)]
struct Repository {
    names: HashMap<String, RuleRef>,
    outer: Option<Rc<Repository>>,
}

impl Repository {
    fn get(&self, name: &str) -> Option<RuleRef> {
        self.names
            .get(name)
            .copied()
            .or_else(|| self.outer.as_ref()?.get(name))
    }
}

/// A grammar as one being compiled holds it (`initGrammar`): its repository, with `$self` its
/// top-level patterns and `$base` the grammar it was included by, or itself.
struct Held {
    raw: Arc<RawGrammar>,
    repository: Rc<Repository>,
}

/// What an include names (`parseInclude`).
enum Include<'a> {
    Base,
    Own,
    Relative(&'a str),
    Grammar(&'a str),
    GrammarRule(&'a str, &'a str),
}

fn parse_include(include: &str) -> Include<'_> {
    match include {
        "$base" => Include::Base,
        "$self" => Include::Own,
        _ => match include.split_once('#') {
            None => Include::Grammar(include),
            Some(("", rule)) => Include::Relative(rule),
            Some((scope, rule)) => Include::GrammarRule(scope, rule),
        },
    }
}

/// Compiles rules from raw grammars (`RuleFactory`).
struct Factory<'a> {
    lookup: &'a dyn Fn(&str) -> Option<Arc<RawGrammar>>,
    grammars: Vec<Held>,
    /// Grammars included by their scope, by their place (`_includedGrammars`).
    external: HashMap<String, usize>,
    ids: HashMap<RuleRef, RuleId>,
    rules: Vec<Option<Rule>>,
}

impl Factory<'_> {
    /// Holds `raw` as a grammar of its own, with `base` its `$base`, or itself.
    fn init(&mut self, raw: Arc<RawGrammar>, base: Option<RuleRef>) -> usize {
        let slot = self.grammars.len();
        let own = RuleRef::new(slot, SELF);
        let mut names: HashMap<String, RuleRef> = raw
            .repository
            .iter()
            .map(|(name, id)| (name.clone(), RuleRef::new(slot, *id)))
            .collect();
        names.insert("$self".to_owned(), own);
        names.insert("$base".to_owned(), base.unwrap_or(own));
        let repository = Rc::new(Repository { names, outer: None });
        self.grammars.push(Held { raw, repository });
        slot
    }

    fn raw(&self, at: RuleRef) -> &RawRule {
        self.grammars[at.grammar].raw.rule(at.raw)
    }

    /// The grammar of scope `scope`, held once, with `$base` that of `repository`
    /// (`getExternalGrammar`).
    fn external(&mut self, scope: &str, repository: &Repository) -> Option<usize> {
        if let Some(slot) = self.external.get(scope) {
            return Some(*slot);
        }
        let raw = (self.lookup)(scope)?;
        let slot = self.init(raw, repository.get("$base"));
        self.external.insert(scope.to_owned(), slot);
        Some(slot)
    }

    /// The number of the rule `at`, compiling it the first time (`getCompiledRuleId`).
    fn compile_rule(&mut self, at: RuleRef, repository: &Rc<Repository>) -> RuleId {
        if let Some(id) = self.ids.get(&at) {
            return *id;
        }
        let id = self.rules.len();
        self.rules.push(None);
        self.ids.insert(at, id);
        let rule = self.build(at, repository);
        self.rules[id] = Some(rule);
        id
    }

    fn build(&mut self, at: RuleRef, repository: &Rc<Repository>) -> Rule {
        let raw = self.raw(at);
        let name = Name::of(raw.name.as_deref());
        let content_name = Name::of(raw.content_name.as_deref());
        let matches = raw.matches.clone().filter(|text| !text.is_empty());
        if let Some(matches) = matches {
            let captures = raw.captures.clone();
            let captures = self.captures(at.grammar, captures.as_deref(), repository);
            let kind = Kind::Match {
                pattern: Pattern::of(&matches),
                captures,
            };
            return Rule::new(name, Name::default(), kind);
        }
        let Some(begin) = raw.begin.clone() else {
            return self.include_only(at, repository, name, content_name);
        };
        let kind = self.begun(at, &begin, repository);
        Rule::new(name, content_name, kind)
    }

    /// A rule of patterns alone, with its own repository over the one it is in.
    fn include_only(
        &mut self,
        at: RuleRef,
        repository: &Rc<Repository>,
        name: Name,
        content_name: Name,
    ) -> Rule {
        let raw = self.raw(at);
        let repository = match &raw.repository {
            Some(own) => Rc::new(Repository {
                names: own
                    .iter()
                    .map(|(name, id)| (name.clone(), RuleRef::new(at.grammar, *id)))
                    .collect(),
                outer: Some(Rc::clone(repository)),
            }),
            None => Rc::clone(repository),
        };
        let patterns = match (&raw.patterns, &raw.include) {
            (Some(patterns), _) => {
                let patterns: Vec<RawId> = patterns.clone();
                self.patterns(at.grammar, &patterns, &repository)
            }
            (None, Some(include)) => {
                let include = include.clone();
                let found = self.included(&include, &repository);
                let ids: Vec<RuleId> = found.into_iter().filter(|id| self.kept(*id)).collect();
                Patterns {
                    missing: ids.len() != 1,
                    ids,
                }
            }
            (None, None) => Patterns::default(),
        };
        Rule::new(name, content_name, Kind::IncludeOnly { patterns })
    }

    /// A begin-end or begin-while rule.
    fn begun(&mut self, at: RuleRef, begin: &str, repository: &Rc<Repository>) -> Kind {
        let raw = self.raw(at);
        let continues = raw.continues.clone().filter(|text| !text.is_empty());
        let end = raw.end.clone().filter(|text| !text.is_empty());
        let end_last = raw.apply_end_pattern_last;
        let begin_captures = raw.begin_captures.clone().or_else(|| raw.captures.clone());
        let end_captures = raw.end_captures.clone().or_else(|| raw.captures.clone());
        let while_captures = raw.while_captures.clone().or_else(|| raw.captures.clone());
        let patterns: Vec<RawId> = raw.patterns.clone().unwrap_or_default();
        let begin_captures = self.captures(at.grammar, begin_captures.as_deref(), repository);
        if let Some(continues) = continues {
            let while_captures = self.captures(at.grammar, while_captures.as_deref(), repository);
            let patterns = self.patterns(at.grammar, &patterns, repository);
            return Kind::BeginWhile {
                begin: Pattern::of(begin),
                begin_captures,
                continues: Pattern::of(&continues),
                while_captures,
                patterns,
            };
        }
        let end_captures = self.captures(at.grammar, end_captures.as_deref(), repository);
        let patterns = self.patterns(at.grammar, &patterns, repository);
        Kind::BeginEnd {
            begin: Pattern::of(begin),
            begin_captures,
            end: Pattern::of(end.as_deref().unwrap_or("\u{FFFF}")),
            end_captures,
            end_last,
            patterns,
        }
    }

    /// A rule's captures by group (`_compileCaptures`).
    fn captures(
        &mut self,
        grammar: usize,
        captures: Option<&[(String, RawId)]>,
        repository: &Rc<Repository>,
    ) -> CaptureRules {
        let Some(captures) = captures else {
            return Vec::new();
        };
        let numbered: Vec<(usize, RawId)> = captures
            .iter()
            .filter_map(|(number, id)| Some((number.parse().ok()?, *id)))
            .collect();
        let most = numbered
            .iter()
            .map(|(number, _)| *number)
            .max()
            .unwrap_or(0);
        let mut rules: CaptureRules = (0..=most).map(|_| None).collect();
        for (number, id) in numbered {
            let at = RuleRef::new(grammar, id);
            let retokenize = self
                .raw(at)
                .patterns
                .is_some()
                .then(|| self.compile_rule(at, repository));
            let raw = self.raw(at);
            rules[number] = Some(CaptureRule {
                name: Name::of(raw.name.as_deref()),
                content_name: Name::of(raw.content_name.as_deref()),
                retokenize,
            });
        }
        rules
    }

    /// The rules `patterns` name, each compiled, with those that hold nothing for want of what
    /// they named left out (`_compilePatterns`).
    fn patterns(
        &mut self,
        grammar: usize,
        patterns: &[RawId],
        repository: &Rc<Repository>,
    ) -> Patterns {
        let mut ids = Vec::new();
        for id in patterns {
            let at = RuleRef::new(grammar, *id);
            let found = match self.raw(at).include.clone() {
                Some(include) => self.included(&include, repository),
                None => Some(self.compile_rule(at, repository)),
            };
            ids.extend(found.filter(|id| self.kept(*id)));
        }
        Patterns {
            missing: ids.len() != patterns.len(),
            ids,
        }
    }

    /// Whether an include of rule `id` is kept: not when it holds nothing because everything it
    /// named was missing. A rule still being compiled is kept.
    fn kept(&self, id: RuleId) -> bool {
        self.rules[id]
            .as_ref()
            .is_none_or(|rule| !rule.is_empty_for_missing())
    }

    /// The rule `include` names from `repository`, compiled; `None` when it names none.
    fn included(&mut self, include: &str, repository: &Rc<Repository>) -> Option<RuleId> {
        match parse_include(include) {
            Include::Base => repository
                .get("$base")
                .map(|at| self.compile_rule(at, repository)),
            Include::Own => repository
                .get("$self")
                .map(|at| self.compile_rule(at, repository)),
            Include::Relative(name) => repository
                .get(name)
                .map(|at| self.compile_rule(at, repository)),
            Include::Grammar(scope) => {
                let slot = self.external(scope, repository)?;
                let theirs = Rc::clone(&self.grammars[slot].repository);
                let own = theirs.get("$self")?;
                Some(self.compile_rule(own, &theirs))
            }
            Include::GrammarRule(scope, name) => {
                let slot = self.external(scope, repository)?;
                let theirs = Rc::clone(&self.grammars[slot].repository);
                let named = theirs.names.get(name).copied()?;
                Some(self.compile_rule(named, &theirs))
            }
        }
    }

    /// The root grammar's injections, each selector's matchers in the order of their priority
    /// (`_collectInjections`).
    fn injections(&mut self, root: usize) -> Vec<Injection> {
        let raw = Arc::clone(&self.grammars[root].raw);
        let repository = Rc::clone(&self.grammars[root].repository);
        let mut injections = Vec::new();
        for (selector, id) in &raw.injections {
            let rule = self.compile_rule(RuleRef::new(root, *id), &repository);
            for (matcher, priority) in parse_selector(selector) {
                injections.push(Injection {
                    matcher,
                    rule,
                    priority,
                });
            }
        }
        injections.sort_by_key(|injection| injection.priority);
        injections
    }
}
