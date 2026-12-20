//! A skin's own glyphs and marks (ADR-0027): SVG files in its `icons` folder, each named for the
//! glyph it replaces (`folder.svg`, any of `glyph::Glyph` and `glyph::MediaGlyph`), and in its
//! `marks` folder, named for the state whose mark it replaces (`working.svg`, `needs-you.svg`,
//! `finished.svg`, `idle.svg`) or numbered frames of a short animation (`working-1.svg`,
//! `working-2.svg`, …). One drawn only in black is drawn in one colour, as the app's own are; one
//! that names colours of its own is drawn in them (`kit::colour_art`). A mark keeps its motion, so
//! what a session is doing still reads whatever the art. A file too large, not a plain file, not
//! an SVG, or one that would draw a picture from another file, is left out, and the app's own is
//! drawn in its place.

use super::{Frame, Skin};
use crate::glyph::{Glyph, MediaGlyph};
use crate::theme::Mode;
use crate::Relock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The folders of a skin that hold its glyphs and its marks.
pub const ICONS: &str = "icons";
pub const MARKS: &str = "marks";
/// The states whose marks a skin may replace, as its files are named.
pub const STATES: [&str; 4] = ["working", "needs-you", "finished", "idle"];
/// A file larger than this is left out: a glyph needs a few hundred bytes.
const MOST_BYTES: u64 = 256 * 1024;
/// An animation longer than this many frames keeps its first ones.
const MOST_FRAMES: usize = 24;
/// An SVG says so within its first this many bytes.
const SVG_WITHIN: usize = 2048;

#[derive(Default)]
struct Art {
    /// The skin folder these were read from; `None` before one is.
    folder: Option<PathBuf>,
    /// The folder of the skin it takes its style from, whose glyphs and marks fill its gaps.
    styled: Option<PathBuf>,
    /// The frame files read, in the mode they were read for.
    framed: HashMap<Frame, PathBuf>,
    icons: HashMap<String, Arc<str>>,
    marks: HashMap<&'static str, Vec<Arc<str>>>,
    frames: HashMap<Frame, Arc<str>>,
}

static ART: Mutex<Option<Art>> = Mutex::new(None);
/// Goes up each time the art changes, so a shell drops what it kept of the last.
static REVISION: AtomicU64 = AtomicU64::new(0);

/// Reads the glyphs, marks and `mode`'s frames of `chosen`, or none for a preset, when they are not
/// the ones read before. Returns whether they changed.
pub fn show(chosen: Option<&Skin>, mode: Mode) -> bool {
    let folder = chosen.and_then(|chosen| chosen.folder.as_deref());
    let styled = chosen.and_then(|chosen| chosen.style.as_ref()?.folder.as_deref());
    let framed: HashMap<Frame, PathBuf> = Frame::ALL
        .into_iter()
        .filter_map(|frame| Some((frame, chosen?.frame(mode, frame)?)))
        .collect();
    let mut art = ART.relock();
    let kept = art.get_or_insert_with(Art::default);
    if kept.folder.as_deref() == folder && kept.styled.as_deref() == styled && kept.framed == framed
    {
        return false;
    }
    let frames = framed
        .iter()
        .filter_map(|(frame, path)| Some((*frame, scene_svg(path)?)))
        .collect();
    // The skin's own take the place of its style's, name by name.
    let mut icons = styled.map(read_icons).unwrap_or_default();
    icons.extend(folder.map(read_icons).unwrap_or_default());
    let mut marks = styled.map(read_marks).unwrap_or_default();
    marks.extend(folder.map(read_marks).unwrap_or_default());
    *kept = Art {
        folder: folder.map(Path::to_path_buf),
        styled: styled.map(Path::to_path_buf),
        framed,
        icons,
        marks,
        frames,
    };
    REVISION.fetch_add(1, Ordering::AcqRel);
    true
}

/// The skin's SVG for `frame` in the mode it was last shown in.
pub fn frame(frame: Frame) -> Option<Arc<str>> {
    ART.relock().as_ref()?.frames.get(&frame).cloned()
}

/// How many times the art has changed.
pub fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

/// The skin's own SVG for the glyph `name`.
pub fn icon(name: &str) -> Option<Arc<str>> {
    ART.relock().as_ref()?.icons.get(name).cloned()
}

/// The skin's own frames for the mark of `state` (`STATES`); none when it has none.
pub fn frames(state: &str) -> Vec<Arc<str>> {
    ART.relock()
        .as_ref()
        .and_then(|art| art.marks.get(state).cloned())
        .unwrap_or_default()
}

fn read_icons(folder: &Path) -> HashMap<String, Arc<str>> {
    svg_files(&folder.join(ICONS))
        .filter(|(stem, _)| Glyph::named(stem).is_some() || MediaGlyph::named(stem).is_some())
        .filter_map(|(stem, path)| Some((stem, svg_text(&path)?)))
        .collect()
}

fn read_marks(folder: &Path) -> HashMap<&'static str, Vec<Arc<str>>> {
    let files: Vec<(String, PathBuf)> = svg_files(&folder.join(MARKS)).collect();
    STATES
        .into_iter()
        .filter_map(|state| {
            let frames = frames_of(state, &files);
            (!frames.is_empty()).then_some((state, frames))
        })
        .collect()
}

/// `state`'s frames among `files`: its numbered ones in order, else the one named for it.
fn frames_of(state: &str, files: &[(String, PathBuf)]) -> Vec<Arc<str>> {
    let mut numbered: Vec<(u32, &PathBuf)> = files
        .iter()
        .filter_map(|(stem, path)| {
            let number = stem.strip_prefix(state)?.strip_prefix('-')?.parse().ok()?;
            Some((number, path))
        })
        .collect();
    numbered.sort_by_key(|(number, _)| *number);
    let paths: Vec<&PathBuf> = if numbered.is_empty() {
        files
            .iter()
            .filter(|(stem, _)| stem == state)
            .map(|(_, path)| path)
            .collect()
    } else {
        numbered.into_iter().map(|(_, path)| path).collect()
    };
    paths
        .into_iter()
        .take(MOST_FRAMES)
        .filter_map(|path| svg_text(path))
        .collect()
}

/// The `.svg` files in `folder`, each with its name without the ending.
fn svg_files(folder: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ending| ending.eq_ignore_ascii_case("svg"))
        })
        .filter_map(|path| Some((path.file_stem()?.to_str()?.to_owned(), path)))
}

/// The SVG at `path`, when it is a plain file, small enough, says it is one, and draws from
/// nothing but itself.
fn svg_text(path: &Path) -> Option<Arc<str>> {
    svg_at_most(path, MOST_BYTES)
}

/// A skin's picture drawn as an SVG (a scene in vectors, drawn at the window's size), held to the
/// same rules as its glyphs: a plain file of at most `SCENE_BYTES`, an SVG that draws from nothing
/// but itself.
pub fn scene_svg(path: &Path) -> Option<Arc<str>> {
    svg_at_most(path, SCENE_BYTES)
}

/// A scene in vectors larger than this is left out: a painted one comes as a picture file.
const SCENE_BYTES: u64 = 4 * 1024 * 1024;

fn svg_at_most(path: &Path, most: u64) -> Option<Arc<str>> {
    let text = String::from_utf8(super::file_at_most(path, most)?).ok()?;
    let head = &text[..text.floor_char_boundary(SVG_WITHIN)];
    (head.contains("<svg") && !reaches_outside(&text)).then(|| Arc::from(text))
}

/// The elements of an SVG that draw a picture from the address they name. The renderer reads the
/// file at any path named so (usvg's own resolver, which GPUI keeps), however large and wherever
/// it is, on the thread that draws.
const PICTURE_ELEMENTS: [&str; 2] = ["image", "feImage"];

/// Whether the SVG `text` would have its renderer read something besides itself: an element that
/// draws a picture, or an entity, which could make one where no tag shows it. A glyph is drawn in
/// one colour, so a picture in it is nothing it needs.
fn reaches_outside(text: &str) -> bool {
    let declares_entity = text.split("<!").skip(1).any(|declaration| {
        declaration
            .get(..6)
            .is_some_and(|word| word.eq_ignore_ascii_case("ENTITY"))
    });
    declares_entity
        || text.split('<').skip(1).any(|tag| {
            let name = tag
                .split(|letter: char| letter.is_whitespace() || letter == '/' || letter == '>')
                .next()
                .unwrap_or_default();
            // A prefix (`svg:image`) names the same element.
            let element = name.rsplit(':').next().unwrap_or_default();
            PICTURE_ELEMENTS
                .iter()
                .any(|picture| picture.eq_ignore_ascii_case(element))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"/>";

    fn write(folder: &Path, part: &str, name: &str, text: &str) {
        std::fs::create_dir_all(folder.join(part)).expect("folder");
        std::fs::write(folder.join(part).join(name), text).expect("file");
    }

    /// The folder glyph, the working frames and the finished frames read.
    type Shown = (Option<Arc<str>>, Vec<Arc<str>>, Vec<Arc<str>>);

    /// A skin in `folder` that names nothing but what its folders hold.
    fn skin_in(folder: &Path) -> Skin {
        Skin {
            id: "Test.nrskin".to_owned(),
            name: "Test".to_owned(),
            folder: Some(folder.to_path_buf()),
            ..Skin::default()
        }
    }

    /// The art read from `folder`. The caller holds `ALONE`, since the art is the app's one.
    fn shown(folder: &Path) -> Shown {
        let before = revision();
        let skin = skin_in(folder);
        assert!(show(Some(&skin), Mode::Dark));
        assert!(
            !show(Some(&skin), Mode::Dark),
            "the same folder is read once"
        );
        assert!(revision() > before);
        (icon("folder"), frames("working"), frames("finished"))
    }

    static ALONE: Mutex<()> = Mutex::new(());

    #[test]
    fn a_skin_s_svg_files_replace_the_glyphs_and_marks_they_are_named_for() {
        let _alone = ALONE.relock();
        let folder = tempfile::tempdir().expect("folder");
        write(folder.path(), ICONS, "folder.svg", SVG);
        write(folder.path(), ICONS, "not-a-glyph.svg", SVG);
        write(folder.path(), MARKS, "working-2.svg", "<svg id=\"b\"/>");
        write(folder.path(), MARKS, "working-10.svg", "<svg id=\"c\"/>");
        write(folder.path(), MARKS, "working-1.svg", "<svg id=\"a\"/>");
        write(folder.path(), MARKS, "working.svg", "<svg id=\"single\"/>");
        write(folder.path(), MARKS, "finished.svg", SVG);
        let (folder_icon, working, finished) = shown(folder.path());
        assert_eq!(folder_icon.as_deref(), Some(SVG));
        let ids: Vec<&str> = working.iter().map(|frame| &frame[9..10]).collect();
        assert_eq!(ids, ["a", "b", "c"], "numbered frames in order win");
        assert_eq!(finished.len(), 1);
        assert!(icon("not-a-glyph").is_none());
        assert!(frames("idle").is_empty());
        assert!(show(None, Mode::Dark));
        assert!(icon("folder").is_none(), "a preset has none");
    }

    #[test]
    fn a_skin_s_frames_are_the_mode_s_own_where_it_names_them() {
        let _alone = ALONE.relock();
        let folder = tempfile::tempdir().expect("folder");
        let open = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 36 8\">";
        std::fs::write(
            folder.path().join("gold.svg"),
            format!("{open}<g id=\"gold\"/></svg>"),
        )
        .expect("frame");
        std::fs::write(
            folder.path().join("ink.svg"),
            format!("{open}<g id=\"ink\"/></svg>"),
        )
        .expect("frame");
        let mut skin = skin_in(folder.path());
        skin.described.drawn.frames.title_bar = "gold.svg".to_owned();
        skin.described.light.drawn.frames.title_bar = "ink.svg".to_owned();
        skin.described.drawn.frames.divider = "../outside.svg".to_owned();
        assert!(show(Some(&skin), Mode::Dark));
        assert!(frame(Frame::TitleBar).is_some_and(|svg| svg.contains("gold")));
        assert!(frame(Frame::Divider).is_none(), "outside the folder");
        let before = revision();
        assert!(
            show(Some(&skin), Mode::Light),
            "the light frames are others"
        );
        assert!(revision() > before);
        assert!(frame(Frame::TitleBar).is_some_and(|svg| svg.contains("ink")));
        assert!(show(None, Mode::Light));
        assert!(frame(Frame::TitleBar).is_none());
    }

    #[test]
    fn a_file_too_large_or_not_an_svg_is_left_out() {
        let _alone = ALONE.relock();
        let folder = tempfile::tempdir().expect("folder");
        write(folder.path(), ICONS, "folder.svg", "not a picture");
        let large = format!("{SVG}{}", " ".repeat(MOST_BYTES as usize));
        write(folder.path(), MARKS, "working.svg", &large);
        write(folder.path(), MARKS, "finished.svg", SVG);
        let (folder_icon, working, finished) = shown(folder.path());
        assert!(folder_icon.is_none());
        assert!(working.is_empty());
        assert_eq!(finished.len(), 1);
    }

    #[test]
    fn an_svg_that_would_read_another_file_is_left_out() {
        let _alone = ALONE.relock();
        let folder = tempfile::tempdir().expect("folder");
        let open = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:svg=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\">";
        write(
            folder.path(),
            ICONS,
            "folder.svg",
            &format!("{open}<image href=\"/dev/zero\" width=\"24\" height=\"24\"/></svg>"),
        );
        write(
            folder.path(),
            MARKS,
            "working.svg",
            &format!("{open}<filter id=\"f\"><feImage href=\"/etc/hosts\"/></filter></svg>"),
        );
        write(
            folder.path(),
            MARKS,
            "needs-you.svg",
            &format!("{open}<svg:image\nhref=\"~/big.png\"/></svg>"),
        );
        write(
            folder.path(),
            MARKS,
            "idle.svg",
            &format!(
                "<!DOCTYPE svg [<!ENTITY i \"&#60;image href='/dev/zero'/&#62;\">]>{open}&i;</svg>"
            ),
        );
        // A word that only begins like one, and a doctype without entities, are fine.
        write(
            folder.path(),
            MARKS,
            "finished.svg",
            &format!("<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"svg11.dtd\">{open}<path id=\"imagery\" d=\"M0 0h24\"/></svg>"),
        );
        let (folder_icon, working, finished) = shown(folder.path());
        assert!(folder_icon.is_none(), "an image");
        assert!(working.is_empty(), "a filter's image");
        assert!(frames("needs-you").is_empty(), "a prefixed image");
        assert!(frames("idle").is_empty(), "an entity");
        assert_eq!(finished.len(), 1);
    }

    #[test]
    fn a_scene_in_vectors_is_held_to_the_glyphs_rules_with_room_for_more() {
        let folder = tempfile::tempdir().expect("folder");
        let open = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 900 600\">";
        // Larger than a glyph may be, as a scene is.
        let large = format!(
            "{open}{}</svg>",
            "<path d=\"M0 0h900v600z\"/>".repeat(12_000)
        );
        let scene = folder.path().join("night.svg");
        std::fs::write(&scene, &large).expect("scene");
        assert!(large.len() as u64 > MOST_BYTES);
        assert_eq!(scene_svg(&scene).as_deref(), Some(large.as_str()));
        let reaching = folder.path().join("reaching.svg");
        std::fs::write(
            &reaching,
            format!("{open}<image href=\"/dev/zero\"/></svg>"),
        )
        .expect("scene");
        assert_eq!(scene_svg(&reaching), None);
        let painted = folder.path().join("painted.png");
        std::fs::write(&painted, b"\x89PNG").expect("picture");
        assert_eq!(scene_svg(&painted), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_what_is_not_a_plain_file_is_not_read() {
        let _alone = ALONE.relock();
        let folder = tempfile::tempdir().expect("folder");
        write(folder.path(), MARKS, "finished.svg", SVG);
        std::fs::create_dir_all(folder.path().join(ICONS)).expect("folder");
        // Its size is nothing, and reading it never ends.
        std::os::unix::fs::symlink("/dev/zero", folder.path().join(ICONS).join("folder.svg"))
            .expect("link");
        std::os::unix::fs::symlink(
            folder.path().join(MARKS).join("finished.svg"),
            folder.path().join(MARKS).join("idle.svg"),
        )
        .expect("link");
        let (folder_icon, _, finished) = shown(folder.path());
        assert!(folder_icon.is_none());
        assert_eq!(finished.len(), 1);
        assert_eq!(frames("idle").len(), 1, "a link to a plain file is read");
    }
}
