//! Mermaid diagrams drawn from their source: a code block that names `mermaid`, in a page or in
//! what an agent said, and a `.mmd` or `.mermaid` file (ADR-0015). Merman, Mermaid's own parsers
//! and layouts written again in Rust, lays a diagram out and writes it as SVG in the theme's
//! colours (`draw`); the shell draws that picture. Nothing is drawn on the thread that lays a
//! page or a conversation out: a diagram is asked for and made on a thread of its own
//! (`drawings`), and until it is made its block shows its source.
//!
//! Its colours follow the theme as code's do (Design rules: monochrome chrome): its boxes are the
//! page's colour on the block's muted ground, their lines and words the text's, and only what
//! tells data apart (a pie's slices, a timeline's sections, a chart's series) takes the app's
//! colours for charts, each moved until it stands 3:1 from the ground, as a workbook's charts do.

mod draw;
mod drawings;

pub use drawings::{done, drawn, drawn_now, picture, redraw_with, settle};

use crate::highlight::Look;
use crate::theme::{contrast_ratio, oklch_to_srgb8, srgb8_to_oklch, Mode, Theme, Token};
use crate::Relock;
use std::sync::Arc;

/// The word a code block's fence names Mermaid by.
const MERMAID: &str = "mermaid";
/// The extensions of a file that is one diagram's source, lowercase.
pub(crate) const EXTENSIONS: [&str; 2] = ["mmd", "mermaid"];
/// The most of a diagram's source drawn; a longer one shows its source.
pub const SOURCE_MOST_BYTES: usize = 256 * 1024;
/// How far a box on a device's ground is moved from the ground, away from the words' colour.
const LIFTED: f64 = 0.35;
/// How far quieter words and lines are moved from the words' colour to the ground, at most, and
/// the contrast they keep there.
const QUIET: f64 = 0.4;
const QUIET_CONTRAST: f64 = 4.5;
/// The most letters of the reason a diagram was not drawn that its block shows.
const WHY_MOST_CHARS: usize = 160;

/// Whether a code block whose fence says `language` is a Mermaid diagram: its first word is
/// `mermaid`, as GitHub reads it.
pub fn names_mermaid(language: &str) -> bool {
    language.split([' ', '\t', ',', '{']).next() == Some(MERMAID)
}

/// The key a diagram's source goes by among those shown as their source (`page::layout::Sheet`).
pub fn source_key(source: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

/// How many code blocks have been coloured and diagrams drawn since the app started: a layout
/// made with fewer has blocks that waited to lay out again (`highlight::blocks::done`, `done`).
pub fn made() -> u64 {
    crate::highlight::blocks::done() + done()
}

/// Whether the file at `path` is one diagram's source, by its extension.
pub fn is_diagram_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// The diagram a `.mmd` or `.mermaid` file at `path` holds, drawn in the theme in effect, for
/// its picture (the shell's, as an SVG file's is drawn) on a thread that is not the window's.
/// Only a plain file is read, and no more of it than a diagram is drawn from. `None` when it
/// cannot be read or drawn, or before the app has a theme.
pub fn file_picture(path: &std::path::Path) -> Option<Arc<Drawing>> {
    use std::io::Read as _;
    // Asked before it is opened: opening a pipe waits for a writer that may never come.
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut source = String::new();
    file.take(SOURCE_MOST_BYTES as u64 + 1)
        .read_to_string(&mut source)
        .ok()?;
    let colours = crate::started().map(|app| Colours::of(&app.theme.relock()))?;
    match drawn_now(&source, colours) {
        Drawn::Whole(drawing) => Some(drawing),
        Drawn::Waiting | Drawn::Refused(_) => None,
    }
}

/// How a diagram is drawn: its colours, as sRGB, from the theme in effect, and the faces of its
/// words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Colours {
    pub look: Look,
    /// The block's muted ground the diagram stands on.
    pub ground: [u8; 3],
    /// Its boxes: the page's colour.
    pub surface: [u8; 3],
    /// Its words.
    pub ink: [u8; 3],
    /// Its quieter words and its lines between boxes.
    pub muted: [u8; 3],
    /// What tells its data apart: the app's colours for charts, standing out from the ground.
    pub data: [[u8; 3]; 8],
    /// The faces its words were measured in (`typeface::epoch`).
    pub faces: u64,
    /// It is laid out for a screen as narrow as a phone's: its boxes stand closer and their words
    /// wrap sooner, so it is drawn larger there.
    pub narrow: bool,
}

impl Colours {
    /// The colours of a diagram in `theme`.
    pub fn of(theme: &Theme) -> Self {
        let rgb = |token: Token| oklch_to_srgb8(theme.token(token).0);
        let ground = rgb(Token::Muted);
        let look = match theme.mode {
            Mode::Dark => Look::Dark,
            Mode::Light => Look::Light,
        };
        Self {
            look,
            ground,
            surface: rgb(Token::Background),
            ink: rgb(Token::Foreground),
            muted: rgb(Token::MutedForeground),
            data: std::array::from_fn(|index| {
                crate::sheets::chart::data_colour(index, theme.mode, ground)
            }),
            faces: crate::text::typeface::epoch(),
            narrow: false,
        }
    }

    /// The colours of a diagram on a device's own `ground` with its words in `ink`
    /// (`remote::diagrams`), as the theme's stand to each other here: its boxes a step from the
    /// ground, away from the words, and its lines between the two, still read at 4.5:1 where the
    /// words are.
    pub fn on(ground: [u8; 3], ink: [u8; 3]) -> Self {
        let lightness = |rgb| srgb8_to_oklch(rgb).l;
        let (look, mode, away) = if lightness(ground) < lightness(ink) {
            (Look::Dark, Mode::Dark, [0; 3])
        } else {
            (Look::Light, Mode::Light, [255; 3])
        };
        let on_ground = |rgb| contrast_ratio(srgb8_to_oklch(rgb), srgb8_to_oklch(ground));
        let muted = (0..=8)
            .map(|step| draw::mixed(ink, ground, QUIET * f64::from(8 - step) / 8.0))
            .find(|muted| on_ground(*muted) >= QUIET_CONTRAST)
            .unwrap_or(ink);
        Self {
            look,
            ground,
            surface: draw::mixed(ground, away, LIFTED),
            ink,
            muted,
            data: std::array::from_fn(|index| {
                crate::sheets::chart::data_colour(index, mode, ground)
            }),
            faces: crate::text::typeface::epoch(),
            narrow: true,
        }
    }
}

/// A diagram drawn: its picture as SVG and the size it is drawn at, in points. `key` names it
/// to the shell, which asks for the picture by it (`picture`).
#[derive(Debug, PartialEq)]
pub struct Drawing {
    pub key: u64,
    pub svg: String,
    pub width: f64,
    pub height: f64,
}

/// What a diagram's source comes to, as far as it is made.
#[derive(Clone, Debug, PartialEq)]
pub enum Drawn {
    Whole(Arc<Drawing>),
    /// It is being made.
    Waiting,
    /// It cannot be drawn, and why, in one line.
    Refused(Arc<str>),
}

/// The reason Merman gave, as one line: its first, cut to a whole word.
fn one_line(why: &str) -> String {
    let first = why.lines().map(str::trim).find(|line| !line.is_empty());
    let line = first.unwrap_or_default();
    if line.chars().count() <= WHY_MOST_CHARS {
        return line.to_owned();
    }
    let cut: String = line.chars().take(WHY_MOST_CHARS).collect();
    let whole = cut.rfind(' ').map_or(cut.as_str(), |space| &cut[..space]);
    format!("{whole}…")
}

/// The size an SVG says it is drawn at: its `viewBox`'s width and height.
fn size_of(svg: &str) -> Option<(f64, f64)> {
    let root = &svg[svg.find("<svg")?..];
    let root = &root[..root.find('>')?];
    let at = root.find("viewBox=\"")? + "viewBox=\"".len();
    let box_ = &root[at..];
    let box_ = &box_[..box_.find('"')?];
    let numbers: Vec<f64> = box_
        .split([' ', ','])
        .filter(|part| !part.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    match numbers[..] {
        [_, _, width, height] if width > 0.0 && height > 0.0 => Some((width, height)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
