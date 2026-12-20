//! A TextMate grammar as shiki ships it (`core/assets/generated/syntax`), read into an arena of
//! rules. Each rule's place in the arena is its identity, which vscode-textmate keeps on the
//! rule's own object: a rule reached by two includes is compiled once.

use serde::de::{Deserializer, MapAccess, Visitor};
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt;

/// A rule's place in its grammar's arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RawId(pub u32);

/// The rule every grammar has at its start, made from its top-level patterns and named for its
/// scope (`$self`, as vscode-textmate's `initGrammar` makes it).
pub const SELF: RawId = RawId(0);

/// One rule of a grammar: a match, a begin and end or while, an include, or patterns alone.
#[derive(Debug, Default)]
pub struct RawRule {
    pub name: Option<String>,
    pub content_name: Option<String>,
    pub matches: Option<String>,
    pub begin: Option<String>,
    pub end: Option<String>,
    pub continues: Option<String>,
    pub captures: Option<Captures>,
    pub begin_captures: Option<Captures>,
    pub end_captures: Option<Captures>,
    pub while_captures: Option<Captures>,
    pub patterns: Option<Vec<RawId>>,
    pub include: Option<String>,
    pub repository: Option<HashMap<String, RawId>>,
    pub apply_end_pattern_last: bool,
}

/// A rule's captures, each by its number as written (`"1"`).
pub type Captures = Vec<(String, RawId)>;

/// A grammar: its rules, the names its repository gives them, and what it injects.
#[derive(Debug)]
pub struct RawGrammar {
    pub scope_name: String,
    pub rules: Vec<RawRule>,
    pub repository: HashMap<String, RawId>,
    /// The rules it injects into its own scopes, each under its selector, in the order written.
    pub injections: Vec<(String, RawId)>,
}

impl RawGrammar {
    pub fn rule(&self, id: RawId) -> &RawRule {
        &self.rules[id.0 as usize]
    }
}

/// Why a grammar could not be read: its JSON is not a grammar's.
#[derive(Debug)]
pub struct Unreadable(serde_json::Error);

impl fmt::Display for Unreadable {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "a grammar that is not one: {}", self.0)
    }
}

impl std::error::Error for Unreadable {}

/// Reads a grammar from its JSON.
pub fn parse_grammar(json: &str) -> Result<RawGrammar, Unreadable> {
    let read: GrammarJson = serde_json::from_str(json).map_err(Unreadable)?;
    let mut arena = Arena::default();
    let self_rule = arena.reserve();
    let patterns = arena.put_all(read.patterns.unwrap_or_default());
    arena.rules[self_rule.0 as usize] = RawRule {
        name: Some(read.scope_name.clone()),
        patterns: Some(patterns),
        ..RawRule::default()
    };
    let repository = arena.put_named(read.repository.map(|map| map.0).unwrap_or_default());
    let injections = read.injections.map(|map| map.0).unwrap_or_default();
    let injections = injections
        .into_iter()
        .map(|(selector, rule)| (selector, arena.put(rule)))
        .collect();
    Ok(RawGrammar {
        scope_name: read.scope_name,
        rules: arena.rules,
        repository: repository.into_iter().collect(),
        injections,
    })
}

/// The rules as they are put in the arena.
#[derive(Default)]
struct Arena {
    rules: Vec<RawRule>,
}

impl Arena {
    fn reserve(&mut self) -> RawId {
        self.rules.push(RawRule::default());
        RawId(self.rules.len() as u32 - 1)
    }

    fn put(&mut self, read: RuleJson) -> RawId {
        let id = self.reserve();
        let rule = RawRule {
            name: read.name,
            content_name: read.content_name,
            matches: read.matches,
            begin: read.begin,
            end: read.end,
            continues: read.continues,
            captures: read.captures.map(|map| self.put_named(map.0)),
            begin_captures: read.begin_captures.map(|map| self.put_named(map.0)),
            end_captures: read.end_captures.map(|map| self.put_named(map.0)),
            while_captures: read.while_captures.map(|map| self.put_named(map.0)),
            patterns: read.patterns.map(|patterns| self.put_all(patterns)),
            include: read.include,
            repository: read
                .repository
                .map(|map| self.put_named(map.0).into_iter().collect()),
            apply_end_pattern_last: read
                .apply_end_pattern_last
                .is_some_and(|value| truthy(&value)),
        };
        self.rules[id.0 as usize] = rule;
        id
    }

    fn put_all(&mut self, rules: Vec<RuleJson>) -> Vec<RawId> {
        rules.into_iter().map(|rule| self.put(rule)).collect()
    }

    fn put_named(&mut self, rules: Vec<(String, RuleJson)>) -> Vec<(String, RawId)> {
        rules
            .into_iter()
            .map(|(name, rule)| (name, self.put(rule)))
            .collect()
    }
}

/// Whether JavaScript takes `value` for true, as vscode-textmate reads `applyEndPatternLast`
/// (grammars write it as `1`).
fn truthy(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(value) => *value,
        serde_json::Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        serde_json::Value::String(text) => !text.is_empty(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GrammarJson {
    scope_name: String,
    patterns: Option<Vec<RuleJson>>,
    repository: Option<Ordered<RuleJson>>,
    injections: Option<Ordered<RuleJson>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuleJson {
    name: Option<String>,
    content_name: Option<String>,
    #[serde(rename = "match")]
    matches: Option<String>,
    begin: Option<String>,
    end: Option<String>,
    #[serde(rename = "while")]
    continues: Option<String>,
    captures: Option<Ordered<RuleJson>>,
    begin_captures: Option<Ordered<RuleJson>>,
    end_captures: Option<Ordered<RuleJson>>,
    while_captures: Option<Ordered<RuleJson>>,
    patterns: Option<Vec<RuleJson>>,
    include: Option<String>,
    repository: Option<Ordered<RuleJson>>,
    apply_end_pattern_last: Option<serde_json::Value>,
}

/// A JSON object's entries in the order written, as JavaScript iterates them.
struct Ordered<T>(Vec<(String, T)>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Ordered<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries<T>(std::marker::PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
            type Value = Ordered<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    entries.push(entry);
                }
                Ok(Ordered(entries))
            }
        }

        deserializer.deserialize_map(Entries(std::marker::PhantomData))
    }
}
