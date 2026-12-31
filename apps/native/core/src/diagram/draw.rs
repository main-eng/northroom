//! A diagram's source to SVG with Merman, in the theme's colours and the app's faces: its theme
//! document is written from the theme in effect (`document`), and its words are measured as the
//! core sets them (`measured`), so a box is as wide as its words drawn in the interface face. The
//! SVG names the faces by their kinds (`system-ui, sans-serif`, `ui-monospace, monospace`), which
//! the shell's drawing gives the app's interface and code faces, a skin's when it brings them.

use super::{one_line, size_of, Colours, Drawing};
use crate::board::card::Font;
use merman::theme::{Appearance, ThemeCompiler, ThemePrecedence, ThemeSelection};
use merman::Renderer;
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// The size of a diagram's words, in points: the size of a table's.
const WORDS_SIZE: f64 = 14.0;
/// A weight Merman names that is no number.
const BOLD: &str = "bold";

/// How a flowchart is laid out for a narrow screen, as Mermaid's own settings say it: at 282 points,
/// the room a phone's conversation has, the words of three flowcharts agents wrote were 6, 10 and 5
/// points with Mermaid's spacing, and are 8, 14 and 7 with this.
const NARROW: &str =
    r#"{"flowchart":{"nodeSpacing":16,"rankSpacing":28,"padding":8,"wrappingWidth":96}}"#;

/// Merman made ready to draw in one set of colours.
pub(super) struct Drawer {
    colours: Colours,
    renderer: Renderer,
}

impl Drawer {
    /// A drawer in `colours`; why not, when Merman refuses the theme written for them.
    pub(super) fn new(colours: Colours) -> Result<Self, String> {
        let appearance = match colours.look {
            crate::highlight::Look::Dark => Appearance::Dark,
            crate::highlight::Look::Light => Appearance::Light,
        };
        let theme = ThemeCompiler::new()
            .compile_json(document(&colours).as_bytes(), Some(appearance))
            .map_err(|why| why.to_string())?;
        // The theme is the app's: a diagram that names one of Mermaid's keeps its shapes, not
        // its colours.
        let selection = ThemeSelection::compiled(theme).with_precedence(ThemePrecedence::Host);
        let layout = if colours.narrow { NARROW } else { "{}" };
        let layout = serde_json::from_str(layout).map_err(|why| why.to_string())?;
        let renderer = Renderer::builder()
            .with_native_theme(selection)
            .with_site_config(merman::MermaidConfig::from_value(layout))
            .with_line_width_measurer(|text, style| {
                let face = (style.font_family.as_deref(), style.font_weight.as_deref());
                Some(measured(text, style.font_size, face))
            })
            .build()
            .map_err(|why| why.to_string())?;
        Ok(Self { colours, renderer })
    }

    /// `source` drawn; why not, in one line.
    pub(super) fn draw(&self, source: &str) -> Result<Drawing, String> {
        let drawn = self
            .renderer
            .render_svg(source)
            .map_err(|why| one_line(&why.to_string()))?;
        let svg = drawn.svg().to_owned();
        let (width, height) = size_of(&svg).ok_or_else(|| "The drawing has no size.".to_owned())?;
        Ok(Drawing {
            key: key_of(&self.colours, source),
            svg,
            width,
            height,
        })
    }
}

/// The name a drawing of `source` in `colours` goes by.
pub(super) fn key_of(colours: &Colours, source: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    colours.hash(&mut hasher);
    source.hash(&mut hasher);
    hasher.finish()
}

/// The width of `text` at `size` in the face its family and weight name, as the core sets
/// words (`typeface`): the monospace for a code face, the interface face for any other.
fn measured(text: &str, size: f64, (family, weight): (Option<&str>, Option<&str>)) -> f64 {
    let mono = family.is_some_and(|family| family.contains("mono"));
    let weight = match weight {
        Some(BOLD) => Font::BOLD,
        Some(number) => number.parse().unwrap_or(Font::REGULAR),
        None => Font::REGULAR,
    };
    let font = Font {
        weight,
        ..if mono {
            Font::mono(size)
        } else {
            Font::sans(size, weight)
        }
    };
    crate::text::typeface::width(text, font)
}

/// `rgb` written `#RRGGBB`.
fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02X}{green:02X}{blue:02X}")
}

/// `from` moved `share` of the way to `to`.
pub(super) fn mixed(from: [u8; 3], to: [u8; 3], share: f64) -> [u8; 3] {
    std::array::from_fn(|at| {
        let (from, to) = (f64::from(from[at]), f64::from(to[at]));
        (from + (to - from) * share).round().clamp(0.0, 255.0) as u8
    })
}

/// How much of the text's colour a box's outline takes on the page's colour.
const BORDER_SHARE: f64 = 0.35;
/// How much of it a group of boxes, a note and an emphasised box take on the ground.
const CONTAINER_SHARE: f64 = 0.05;
const CALLOUT_SHARE: f64 = 0.10;
const EMPHASIS_SHARE: f64 = 0.14;
/// How much of it a guide (a gridline, a lifeline) takes on the ground.
const GUIDE_SHARE: f64 = 0.18;
/// How much of a data colour a box filled with it takes on the page's colour, so the words on
/// it read in the text's colour.
const FILL_SHARE: f64 = 0.30;

/// Merman's theme document for `colours` (Theme v2): the app's faces and corners, flat as a
/// view's surfaces are, its one appearance in the theme's colours.
fn document(colours: &Colours) -> String {
    let Colours {
        look,
        ground,
        surface,
        ink,
        muted,
        data,
        faces: _,
        narrow,
    } = *colours;
    let density = if narrow { "compact" } else { "balanced" };
    let appearance = match look {
        crate::highlight::Look::Dark => "dark",
        crate::highlight::Look::Light => "light",
    };
    let list = |colours: &mut dyn Iterator<Item = [u8; 3]>| {
        colours
            .map(|colour| format!("\"{}\"", hex(colour)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let inks = list(&mut data.iter().copied());
    let fills = list(
        &mut data
            .iter()
            .map(|colour| mixed(surface, *colour, FILL_SHARE)),
    );
    let mut json = String::new();
    let _ = write!(
        json,
        r#"{{
  "schema_version": 2,
  "id": "northroom",
  "name": "Northroom",
  "category": "reading",
  "default_appearance": "{appearance}",
  "typography": {{
    "sans": ["system-ui", "sans-serif"],
    "mono": ["ui-monospace", "monospace"],
    "serif": ["ui-serif", "serif"],
    "body_family": "sans",
    "title_family": "sans",
    "code_family": "mono",
    "base_size_px": {WORDS_SIZE},
    "title_weight": 600,
    "label_weight": 400
  }},
  "form": {{
    "density": "{density}",
    "radius": 6,
    "container_radius": 10,
    "stroke_width": 1,
    "connector_width": 1.25,
    "edge_style": "curved",
    "marker_style": "classic",
    "edge_label_bg": "auto",
    "elevation": "flat",
    "chart": {{
      "gridlines": true,
      "bar_radius": 4,
      "line_markers": true,
      "pie_gap_px": 1.5,
      "pie_opacity": 1.0
    }}
  }},
  "appearances": {{
    "{appearance}": {{
      "seed": {{
        "canvas": "{canvas}",
        "surface": "{surface}",
        "ink": "{ink}",
        "accent": "{ink}",
        "callout": "{callout}"
      }},
      "roles": {{
        "surface.container": "{container}",
        "surface.emphasis": "{emphasis}",
        "stroke.border": "{border}",
        "stroke.connector": "{muted}",
        "stroke.guide": "{guide}",
        "text.muted": "{muted}",
        "text.callout": "{ink}",
        "text.on_emphasis": "{ink}"
      }},
      "data": {{
        "ink": [{inks}],
        "fill": [{fills}],
        "fill_ink": "{ink}"
      }}
    }}
  }}
}}"#,
        canvas = hex(ground),
        surface = hex(surface),
        ink = hex(ink),
        muted = hex(muted),
        callout = hex(mixed(ground, ink, CALLOUT_SHARE)),
        container = hex(mixed(ground, ink, CONTAINER_SHARE)),
        emphasis = hex(mixed(ground, ink, EMPHASIS_SHARE)),
        border = hex(mixed(surface, ink, BORDER_SHARE)),
        guide = hex(mixed(ground, ink, GUIDE_SHARE)),
    );
    json
}

/// A drawer kept for the colours it was last made for, made anew when they change.
pub(super) struct Kept {
    drawer: Option<(Colours, Result<Drawer, Arc<str>>)>,
}

impl Kept {
    pub(super) const fn new() -> Self {
        Self { drawer: None }
    }

    /// The drawer for `colours`, made if the one kept is for others; why none, when Merman
    /// refuses the theme.
    pub(super) fn for_colours(&mut self, colours: Colours) -> Result<&Drawer, Arc<str>> {
        if self
            .drawer
            .as_ref()
            .is_some_and(|(kept, _)| *kept != colours)
        {
            self.drawer = None;
        }
        let (_, drawer) = self
            .drawer
            .get_or_insert_with(|| (colours, Drawer::new(colours).map_err(Arc::from)));
        drawer.as_ref().map_err(Arc::clone)
    }
}
