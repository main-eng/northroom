//! The marks a shell draws an opened page with (`Mark`), and the fonts, inks and styled words
//! they are made of.
//!
//! Where words wrap is the typesetter's to say (`typeset`): a layout asks a `Measure` how many
//! lines a set of words takes at a width, and stacks its blocks by the answers.

use crate::board::Frame;
use crate::glyph::Glyph;
use crate::page::inline::{Mark as InlineMark, Segment};
use crate::page::BlockKind;
use crate::theme::{Paint, Token};

/// A face at a size. The sans is Inter at `weight`; the monospace has one weight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub size: f64,
    pub weight: f64,
    pub mono: bool,
    /// The upright face leaned 0.2 of its height forward: the app loads no italic, so the
    /// upright one is slanted.
    pub slanted: bool,
    /// Its digits all one width (`font-variant-numeric: tabular-nums`), so a number keeps its
    /// width as it changes.
    pub tabular: bool,
}

impl Font {
    /// The named weights the app's faces use, as CSS numbers them.
    pub const REGULAR: f64 = 400.0;
    pub const MEDIUM: f64 = 500.0;
    pub const SEMIBOLD: f64 = 600.0;
    pub const BOLD: f64 = 700.0;

    pub const fn sans(size: f64, weight: f64) -> Self {
        Self {
            size,
            weight,
            mono: false,
            slanted: false,
            tabular: false,
        }
    }

    pub const fn mono(size: f64) -> Self {
        Self {
            size,
            weight: Self::REGULAR,
            mono: true,
            slanted: false,
            tabular: false,
        }
    }

    /// The face with its digits all one width.
    pub const fn tabular(self) -> Self {
        Self {
            tabular: true,
            ..self
        }
    }
}

/// A colour at a share of its own opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub paint: Paint,
    pub opacity: f64,
}

impl Ink {
    pub fn of(paint: impl Into<Paint>) -> Self {
        Self {
            paint: paint.into(),
            opacity: 1.0,
        }
    }
}

/// How a stretch of words is set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub font: Font,
    /// A theme colour, or a fixed one: code in its grammar's colours (`highlight::Palette`).
    pub color: Paint,
    /// A line through the words, a third of the font's height up.
    pub strike: bool,
    /// Inline code: a rounded ground behind it.
    pub code: bool,
    /// A line under the words, as a link has.
    pub underline: Option<Ink>,
    /// Room added after each letter (CSS `letter-spacing`); 0 none.
    pub tracking: f64,
    /// The share of `color`'s own opacity the words are drawn at.
    pub opacity: f64,
}

/// A stretch of words, or empty room in a line.
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    Words {
        text: String,
        style: Style,
    },
    /// Room `width` wide that takes its place in the line as words do: the padding either side
    /// of inline code, inside its ground.
    Space {
        width: f64,
        style: Style,
    },
}

/// Words set in lines from (`x`, `top`), each line `line_height` tall with the height of
/// `line_font` centred in it, as a browser sets a block's lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Words {
    pub x: f64,
    pub top: f64,
    pub width: f64,
    /// False keeps each line whole and lets the card cut it (`white-space: pre`); the words'
    /// own line ends still break.
    pub wraps: bool,
    pub line_height: f64,
    pub line_font: Font,
    /// A tab this many spaces of the first run's font wide; 0 Core Text's own stops.
    pub tab_spaces: u32,
    /// Nothing is drawn outside this.
    pub clip: Option<Frame>,
    pub runs: Vec<Run>,
}

/// What a card draws, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// `icon` in `color`.
    Glyph {
        frame: Frame,
        icon: Glyph,
        color: Paint,
    },
    /// One line of words, cut with an ellipsis past `max_width`.
    Line {
        text: String,
        font: Font,
        color: Paint,
        x: f64,
        top: f64,
        line_height: f64,
        max_width: f64,
    },
    Words(Words),
    /// Words set as the open page sets them, both while editing and at rest: Core Text's fixed
    /// line height, with the baseline `ceil(line_height - round(descent))` less
    /// `ceil((line_height - round(ascent) - round(descent)) / 2)` below each line's top, in
    /// points, not snapped to the screen. This puts body type where Chromium puts it, which
    /// `Words` does not.
    PageWords(Words),
    /// A filled rectangle, its corners rounded by `radius` (0 square).
    Fill {
        frame: Frame,
        radius: f64,
        ink: Ink,
    },
    /// A to-do's box standing on the baseline of the line at `line_top`; `frame`'s `y` is how
    /// far its top sits above that baseline. A checked box is filled with `ink`; an unchecked
    /// one is outlined with a `stroke` line, `inset` inside its frame.
    Box {
        frame: Frame,
        line_top: f64,
        line_height: f64,
        line_font: Font,
        radius: f64,
        ink: Ink,
        stroke: f64,
        inset: f64,
    },
    /// Fades what is under it out into `token`, clear at its top and solid at its bottom.
    Fade {
        frame: Frame,
        token: Token,
    },
    /// The oval inside `frame`, filled with `ink`.
    Oval {
        frame: Frame,
        ink: Ink,
    },
    /// A session's dot inside `frame` in the shape `sign`, drawn `sign.growth()` times as
    /// wide about its middle, in `ink`.
    Sign {
        frame: Frame,
        sign: crate::terminal::activity::Sign,
        ink: Ink,
    },
    /// The card's folder art (`board::art`), its 321:270 box in `frame`, in `color`.
    Art {
        frame: Frame,
        color: String,
    },
    /// The card's file as a picture (a video's first frame), at most `pixels` on a side,
    /// covering `frame` about its middle.
    Picture {
        frame: Frame,
        video: bool,
        pixels: u32,
        /// Shown whole inside `frame` rather than covering it (`board::shown_whole`).
        whole: bool,
    },
    /// The video frame `seconds` in, shown while skimming. At most `pixels` on a side, covering
    /// `frame` about its middle.
    VideoMoment {
        frame: Frame,
        seconds: f64,
        pixels: u32,
        /// Shown whole inside `frame` rather than covering it (`board::shown_whole`).
        whole: bool,
    },
    /// A picture file outside the drive at `path` (a file attached to what is said next in a
    /// conversation), at most `pixels` on a side, covering `frame` about its middle, its
    /// corners rounded by `radius`.
    PictureAt {
        frame: Frame,
        path: String,
        pixels: u32,
        radius: f64,
    },
    /// A film at `path` (a clip an agent names in a conversation), played where it is drawn
    /// without its sound and from its start again at its end, each frame at most `pixels` on a
    /// side, covering `frame` about its middle, its corners rounded by `radius`. Its first frame
    /// stands for it until it plays, and where it can't.
    FilmAt {
        frame: Frame,
        path: String,
        pixels: u32,
        radius: f64,
    },
    /// The system thumbnail of the card's file (`FileRead::shows_system_thumbnail`), at most
    /// `pixels` on a side, covering `frame` from its top edge so a document shows its first
    /// lines. The card gets an inner border so a white page keeps its edge. When a thumbnail
    /// exists, the marks after this one are skipped; while loading, or without one, they draw.
    SystemPicture {
        frame: Frame,
        pixels: u32,
    },
    /// A terminal program's own logo, by name, in its colours.
    Logo {
        frame: Frame,
        name: &'static str,
    },
    /// The outline of `frame`, its corners rounded by `radius` (0 square), drawn `width` wide
    /// about the frame's edge.
    Stroke {
        frame: Frame,
        radius: f64,
        ink: Ink,
        width: f64,
    },
    /// A diagram drawn from its source (`diagram`), filling `frame`: the drawing the shell
    /// asks the core for by `key` (`diagram::picture`), written in hex.
    Diagram {
        frame: Frame,
        key: String,
    },
    /// The picture file `id`, no larger than `pixels` on a side, filling `frame` on a `ground`,
    /// its corners rounded by `radius`.
    Image {
        frame: Frame,
        id: String,
        radius: f64,
        ground: Token,
        pixels: u32,
    },
}

/// How words are set (`typeset::measure`): how many lines `words` take and how wide the widest
/// is.
/// Empty words, or words with no width to go in, take no lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    pub lines: usize,
    pub widest: f64,
}

pub type Measure<'a> = dyn FnMut(&Words) -> Measured + 'a;

/// The marker a list item shows before its words, on a card as on the open page: a bullet
/// that changes with each level in, or a numbered item's number. `None` for anything else (a
/// to-do draws its box).
pub fn list_marker(kind: &BlockKind, number: Option<u32>) -> Option<String> {
    match kind {
        BlockKind::Bullet { indent, .. } => {
            Some(["•", "◦", "▪"][usize::from(*indent) % 3].to_owned())
        }
        BlockKind::Numbered { .. } => Some(format!("{}.", number.unwrap_or(0))),
        _ => None,
    }
}

/// Inline code's padding either side: 0.3 rem, inside its ground.
pub(crate) const CODE_PADDING: f64 = 4.8;

/// The face a stretch of a block's words is drawn in, in the block's type `size` and `weight`,
/// for its marks: code in the monospace at 0.85 of the size, bold at 600, italic slanted. The
/// page draws its words in these faces at rest (`styled`) and while they are typed in
/// (`page::inline_edit::style`).
pub(crate) fn marked_face(size: f64, weight: f64, code: bool, bold: bool, italic: bool) -> Font {
    let upright = if code {
        Font::mono(size * 0.85)
    } else {
        Font::sans(size, if bold { Font::SEMIBOLD } else { weight })
    };
    Font {
        slanted: italic,
        ..upright
    }
}

/// A block's words styled by their marks: bold at 600, italic slanted, strike through, code in
/// the monospace at 0.85 of the size padded 0.3 rem either side, links underlined at 40% of
/// the text colour. A line end inside the words ends its line.
pub(crate) fn styled(
    segments: &[Segment],
    size: f64,
    weight: f64,
    color: Token,
    struck: bool,
) -> Vec<Run> {
    let mut runs = Vec::new();
    for segment in segments {
        let code = segment.marks.contains(&InlineMark::Code);
        let font = marked_face(
            size,
            weight,
            code,
            segment.marks.contains(&InlineMark::Bold),
            segment.marks.contains(&InlineMark::Italic),
        );
        let style = Style {
            font,
            color: color.into(),
            strike: segment.marks.contains(&InlineMark::Strike) || struck,
            code,
            underline: segment
                .link
                .as_ref()
                .filter(|link| !link.href.is_empty())
                .map(|_| Ink {
                    paint: Token::Foreground.into(),
                    opacity: 0.4,
                }),
            tracking: 0.0,
            opacity: 1.0,
        };
        // The padding is room, not words: nothing strikes or underlines it.
        let padding = Run::Space {
            width: CODE_PADDING,
            style: Style {
                strike: false,
                underline: None,
                ..style
            },
        };
        if code {
            runs.push(padding.clone());
        }
        let text = segment.text.clone();
        runs.push(Run::Words { text, style });
        if code {
            runs.push(padding);
        }
    }
    runs
}

/// Words in one face and colour, their line ends kept.
pub(crate) fn plain(text: &str, font: Font, color: Token) -> Vec<Run> {
    let style = Style {
        font,
        color: color.into(),
        strike: false,
        code: false,
        underline: None,
        tracking: 0.0,
        opacity: 1.0,
    };
    vec![Run::Words {
        text: text.to_owned(),
        style,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_marker_changes_with_each_level_and_counts_numbers() {
        let bullet = |indent| BlockKind::Bullet {
            indent,
            text: String::new(),
        };
        assert_eq!(list_marker(&bullet(0), None).as_deref(), Some("•"));
        assert_eq!(list_marker(&bullet(1), None).as_deref(), Some("◦"));
        assert_eq!(list_marker(&bullet(5), None).as_deref(), Some("▪"));
        assert_eq!(
            list_marker(
                &BlockKind::Numbered {
                    indent: 0,
                    text: String::new()
                },
                Some(3)
            )
            .as_deref(),
            Some("3.")
        );
        assert_eq!(
            list_marker(
                &BlockKind::Todo {
                    indent: 0,
                    checked: false,
                    text: String::new()
                },
                None
            ),
            None
        );
    }

    #[test]
    fn marks_choose_the_face_code_in_the_monospace_bold_at_600_italic_slanted() {
        assert_eq!(
            marked_face(15.0, 400.0, false, false, false),
            Font::sans(15.0, Font::REGULAR)
        );
        assert_eq!(
            marked_face(15.0, 400.0, false, true, false),
            Font::sans(15.0, Font::SEMIBOLD)
        );
        // Code keeps its one weight, at 0.85 of the size, and leans when italic.
        assert_eq!(
            marked_face(20.0, 600.0, true, true, true),
            Font {
                slanted: true,
                ..Font::mono(17.0)
            }
        );
    }
}
