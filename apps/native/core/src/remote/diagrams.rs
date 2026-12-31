//! A Mermaid diagram as a device draws it (ADR-0015, ADR-0016): the SVG the core draws for its own
//! views (`diagram`), in colours that read on the ground the device says it draws it on. A device
//! holds none of Mermaid's parsers or layouts: it sends a diagram's source, wherever it read it (what
//! an agent said, a page, a `.mmd` file), and is sent the drawing, so all three are one ask. Both of a
//! device's looks come in one answer, so one that turns from light to dark asks nothing again.

use crate::diagram::{drawn_now, Colours, Drawn};
use crate::remote::colours::rgb;
use serde::{Deserialize, Serialize};

/// The most bytes of one look's SVG sent: two of them keep well inside the link's 4 MiB for a
/// message. The largest of the 287 diagrams Merman was tried on is a tenth of it.
const SVG_MOST_BYTES: usize = 1024 * 1024;
/// Why a diagram past it is not sent.
const TOO_LARGE: &str = "Its drawing is too large to send.";
/// Why a diagram asked for in what is no colour is not drawn.
const NO_COLOUR: &str = "Its colours could not be read.";

/// What a device draws a diagram on in one look, and writes its words in, each `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Paper {
    pub ground: String,
    pub ink: String,
}

impl Paper {
    /// The colours a diagram is drawn in on it; `None` when one is not `#rrggbb`.
    fn colours(&self) -> Option<Colours> {
        Some(Colours::on(rgb(&self.ground)?, rgb(&self.ink)?))
    }
}

/// A diagram drawn in one look: its SVG, and the size it is drawn at, in points.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sketch {
    pub svg: String,
    pub width: f64,
    pub height: f64,
}

/// `source` drawn on `paper`; why not, in one line.
fn sketch(source: &str, paper: &Paper) -> Result<Sketch, String> {
    let colours = paper.colours().ok_or(NO_COLOUR)?;
    match drawn_now(source, colours) {
        Drawn::Whole(drawing) if drawing.svg.len() > SVG_MOST_BYTES => Err(TOO_LARGE.to_owned()),
        Drawn::Whole(drawing) => Ok(Sketch {
            svg: drawing.svg.clone(),
            width: drawing.width,
            height: drawing.height,
        }),
        Drawn::Refused(why) => Err(why.to_string()),
        // `drawn_now` waits until it is made.
        Drawn::Waiting => Err(String::new()),
    }
}

/// `source` drawn in a device's light and dark looks; why not, in one line.
pub fn sketches(source: &str, light: &Paper, dark: &Paper) -> Result<[Sketch; 2], String> {
    Ok([sketch(source, light)?, sketch(source, dark)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paper(ground: &str, ink: &str) -> Paper {
        Paper {
            ground: ground.to_owned(),
            ink: ink.to_owned(),
        }
    }

    #[test]
    fn a_diagram_is_drawn_in_both_looks_its_words_in_the_devices_own_colour() {
        let (light, dark) = (paper("#ffffff", "#102030"), paper("#2c2c2e", "#f0e0d0"));
        let source = "flowchart TD\n  Ask[Ask for it] --> Made[Made]\n";
        let [light, dark] = sketches(source, &light, &dark).expect("a flowchart is drawn");
        assert!(light.svg.contains("Ask for it") && light.svg.contains("#102030"));
        assert!(dark.svg.contains("#F0E0D0") && !dark.svg.contains("#102030"));
        // One layout, whatever its colours: a device that changes looks moves nothing.
        assert_eq!((light.width, light.height), (dark.width, dark.height));
        assert!(light.width > 0.0 && light.height > 0.0);
    }

    #[test]
    fn what_cannot_be_drawn_says_why_in_a_line() {
        let page = paper("#ffffff", "#000000");
        let why = sketches("flowchart TD\n  A[never closed\n", &page, &page).unwrap_err();
        assert!(!why.is_empty() && !why.contains('\n'), "{why}");
        let bad = paper("white", "#000000");
        assert_eq!(
            sketches("flowchart TD\n  A --> B\n", &page, &bad),
            Err(NO_COLOUR.to_owned())
        );
    }
}
