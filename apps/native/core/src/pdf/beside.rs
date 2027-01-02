//! Public documents as another reader, hayro, draws them, beside ours: what it shows and ours
//! leaves out is a fault of ours. Run each night (`slow-checks.yml`), as the documents are on
//! other people's servers.
//!
//! The other PDF tests draw files a test wrote. All of them passed while tax forms had lost their
//! digits and everything saved on a Mac its words.

use super::*;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use std::path::{Path, PathBuf};
use std::process::Command as Program;

/// What people open, by the programs that made it: each writes its fonts and pictures its own way.
const DOCUMENTS: &[&str] = &[
    "https://arxiv.org/pdf/1706.03762",
    "https://www.berkshirehathaway.com/2024ar/2024ar.pdf",
    "https://bitcoin.org/bitcoin.pdf",
    "https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf",
    "https://www.federalreserve.gov/monetarypolicy/files/fomcminutes20241218.pdf",
    "https://www.federalreserve.gov/monetarypolicy/files/monetary20241218a1.pdf",
    "https://www.irs.gov/pub/irs-pdf/f1040.pdf",
    "https://www.irs.gov/pub/irs-pdf/f1099b.pdf",
    "https://www.irs.gov/pub/irs-pdf/f4868.pdf",
    "https://www.irs.gov/pub/irs-pdf/f8949.pdf",
    "https://www.uscis.gov/sites/default/files/document/forms/i-9-paper-version.pdf",
    "https://www.irs.gov/pub/irs-pdf/fss4.pdf",
    "https://www.irs.gov/pub/irs-pdf/fw4.pdf",
    "https://www.irs.gov/pub/irs-pdf/fw9.pdf",
    "https://arxiv.org/pdf/2005.14165",
    "https://www.berkshirehathaway.com/letters/2024ltr.pdf",
    "https://www.medicare.gov/Pubs/pdf/10050-medicare-and-you.pdf",
    "https://nvlpubs.nist.gov/nistpubs/FIPS/NIST.FIPS.180-4.pdf",
    "https://www.irs.gov/pub/irs-pdf/p501.pdf",
    "https://www.irs.gov/pub/irs-pdf/p550.pdf",
    "https://www.rfc-editor.org/rfc/rfc9110.pdf",
    "https://www.irs.gov/pub/irs-pdf/f1040sd.pdf",
    "https://www.supremecourt.gov/opinions/23pdf/22-451_7m58.pdf",
    "https://raw.githubusercontent.com/mozilla/pdf.js/master/web/compressed.tracemonkey-pldi-09.pdf",
    "https://ethereum.github.io/yellowpaper/paper.pdf",
];

/// The pages of each that are drawn.
const PAGES: usize = 8;
/// How wide a page is drawn, in pixels, and the parts it is looked at in.
const WIDTH: f64 = 900.0;
const COLUMNS: usize = 60;
const ROWS: usize = 78;
/// The ink that makes a part worth looking at: about a letter's.
const INKED: f64 = 4.0;

/// A page's ink, part by part. A pixel's ink is how much darker it is than the lightest beside
/// it, so words count on any ground and a flat colour doesn't.
struct Ink(Vec<f64>);

impl Ink {
    fn of(width: usize, height: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Self {
        let light: Vec<i32> = (0..width * height)
            .map(|at| {
                let [red, green, blue, _] = pixel(at % width, at / width).map(i32::from);
                (77 * red + 150 * green + 29 * blue) >> 8
            })
            .collect();
        let mut parts = vec![0.0; COLUMNS * ROWS];
        for (y, x) in (2..height - 2).flat_map(|y| (2..width - 2).map(move |x| (y, x))) {
            let lightest = [y - 2, y, y + 2]
                .into_iter()
                .flat_map(|y| [x - 2, x, x + 2].map(|x| light[y * width + x]))
                .max()
                .expect("nine");
            let ink = f64::from(lightest - light[y * width + x]) / 255.0;
            parts[y * ROWS / height * COLUMNS + x * COLUMNS / width] += ink;
        }
        Ink(parts)
    }

    /// How many parts hold ink.
    fn inked(&self) -> usize {
        self.0.iter().filter(|ink| **ink >= INKED).count()
    }

    /// How many parts hold ink here and less than a quarter of it in `other`, where a little to
    /// the side is no loss.
    fn lost_in(&self, other: &Ink) -> usize {
        let near = |at: usize| {
            let (column, row) = (at % COLUMNS, at / COLUMNS);
            let beside = (row.saturating_sub(1)..=(row + 1).min(ROWS - 1))
                .flat_map(|row| {
                    (column.saturating_sub(1)..=(column + 1).min(COLUMNS - 1))
                        .map(move |column| row * COLUMNS + column)
                })
                .map(|beside| other.0[beside])
                .fold(0.0, f64::max);
            other.0[at].max(beside * 0.35)
        };
        (0..self.0.len())
            .filter(|at| self.0[*at] >= INKED && near(*at) < self.0[*at] / 4.0)
            .count()
    }
}

/// A page as the app shows it: our layers, and between them the JPEGs left to the system.
fn ours(document: &Document, page: &Page) -> Ink {
    let scale = WIDTH / page.size().0;
    let (width, height) = (WIDTH as usize, (page.size().1 * scale) as usize);
    let mut shown = raster::Canvas::new(width, height);
    shown.shade(|_| Some([1.0; 4]), None);
    let mut sources = Vec::new();
    for item in slide_of(document, page, 0, &mut sources).items {
        let Item::Picture(placed) = item else {
            continue;
        };
        match sources[placed.picture] {
            Source::PdfLayer { layer, .. } => {
                let mut renderer = render::Renderer::new(width, height, layer);
                run_page(document, page, &mut renderer, scale);
                shown.composite(&renderer.canvas, 1.0, None);
            }
            Source::PdfPicture { picture, .. } => {
                let mut extractor = render::Extractor::new(picture);
                run_page(document, page, &mut extractor, 1.0);
                if let Some(jpeg) = extractor.found.as_deref().and_then(image::decode_jpeg) {
                    draw_jpeg(&mut shown, &jpeg, &placed, scale);
                }
            }
            _ => {}
        }
    }
    Ink::of(width, height, |x, y| shown.pixel(x, y))
}

/// Draws a picture as the system does, whole behind the frame that cuts it.
fn draw_jpeg(shown: &mut raster::Canvas, jpeg: &image::Picture, placed: &Placed, scale: f64) {
    let [left, top, right, bottom] = placed.crop;
    let frame = placed.frame;
    let (width, height) = (
        frame.width / (1.0 - left - right) * scale,
        frame.height / (1.0 - top - bottom) * scale,
    );
    let (x, y) = (frame.x * scale, frame.y * scale);
    let (far_x, far_y) = (x + frame.width * scale, y + frame.height * scale);
    let cut = [
        Command::Move(x, y),
        Command::Line(far_x, y),
        Command::Line(far_x, far_y),
        Command::Line(x, far_y),
        Command::Close,
    ];
    let cut = shown.clip_mask(&cut, raster::FillRule::Nonzero, None);
    let place = [
        width,
        0.0,
        0.0,
        -height,
        x - left * width,
        y - top * height + height,
    ];
    shown.image(
        &jpeg.rgba,
        (jpeg.width, jpeg.height),
        place,
        1.0,
        Some(&cut),
    );
}

/// A page as hayro draws it.
fn theirs(page: &hayro::hayro_syntax::page::Page) -> Ink {
    let scale = WIDTH as f32 / page.render_dimensions().0;
    let drawn = hayro::render(
        page,
        &hayro::RenderCache::new(),
        &InterpreterSettings::default(),
        &hayro::RenderSettings::default(),
        &hayro::PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let (width, height) = (usize::from(drawn.width()), usize::from(drawn.height()));
    let pixels = drawn.data_as_u8_slice();
    Ink::of(width, height, |x, y| {
        let at = (y * width + x) * 4;
        [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
    })
}

/// The document at `address`, kept in the computer's folder for such things once it is fetched.
fn fetched(address: &str) -> Option<Vec<u8>> {
    let folder = std::env::temp_dir().join("northroom-pdf-documents");
    std::fs::create_dir_all(&folder).expect("a folder");
    let name: String = address
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() {
                letter
            } else {
                '-'
            }
        })
        .collect();
    let file: PathBuf = folder.join(name);
    if !file.exists() {
        fetch(address, &file);
    }
    std::fs::read(&file).ok()
}

fn fetch(address: &str, file: &Path) {
    let part = file.with_extension("part");
    let got = Program::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--retry", "3", "--max-time", "300", "--output"])
        .arg(&part)
        .arg(address)
        .status()
        .is_ok_and(|status| status.success());
    if got {
        std::fs::rename(&part, file).expect("kept");
    }
}

/// What is missing from the first pages of the document at `address`, a line for each page, and
/// how many parts of them ours lost; `None` when it could not be fetched.
fn compared(address: &str) -> Option<(String, usize)> {
    let bytes = fetched(address)?;
    let (document, pages) = open_pages(bytes.clone(), None).expect("ours reads it");
    let beside = Pdf::new(bytes).expect("hayro reads it");
    let mut said = String::new();
    let mut lost = 0;
    for (number, (page, other)) in pages.iter().zip(beside.pages().iter()).enumerate() {
        if number == PAGES {
            break;
        }
        let (ours, theirs) = (ours(&document, page), theirs(other));
        let missing = theirs.lost_in(&ours);
        lost += missing;
        said += &format!(
            "{address} page {}: {missing} of {} parts lost, {} by hayro\n",
            number + 1,
            theirs.inked(),
            ours.lost_in(&theirs),
        );
    }
    Some((said, lost))
}

#[test]
#[ignore = "fetches public documents"]
fn ours_shows_what_another_reader_shows() {
    let told: Vec<Option<(String, usize)>> = std::thread::scope(|scope| {
        let threads: Vec<_> = DOCUMENTS
            .iter()
            .map(|address| scope.spawn(|| compared(address)))
            .collect();
        threads
            .into_iter()
            .map(|thread| thread.join().expect("compared"))
            .collect()
    });
    for (address, told) in DOCUMENTS.iter().zip(&told) {
        match told {
            Some((said, _)) => eprint!("{said}"),
            None => eprintln!("{address} could not be fetched"),
        }
    }
    let lost: usize = told.iter().flatten().map(|(_, lost)| lost).sum();
    assert_eq!(lost, 0, "parts that hayro shows and ours doesn't");
}
