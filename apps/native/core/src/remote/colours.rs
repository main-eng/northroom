//! Code in its colours as a device draws it (ADR-0015, ADR-0016): a source file a device shows as
//! its text, and each code block of a page or of what an agent said. The core colours it as it
//! colours its own views (`highlight`), so a device holds no grammar, and moves each colour by
//! its lightness until it reads at 4.5:1 on the ground the device says it draws the code on
//! (`highlight::on_ground`), as the computer moves it for its own ground. Both of a device's
//! looks come in one answer, so a device that turns from light to dark asks nothing again.
//!
//! Runs are counted in UTF-16 units of the text as the device holds it, a line break of `\r\n`
//! two of them, as a device's text view counts.

use crate::highlight::{self, Look, Palette, Run};
use crate::page::{BlockKind, Page};
use crate::remote::blocks::{Shown, ShownKind};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Serialize, Serializer};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

/// The most UTF-16 units of code blocks one answer colours (a page's blocks, or the parts of a
/// conversation sent together): the blocks past it are sent plain, so an answer of code keeps
/// well inside the link's 4 MiB for a message. A source file is coloured to the computer's own
/// limit (`highlight::colour`).
pub const BLOCKS_MOST_UNITS: usize = 64 * 1024;

/// A run's style, added together: as the computer draws code, bold, underlined or struck
/// through, never slanted.
const BOLD: u8 = 1;
const UNDERLINE: u8 = 2;
const STRUCK: u8 = 4;

/// The grounds a device draws code on in its light and its dark look, each `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Grounds {
    pub light: String,
    pub dark: String,
}

impl Grounds {
    /// Each look's ground, light then dark; `None` when one is not `#rrggbb`.
    pub fn parsed(&self) -> Option<([u8; 3], [u8; 3])> {
        Some((rgb(&self.light)?, rgb(&self.dark)?))
    }

    /// The palette code is coloured in for each look; `None` when a ground is not `#rrggbb`.
    fn palettes(&self) -> Option<[Palette; 2]> {
        Some([
            Palette {
                look: Look::Light,
                ground: rgb(&self.light)?,
            },
            Palette {
                look: Look::Dark,
                ground: rgb(&self.dark)?,
            },
        ])
    }
}

/// `#rrggbb` as its three channels.
pub(super) fn rgb(hex: &str) -> Option<[u8; 3]> {
    let digits = hex.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// Code in its colours for both of a device's looks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Colours {
    pub light: Inked,
    pub dark: Inked,
}

/// Code's runs in one look, end to end over the whole of its text: each run's colour is one of
/// `inks`, by its place.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Inked {
    pub inks: Vec<&'static str>,
    pub runs: Vec<InkRun>,
}

/// One run, sent as `[length, ink]`, or `[length, ink, style]` when it is bold (1), underlined
/// (2) or struck through (4), added together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InkRun {
    pub length: u32,
    pub ink: u32,
    pub style: u8,
}

impl Serialize for InkRun {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(if self.style == 0 { 2 } else { 3 }))?;
        seq.serialize_element(&self.length)?;
        seq.serialize_element(&self.ink)?;
        if self.style != 0 {
            seq.serialize_element(&self.style)?;
        }
        seq.end()
    }
}

impl Inked {
    /// `runs`, which colour `text` (lines joined by `\n` alone), as runs over `text` itself,
    /// each colour moved to read on `palette`'s ground. A line break, which shows no colour,
    /// joins the run before it, and runs alike side by side are one. `None` when the runs are
    /// not of `text`, or it holds no coloured run.
    fn of(text: &str, runs: &[Run], palette: Palette) -> Option<Self> {
        let mut inked = Self::default();
        let mut rest = text;
        // Line breaks before the first coloured run, which joins them.
        let mut leading = 0;
        for run in runs {
            let taken = if run.text == "\n" && rest.starts_with("\r\n") {
                "\r\n"
            } else {
                rest.get(..run.text.len()).filter(|own| *own == run.text)?
            };
            rest = &rest[taken.len()..];
            let length = units(taken);
            match (run.color, inked.runs.last_mut()) {
                (None, Some(last)) => last.length += length,
                (None, None) => leading += length,
                (Some(color), _) => {
                    let ink = inked.ink(palette.shown(color));
                    inked.push(InkRun {
                        length: length + std::mem::take(&mut leading),
                        ink,
                        style: style_of(run),
                    });
                }
            }
        }
        let last = inked.runs.last_mut()?;
        last.length += units(rest);
        Some(inked)
    }

    fn ink(&mut self, hex: &'static str) -> u32 {
        let at = self
            .inks
            .iter()
            .position(|ink| *ink == hex)
            .unwrap_or_else(|| {
                self.inks.push(hex);
                self.inks.len() - 1
            });
        u32::try_from(at).unwrap_or(u32::MAX)
    }

    fn push(&mut self, run: InkRun) {
        match self.runs.last_mut() {
            Some(last) if (last.ink, last.style) == (run.ink, run.style) => {
                last.length += run.length;
            }
            _ => self.runs.push(run),
        }
    }
}

fn style_of(run: &Run) -> u8 {
    let mut style = 0;
    if run.bold {
        style |= BOLD;
    }
    if run.underline {
        style |= UNDERLINE;
    }
    if run.strikethrough {
        style |= STRUCK;
    }
    style
}

/// How many UTF-16 units `text` is.
fn units(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).unwrap_or(u32::MAX)
}

/// `text` in the colours of `language` for both looks, each made by `colour`, on `grounds`.
fn coloured(
    text: &str,
    grounds: &Grounds,
    colour: impl Fn(Look) -> Option<Arc<Vec<Run>>>,
) -> Option<Colours> {
    let [light, dark] = grounds.palettes()?;
    Some(Colours {
        light: Inked::of(text, &colour(Look::Light)?, light)?,
        dark: Inked::of(text, &colour(Look::Dark)?, dark)?,
    })
}

/// A source file's text in its colours, its grammar chosen by the file's name as the computer's
/// own view chooses it; `None` for a kind with no grammar, or text past the highlighter's limit.
pub fn of_file(name: &str, text: &str, grounds: &Grounds) -> Option<Colours> {
    let language = highlight::language(crate::list::name_extension(name))?;
    coloured(text, grounds, |look| {
        highlight::colour(text, language, look).map(Arc::new)
    })
}

/// The most bytes of a file read to colour it: four for each of the highlighter's UTF-16 units,
/// past which a file stays plain on the computer too.
const FILE_MOST_BYTES: u64 = 400_000;

/// The source file at `path` in its colours, and how many UTF-16 units it was when read; `None`
/// for a kind with no grammar, a file past the highlighter's limit, one that is not text, and
/// anything but a plain file.
pub fn of_path(path: &Path, grounds: &Grounds) -> Option<(u64, Colours)> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    highlight::language(crate::list::name_extension(&name))?;
    let details = std::fs::symlink_metadata(path).ok()?;
    if !details.is_file() || details.len() > FILE_MOST_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(FILE_MOST_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let colours = of_file(&name, &text, grounds)?;
    Some((text.encode_utf16().count() as u64, colours))
}

/// How much more code an answer may colour (`BLOCKS_MOST_UNITS`).
pub struct Budget(usize);

impl Default for Budget {
    fn default() -> Self {
        Self(BLOCKS_MOST_UNITS)
    }
}

impl Budget {
    /// Takes `text` from what is left, when it fits.
    fn take(&mut self, text: &str) -> bool {
        let length = text.encode_utf16().count();
        let fits = length <= self.0;
        if fits {
            self.0 -= length;
        }
        fits
    }
}

/// A code block's source in its colours, when its fence names a language the core has a
/// grammar for and it fits in `budget`; the colours made are kept for the computer's own views
/// too (`highlight::blocks::now`).
pub fn of_block(
    text: &str,
    named: Option<&str>,
    grounds: &Grounds,
    budget: &mut Budget,
) -> Option<Colours> {
    let language = highlight::fence_language(named?)?;
    if text.is_empty() || !budget.take(text) {
        return None;
    }
    coloured(text, grounds, |look| {
        highlight::blocks::now(text, language, look)
    })
}

/// Gives each code block of `blocks` its colours on `grounds`, as far as `budget` goes.
pub fn colour_blocks(blocks: &mut [Shown], grounds: &Grounds, budget: &mut Budget) {
    for block in blocks {
        if let ShownKind::Code {
            language,
            text,
            colours,
        } = &mut block.kind
        {
            *colours = of_block(text, language.as_deref(), grounds, budget);
        }
    }
}

/// A code block of what an agent said, in its colours: its source, by which a device finds it
/// among the blocks it reads, and the colours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Said {
    pub text: String,
    #[serde(flatten)]
    pub colours: Colours,
}

/// The code blocks of `markdown`, what an agent said, in their colours, read into blocks as the
/// computer's conversation reads it (`Page::shown`).
pub fn of_said(markdown: &str, grounds: &Grounds, budget: &mut Budget) -> Vec<Said> {
    if !markdown.contains("```") && !markdown.contains("~~~") {
        return Vec::new();
    }
    let page = Page::shown(markdown, &mut String::new);
    page.blocks
        .into_iter()
        .filter_map(|block| match block.kind {
            BlockKind::Code { language, text } => {
                let colours = of_block(&text, language.as_deref(), grounds, budget)?;
                Some(Said { text, colours })
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grounds() -> Grounds {
        Grounds {
            light: "#ffffff".to_owned(),
            dark: "#000000".to_owned(),
        }
    }

    fn total(inked: &Inked) -> u32 {
        inked.runs.iter().map(|run| run.length).sum()
    }

    #[test]
    fn a_file_is_coloured_end_to_end_in_both_looks_counted_as_a_text_view_counts() {
        let text = "fn é() {\r\n    let x = \"ü\"; // done\r\n}\r\n";
        let colours = of_file("main.rs", text, &grounds()).expect("rust is coloured");
        let length = u32::try_from(text.encode_utf16().count()).unwrap();
        assert_eq!(total(&colours.light), length);
        assert_eq!(total(&colours.dark), length);
        // `fn` is a keyword, coloured apart from the name after it.
        let first = colours.dark.runs[0];
        assert_eq!(first.length, 2);
        assert_ne!(colours.dark.runs[1].ink, first.ink);
        assert!(colours.light.inks.iter().all(|ink| rgb(ink).is_some()));
    }

    #[test]
    fn a_colour_is_moved_until_it_reads_on_the_ground_the_device_names() {
        let text = "// a comment\nlet a = 1;\n";
        let light = Grounds {
            light: "#ffffff".to_owned(),
            dark: "#ffffff".to_owned(),
        };
        // The dark look's light colours, drawn on white, are darkened until they read there.
        let on_white = of_file("a.js", text, &light).expect("javascript is coloured");
        for ink in &on_white.dark.inks {
            let ratio = crate::theme::contrast_ratio(
                crate::theme::srgb8_to_oklch(rgb(ink).expect("an ink")),
                crate::theme::srgb8_to_oklch([255, 255, 255]),
            );
            assert!(ratio >= 4.5, "{ink} reads on white at {ratio}");
        }
    }

    #[test]
    fn a_file_is_read_for_its_colours_only_when_it_is_plain_text_of_a_coloured_kind() {
        let folder = tempfile::tempdir().unwrap();
        let script = folder.path().join("run.sh");
        std::fs::write(&script, "echo hi\n").unwrap();
        let (units, colours) = of_path(&script, &grounds()).expect("shell is coloured");
        assert_eq!(units, 8);
        assert_eq!(total(&colours.dark), 8);
        let notes = folder.path().join("notes.txt");
        std::fs::write(&notes, "echo hi\n").unwrap();
        assert_eq!(of_path(&notes, &grounds()), None);
        let binary = folder.path().join("blob.rs");
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(of_path(&binary, &grounds()), None);
        let big = folder.path().join("big.rs");
        std::fs::write(&big, "x".repeat(FILE_MOST_BYTES as usize + 1)).unwrap();
        assert_eq!(of_path(&big, &grounds()), None);
        assert_eq!(of_path(folder.path(), &grounds()), None);
    }

    #[test]
    fn a_kind_with_no_grammar_and_a_bad_ground_are_plain() {
        assert_eq!(of_file("notes.txt", "plain words", &grounds()), None);
        let bad = Grounds {
            light: "white".to_owned(),
            dark: "#000000".to_owned(),
        };
        assert_eq!(of_file("main.rs", "fn a() {}", &bad), None);
    }

    #[test]
    fn a_run_is_sent_as_its_length_and_ink_and_a_style_only_when_it_has_one() {
        let plain = InkRun {
            length: 4,
            ink: 1,
            style: 0,
        };
        let bold = InkRun {
            style: BOLD,
            ..plain
        };
        assert_eq!(
            serde_json::to_string(&[plain, bold]).unwrap(),
            "[[4,1],[4,1,1]]"
        );
    }

    #[test]
    fn the_code_blocks_of_what_was_said_come_by_their_text_until_the_budget_is_spent() {
        let said = "Here:\n\n```rust,ignore\nfn a() {}\n```\n\n```text\nplain\n```\n\n```ts\nlet b = 1;\n```\n";
        let coloured = of_said(said, &grounds(), &mut Budget::default());
        let texts: Vec<&str> = coloured.iter().map(|said| said.text.as_str()).collect();
        assert_eq!(texts, ["fn a() {}", "let b = 1;"]);
        let mut spent = Budget(12);
        let coloured = of_said(said, &grounds(), &mut spent);
        assert_eq!(coloured.len(), 1, "the second block is past what is left");
        assert!(of_said("No code here.", &grounds(), &mut Budget::default()).is_empty());
    }
}
