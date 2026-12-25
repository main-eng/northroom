//! Syntax colours for source files and for the code blocks of pages and conversations: shiki's
//! own grammars and GitHub's themes (`core/assets/generated/syntax`, written by
//! `scripts/syntax/grammars.ts`), run by the core itself on every system.
//!
//! The tokenizer is vscode-textmate's, the one shiki runs, written again here (`tokenize`,
//! `rules`, `stack`, `theme`), and its patterns are matched by Oniguruma, the engine shiki compiles
//! to WebAssembly (`scanner`), so a file is coloured here as shiki colours it: the colours shiki
//! answered in JavaScriptCore are the tests' (`highlight_fixtures.json`, `recorded.json`). The dark
//! look is github-dark-default and the light look github-light-default, as GitHub pairs them; a
//! colour is then moved, by its lightness alone, until it reads on the ground it is drawn on
//! (`on_ground`), as a terminal's colours are (ADR-0027).
//!
//! Each thread compiles the grammars it colours with once, as it first needs them; the grammars'
//! JSON is read once for all of them.

pub mod blocks;
mod raw;
mod rules;
mod scanner;
mod selector;
mod source;
mod stack;
mod theme;
mod tokenize;

#[cfg(test)]
mod tests;

use crate::Relock;
use raw::RawGrammar;
use rules::Grammar;
use stack::Styler;
use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use theme::{Matching, Theme, BOLD, ITALIC, STRIKETHROUGH, UNDERLINE};

/// Text longer than this stays plain. Counted in UTF-16 units, as shiki counts a string.
const LIMIT_UTF16_UNITS: usize = 100_000;

/// The contrast a colour is moved to on its ground, as text is (WCAG's 4.5:1).
const READABLE_RATIO: f64 = 4.5;

/// Each grammar: the language a file or code block names it by, its scope, and its JSON.
const GRAMMARS: [(&str, &str, &str); 14] = [
    (
        "javascript",
        "source.js",
        include_str!("../assets/generated/syntax/javascript.json"),
    ),
    (
        "typescript",
        "source.ts",
        include_str!("../assets/generated/syntax/typescript.json"),
    ),
    (
        "json",
        "source.json",
        include_str!("../assets/generated/syntax/json.json"),
    ),
    (
        "bash",
        "source.shell",
        include_str!("../assets/generated/syntax/shellscript.json"),
    ),
    (
        "css",
        "source.css",
        include_str!("../assets/generated/syntax/css.json"),
    ),
    (
        "html",
        "text.html.basic",
        include_str!("../assets/generated/syntax/html.json"),
    ),
    (
        "python",
        "source.python",
        include_str!("../assets/generated/syntax/python.json"),
    ),
    (
        "rust",
        "source.rust",
        include_str!("../assets/generated/syntax/rust.json"),
    ),
    (
        "go",
        "source.go",
        include_str!("../assets/generated/syntax/go.json"),
    ),
    (
        "yaml",
        "source.yaml",
        include_str!("../assets/generated/syntax/yaml.json"),
    ),
    (
        "markdown",
        "text.html.markdown",
        include_str!("../assets/generated/syntax/markdown.json"),
    ),
    (
        "sql",
        "source.sql",
        include_str!("../assets/generated/syntax/sql.json"),
    ),
    (
        "tsx",
        "source.tsx",
        include_str!("../assets/generated/syntax/tsx.json"),
    ),
    (
        "jsx",
        "source.js.jsx",
        include_str!("../assets/generated/syntax/jsx.json"),
    ),
];

/// Other names a file's extension or a code block gives a grammar: shiki's, and a few more.
const ALIASES: [(&str, &str); 17] = [
    ("js", "javascript"),
    ("mjs", "javascript"),
    ("cjs", "javascript"),
    ("ts", "typescript"),
    ("mts", "typescript"),
    ("cts", "typescript"),
    ("sh", "bash"),
    ("shell", "bash"),
    ("shellscript", "bash"),
    ("zsh", "bash"),
    ("console", "bash"),
    ("py", "python"),
    ("rs", "rust"),
    ("yml", "yaml"),
    ("md", "markdown"),
    ("jsonc", "json"),
    ("golang", "go"),
];

/// The grammar for `name`, a file's extension (`list::name_extension`) or the language a code
/// block names, ignoring case and surrounding spaces. `None` when there is no grammar for it.
pub fn language(name: &str) -> Option<&'static str> {
    let lower = name.trim().to_lowercase();
    let name = ALIASES
        .iter()
        .find(|(alias, _)| *alias == lower)
        .map_or(lower.as_str(), |(_, name)| name);
    GRAMMARS
        .iter()
        .map(|(language, _, _)| *language)
        .find(|language| *language == name)
}

/// The first word of what a code block's fence names (`rust,ignore`, `ts twoslash`), which says
/// its language: the same on every system and for every device a page or a conversation is
/// shown on.
pub fn fence_word(named: &str) -> &str {
    named
        .trim()
        .split([' ', '\t', ',', '{'])
        .next()
        .unwrap_or_default()
}

/// The grammar for a code block whose fence names `named`, by its first word (`fence_word`).
pub fn fence_language(named: &str) -> Option<&'static str> {
    language(fence_word(named))
}

/// Which of the two themes colours: GitHub's dark one, or its light one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    Dark,
    Light,
}

impl Look {
    fn json(self) -> &'static str {
        match self {
            Look::Dark => include_str!("../assets/generated/syntax/github-dark-default.json"),
            Look::Light => include_str!("../assets/generated/syntax/github-light-default.json"),
        }
    }
}

/// How code is coloured in a theme: the look, and the ground a code block is drawn on, which
/// each colour is moved to read on (`on_ground`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Palette {
    pub look: Look,
    pub ground: [u8; 3],
}

impl Palette {
    /// The palette of code blocks in `theme`: its mode's look, on its muted ground, which a
    /// code block is filled with.
    pub fn of(theme: &crate::theme::Theme) -> Self {
        let look = match theme.mode {
            crate::theme::Mode::Dark => Look::Dark,
            crate::theme::Mode::Light => Look::Light,
        };
        let (ground, _) = theme.token(crate::theme::Token::Muted);
        Self {
            look,
            ground: crate::theme::oklch_to_srgb8(ground),
        }
    }

    /// `color` as drawn on this palette's ground, as `#rrggbb` (`on_ground`).
    pub fn shown(self, color: Rgba) -> &'static str {
        hex(on_ground(color, self.ground))
    }
}

/// `rgb` written `#rrggbb`, made once for each colour and kept for the app's run, as the
/// colours a mark is drawn in are named for as long as the mark is drawn. The colours of code
/// on a ground are a few dozen for each theme.
fn hex(rgb: [u8; 3]) -> &'static str {
    static NAMED: Mutex<Option<HashMap<[u8; 3], &'static str>>> = Mutex::new(None);
    let mut named = NAMED.relock();
    let named = named.get_or_insert_with(HashMap::new);
    named.entry(rgb).or_insert_with(|| {
        let [red, green, blue] = rgb;
        Box::leak(format!("#{red:02x}{green:02x}{blue:02x}").into_boxed_str())
    })
}

/// An sRGB colour with straight alpha, channels 0–255.
pub type Rgba = [u8; 4];

/// A run of highlighted text. `color` is `None` only for the line break between two lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub color: Option<Rgba>,
    pub italic: bool,
    pub bold: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

impl Run {
    fn line_break() -> Self {
        Self {
            text: "\n".to_owned(),
            color: None,
            italic: false,
            bold: false,
            underline: false,
            strikethrough: false,
        }
    }
}

/// `code` in the colours of `language` and `look`: each token with its colour (the theme's text
/// colour where it gives none) and style, the lines joined by a run of `\n` alone (so `\r\n`
/// becomes `\n`). `None` when it stays plain: past 100,000 characters, or a grammar that fails.
pub fn colour(code: &str, language: &'static str, look: Look) -> Option<Vec<Run>> {
    if code.encode_utf16().count() > LIMIT_UTF16_UNITS {
        return None;
    }
    COMPILED.with(|compiled| compiled.borrow_mut().colour(code, language, look))
}

/// `color` as it is drawn on `ground`: over it as far as it is opaque, then moved by its
/// lightness alone, its hue kept, until it reads there at 4.5:1. A colour that reads as it is
/// stays exactly as it is.
///
/// Kept once worked out: a file or a block has thousands of runs in a few dozen colours, and all
/// of them are asked for each time it is laid out, which is on every key typed in its page.
pub fn on_ground(color: Rgba, ground: [u8; 3]) -> [u8; 3] {
    /// How many are kept before they are worked out again: far more than the themes in use have.
    const KEPT: usize = 4096;
    /// Each colour on its ground, and how it is drawn there.
    type Moved = HashMap<(Rgba, [u8; 3]), [u8; 3]>;
    thread_local! {
        static MOVED: RefCell<Moved> = RefCell::default();
    }
    MOVED.with_borrow_mut(|moved| {
        if moved.len() >= KEPT {
            moved.clear();
        }
        *moved
            .entry((color, ground))
            .or_insert_with(|| moved_to_read(color, ground))
    })
}

fn moved_to_read(color: Rgba, ground: [u8; 3]) -> [u8; 3] {
    let [red, green, blue, alpha] = color.map(f64::from);
    let over = |channel: f64, under: u8| {
        (channel * alpha / 255.0 + f64::from(under) * (1.0 - alpha / 255.0)).round() as u8
    };
    let opaque = [
        over(red, ground[0]),
        over(green, ground[1]),
        over(blue, ground[2]),
    ];
    let given = crate::theme::srgb8_to_oklch(opaque);
    let surface = crate::theme::srgb8_to_oklch(ground);
    match crate::theme::raise_contrast(given, &[surface], READABLE_RATIO) {
        (_, false) => opaque,
        (moved, true) => crate::theme::oklch_to_srgb8(moved),
    }
}

/// The grammars' JSON, each read once for every thread.
fn raw_grammar(scope: &str) -> Option<Arc<RawGrammar>> {
    static READ: [OnceLock<Option<Arc<RawGrammar>>>; 14] = [const { OnceLock::new() }; 14];
    let index = GRAMMARS.iter().position(|(_, own, _)| *own == scope)?;
    READ[index]
        .get_or_init(|| match raw::parse_grammar(GRAMMARS[index].2) {
            Ok(grammar) if grammar.scope_name == scope => Some(Arc::new(grammar)),
            Ok(grammar) => {
                eprintln!("highlight\t{scope}: the grammar is {}", grammar.scope_name);
                None
            }
            Err(why) => {
                eprintln!("highlight\t{scope}: {why}");
                None
            }
        })
        .clone()
}

thread_local! {
    /// The grammars and themes this thread has compiled.
    static COMPILED: RefCell<Compiled> = RefCell::new(Compiled::default());
}

#[derive(Default)]
struct Compiled {
    grammars: HashMap<&'static str, Rc<Grammar>>,
    themes: HashMap<Look, Matching>,
}

impl Compiled {
    fn grammar(&mut self, language: &'static str) -> Option<Rc<Grammar>> {
        if let Some(grammar) = self.grammars.get(language) {
            return Some(Rc::clone(grammar));
        }
        let (_, scope, _) = GRAMMARS.iter().find(|(name, _, _)| *name == language)?;
        let grammar = Rc::new(Grammar::compile(raw_grammar(scope)?, &raw_grammar));
        self.grammars.insert(language, Rc::clone(&grammar));
        Some(grammar)
    }

    fn theme(&mut self, look: Look) -> Option<&mut Matching> {
        match self.themes.entry(look) {
            Entry::Occupied(found) => Some(found.into_mut()),
            Entry::Vacant(empty) => {
                let theme = theme::parse_theme(look.json())
                    .inspect_err(|why| eprintln!("highlight\t{look:?}: {why}"))
                    .ok()?;
                Some(empty.insert(Matching::new(Rc::new(theme))))
            }
        }
    }

    fn colour(&mut self, code: &str, language: &'static str, look: Look) -> Option<Vec<Run>> {
        let grammar = self.grammar(language)?;
        let matching = self.theme(look)?;
        let theme = Rc::clone(&matching.theme);
        let mut styler = Styler::new(matching);
        let lines = tokenize::tokenize(code, &grammar, &mut styler, &Instant::now)
            .inspect_err(|why| eprintln!("highlight\t{language}: {why}"))
            .ok()?;
        Some(runs_of(code, &lines, &theme))
    }
}

/// The tokens of each line as runs, the lines joined by line breaks.
fn runs_of(code: &str, lines: &[Vec<tokenize::Token>], theme: &Theme) -> Vec<Run> {
    let foreground = rgba(&theme.foreground);
    let mut runs = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            runs.push(Run::line_break());
        }
        runs.extend(line.iter().map(|token| {
            let style = token.font_style as i32;
            Run {
                text: code[token.start..token.end].to_owned(),
                color: theme.color(token.color).and_then(rgba).or(foreground),
                italic: style & ITALIC != 0,
                bold: style & BOLD != 0,
                underline: style & UNDERLINE != 0,
                strikethrough: style & STRIKETHROUGH != 0,
            }
        }));
    }
    runs
}

/// Parses `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`, with the `#` optional and hex digits in
/// either case.
fn rgba(hex: &str) -> Option<Rgba> {
    let digits = hex.strip_prefix('#').unwrap_or(hex);
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize, width: usize| {
        let value = u8::from_str_radix(&digits[at..at + width], 16).ok()?;
        Some(if width == 1 { value * 17 } else { value })
    };
    let (width, count) = match digits.len() {
        3 | 4 => (1, digits.len()),
        6 | 8 => (2, digits.len() / 2),
        _ => return None,
    };
    let mut channels = [u8::MAX; 4];
    for (index, slot) in channels.iter_mut().enumerate().take(count) {
        *slot = channel(index * width, width)?;
    }
    Some(channels)
}
