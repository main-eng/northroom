//! Skins (ADR-0027): the person's look for the whole app. A skin is one of the presets the app
//! ships, or a folder named `<name>.nrskin` in the `skins` folder beside the settings file,
//! holding a `skin.json` and what it names. Nothing in a skin runs: it is colours and a picture,
//! so a skin from anyone is safe to open, and an agent can write one.
//!
//! ```json
//! { "name": "Sakura Dusk", "picture": "wallpaper.jpg", "strength": 45,
//!   "dark": { "accent": "#FF8FB1", "needsYou": "#FFB347" } }
//! ```
//!
//! Every key is optional. A colour a skin leaves out is taken from its picture
//! (`picture::read`), then from Northroom's own look.

pub mod art;
pub mod fonts;
pub mod picture;
pub mod scene;
pub mod shipped;

use crate::settings::appearance::PRESETS;
use crate::theme::Mode;
use crate::Relock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// The skins folder's name, beside the settings file.
pub const FOLDER: &str = "skins";
/// A skin folder's name ends with this.
pub const EXTENSION: &str = "nrskin";
/// The file in a skin folder that describes it.
pub const FILE: &str = "skin.json";
/// How much of a skin's picture shows when neither the skin nor the person says, 0 to 100.
pub const STRENGTH: f64 = 45.0;
/// A `skin.json` larger than this is left out: its colours and names take a few hundred bytes.
const MOST_DESCRIBED: u64 = 1024 * 1024;

/// The bytes of the file at `path`, when it is a plain file of at most `most` bytes. A skin is a
/// folder from anyone, and an archive keeps links: one in it to a device, a pipe or a file still
/// growing is not read, since reading it would never end, or would fill the memory, on the thread
/// that asked.
pub(crate) fn file_at_most(path: &Path, most: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let found = std::fs::metadata(path).ok()?;
    if !found.is_file() || found.len() > most {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(most + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

/// One mode's colours as a skin names them, each `#RRGGBB`; empty ones are left to the picture
/// and to Northroom. What it draws in that mode, when it differs from what the skin draws in
/// both (`Drawn`), is named here too.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Colors {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub background: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub foreground: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub accent: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cta: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contrast: Option<f64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub needs_you: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub finished: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub working: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub idle: String,
    /// The terminal's sixteen named colours in the ANSI order; without them the theme's own
    /// give them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub terminal: Vec<String>,
    /// What this mode draws in place of what the skin draws in both: a night scene, oak for a
    /// sidebar that is parchment by day.
    #[serde(flatten)]
    pub drawn: Drawn,
}

/// What a skin draws besides its colours, each a file in its folder: its picture, the materials
/// of the title bar and the sidebar, and its frames. Named at the top of `skin.json` for both
/// modes; a mode names its own (`Colors::drawn`) to differ.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Drawn {
    /// A picture file, or a scene in vectors (`.svg`, `art::scene_svg`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub picture: String,
    /// How near each spot of the picture is, as a picture of its own in greys, white the
    /// nearest: what the scene moves by (`scene`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub depth: String,
    /// What moves in the picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<scene::Scene>,
    #[serde(skip_serializing_if = "Surfaces::is_empty")]
    pub materials: Surfaces,
    #[serde(skip_serializing_if = "Frames::is_empty")]
    pub frames: Frames,
}

/// A file for each surface a skin may lay a material on: tiled under the surface's words, under
/// as much of its colour as text needs to read (`theme::Veil`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Surfaces {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title_bar: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sidebar: String,
}

impl Surfaces {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A skin's frames, each an SVG drawn where no words are, in the room each part already has
/// (`art::frame`): along the title bar's foot, down the sidebar's edge, and on the line above the
/// sessions list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Frames {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title_bar: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sidebar: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub divider: String,
}

impl Frames {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A surface a skin may lay a material on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    TitleBar,
    Sidebar,
}

impl Surface {
    pub const ALL: [Surface; 2] = [Surface::TitleBar, Surface::Sidebar];

    /// The surface as the shell names it.
    pub fn name(self) -> &'static str {
        match self {
            Surface::TitleBar => "title-bar",
            Surface::Sidebar => "sidebar",
        }
    }

    pub fn named(name: &str) -> Option<Surface> {
        Self::ALL.into_iter().find(|surface| surface.name() == name)
    }

    fn of(self, surfaces: &Surfaces) -> &String {
        match self {
            Surface::TitleBar => &surfaces.title_bar,
            Surface::Sidebar => &surfaces.sidebar,
        }
    }
}

/// Where a skin's frame is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Frame {
    /// Along the title bar's foot, repeated across.
    TitleBar,
    /// Down the sidebar's right edge, repeated down.
    Sidebar,
    /// Centred on the line above the sessions list.
    Divider,
}

impl Frame {
    pub const ALL: [Frame; 3] = [Frame::TitleBar, Frame::Sidebar, Frame::Divider];

    /// The frame as the shell names it.
    pub fn name(self) -> &'static str {
        match self {
            Frame::TitleBar => "title-bar",
            Frame::Sidebar => "sidebar",
            Frame::Divider => "divider",
        }
    }

    pub fn named(name: &str) -> Option<Frame> {
        Self::ALL.into_iter().find(|frame| frame.name() == name)
    }

    fn of(self, frames: &Frames) -> &String {
        match self {
            Frame::TitleBar => &frames.title_bar,
            Frame::Sidebar => &frames.sidebar,
            Frame::Divider => &frames.divider,
        }
    }
}

impl Colors {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A skin's `skin.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Described {
    pub name: String,
    /// What it draws in both modes: its picture, its materials and frames.
    #[serde(flatten)]
    pub drawn: Drawn,
    /// How much of the picture shows, 0 to 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<f64>,
    #[serde(skip_serializing_if = "Colors::is_empty")]
    pub light: Colors,
    #[serde(skip_serializing_if = "Colors::is_empty")]
    pub dark: Colors,
    #[serde(skip_serializing_if = "Fonts::is_empty")]
    pub fonts: Fonts,
    #[serde(skip_serializing_if = "Sounds::is_empty")]
    pub sounds: Sounds,
    /// A skin the app ships (`shipped::ids`) whose materials, frames, glyphs, marks, faces and
    /// sounds this one takes where it names none of its own, keeping its own colours and picture:
    /// a picture of the person's in Kingdom's style.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub style: String,
    /// Words a search of the themes finds it by, besides its name: what its picture shows,
    /// its colours, its mood.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub keywords: String,
}

/// The sounds a skin plays as a session comes to need the person or finishes, each a short file
/// in its folder, while the person lets sounds play (`sound`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sounds {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub needs_you: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub finished: String,
}

impl Sounds {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What a skin's face is for (`Fonts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceRole {
    Interface,
    Code,
    Heading,
}

/// A moment a skin's sound marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    NeedsYou,
    Finished,
}

/// The faces a skin names, each a file in its folder (`fonts`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Fonts {
    /// In place of Inter, for every word of the interface.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub interface: String,
    /// In place of Geist Mono, for code in pages and conversations.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// For headings alone: the names of the session list's groups, a page's title, Settings'
    /// headings. Every other word keeps the interface face.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub heading: String,
}

impl Fonts {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A skin the person can choose.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin {
    /// A preset's id, or the folder's name (`Kingdom.nrskin`).
    pub id: String,
    pub name: String,
    /// `None` for a preset the app ships.
    pub folder: Option<PathBuf>,
    pub described: Described,
    /// The shipped skin it takes its style from (`Described::style`), as read with it.
    pub style: Option<Box<Skin>>,
}

impl Skin {
    /// The file `named` in the skin's own folder. A name that leaves the folder (`../x`, `/x`)
    /// names nothing.
    pub fn inside(&self, named: &str) -> Option<PathBuf> {
        let folder = self.folder.as_ref()?;
        let path = Path::new(named);
        let inside = !named.is_empty()
            && path
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
        inside.then(|| folder.join(path))
    }

    /// What `pick` takes of what the skin draws in `mode`: the mode's own, else the skin's for both,
    /// else its style's.
    fn drawn(&self, mode: Mode, pick: impl Fn(&Drawn) -> &String + Copy) -> Option<PathBuf> {
        self.own(mode, pick)
            .or_else(|| self.style.as_ref()?.drawn(mode, pick))
    }

    /// `drawn` with nothing of its style's.
    fn own(&self, mode: Mode, pick: impl Fn(&Drawn) -> &String) -> Option<PathBuf> {
        let own = pick(&self.colors(mode).drawn);
        self.inside(if own.is_empty() {
            pick(&self.described.drawn)
        } else {
            own
        })
    }

    /// The picture behind the window in `mode`, when the skin names one inside its own folder.
    pub fn picture(&self, mode: Mode) -> Option<PathBuf> {
        self.drawn(mode, |drawn| &drawn.picture)
    }

    /// The depth of `picture` in `mode`. A style's is of the style's own picture, and no other.
    pub fn depth(&self, mode: Mode) -> Option<PathBuf> {
        let style = || {
            let pictured = self.own(mode, |drawn| &drawn.picture).is_some();
            self.style.as_ref().filter(|_| !pictured)?.depth(mode)
        };
        self.own(mode, |drawn| &drawn.depth).or_else(style)
    }

    /// What moves in `picture` in `mode`: the mode's own, else the skin's for both. A style lends
    /// none, since it says where lamps and rain are in its own picture.
    pub fn scene(&self, mode: Mode) -> scene::Scene {
        let own = self.colors(mode).drawn.scene.as_ref();
        own.or(self.described.drawn.scene.as_ref())
            .cloned()
            .unwrap_or_default()
    }

    /// Whether the skin shows a picture in either mode.
    pub fn has_picture(&self) -> bool {
        [Mode::Light, Mode::Dark]
            .into_iter()
            .any(|mode| self.picture(mode).is_some())
    }

    /// Whether either mode's picture moves on this system: a scene, or a GIF.
    pub fn has_motion(&self) -> bool {
        [Mode::Light, Mode::Dark]
            .into_iter()
            .filter_map(|mode| self.picture(mode))
            .any(|path| is_scene(&path) || is_gif(&path))
    }

    /// The material laid on `surface` in `mode`.
    pub fn material(&self, mode: Mode, surface: Surface) -> Option<PathBuf> {
        self.drawn(mode, |drawn| surface.of(&drawn.materials))
    }

    /// The frame drawn at `frame` in `mode`.
    pub fn frame(&self, mode: Mode, frame: Frame) -> Option<PathBuf> {
        self.drawn(mode, |drawn| frame.of(&drawn.frames))
    }

    /// Whether the skin names a sound for either moment.
    pub fn has_sounds(&self) -> bool {
        [Moment::NeedsYou, Moment::Finished]
            .into_iter()
            .any(|moment| self.sound(moment).is_some())
    }

    /// The sound played at `moment`: the skin's own, else its style's.
    pub fn sound(&self, moment: Moment) -> Option<PathBuf> {
        let sounds = &self.described.sounds;
        self.inside(match moment {
            Moment::NeedsYou => &sounds.needs_you,
            Moment::Finished => &sounds.finished,
        })
        .or_else(|| self.style.as_ref()?.sound(moment))
    }

    /// The face for `role`: the skin's own, else its style's.
    pub fn face(&self, role: FaceRole) -> Option<PathBuf> {
        let fonts = &self.described.fonts;
        self.inside(match role {
            FaceRole::Interface => &fonts.interface,
            FaceRole::Code => &fonts.code,
            FaceRole::Heading => &fonts.heading,
        })
        .or_else(|| self.style.as_ref()?.face(role))
    }

    /// How much of the picture shows when the person has not said, 0 to 100.
    pub fn strength(&self) -> f64 {
        self.described
            .strength
            .filter(|strength| strength.is_finite())
            .unwrap_or(STRENGTH)
            .clamp(0.0, 100.0)
    }

    pub fn colors(&self, mode: Mode) -> &Colors {
        match mode {
            Mode::Light => &self.described.light,
            Mode::Dark => &self.described.dark,
        }
    }
}

/// The skins folder beside `settings_file`.
pub fn folder_beside(settings_file: &Path) -> Option<PathBuf> {
    settings_file.parent().map(|parent| parent.join(FOLDER))
}

/// The presets in order, descriptions of the illustrated skins, then personal folders by
/// name. A bundled skin is written when used or shared, never just to list it.
pub fn list(folder: Option<&Path>, language: &str) -> Vec<Skin> {
    let mut skins = shipped(language);
    if let Some(folder) = folder {
        shipped::retire(folder);
        skins.extend(shipped::listed(folder));
    }
    let mut own: Vec<Skin> = folder
        .and_then(|folder| std::fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| read(&entry.path()))
        .collect();
    own.sort_by_key(|skin| (skin.name.to_lowercase(), skin.id.clone()));
    skins.extend(own);
    skins
}

/// The presets as skins: colours only.
fn shipped(language: &str) -> Vec<Skin> {
    PRESETS
        .iter()
        .map(|preset| {
            let colors =
                |(background, foreground, accent, contrast): (&str, &str, &str, f64)| Colors {
                    background: background.to_owned(),
                    foreground: foreground.to_owned(),
                    accent: accent.to_owned(),
                    cta: foreground.to_owned(),
                    contrast: Some(contrast),
                    ..Colors::default()
                };
            Skin {
                id: preset.id.to_owned(),
                name: crate::strings::text(language, preset.name).to_owned(),
                folder: None,
                described: Described {
                    light: colors(preset.light),
                    dark: colors(preset.dark),
                    keywords: preset.keywords.to_owned(),
                    ..Described::default()
                },
                style: None,
            }
        })
        .collect()
}

/// Whether `id` names a preset the app ships.
pub fn is_shipped(id: &str) -> bool {
    PRESETS.iter().any(|preset| preset.id == id)
}

/// The skin in the folder `path` (`<name>.nrskin`). A folder whose `skin.json` is missing or
/// broken is still a skin, named for its folder, so one an agent is still writing lists.
pub fn read(path: &Path) -> Option<Skin> {
    if path.extension()? != EXTENSION || !path.is_dir() {
        return None;
    }
    let described: Described = file_at_most(&path.join(FILE), MOST_DESCRIBED)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let name = match described.name.trim() {
        "" => path.file_stem()?.to_string_lossy().into_owned(),
        named => named.to_owned(),
    };
    // A style is a skin the app ships, written out beside the person's: never one of theirs, so
    // no skin takes its style from another that takes its own from it.
    let style = Some(described.style.as_str())
        .filter(|style| shipped::is_shipped(style))
        .zip(path.parent())
        .and_then(|(style, skins)| shipped::skin(skins, style))
        .map(Box::new);
    Some(Skin {
        id: path.file_name()?.to_str()?.to_owned(),
        name,
        folder: Some(path.to_path_buf()),
        described,
        style,
    })
}

/// A skin sent to the person is copied in up to this many bytes, files and folders deep.
const INSTALL_MOST_BYTES: u64 = 64 * 1024 * 1024;
const INSTALL_MOST_FILES: usize = 2_000;
const INSTALL_MOST_DEPTH: usize = 6;

/// Installs the skin folder at `path`, one sent to the person and opened, in `skins` under a free
/// name (`Castle.nrskin`, `Castle 2.nrskin`), and returns its id. Only plain files and folders
/// are copied: a link is left behind, never followed, and a skin past the limits is refused, so a
/// stranger's skin can neither reach outside itself nor fill the disk.
pub fn install(skins: &Path, path: &Path) -> std::io::Result<String> {
    let found = std::fs::symlink_metadata(path)?;
    if !found.is_dir() || path.extension().is_none_or(|ending| ending != EXTENSION) {
        return Err(std::io::Error::other("not a skin folder"));
    }
    let mut files = Vec::new();
    gather(path, Path::new(""), 0, &mut files)?;
    let bytes: u64 = files.iter().map(|(_, length)| length).sum();
    if files.len() > INSTALL_MOST_FILES || bytes > INSTALL_MOST_BYTES {
        return Err(std::io::Error::other(
            "the skin is larger than a skin may be",
        ));
    }
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::trim)
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Skin");
    std::fs::create_dir_all(skins)?;
    let target = (1..)
        .map(|count| match count {
            1 => skins.join(format!("{stem}.{EXTENSION}")),
            _ => skins.join(format!("{stem} {count}.{EXTENSION}")),
        })
        .find(|candidate| !candidate.exists())
        .expect("a free name");
    // Copied beside the skins and moved into place, so a skin half copied never lists.
    let beside = skins.join(format!(".{}.installing", uuid::Uuid::new_v4()));
    std::fs::create_dir(&beside)?;
    let result = (|| {
        for (inner, _) in &files {
            let to = beside.join(inner);
            std::fs::create_dir_all(to.parent().unwrap_or(&beside))?;
            std::fs::copy(path.join(inner), to)?;
        }
        std::fs::rename(&beside, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&beside);
    }
    result?;
    Ok(target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default())
}

/// The plain files under `folder` (at `inner` from the skin's top, `depth` folders down), each
/// with its length. A link or anything else is skipped; a skin too deep is refused.
fn gather(
    folder: &Path,
    inner: &Path,
    depth: usize,
    files: &mut Vec<(PathBuf, u64)>,
) -> std::io::Result<()> {
    if depth > INSTALL_MOST_DEPTH || files.len() > INSTALL_MOST_FILES {
        return Err(std::io::Error::other(
            "the skin is deeper than a skin may be",
        ));
    }
    for entry in std::fs::read_dir(folder.join(inner))? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let at = inner.join(entry.file_name());
        if kind.is_dir() {
            gather(folder, &at, depth + 1, files)?;
        } else if kind.is_file() {
            files.push((at, entry.metadata()?.len()));
        }
    }
    Ok(())
}

/// Gives the person's skin in `folder` the style of the shipped skin `style` (`Described::style`),
/// or none, by writing its `skin.json` again with every other key as it was.
pub fn set_style(folder: &Path, style: Option<&str>) -> std::io::Result<()> {
    let file = folder.join(FILE);
    let mut kept: serde_json::Map<String, serde_json::Value> =
        match std::fs::symlink_metadata(&file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
            Err(error) => return Err(error),
            Ok(info) if info.is_file() => {
                let bytes = file_at_most(&file, MOST_DESCRIBED)
                    .ok_or_else(|| std::io::Error::other("cannot read skin.json"))?;
                serde_json::from_slice(&bytes)?
            }
            Ok(_) => return Err(std::io::Error::other("skin.json is not a plain file")),
        };
    match style {
        Some(style) => kept.insert("style".to_owned(), style.into()),
        None => kept.remove("style"),
    };
    let written = serde_json::to_vec_pretty(&kept).map_err(std::io::Error::other)?;
    // Written beside it and moved into place, so a reader never meets half a file.
    use std::io::Write as _;
    let beside = folder.join(format!(".{FILE}.{}", uuid::Uuid::new_v4()));
    let mut temporary = std::fs::File::create_new(&beside)?;
    let result = temporary.write_all(&written);
    drop(temporary);
    result
        .and_then(|()| std::fs::rename(&beside, &file))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&beside);
        })
}

/// Makes a skin of the picture at `picture` in `folder`: a new `<stem>.nrskin` holding a copy of
/// it and a `skin.json` naming it. Returns the skin's id.
pub fn from_picture(folder: &Path, picture: &Path) -> std::io::Result<String> {
    let stem = picture
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::trim)
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Picture");
    let extension = picture
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("png")
        .to_lowercase();
    std::fs::create_dir_all(folder)?;
    let skin = (1..)
        .map(|count| match count {
            1 => folder.join(format!("{stem}.{EXTENSION}")),
            _ => folder.join(format!("{stem} {count}.{EXTENSION}")),
        })
        .find(|candidate| !candidate.exists())
        .expect("a free name");
    std::fs::create_dir(&skin)?;
    let file = format!("picture.{extension}");
    std::fs::copy(picture, skin.join(&file))?;
    let described = Described {
        name: stem.to_owned(),
        drawn: Drawn {
            picture: file,
            ..Drawn::default()
        },
        ..Described::default()
    };
    std::fs::write(
        skin.join(FILE),
        serde_json::to_vec_pretty(&described).map_err(std::io::Error::other)?,
    )?;
    Ok(skin
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default())
}

/// The picture of the skin in use, which the shell reads and draws behind the window.
static SHOWN: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The depth of that picture and what moves in it.
static SHOWN_SCENE: Mutex<Option<ShownScene>> = Mutex::new(None);

/// What the scene of the skin in use is made of (`crate::scene`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShownScene {
    pub depth: Option<PathBuf>,
    pub moves: scene::Moves,
}

/// The materials of the skin in use, which the shell reads and lays under the title bar and the
/// sidebar.
static SHOWN_MATERIALS: Mutex<Option<HashMap<Surface, PathBuf>>> = Mutex::new(None);

/// Puts `chosen` on in `mode`, or a preset's look for none (`ffi::apply_appearance`): its picture
/// behind the window, its materials, its heading face and its glyphs and marks.
pub fn show(chosen: Option<&Skin>, mode: Mode) {
    show_picture(chosen.and_then(|chosen| chosen.picture(mode)));
    *SHOWN_SCENE.relock() = chosen.map(|chosen| ShownScene {
        depth: chosen.depth(mode),
        moves: chosen.scene(mode).moves(),
    });
    *SHOWN_MATERIALS.relock() = Some(
        Surface::ALL
            .into_iter()
            .filter_map(|surface| Some((surface, chosen?.material(mode, surface)?)))
            .collect(),
    );
    fonts::show(chosen);
    art::show(chosen, mode);
}

/// The material the skin in use lays on `surface`.
pub fn shown_material(surface: Surface) -> Option<PathBuf> {
    SHOWN_MATERIALS.relock().as_ref()?.get(&surface).cloned()
}

/// Says which picture the skin in use has, if any.
fn show_picture(path: Option<PathBuf>) {
    *SHOWN.relock() = path;
}

pub fn is_gif(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"))
}

/// An animation keeps the compressed file in memory so it can rewind without reopening it.
pub fn gif_bytes(path: &Path) -> Option<Vec<u8>> {
    file_at_most(path, 32 * 1024 * 1024)
}

/// The picture of the skin in use.
pub fn shown_picture() -> Option<PathBuf> {
    SHOWN.relock().clone()
}

/// The depth and the moves of the picture of the skin in use.
pub fn shown_scene() -> ShownScene {
    SHOWN_SCENE.relock().clone().unwrap_or_default()
}

/// Whether the picture at `path` shows as a living scene with the window's panes as glass over
/// it (`crate::scene`). An animation keeps its own frames, and off a Mac there is no layer to
/// draw a scene in, so both show behind the window's veil.
pub fn is_scene(path: &Path) -> bool {
    cfg!(target_os = "macos") && !is_gif(path) && !SCENE_REFUSED.load(Ordering::Relaxed)
}

/// Whether this computer turned out not to draw scenes. It is not asked again until the app is
/// opened anew.
static SCENE_REFUSED: AtomicBool = AtomicBool::new(false);

/// This computer draws no scene. The picture shows as it does off a Mac from now on, behind the
/// veil measured for it sharp, or text would stand on more of it than it can be read over.
pub(crate) fn refuse_scenes() {
    SCENE_REFUSED.store(true, Ordering::Relaxed);
    crate::ffi::apply_appearance();
}

/// What each picture read so far gave, by its path. Kept for as long as the app runs: reading
/// one again means decoding it again.
static READINGS: Mutex<Option<HashMap<PathBuf, picture::Reading>>> = Mutex::new(None);

/// What the picture at `path` gave, once the shell has read it.
pub fn reading(path: &Path) -> Option<picture::Reading> {
    READINGS.relock().as_ref()?.get(path).cloned()
}

/// Keeps what the picture at `path` gave.
pub fn keep_reading(path: &Path, reading: picture::Reading) {
    READINGS
        .relock()
        .get_or_insert_with(HashMap::new)
        .insert(path.to_path_buf(), reading);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_skin(folder: &Path, name: &str, json: &str) -> PathBuf {
        let skin = folder.join(name);
        std::fs::create_dir_all(&skin).expect("folder");
        std::fs::write(skin.join(FILE), json).expect("skin.json");
        skin
    }

    #[test]
    fn the_presets_come_first_then_the_person_s_skins_by_name() {
        let folder = tempfile::tempdir().expect("folder");
        write_skin(folder.path(), "b.nrskin", r#"{ "name": "Zen" }"#);
        write_skin(folder.path(), "a.nrskin", r#"{ "name": "Aurora" }"#);
        std::fs::create_dir(folder.path().join("not a skin")).expect("folder");
        let skins = list(Some(folder.path()), "en");
        let names: Vec<&str> = skins.iter().map(|skin| skin.name.as_str()).collect();
        let shipped = shipped::ids().count();
        assert_eq!(names.len(), PRESETS.len() + shipped + 2);
        assert_eq!(names[0], "Northroom");
        let built_in: Vec<_> = shipped::ids()
            .map(|id| shipped::name(id).unwrap())
            .collect();
        assert_eq!(&names[PRESETS.len()..PRESETS.len() + shipped], built_in);
        assert!(
            !folder.path().join(shipped::FOLDER).exists(),
            "browsing unpacks no themes"
        );
        assert_eq!(&names[PRESETS.len() + shipped..], ["Aurora", "Zen"]);
        assert!(skins[..PRESETS.len()]
            .iter()
            .all(|skin| skin.folder.is_none()));
        assert_eq!(list(None, "en").len(), PRESETS.len());
    }

    #[test]
    fn a_skin_names_its_colours_and_picture_and_leaves_out_the_rest() {
        let folder = tempfile::tempdir().expect("folder");
        let path = write_skin(
            folder.path(),
            "Dusk.nrskin",
            r##"{ "name": "Sakura Dusk", "picture": "sky.jpg", "strength": 60,
                 "dark": { "accent": "#FF8FB1", "needsYou": "#FFB347" }, "unknown": 1 }"##,
        );
        let skin = read(&path).expect("a skin");
        assert_eq!(skin.id, "Dusk.nrskin");
        assert_eq!(skin.name, "Sakura Dusk");
        assert_eq!(skin.picture(Mode::Dark), Some(path.join("sky.jpg")));
        assert_eq!(skin.picture(Mode::Light), Some(path.join("sky.jpg")));
        assert_eq!(skin.strength(), 60.0);
        assert_eq!(skin.colors(Mode::Dark).accent, "#FF8FB1");
        assert_eq!(skin.colors(Mode::Dark).needs_you, "#FFB347");
        assert!(skin.colors(Mode::Light).accent.is_empty());
    }

    #[test]
    fn a_picture_outside_the_skin_s_folder_is_no_picture() {
        let folder = tempfile::tempdir().expect("folder");
        for named in ["../secret.png", "/etc/x.png", "a/../../b.png", ""] {
            let json = format!(r#"{{ "picture": {} }}"#, serde_json::json!(named));
            let path = write_skin(folder.path(), "Out.nrskin", &json);
            assert_eq!(
                read(&path).expect("a skin").picture(Mode::Dark),
                None,
                "{named}"
            );
        }
        let path = write_skin(
            folder.path(),
            "In.nrskin",
            r#"{ "picture": "art/sky.png" }"#,
        );
        assert_eq!(
            read(&path).expect("a skin").picture(Mode::Light),
            Some(path.join("art/sky.png"))
        );
    }

    #[test]
    fn a_broken_or_missing_description_is_a_skin_named_for_its_folder() {
        let folder = tempfile::tempdir().expect("folder");
        let broken = write_skin(folder.path(), "Half written.nrskin", "{ \"name\": ");
        let skin = read(&broken).expect("a skin");
        assert_eq!(skin.name, "Half written");
        assert_eq!(skin.described, Described::default());
        assert_eq!(skin.strength(), STRENGTH);
        let bare = folder.path().join("Bare.nrskin");
        std::fs::create_dir(&bare).expect("folder");
        assert_eq!(read(&bare).expect("a skin").name, "Bare");
        assert_eq!(read(&folder.path().join("Missing.nrskin")), None);
    }

    #[test]
    fn a_picture_becomes_a_skin_of_its_own_beside_any_of_the_same_name() {
        let folder = tempfile::tempdir().expect("folder");
        let picture = folder.path().join("Night City.PNG");
        std::fs::write(&picture, b"pixels").expect("picture");
        let skins = folder.path().join(FOLDER);
        let first = from_picture(&skins, &picture).expect("a skin");
        let second = from_picture(&skins, &picture).expect("another");
        assert_eq!(first, "Night City.nrskin");
        assert_eq!(second, "Night City 2.nrskin");
        let skin = read(&skins.join(&first)).expect("a skin");
        assert_eq!(skin.name, "Night City");
        let copied = skin.picture(Mode::Dark).expect("its picture");
        assert_eq!(copied.file_name().expect("a name"), "picture.png");
        assert_eq!(std::fs::read(copied).expect("copied"), b"pixels");
        // What it writes is only what it names.
        let written = std::fs::read_to_string(skins.join(&first).join(FILE)).expect("written");
        assert!(!written.contains("light"));
    }

    #[test]
    fn a_mode_draws_its_own_where_it_names_one_and_the_skin_s_elsewhere() {
        let folder = tempfile::tempdir().expect("folder");
        let path = write_skin(
            folder.path(),
            "Kingdom.nrskin",
            r##"{ "name": "Kingdom", "picture": "night.svg",
                 "materials": { "titleBar": "stone.svg", "sidebar": "oak.svg" },
                 "frames": { "titleBar": "crenels.svg", "divider": "../out.svg" },
                 "light": { "background": "#F7EED6", "picture": "day.svg",
                            "materials": { "sidebar": "parchment.svg" } },
                 "fonts": { "heading": "fonts/Cinzel.ttf" },
                 "sounds": { "needsYou": "horn.wav", "finished": "/etc/bell.wav" } }"##,
        );
        let skin = read(&path).expect("a skin");
        assert_eq!(skin.picture(Mode::Dark), Some(path.join("night.svg")));
        assert_eq!(skin.picture(Mode::Light), Some(path.join("day.svg")));
        assert_eq!(
            skin.material(Mode::Light, Surface::Sidebar),
            Some(path.join("parchment.svg"))
        );
        assert_eq!(
            skin.material(Mode::Dark, Surface::Sidebar),
            Some(path.join("oak.svg"))
        );
        assert_eq!(
            skin.material(Mode::Light, Surface::TitleBar),
            Some(path.join("stone.svg"))
        );
        assert_eq!(
            skin.frame(Mode::Light, Frame::TitleBar),
            Some(path.join("crenels.svg"))
        );
        assert_eq!(skin.frame(Mode::Dark, Frame::Divider), None, "outside");
        assert_eq!(skin.frame(Mode::Dark, Frame::Sidebar), None);
        assert_eq!(skin.described.fonts.heading, "fonts/Cinzel.ttf");
        assert_eq!(skin.sound(Moment::NeedsYou), Some(path.join("horn.wav")));
        assert_eq!(skin.sound(Moment::Finished), None, "outside");
        assert_eq!(skin.colors(Mode::Light).background, "#F7EED6");
        assert!(skin.has_picture());
    }

    /// Every key in `value`, as a path from its top (`dark.materials.sidebar`).
    fn key_paths(value: &serde_json::Value, prefix: &str, paths: &mut Vec<String>) {
        if let serde_json::Value::Object(map) = value {
            for (key, inner) in map {
                let path = format!("{prefix}{key}");
                key_paths(inner, &format!("{path}."), paths);
                paths.push(path);
            }
        }
    }

    #[test]
    fn the_guide_names_only_keys_a_skin_has_and_glyphs_the_app_has() {
        let guide = include_str!("../../../../../docs/skins.md");
        let example = guide
            .split("```json")
            .nth(1)
            .and_then(|rest| rest.split("```").next())
            .expect("the guide's skin.json");
        let written: serde_json::Value = serde_json::from_str(example).expect("JSON");
        let described: Described = serde_json::from_value(written.clone()).expect("a skin");
        let read = serde_json::to_value(&described).expect("written again");
        let (mut named, mut kept) = (Vec::new(), Vec::new());
        key_paths(&written, "", &mut named);
        key_paths(&read, "", &mut kept);
        for path in named {
            assert!(
                kept.contains(&path),
                "the guide names {path}, which no skin has"
            );
        }
        let listed = guide
            .split("The names:")
            .nth(1)
            .and_then(|rest| rest.split("Draw on").next())
            .expect("the guide's glyph names");
        let glyphs: Vec<&str> = listed.split('`').skip(1).step_by(2).collect();
        assert!(glyphs.len() > 80, "{}", glyphs.len());
        for name in glyphs {
            assert!(
                crate::glyph::Glyph::named(name).is_some()
                    || crate::glyph::MediaGlyph::named(name).is_some(),
                "the guide names a glyph {name} the app has none of"
            );
        }
    }

    #[test]
    fn a_skin_in_a_style_takes_what_it_names_none_of_from_the_shipped_skin() {
        let folder = tempfile::tempdir().expect("folder");
        let path = write_skin(
            folder.path(),
            "Beach.nrskin",
            r##"{ "name": "Beach", "picture": "beach.jpg", "style": "kingdom",
                 "frames": { "divider": "shell.svg" } }"##,
        );
        let skin = read(&path).expect("a skin");
        let style = skin.style.as_deref().expect("Kingdom");
        assert_eq!(style.name, "Kingdom");
        assert_eq!(
            skin.picture(Mode::Dark),
            Some(path.join("beach.jpg")),
            "its own"
        );
        assert_eq!(
            skin.depth(Mode::Dark),
            None,
            "the style's is of another picture"
        );
        assert!(style.depth(Mode::Dark).is_some());
        assert_eq!(
            skin.frame(Mode::Dark, Frame::Divider),
            Some(path.join("shell.svg"))
        );
        assert_eq!(skin.sound(Moment::NeedsYou), style.sound(Moment::NeedsYou));
        assert!(skin
            .face(FaceRole::Heading)
            .is_some_and(|face| face.exists()));
        assert!(
            skin.colors(Mode::Dark).accent.is_empty(),
            "the colours stay its picture's"
        );
        // A style that names no shipped skin, or the person's own, is none.
        set_style(&path, Some("Beach.nrskin")).expect("written");
        assert!(read(&path).expect("a skin").style.is_none());
        set_style(&path, None).expect("written");
        let kept = std::fs::read_to_string(path.join(FILE)).expect("written");
        assert!(
            !kept.contains("style") && kept.contains("shell.svg"),
            "{kept}"
        );
    }

    #[test]
    fn changing_style_never_replaces_an_unreadable_description() {
        let folder = tempfile::tempdir().unwrap();
        let path = write_skin(folder.path(), "Castle.nrskin", "{");
        assert!(set_style(&path, Some("kingdom")).is_err());
        assert_eq!(std::fs::read_to_string(path.join(FILE)).unwrap(), "{");
    }

    #[test]
    fn installing_and_styling_a_skin_leave_another_writers_files_alone() {
        let folder = tempfile::tempdir().unwrap();
        let path = write_skin(folder.path(), "Castle.nrskin", "{}");
        let other = path.join(".skin.json.new");
        std::fs::write(&other, "mine").unwrap();
        let skins = folder.path().join("skins");
        let beside = skins.join(".Castle.installing");
        std::fs::create_dir_all(&beside).unwrap();
        std::fs::write(beside.join("mine"), "mine").unwrap();
        install(&skins, &path).unwrap();
        assert!(beside.join("mine").exists());
        set_style(&path, Some("kingdom")).unwrap();
        assert_eq!(std::fs::read_to_string(other).unwrap(), "mine");
    }

    #[test]
    fn a_skin_sent_to_the_person_is_copied_in_beside_any_of_its_name_without_its_links() {
        let folder = tempfile::tempdir().expect("folder");
        let sent = write_skin(folder.path(), "Castle.nrskin", r#"{ "name": "Castle" }"#);
        std::fs::create_dir_all(sent.join("marks")).expect("marks");
        std::fs::write(sent.join("marks/idle.svg"), "<svg/>").expect("mark");
        let skins = folder.path().join(FOLDER);
        assert_eq!(install(&skins, &sent).expect("installed"), "Castle.nrskin");
        assert_eq!(install(&skins, &sent).expect("again"), "Castle 2.nrskin");
        let installed = read(&skins.join("Castle.nrskin")).expect("a skin");
        assert_eq!(installed.name, "Castle");
        assert!(skins.join("Castle.nrskin/marks/idle.svg").exists());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/hosts", sent.join("hosts.svg")).expect("link");
            let id = install(&skins, &sent).expect("again");
            assert!(
                !skins.join(id).join("hosts.svg").exists(),
                "a link is left behind"
            );
        }
        let not_a_skin = folder.path().join("Castle");
        std::fs::create_dir_all(&not_a_skin).expect("folder");
        assert!(install(&skins, &not_a_skin).is_err());
        assert!(!skins.join(".Castle.installing").exists());
    }

    #[test]
    fn a_strength_out_of_range_is_held_to_it() {
        let skin = |strength: Option<f64>| Skin {
            described: Described {
                strength,
                ..Described::default()
            },
            ..Skin::default()
        };
        assert_eq!(skin(Some(140.0)).strength(), 100.0);
        assert_eq!(skin(Some(-1.0)).strength(), 0.0);
        assert_eq!(skin(Some(f64::NAN)).strength(), STRENGTH);
        assert_eq!(skin(None).strength(), STRENGTH);
    }
}
