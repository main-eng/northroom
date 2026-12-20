//! Where the tokenizer is between lines and within one: the rules it is inside
//! (`StateStackImpl`), each with the scopes its name and its content name put the text in
//! (`AttributedScopeStack`), and what those scopes come to as a token's attributes, the bits
//! vscode-textmate packs them in (`EncodedTokenMetadata`).

use super::rules::RuleId;
use super::theme::{Matching, ScopePath, Style, NOT_SET};
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

/// A token's attributes packed as vscode-textmate packs them: its language, its standard type
/// (comment, string, regular expression, other), its font style and its colours. Two tokens side
/// by side with the same attributes are one.
pub type Attributes = u32;

const LANGUAGE_MASK: u32 = 0xFF;
const TYPE_OFFSET: u32 = 8;
const TYPE_MASK: u32 = 0x300;
const FONT_STYLE_OFFSET: u32 = 11;
const FONT_STYLE_MASK: u32 = 0x7800;
const FOREGROUND_OFFSET: u32 = 15;
const FOREGROUND_MASK: u32 = 0x00FF_8000;
const BACKGROUND_OFFSET: u32 = 24;
const BACKGROUND_MASK: u32 = 0xFF00_0000;

/// A standard type that leaves the type a scope is in.
const TYPE_NOT_SET: u32 = 8;

/// The language every grammar is loaded as, as shiki loads it (`loadGrammarWithConfiguration`
/// with the language 1 and no embedded languages).
pub const LANGUAGE: u32 = 1;

pub fn font_style_of(attributes: Attributes) -> u32 {
    (attributes & FONT_STYLE_MASK) >> FONT_STYLE_OFFSET
}

pub fn foreground_of(attributes: Attributes) -> u32 {
    (attributes & FOREGROUND_MASK) >> FOREGROUND_OFFSET
}

/// `attributes` with each field set that is set: a language that is not 0, a type that is not
/// `TYPE_NOT_SET`, a font style that is not `NOT_SET` and colours that are not 0
/// (`EncodedTokenMetadata.set`).
pub fn with(attributes: Attributes, language: u32, token_type: u32, style: Style) -> Attributes {
    let mut language_now = attributes & LANGUAGE_MASK;
    let mut type_now = (attributes & TYPE_MASK) >> TYPE_OFFSET;
    let mut font_style = font_style_of(attributes);
    let mut foreground = foreground_of(attributes);
    let mut background = (attributes & BACKGROUND_MASK) >> BACKGROUND_OFFSET;
    if language != 0 {
        language_now = language;
    }
    if token_type != TYPE_NOT_SET {
        type_now = token_type;
    }
    if style.font_style != NOT_SET {
        font_style = style.font_style as u32;
    }
    if style.foreground != 0 {
        foreground = style.foreground;
    }
    if style.background != 0 {
        background = style.background;
    }
    language_now
        | type_now << TYPE_OFFSET
        | font_style << FONT_STYLE_OFFSET
        | foreground << FOREGROUND_OFFSET
        | background << BACKGROUND_OFFSET
}

/// What a scope's name says of its standard type: the first of `comment`, `string`, `regex` and
/// `meta.embedded` that stands as a word in it (`/\b(comment|string|regex|meta\.embedded)\b/`).
pub fn type_of_scope(scope: &str) -> u32 {
    const KINDS: [(&str, u32); 4] = [
        ("comment", 1),
        ("string", 2),
        ("regex", 3),
        ("meta.embedded", 0),
    ];
    let bytes = scope.as_bytes();
    let word = |at: usize| {
        bytes
            .get(at)
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    };
    for start in (0..bytes.len()).filter(|&start| start == 0 || !word(start - 1)) {
        let rest = &bytes[start..];
        let found = KINDS
            .iter()
            .find(|(kind, _)| rest.starts_with(kind.as_bytes()) && !word(start + kind.len()));
        if let Some((_, token_type)) = found {
            return *token_type;
        }
    }
    TYPE_NOT_SET
}

/// The scopes a place is in, with the attributes they give its text (`AttributedScopeStack`).
#[derive(Debug)]
pub struct Scopes {
    pub path: Rc<ScopePath>,
    pub attributes: Attributes,
}

/// What a theme gives each scope while a grammar tokenizes: its style, and its standard type,
/// each found once.
pub struct Styler<'a> {
    pub theme: &'a mut Matching,
    types: HashMap<Rc<str>, u32>,
}

impl<'a> Styler<'a> {
    pub fn new(theme: &'a mut Matching) -> Self {
        Self {
            theme,
            types: HashMap::new(),
        }
    }

    fn type_of(&mut self, scope: &Rc<str>) -> u32 {
        *self
            .types
            .entry(Rc::clone(scope))
            .or_insert_with(|| type_of_scope(scope))
    }

    /// `attributes` under the scope `path` ends in (`mergeAttributes`).
    fn merged(&mut self, attributes: Attributes, path: &ScopePath) -> Attributes {
        let token_type = self.type_of(&path.name);
        let style = self.theme.style(path).unwrap_or(Style {
            font_style: NOT_SET,
            foreground: 0,
            background: 0,
        });
        with(attributes, 0, token_type, style)
    }

    /// The scopes of the grammar's own scope `scope`, with the theme's defaults
    /// (`createRootAndLookUpScopeName`).
    pub fn root(&mut self, scope: &str) -> Rc<Scopes> {
        let defaults = self.theme.theme.defaults;
        let attributes = with(0, LANGUAGE, TYPE_NOT_SET, defaults);
        let path = ScopePath::push(None, Rc::from(scope));
        let attributes = self.merged(attributes, &path);
        Rc::new(Scopes { path, attributes })
    }

    /// `scopes` with the scopes `name` says (several, when it holds spaces) inside them, or
    /// `scopes` itself for no name (`pushAttributed`).
    pub fn pushed(&mut self, scopes: &Rc<Scopes>, name: Option<&str>) -> Rc<Scopes> {
        let Some(name) = name else {
            return Rc::clone(scopes);
        };
        let mut at = Rc::clone(scopes);
        for scope in name.split(' ') {
            let path = ScopePath::push(Some(Rc::clone(&at.path)), Rc::from(scope));
            let attributes = self.merged(at.attributes, &path);
            at = Rc::new(Scopes { path, attributes });
        }
        at
    }
}

/// One rule the tokenizer is inside, with those it is inside of.
#[derive(Debug)]
pub struct State {
    pub parent: Option<Rc<State>>,
    pub rule: RuleId,
    /// Where on the line it was entered, and the anchor then: meaningful only on the line being
    /// tokenized, and -1 on every line after.
    enter: Cell<isize>,
    anchor: Cell<isize>,
    /// Its begin matched up to the end of its line.
    pub captured_eol: bool,
    /// Its end, or while, with back-references filled in from what its begin matched.
    pub end_rule: Option<Rc<str>>,
    pub names: Rc<Scopes>,
    pub contents: Rc<Scopes>,
}

impl State {
    pub fn root(rule: RuleId, scopes: Rc<Scopes>) -> Rc<State> {
        Rc::new(State {
            parent: None,
            rule,
            enter: Cell::new(-1),
            anchor: Cell::new(-1),
            captured_eol: false,
            end_rule: None,
            names: Rc::clone(&scopes),
            contents: scopes,
        })
    }

    pub fn enter(&self) -> isize {
        self.enter.get()
    }

    pub fn anchor(&self) -> isize {
        self.anchor.get()
    }

    /// Forgets where on a line each rule was entered, for the next line (`reset`).
    pub fn reset(self: &Rc<State>) {
        let mut at = Some(self);
        while let Some(state) = at {
            state.enter.set(-1);
            state.anchor.set(-1);
            at = state.parent.as_ref();
        }
    }

    pub fn push(self: &Rc<State>, pushed: Pushed) -> Rc<State> {
        Rc::new(State {
            parent: Some(Rc::clone(self)),
            rule: pushed.rule,
            enter: Cell::new(pushed.enter),
            anchor: Cell::new(pushed.anchor),
            captured_eol: pushed.captured_eol,
            end_rule: None,
            names: Rc::clone(&pushed.names),
            contents: pushed.contents,
        })
    }

    /// This state with its content in `contents` instead (`withContentNameScopesList`).
    pub fn with_contents(self: &Rc<State>, contents: Rc<Scopes>) -> Rc<State> {
        if Rc::ptr_eq(&self.contents, &contents) {
            return Rc::clone(self);
        }
        Rc::new(State {
            parent: self.parent.clone(),
            rule: self.rule,
            enter: self.enter.clone(),
            anchor: self.anchor.clone(),
            captured_eol: self.captured_eol,
            end_rule: self.end_rule.clone(),
            names: Rc::clone(&self.names),
            contents,
        })
    }

    /// This state ending at `end_rule` instead (`withEndRule`).
    pub fn with_end_rule(self: &Rc<State>, end_rule: String) -> Rc<State> {
        if self.end_rule.as_deref() == Some(end_rule.as_str()) {
            return Rc::clone(self);
        }
        Rc::new(State {
            parent: self.parent.clone(),
            rule: self.rule,
            enter: self.enter.clone(),
            anchor: self.anchor.clone(),
            captured_eol: self.captured_eol,
            end_rule: Some(Rc::from(end_rule)),
            names: Rc::clone(&self.names),
            contents: Rc::clone(&self.contents),
        })
    }

    /// Whether this state, or one it is inside that was entered where `other` was, is in the
    /// rule `other` is: pushing `other` would go round without end (`hasSameRuleAs`).
    pub fn has_same_rule_as(self: &Rc<State>, other: &State) -> bool {
        let mut at = Some(self);
        while let Some(state) = at.filter(|state| state.enter() == other.enter()) {
            if state.rule == other.rule {
                return true;
            }
            at = state.parent.as_ref();
        }
        false
    }
}

/// What a rule pushed onto the state is entered with.
pub struct Pushed {
    pub rule: RuleId,
    pub enter: isize,
    pub anchor: isize,
    pub captured_eol: bool,
    pub names: Rc<Scopes>,
    pub contents: Rc<Scopes>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scope_has_the_standard_type_its_name_says_as_a_word() {
        assert_eq!(type_of_scope("string.quoted.double.ts"), 2);
        assert_eq!(type_of_scope("comment.line.double-slash"), 1);
        assert_eq!(type_of_scope("string.regexp.ts"), 2);
        assert_eq!(
            type_of_scope("constant.character.escape.regexp"),
            TYPE_NOT_SET
        );
        assert_eq!(type_of_scope("meta.embedded.block.html"), 0);
        assert_eq!(type_of_scope("punctuation.definition.string.begin"), 2);
        assert_eq!(type_of_scope("substring"), TYPE_NOT_SET);
        assert_eq!(type_of_scope("keyword.other.regex"), 3);
    }

    #[test]
    fn a_field_set_to_nothing_is_left_as_it_was() {
        let set = with(
            0,
            LANGUAGE,
            2,
            Style {
                font_style: 1,
                foreground: 5,
                background: 2,
            },
        );
        let kept = with(
            set,
            0,
            TYPE_NOT_SET,
            Style {
                font_style: NOT_SET,
                foreground: 0,
                background: 0,
            },
        );
        assert_eq!(kept, set);
        assert_eq!((font_style_of(set), foreground_of(set)), (1, 5));
        let changed = with(
            set,
            0,
            TYPE_NOT_SET,
            Style {
                font_style: 0,
                foreground: 7,
                background: 0,
            },
        );
        assert_eq!((font_style_of(changed), foreground_of(changed)), (0, 7));
    }
}
