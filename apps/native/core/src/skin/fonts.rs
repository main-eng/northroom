//! The faces the app's words are set in (ADR-0027): in each slot (`typeface::Slot`) the person's
//! own choice of a font on their computer (`settings::appearance::text`), else the file the
//! skin's `skin.json` names in its own folder (`"fonts": { "interface": "fonts/X.ttf",
//! "code": "fonts/Y.otf", "heading": … }`), else the app's own.
//!
//! This says which face is wanted (`wanted`). The shell reads it, proves it can be drawn and the
//! core that it can be set, and puts it in place (`kit::fonts::settle`); one that fails either
//! is `refused` and the next wanted takes its place. Every layout is then made again
//! (`typeface::epoch`). The platform alone measures the session headings as it paints them, so
//! it loads a heading's face as it first draws one.

use super::{FaceRole, Skin};
use crate::text::typeface::Slot;
use crate::Relock;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// A face larger than this is left out: a whole family is a few megabytes.
pub const MOST_BYTES: u64 = 32 * 1024 * 1024;

/// A face's file as it was when it was looked at. One put in its place is another, so it is read
/// even when the one before it was in use, or could not be.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct File {
    pub path: PathBuf,
    bytes: u64,
    changed: Option<SystemTime>,
}

impl File {
    /// The file at `path` now; one that is not there is one of no bytes.
    pub fn at(path: PathBuf) -> Self {
        let stat = std::fs::metadata(&path).ok();
        Self {
            path,
            bytes: stat.as_ref().map_or(0, std::fs::Metadata::len),
            changed: stat.and_then(|stat| stat.modified().ok()),
        }
    }
}

/// Where a face comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// A file in a skin's folder.
    Skin(File),
    /// A family of the person's computer, by its name.
    Installed(String),
}

impl Source {
    /// Whether it is, or was, where `other` is: the same file, whatever is in it, or the same
    /// family.
    pub fn is_in_place_of(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Skin(one), Self::Skin(another)) => one.path == another.path,
            _ => self == other,
        }
    }
}

/// A family of the person's computer that the app's words can be set in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    /// Every letter is as wide as every other, as code is set.
    pub fixed: bool,
}

/// The faces wanted in each slot, the first first.
static WANTED: Mutex<[Vec<Source>; 2]> = Mutex::new([Vec::new(), Vec::new()]);
/// Faces that could not be drawn or set.
static REFUSED: Mutex<Vec<Source>> = Mutex::new(Vec::new());
/// The families of the computer, once the shell has read them, by name.
static INSTALLED: Mutex<Option<Vec<Installed>>> = Mutex::new(None);

/// The platform can draw a face of the person's skin or one of the app's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heading {
    Personal(File),
    Bundled {
        source: &'static str,
        bytes: &'static [u8],
    },
}

static SHOWN: Mutex<Option<Heading>> = Mutex::new(None);

fn heading(skin: &Skin) -> Option<Heading> {
    super::shipped::heading(skin).or_else(|| {
        skin.face(FaceRole::Heading)
            .map(File::at)
            .filter(|file| !is_refused(&Source::Skin(file.clone())))
            .map(Heading::Personal)
    })
}

/// Says which faces are wanted from now on: the person's `own` families for the interface and for
/// code, empty for none, over those `skin` names, as their files are now.
pub fn show(skin: Option<&Skin>, own: [&str; 2]) {
    let named = [FaceRole::Interface, FaceRole::Code]
        .map(|role| Some(Source::Skin(File::at(skin?.face(role)?))));
    let mut wanted = WANTED.relock();
    for ((slot, own), named) in wanted.iter_mut().zip(own).zip(named) {
        let own = (!own.is_empty()).then(|| Source::Installed(own.to_owned()));
        *slot = own.into_iter().chain(named).collect();
    }
    drop(wanted);
    *SHOWN.relock() = skin.and_then(heading);
}

/// The face to set `slot`'s words in, the app's own for `None`.
pub fn wanted(slot: Slot) -> Option<Source> {
    let wanted = WANTED.relock()[slot as usize].clone();
    wanted.into_iter().find(|source| !is_refused(source))
}

/// The heading face to use now. A plain preset clears the previous skin's face.
pub fn shown_heading() -> Option<Heading> {
    SHOWN.relock().clone()
}

/// The face file at `path` in a skin's folder.
pub fn read(path: &Path) -> Option<Vec<u8>> {
    super::file_at_most(path, MOST_BYTES)
}

/// Notes that the face from `source` could not be drawn or set, so another takes its place.
pub fn refused(source: Source) {
    let heading = matches!((&source, &*SHOWN.relock()),
        (Source::Skin(file), Some(Heading::Personal(shown))) if file == shown);
    if heading {
        *SHOWN.relock() = None;
    }
    let mut refused = REFUSED.relock();
    if !refused.contains(&source) {
        refused.push(source);
    }
}

pub fn is_refused(source: &Source) -> bool {
    REFUSED.relock().contains(source)
}

/// Whether a face `skin` names could not be used.
pub fn any_refused(skin: Option<&Skin>) -> bool {
    [FaceRole::Interface, FaceRole::Code, FaceRole::Heading]
        .into_iter()
        .filter_map(|role| skin?.face(role))
        .any(|path| is_refused(&Source::Skin(File::at(path))))
}

/// Takes the families the computer has now, off the thread that draws, and has the app look again
/// at the ones it wants: one that could not be used may have come back.
pub fn take_installed(mut families: Vec<Installed>) {
    families.sort_by_cached_key(|family| (family.name.to_lowercase(), family.name.clone()));
    families.dedup_by(|again, family| again.name == family.name);
    REFUSED
        .relock()
        .retain(|source| !matches!(source, Source::Installed(_)));
    *INSTALLED.relock() = Some(families);
    crate::notify_changed();
}

/// The names of the families words can be set in in `slot`: only code is set in one whose
/// letters are all as wide.
pub fn installed(slot: Slot) -> Vec<String> {
    let families = INSTALLED.relock();
    families
        .iter()
        .flatten()
        .filter(|family| family.fixed || slot == Slot::Interface)
        .map(|family| family.name.clone())
        .collect()
}

/// What is wanted, refused and installed is the whole app's, so the tests that say it run one at
/// a time.
#[cfg(test)]
pub(crate) static ALONE: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::{Described, Fonts};

    fn skin(folder: &Path, interface: &str) -> Skin {
        Skin {
            id: "Ink.nrskin".to_owned(),
            name: "Ink".to_owned(),
            folder: Some(folder.to_path_buf()),
            described: Described {
                fonts: Fonts {
                    interface: interface.to_owned(),
                    ..Fonts::default()
                },
                ..Described::default()
            },
            style: None,
        }
    }

    #[test]
    fn a_face_is_named_inside_the_skin_s_folder_or_not_at_all() {
        let folder = Path::new("/skins/Ink.nrskin");
        assert_eq!(
            skin(folder, "fonts/Zen.ttf").face(FaceRole::Interface),
            Some(folder.join("fonts/Zen.ttf"))
        );
        for named in ["", "../Zen.ttf", "/Library/Fonts/Zen.ttf"] {
            assert_eq!(
                skin(folder, named).face(FaceRole::Interface),
                None,
                "{named}"
            );
        }
    }

    #[test]
    fn the_person_s_font_comes_before_the_skin_s_and_one_refused_gives_way_to_the_next() {
        let _alone = ALONE.relock();
        let folder = Path::new("/skins/Wanted.nrskin");
        let named = skin(folder, "fonts/Zen.ttf");
        let of_skin = Source::Skin(File::at(folder.join("fonts/Zen.ttf")));
        let own = Source::Installed("A family no test has".to_owned());
        show(Some(&named), ["A family no test has", ""]);
        assert_eq!(wanted(Slot::Interface), Some(own.clone()));
        assert_eq!(wanted(Slot::Code), None);
        refused(own.clone());
        assert_eq!(wanted(Slot::Interface), Some(of_skin.clone()));
        assert!(!any_refused(Some(&named)), "the skin's own is fine");
        refused(of_skin);
        assert_eq!(wanted(Slot::Interface), None);
        assert!(any_refused(Some(&named)));
        // Installed since: the computer's families are read again.
        take_installed(Vec::new());
        assert_eq!(wanted(Slot::Interface), Some(own));
        show(None, ["", ""]);
        assert_eq!(wanted(Slot::Interface), None);
    }

    /// The maker of a skin puts another font in the place of one, and puts the skin on again.
    #[test]
    fn a_font_file_that_was_replaced_is_another_and_no_longer_refused() {
        let _alone = ALONE.relock();
        let folder = tempfile::tempdir().expect("folder");
        std::fs::create_dir(folder.path().join("fonts")).expect("fonts");
        let file = folder.path().join("fonts/Body.ttf");
        std::fs::write(&file, "broken").expect("the first");
        let mut named = skin(folder.path(), "fonts/Body.ttf");
        named.described.fonts.heading = "fonts/Body.ttf".to_owned();
        show(Some(&named), ["", ""]);
        let first = wanted(Slot::Interface).expect("the skin's");
        show(Some(&named), ["", ""]);
        assert_eq!(wanted(Slot::Interface).as_ref(), Some(&first), "the same");
        refused(first.clone());
        assert_eq!(wanted(Slot::Interface), None);
        assert!(any_refused(Some(&named)) && shown_heading().is_none());
        std::fs::write(&file, "another font").expect("the second");
        show(Some(&named), ["", ""]);
        assert!(wanted(Slot::Interface).is_some_and(|second| second != first));
        assert!(!any_refused(Some(&named)) && shown_heading().is_some());
        show(None, ["", ""]);
    }

    #[test]
    fn the_computer_s_families_are_listed_by_name_and_code_has_the_fixed_ones() {
        let _alone = ALONE.relock();
        let family = |name: &str, fixed| Installed {
            name: name.to_owned(),
            fixed,
        };
        take_installed(vec![
            family("Zapfino", false),
            family("avenir", false),
            family("Menlo", true),
            family("Menlo", true),
        ]);
        assert_eq!(installed(Slot::Interface), ["avenir", "Menlo", "Zapfino"]);
        assert_eq!(installed(Slot::Code), ["Menlo"]);
        take_installed(Vec::new());
    }

    #[test]
    fn bundled_headings_follow_the_skin_and_style_and_yield_to_a_personal_face() {
        let folder = tempfile::tempdir().expect("folder");
        for id in crate::skin::shipped::ids() {
            let bundled = crate::skin::shipped::skin(folder.path(), id).expect("shipped skin");
            assert!(!any_refused(Some(&bundled)), "{id}");
            let Some(Heading::Bundled { source: face, .. }) = heading(&bundled) else {
                panic!("{id} needs an embedded heading");
            };
            assert!(crate::skin::shipped::heading_sources().any(|source| source == face));
            let mut own = skin(folder.path(), "");
            own.style = Some(Box::new(bundled));
            assert!(
                matches!(heading(&own), Some(Heading::Bundled { source, bytes }) if source == face && !bytes.is_empty())
            );
            own.described.fonts.heading = "fonts/Mine.ttf".to_owned();
            let mine = folder.path().join("fonts/Mine.ttf");
            assert_eq!(heading(&own), Some(Heading::Personal(File::at(mine))));
        }
        assert!(heading(&Skin::default()).is_none());
    }

    #[test]
    fn a_heading_face_that_cannot_be_drawn_is_said_and_its_words_keep_the_interface_s() {
        let folder = Path::new("/skins/Heading.nrskin");
        let mut named = skin(folder, "");
        named.described.fonts.heading = "fonts/Broken.ttf".to_owned();
        assert!(heading(&named).is_some());
        refused(Source::Skin(File::at(folder.join("fonts/Broken.ttf"))));
        assert!(heading(&named).is_none());
        assert!(any_refused(Some(&named)));
    }
}
