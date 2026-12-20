//! A VS Code colour theme as shiki gives it to vscode-textmate: its rules for scopes read into a
//! tree by the parts of a scope's name, and the style a scope takes found in it (`Theme.match`).
//! Colours are numbered as vscode-textmate numbers them, in the order the rules name them.

use serde::Deserialize;
use std::collections::HashMap;
use std::rc::Rc;

/// A font style vscode-textmate keeps as bits; `NOT_SET` leaves the style a scope is in.
pub const NOT_SET: i32 = -1;
pub const ITALIC: i32 = 1;
pub const BOLD: i32 = 2;
pub const UNDERLINE: i32 = 4;
pub const STRIKETHROUGH: i32 = 8;

/// A colour's number in the theme's map; 0 leaves the colour a scope is in.
pub type ColorId = u32;

/// What a scope sets: its font style and colours, each `NOT_SET` or 0 where it sets none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub font_style: i32,
    pub foreground: ColorId,
    pub background: ColorId,
}

/// A theme, read.
#[derive(Debug)]
pub struct Theme {
    /// Each colour by its number, as written in upper case (`#E6EDF3`); number 0 is none.
    colors: Vec<String>,
    /// The style text takes where no rule says otherwise.
    pub defaults: Style,
    /// The theme's text colour (`fg`, as shiki finds it).
    pub foreground: String,
    root: Trie,
}

impl Theme {
    /// Colour `id` as written, in upper case.
    pub fn color(&self, id: ColorId) -> Option<&str> {
        self.colors
            .get(id as usize)
            .map(String::as_str)
            .filter(|color| !color.is_empty())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThemeJson {
    #[serde(rename = "type")]
    kind: Option<String>,
    /// The editor's colours, some of them lists, of which only the text and ground are read.
    colors: Option<HashMap<String, serde_json::Value>>,
    token_colors: Option<Vec<SettingJson>>,
    settings: Option<Vec<SettingJson>>,
    fg: Option<String>,
    bg: Option<String>,
}

#[derive(Clone, Deserialize)]
struct SettingJson {
    name: Option<String>,
    scope: Option<Scope>,
    settings: Option<SettingsJson>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Scope {
    One(String),
    Many(Vec<String>),
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsJson {
    font_style: Option<String>,
    foreground: Option<String>,
    background: Option<String>,
}

/// Why a theme could not be read: its JSON is not a theme's.
#[derive(Debug)]
pub struct Unreadable(serde_json::Error);

impl std::fmt::Display for Unreadable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(formatter, "a theme that is not one: {}", self.0)
    }
}

impl std::error::Error for Unreadable {}

/// VS Code's text and ground when a theme names neither.
const FALLBACK_DARK: (&str, &str) = ("#bbbbbb", "#1e1e1e");
const FALLBACK_LIGHT: (&str, &str) = ("#333333", "#fffffe");

/// Reads a theme from its JSON, as shiki's `normalizeTheme` and vscode-textmate's
/// `Theme.createFromRawTheme` do.
pub fn parse_theme(json: &str) -> Result<Theme, Unreadable> {
    let read: ThemeJson = serde_json::from_str(json).map_err(Unreadable)?;
    let mut settings = read
        .settings
        .clone()
        .or(read.token_colors.clone())
        .unwrap_or_default();
    let (foreground, background) = text_and_ground(&read, &settings);
    let has_global = settings
        .first()
        .is_some_and(|first| first.settings.is_some() && first.scope.is_none());
    if !has_global {
        let global = SettingsJson {
            foreground: Some(foreground.clone()),
            background: Some(background),
            font_style: None,
        };
        settings.insert(
            0,
            SettingJson {
                name: None,
                scope: None,
                settings: Some(global),
            },
        );
    }
    let mut rules = parsed_rules(&settings);
    Ok(resolved(&mut rules, foreground))
}

/// The theme's text and ground: from its rule with neither name nor scope, else its editor's
/// colours, else VS Code's.
fn text_and_ground(read: &ThemeJson, settings: &[SettingJson]) -> (String, String) {
    if let (Some(fg), Some(bg)) = (&read.fg, &read.bg) {
        return (fg.clone(), bg.clone());
    }
    let global = settings
        .iter()
        .find(|setting| setting.name.is_none() && setting.scope.is_none());
    let global = global
        .and_then(|setting| setting.settings.clone())
        .unwrap_or_default();
    let editor = |key: &str| {
        let colors = read.colors.as_ref()?;
        colors.get(key)?.as_str().map(str::to_owned)
    };
    let light = read.kind.as_deref() == Some("light");
    let (fallback_fg, fallback_bg) = if light { FALLBACK_LIGHT } else { FALLBACK_DARK };
    let fg = global.foreground.or_else(|| read.fg.clone());
    let bg = global.background.or_else(|| read.bg.clone());
    let fg = fg.or_else(|| editor("editor.foreground"));
    let bg = bg.or_else(|| editor("editor.background"));
    (
        fg.unwrap_or_else(|| fallback_fg.to_owned()),
        bg.unwrap_or_else(|| fallback_bg.to_owned()),
    )
}

/// One scope's rule, as `parseTheme` reads it.
#[derive(Clone, Debug)]
struct Parsed {
    scope: String,
    parents: Option<Vec<String>>,
    index: usize,
    font_style: i32,
    foreground: Option<String>,
    background: Option<String>,
}

fn parsed_rules(settings: &[SettingJson]) -> Vec<Parsed> {
    let mut rules = Vec::new();
    for (index, entry) in settings.iter().enumerate() {
        let Some(style) = &entry.settings else {
            continue;
        };
        let scopes: Vec<String> = match &entry.scope {
            Some(Scope::One(scope)) => scope
                .trim_matches(',')
                .split(',')
                .map(str::to_owned)
                .collect(),
            Some(Scope::Many(scopes)) => scopes.clone(),
            None => vec![String::new()],
        };
        let font_style = style.font_style.as_deref().map_or(NOT_SET, font_style_of);
        let foreground = style.foreground.clone().filter(|color| is_hex_color(color));
        let background = style.background.clone().filter(|color| is_hex_color(color));
        for scope in scopes {
            let mut segments: Vec<String> = scope.trim().split(' ').map(str::to_owned).collect();
            let scope = segments.pop().unwrap_or_default();
            let parents = (!segments.is_empty()).then(|| segments.into_iter().rev().collect());
            rules.push(Parsed {
                scope,
                parents,
                index,
                font_style,
                foreground: foreground.clone(),
                background: background.clone(),
            });
        }
    }
    rules
}

/// A font style as a theme writes it (`"italic bold"`) as bits.
fn font_style_of(written: &str) -> i32 {
    written.split(' ').fold(0, |style, word| {
        style
            | match word {
                "italic" => ITALIC,
                "bold" => BOLD,
                "underline" => UNDERLINE,
                "strikethrough" => STRIKETHROUGH,
                _ => 0,
            }
    })
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (`isValidHexColor`).
fn is_hex_color(color: &str) -> bool {
    color.strip_prefix('#').is_some_and(|digits| {
        matches!(digits.len(), 3 | 4 | 6 | 8) && digits.bytes().all(|byte| byte.is_ascii_hexdigit())
    })
}

/// Orders two lists of parent scopes as `strArrCmp` does: by length, then scope by scope.
fn compare_parents(a: &Option<Vec<String>>, b: &Option<Vec<String>>) -> std::cmp::Ordering {
    match (a, b) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(a), Some(b)) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
    }
}

/// The colour map vscode-textmate builds as it reads a theme: colours numbered from 1 in the
/// order they are first named, in upper case.
#[derive(Default)]
struct Colors {
    ids: HashMap<String, ColorId>,
    colors: Vec<String>,
}

impl Colors {
    fn id(&mut self, color: Option<&str>) -> ColorId {
        let Some(color) = color else {
            return 0;
        };
        let color = color.to_uppercase();
        if let Some(id) = self.ids.get(&color) {
            return *id;
        }
        if self.colors.is_empty() {
            self.colors.push(String::new());
        }
        self.colors.push(color.clone());
        let id = self.colors.len() as ColorId - 1;
        self.ids.insert(color, id);
        id
    }
}

/// `resolveParsedThemeRules`: the rules sorted, those for every scope taken as the defaults, and
/// the rest put in the tree.
fn resolved(rules: &mut Vec<Parsed>, foreground: String) -> Theme {
    rules.sort_by(|a, b| {
        a.scope
            .cmp(&b.scope)
            .then_with(|| compare_parents(&a.parents, &b.parents))
            .then(a.index.cmp(&b.index))
    });
    let (mut font_style, mut default_fg, mut default_bg) =
        (0, "#000000".to_owned(), "#ffffff".to_owned());
    let defaults_end = rules
        .iter()
        .take_while(|rule| rule.scope.is_empty())
        .count();
    for rule in rules.drain(..defaults_end) {
        if rule.font_style != NOT_SET {
            font_style = rule.font_style;
        }
        default_fg = rule.foreground.unwrap_or(default_fg);
        default_bg = rule.background.unwrap_or(default_bg);
    }
    let mut colors = Colors::default();
    let defaults = Style {
        font_style,
        foreground: colors.id(Some(&default_fg)),
        background: colors.id(Some(&default_bg)),
    };
    let mut root = Trie::new(TrieRule::new(0, None, NOT_SET, 0, 0), Vec::new());
    for rule in rules.iter() {
        let style = Style {
            font_style: rule.font_style,
            foreground: colors.id(rule.foreground.as_deref()),
            background: colors.id(rule.background.as_deref()),
        };
        root.insert(0, &rule.scope, rule.parents.as_deref(), style);
    }
    Theme {
        colors: colors.colors,
        defaults,
        foreground,
        root,
    }
}

/// A rule in the tree: how deep its scope is, the parent scopes it asks for, and its style.
#[derive(Clone, Debug)]
pub struct TrieRule {
    depth: usize,
    parents: Rc<[String]>,
    style: Style,
}

impl TrieRule {
    fn new(
        depth: usize,
        parents: Option<&[String]>,
        font_style: i32,
        foreground: ColorId,
        background: ColorId,
    ) -> Self {
        Self {
            depth,
            parents: parents.map_or_else(|| Rc::from([]), Rc::from),
            style: Style {
                font_style,
                foreground,
                background,
            },
        }
    }

    /// Takes `style` over this rule's where it sets something (`acceptOverwrite`).
    fn overwrite(&mut self, depth: usize, style: Style) {
        self.depth = self.depth.max(depth);
        if style.font_style != NOT_SET {
            self.style.font_style = style.font_style;
        }
        if style.foreground != 0 {
            self.style.foreground = style.foreground;
        }
        if style.background != 0 {
            self.style.background = style.background;
        }
    }
}

/// The tree of rules by the parts of a scope's name (`ThemeTrieElement`).
#[derive(Clone, Debug)]
struct Trie {
    main: TrieRule,
    with_parents: Vec<TrieRule>,
    children: HashMap<String, Trie>,
}

impl Trie {
    fn new(main: TrieRule, with_parents: Vec<TrieRule>) -> Self {
        Self {
            main,
            with_parents,
            children: HashMap::new(),
        }
    }

    /// The rules for `scope`, the most specific first (`match`).
    fn rules_for(&self, scope: &str) -> Vec<TrieRule> {
        if !scope.is_empty() {
            let (head, tail) = scope.split_once('.').unwrap_or((scope, ""));
            if let Some(child) = self.children.get(head) {
                return child.rules_for(tail);
            }
        }
        let mut rules = self.with_parents.clone();
        rules.push(self.main.clone());
        rules.sort_by(by_specificity);
        rules
    }

    fn insert(&mut self, depth: usize, scope: &str, parents: Option<&[String]>, style: Style) {
        if scope.is_empty() {
            self.insert_here(depth, parents, style);
            return;
        }
        let (head, tail) = scope.split_once('.').unwrap_or((scope, ""));
        let (main, with_parents) = (&self.main, &self.with_parents);
        let child = self
            .children
            .entry(head.to_owned())
            .or_insert_with(|| Trie::new(main.clone(), with_parents.clone()));
        child.insert(depth + 1, tail, parents, style);
    }

    fn insert_here(&mut self, depth: usize, parents: Option<&[String]>, mut style: Style) {
        let Some(parents) = parents else {
            self.main.overwrite(depth, style);
            return;
        };
        if let Some(rule) = self
            .with_parents
            .iter_mut()
            .find(|rule| *rule.parents == *parents)
        {
            rule.overwrite(depth, style);
            return;
        }
        if style.font_style == NOT_SET {
            style.font_style = self.main.style.font_style;
        }
        if style.foreground == 0 {
            style.foreground = self.main.style.foreground;
        }
        if style.background == 0 {
            style.background = self.main.style.background;
        }
        let rule = TrieRule::new(
            depth,
            Some(parents),
            style.font_style,
            style.foreground,
            style.background,
        );
        self.with_parents.push(rule);
    }
}

/// The more specific rule first (`_cmpBySpecificity`): the deeper scope, then the longer parent
/// scopes, one by one, then the more of them.
fn by_specificity(a: &TrieRule, b: &TrieRule) -> std::cmp::Ordering {
    if a.depth != b.depth {
        return b.depth.cmp(&a.depth);
    }
    let (mut at_a, mut at_b) = (0, 0);
    loop {
        if a.parents.get(at_a).is_some_and(|scope| scope == ">") {
            at_a += 1;
        }
        if b.parents.get(at_b).is_some_and(|scope| scope == ">") {
            at_b += 1;
        }
        let (Some(scope_a), Some(scope_b)) = (a.parents.get(at_a), b.parents.get(at_b)) else {
            break;
        };
        let longer = scope_b.len().cmp(&scope_a.len());
        if longer.is_ne() {
            return longer;
        }
        at_a += 1;
        at_b += 1;
    }
    b.parents.len().cmp(&a.parents.len())
}

/// A scope path, innermost last: each scope with the path it is under.
#[derive(Debug)]
pub struct ScopePath {
    pub parent: Option<Rc<ScopePath>>,
    pub name: Rc<str>,
}

impl ScopePath {
    pub fn push(parent: Option<Rc<ScopePath>>, name: Rc<str>) -> Rc<ScopePath> {
        Rc::new(ScopePath { parent, name })
    }

    /// Every scope, outermost first.
    pub fn names(&self) -> Vec<Rc<str>> {
        let mut names = vec![Rc::clone(&self.name)];
        let mut at = self.parent.as_deref();
        while let Some(path) = at {
            names.push(Rc::clone(&path.name));
            at = path.parent.as_deref();
        }
        names.reverse();
        names
    }
}

/// The theme with what it found for each scope kept, as vscode-textmate keeps it.
pub struct Matching {
    pub theme: Rc<Theme>,
    found: HashMap<Rc<str>, Vec<TrieRule>>,
}

impl Matching {
    pub fn new(theme: Rc<Theme>) -> Self {
        Self {
            theme,
            found: HashMap::new(),
        }
    }

    /// The style the innermost scope of `path` takes under the scopes it is in, or `None` when
    /// no rule's parent scopes are those it is in (`Theme.match`).
    pub fn style(&mut self, path: &ScopePath) -> Option<Style> {
        let theme = &self.theme;
        let rules = self
            .found
            .entry(Rc::clone(&path.name))
            .or_insert_with(|| theme.root.rules_for(&path.name));
        let rule = rules
            .iter()
            .find(|rule| parents_match(path.parent.as_deref(), &rule.parents))?;
        Some(rule.style)
    }
}

/// Whether the scopes `path` is in hold `parents`, innermost first, a `>` asking for the very
/// next one (`_scopePathMatchesParentScopes`).
fn parents_match(mut path: Option<&ScopePath>, parents: &[String]) -> bool {
    let mut index = 0;
    while index < parents.len() {
        let next = parents[index] == ">";
        index += usize::from(next);
        let Some(pattern) = parents.get(index) else {
            return false;
        };
        let Some(found) = scope_at_or_above(path, pattern, next) else {
            return false;
        };
        path = found.parent.as_deref();
        index += 1;
    }
    true
}

/// The nearest of `path` and the scopes it is in that `pattern` names, or `path` alone when
/// it must be the very `next`.
fn scope_at_or_above<'a>(
    mut path: Option<&'a ScopePath>,
    pattern: &str,
    next: bool,
) -> Option<&'a ScopePath> {
    while let Some(at) = path {
        if scope_matches(&at.name, pattern) {
            return Some(at);
        }
        if next {
            return None;
        }
        path = at.parent.as_deref();
    }
    None
}

fn scope_matches(scope: &str, pattern: &str) -> bool {
    scope == pattern
        || (scope.starts_with(pattern) && scope.as_bytes().get(pattern.len()) == Some(&b'.'))
}
