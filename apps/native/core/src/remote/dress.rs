//! The theme in use as a paired phone dresses in it (ADR-0027): the colours a widget's page has
//! here, the painting with what moves in it and the glass text stands on over it, and the heading
//! face. The phone draws the scene with this computer's own shader (`scene::sent`), so what is
//! kept of a theme is kept here once.
//!
//! The files go apart from the words (`Ask::Art`), each named by what it holds: a phone that has
//! one keeps it, and asks for nothing twice.

use super::protocol::{Dress, Look, Looks, Pictured, Piece, Stamp};
use crate::scene::sent::Blur;
use crate::scene::{Air, Pixels, Pressed, Stage};
use crate::settings::appearance::{Choice, Settings};
use crate::skin::{FaceRole, ShownScene, Skin};
use crate::theme::{derive, oklch_to_srgb8, Mode, OnGlass, Theme, Token};
use crate::Relock;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A picture or a face larger than this stays here, and the phone shows the theme without it.
const ART_MOST_BYTES: u64 = 32 * 1024 * 1024;
/// The size a picture is measured at for what text on it needs, as the shell measures its own.
const MEASURED_AT: u32 = 640;

/// A file of the theme a phone may ask for.
#[derive(Clone)]
struct Art {
    name: String,
    /// What it was made from; the shader is made from nothing.
    from: Option<(PathBuf, Stamp)>,
    /// What is sent, when that is not the file as it is.
    made: Option<Arc<Vec<u8>>>,
}

/// The looks last made, and the art they name.
#[derive(Default)]
struct Kept {
    /// The theme's revision they were made at.
    revision: Option<u64>,
    looks: Option<Arc<Looks>>,
    art: Vec<Art>,
    making: bool,
}

static KEPT: Mutex<Kept> = Mutex::new(Kept {
    revision: None,
    looks: None,
    art: Vec::new(),
    making: false,
});

/// The theme for a phone's light and dark looks. Making one reads pictures, so that is done on a
/// thread of its own, and until it is done the last one holds.
pub(crate) fn looks() -> Option<Arc<Looks>> {
    let mut kept = KEPT.relock();
    if kept.revision != Some(crate::ffi::nr_theme_revision()) && !kept.making {
        kept.making = std::thread::Builder::new()
            .name("phone theme".to_owned())
            .spawn(make)
            .is_ok();
    }
    kept.looks.clone()
}

/// Up to `length` bytes from byte `from` of the art called `name`, while the theme in use has it.
pub(crate) fn piece(name: &str, from: u64, length: usize) -> Option<Piece> {
    let art = {
        let kept = KEPT.relock();
        kept.art.iter().find(|art| art.name == name)?.clone()
    };
    art.piece(from, length)
}

impl Art {
    fn piece(&self, from: u64, length: usize) -> Option<Piece> {
        if let Some(made) = &self.made {
            return Some(super::run::piece_of(made, from, length));
        }
        let (path, stamp) = self.from.as_ref()?;
        // Written over since, it is no longer what it was called.
        let piece = super::run::read_piece(path, from, length).ok()?;
        (Stamp::of(path) == Some(*stamp)).then_some(piece)
    }
}

fn make() {
    let settings = crate::ffi::with_appearance(|settings| settings.clone());
    let unread = unread(&settings);
    unread.iter().for_each(|path| measure(path));
    if !unread.is_empty() {
        // A theme may have taken its colours from one of them.
        crate::notify_changed();
    }
    let revision = crate::ffi::nr_theme_revision();
    let settings = crate::ffi::with_appearance(|settings| settings.clone());
    let mut art = Shelf {
        before: KEPT.relock().art.clone(),
        now: Vec::new(),
    };
    let looks = looks_of(&settings, &mut art);
    let mut kept = KEPT.relock();
    if let Some(looks) = looks {
        kept.looks = Some(Arc::new(looks));
        kept.art = art.now;
    }
    kept.revision = Some(revision);
    kept.making = false;
}

/// The pictures of the theme in use that no one measured: the shell reads those it shows, and a
/// phone may show the other mode's.
fn unread(settings: &Settings) -> Vec<PathBuf> {
    let Some(chosen) = settings.folder_skin() else {
        return Vec::new();
    };
    let mut unread = Vec::new();
    for mode in [Mode::Light, Mode::Dark] {
        let painted = chosen.shown_scene(mode, settings.sky()).painted;
        for path in [painted.picture, painted.night].into_iter().flatten() {
            if crate::skin::reading(&path).is_none() && !unread.contains(&path) {
                unread.push(path);
            }
        }
    }
    unread
}

/// Measures the picture at `path` as the shell does (`app_ffi::picture_read`). One the system
/// cannot read, a drawing in vectors among them, stays unmeasured, and no phone shows it.
fn measure(path: &Path) {
    if let Some(small) = decoded(path).map(|read| smaller(read, MEASURED_AT)) {
        crate::app_ffi::picture_read(path, &as_measured(&small));
    }
}

fn as_measured(pixels: &Pixels) -> crate::skin::picture::Pixels<'_> {
    crate::skin::picture::Pixels {
        width: pixels.width as usize,
        height: pixels.height as usize,
        bgra: &pixels.bgra,
    }
}

fn decoded(path: &Path) -> Option<Pixels> {
    pixels(&crate::skin::file_at_most(path, ART_MOST_BYTES)?)
}

fn pixels(bytes: &[u8]) -> Option<Pixels> {
    let read = crate::model::picture::decode(bytes)?;
    let mut bgra = read.rgba;
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Pixels {
        width: read.width,
        height: read.height,
        bgra,
    })
}

/// `pixels` halved until its long side is at most twice `most`.
fn smaller(mut pixels: Pixels, most: u32) -> Pixels {
    while pixels.width.max(pixels.height) > most * 2 {
        pixels = pixels.halved();
    }
    pixels
}

/// How a file of the theme goes to a phone.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Goes {
    AsItIs,
    /// As something made from it.
    Made,
}

/// The art of the looks being made, with that of the last ones, whose names need no working out
/// again while their files are as they were.
#[derive(Default)]
struct Shelf {
    before: Vec<Art>,
    now: Vec<Art>,
}

impl Shelf {
    /// The name of the file at `path`, sent as it is.
    fn file(&mut self, path: &Path) -> Option<String> {
        self.put(path, Goes::AsItIs, |bytes| Some((name_of(&bytes), None)))
    }

    /// The name of the depth at `path`, sent as the shader reads it.
    fn depth(&mut self, path: &Path) -> Option<String> {
        self.put(path, Goes::Made, |bytes| {
            let depth = smaller(pixels(&bytes)?, crate::scene::DEPTH_DETAIL);
            let made = crate::scene::sent::depth(&depth);
            Some((name_of(&made), Some(Arc::new(made))))
        })
    }

    fn shader(&mut self) -> Option<String> {
        let shader = crate::scene::sent::shader()?;
        let known = self.before.iter().find(|art| art.from.is_none());
        let art = match known {
            Some(art) => art.clone(),
            None => {
                let made = serde_json::to_vec(shader).ok()?;
                Art {
                    name: name_of(&made),
                    from: None,
                    made: Some(Arc::new(made)),
                }
            }
        };
        Some(self.keep(art))
    }

    fn put(
        &mut self,
        path: &Path,
        goes: Goes,
        read: impl FnOnce(Vec<u8>) -> Option<(String, Option<Arc<Vec<u8>>>)>,
    ) -> Option<String> {
        let from = Some((path.to_path_buf(), Stamp::of(path)?));
        let known = self
            .now
            .iter()
            .chain(&self.before)
            .find(|art| art.from == from && art.made.is_some() == (goes == Goes::Made));
        let art = match known {
            Some(art) => art.clone(),
            None => {
                let (name, made) = read(crate::skin::file_at_most(path, ART_MOST_BYTES)?)?;
                Art { name, from, made }
            }
        };
        Some(self.keep(art))
    }

    fn keep(&mut self, art: Art) -> String {
        let name = art.name.clone();
        if !self.now.iter().any(|kept| kept.name == name) {
            self.now.push(art);
        }
        name
    }
}

fn name_of(bytes: &[u8]) -> String {
    crate::digest::sha256_hex(bytes)[..32].to_owned()
}

fn looks_of(settings: &Settings, art: &mut Shelf) -> Option<Looks> {
    let chosen = settings.folder_skin();
    let light = look_of(settings, chosen.as_ref(), Mode::Light, art)?;
    let dark = look_of(settings, chosen.as_ref(), Mode::Dark, art)?;
    let pictured = [&light, &dark].iter().any(|look| {
        look.dress
            .as_ref()
            .is_some_and(|dress| dress.picture.is_some())
    });
    Some(Looks {
        light,
        dark,
        mode: held(settings),
        moves: settings.motion,
        shader: pictured.then(|| art.shader()).flatten(),
    })
}

/// The mode a phone keeps to, when the person chose one here or left it to the sun; `None` leaves
/// it to the phone's own, as it is left to the computer's here.
fn held(settings: &Settings) -> Option<&'static str> {
    if settings.sky().is_none() && settings.theme == Choice::System {
        return None;
    }
    Some(match settings.mode(false) {
        Mode::Light => "light",
        Mode::Dark => "dark",
    })
}

fn look_of(
    settings: &Settings,
    chosen: Option<&Skin>,
    mode: Mode,
    art: &mut Shelf,
) -> Option<Look> {
    let mut appearance = settings.theme_of(mode).appearance();
    let scene = chosen.map(|chosen| (chosen, chosen.shown_scene(mode, settings.sky())));
    let picture = scene.as_ref().and_then(|(chosen, scene)| {
        // A phone has glass over every picture, one that this computer shows without it too.
        appearance.picture = Some(settings.behind(chosen, scene, mode, true)?);
        art.file(scene.painted.picture.as_deref()?)
    });
    if picture.is_none() {
        appearance.picture = None;
    }
    let theme = derive(&appearance, mode)?;
    let heading = chosen
        .and_then(|chosen| chosen.face(FaceRole::Heading))
        .and_then(|face| art.file(&face));
    let pictured = picture.zip(scene).map(|(picture, (chosen, scene))| {
        let made = Pressed::from(&settings.glass_of(chosen));
        pictured(picture, &scene, &theme, made, art)
    });
    let mut look = Look::of(&theme);
    look.dress = Some(Dress {
        colors: colors(&theme, pictured.is_some()),
        picture: pictured,
        heading,
    });
    Some(look)
}

fn pictured(
    picture: String,
    scene: &ShownScene,
    theme: &Theme,
    made: Pressed,
    art: &mut Shelf,
) -> Pictured {
    let painted = &scene.painted;
    let night = painted.night.as_deref().and_then(|night| art.file(night));
    let air = Air {
        moves: scene.moves.clone(),
        light: scene.light,
    };
    let rgb = |token| {
        let [r, g, b] = oklch_to_srgb8(theme.token(token).0);
        [r, g, b].map(|part| f32::from(part) / 255.0)
    };
    let ground = rgb(Token::Ground);
    let edge = crate::scene::rim(ground, rgb(Token::Foreground), rgb(Token::Popover));
    let [r, g, b] = ground;
    let glass = Stage {
        tint: [r, g, b, theme.token(Token::Ground).1 as f32],
        edge,
        veil: theme.token(Token::Scene).1 as f32,
        holds: theme.glass_holds(),
        glass: made,
        ..Stage::default()
    };
    let worst = theme.veil.map_or(theme.background, |veil| veil.ground);
    Pictured {
        worst: hex(oklch_to_srgb8(worst)),
        depth: painted.depth.as_deref().and_then(|depth| art.depth(depth)),
        scene: crate::scene::sent::at_rest(&air, night.is_some(), glass),
        blur: Blur::of(made),
        picture,
        night,
    }
}

/// Every colour of `theme` as a widget's page has it: over `glass`, or on a ground of its own.
fn colors(theme: &Theme, glass: bool) -> std::collections::BTreeMap<&'static str, String> {
    let text = theme.token(Token::Foreground).0;
    Token::ALL
        .into_iter()
        .map(|token| {
            let (own, alpha) = theme.token(token);
            let (colour, alpha) = match token.on_glass() {
                OnGlass::Clear if glass => (own, 0.0),
                OnGlass::OfText(share) if glass => (text, f64::from(share)),
                OnGlass::Itself | OnGlass::Clear | OnGlass::OfText(_) => (own, alpha),
            };
            let alpha = (alpha * 255.0).round() as u8;
            let colour = format!("{}{alpha:02x}", hex(oklch_to_srgb8(colour)));
            (token.name(), colour)
        })
        .collect()
}

fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

#[cfg(test)]
mod tests;
