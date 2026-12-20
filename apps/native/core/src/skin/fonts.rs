//! A skin's faces (ADR-0027): the files its `skin.json` names for the interface, for code and for
//! headings (`"fonts": { "interface": "fonts/X.ttf", "code": "fonts/Y.otf", "heading": … }`), in
//! its own folder. Personal files are loaded at startup, before any layout uses them.
//! The shell proves each face can be drawn and the core that it can be set. The platform
//! alone measures the session headings as it paints them, so the app can switch between
//! its own limited set of heading faces with the rest of the skin.

use super::{FaceRole, Skin};
use crate::Relock;
use std::path::PathBuf;
use std::sync::Mutex;

/// A face file larger than this is left out: a whole family is a few megabytes.
const MOST_BYTES: u64 = 32 * 1024 * 1024;

/// A face a skin names, read.
pub struct Named {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
}

/// The faces the skin in use names, read from its folder.
#[derive(Default)]
pub struct AtStart {
    pub interface: Option<Named>,
    pub code: Option<Named>,
    /// For headings alone, set by the platform (`kit::fonts::heading_family`).
    pub heading: Option<Named>,
}

/// The faces of the skin the settings file has on, read as the app starts.
pub fn at_start() -> AtStart {
    let file = crate::paths::get().settings_file;
    let settings = crate::settings::appearance::Settings::open(&file);
    let Some(skin) = settings.folder_skin() else {
        return AtStart::default();
    };
    let read = |path: Option<PathBuf>| {
        let path = path?;
        let bytes = super::file_at_most(&path, MOST_BYTES)?;
        Some(Named { path, bytes })
    };
    AtStart {
        interface: read(skin.face(FaceRole::Interface)),
        code: read(skin.face(FaceRole::Code)),
        heading: if super::shipped::heading(&skin).is_some() {
            None
        } else {
            read(skin.face(FaceRole::Heading))
        },
    }
}

/// Faces a skin named that could not be drawn or set as the app started.
static REFUSED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// The file the heading face in use came from, which the platform sets alone.
static HEADING: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The platform can draw a personal face loaded at startup or one of the
/// app's own. No other file is read or registered when changing skins.
#[derive(Clone, Copy)]
pub enum Heading {
    Personal,
    Bundled {
        source: &'static str,
        bytes: &'static [u8],
    },
}

static SHOWN: Mutex<Option<Heading>> = Mutex::new(None);

fn heading(skin: &Skin) -> Option<Heading> {
    super::shipped::heading(skin).or_else(|| {
        let path = skin.face(FaceRole::Heading)?;
        (HEADING.relock().as_ref() == Some(&path)).then_some(Heading::Personal)
    })
}

pub(super) fn show(skin: Option<&Skin>) {
    *SHOWN.relock() = skin.and_then(heading);
}

/// The heading face to use now. A plain preset clears the previous skin's face.
pub fn shown_heading() -> Option<Heading> {
    *SHOWN.relock()
}

/// Notes that the platform put the heading face from `path` in place as the app started.
pub fn heading_in_use(path: PathBuf) {
    *HEADING.relock() = Some(path);
}

/// Notes that the face at `path` could not be used.
pub fn refused(path: PathBuf) {
    REFUSED.relock().push(path);
}

/// How the faces a skin names stand: in use, waiting for the next start, or refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    InUse,
    NextStart,
    Refused,
}

/// How the faces `skin` names stand.
pub fn standing(skin: Option<&Skin>) -> Standing {
    let named = [
        skin.and_then(|skin| skin.face(FaceRole::Interface)),
        skin.and_then(|skin| skin.face(FaceRole::Code)),
        skin.and_then(|skin| skin.face(FaceRole::Heading)),
    ];
    let refused = REFUSED.relock();
    if named.iter().flatten().any(|path| refused.contains(path)) {
        Standing::Refused
    } else if in_use(skin) {
        Standing::InUse
    } else {
        Standing::NextStart
    }
}

/// Whether all requested faces can be used without restarting.
pub fn in_use(skin: Option<&Skin>) -> bool {
    use crate::text::typeface::{skin_face_source, Slot};
    let wanted = |role: FaceRole| skin.and_then(|skin| skin.face(role));
    wanted(FaceRole::Interface) == skin_face_source(Slot::Interface)
        && wanted(FaceRole::Code) == skin_face_source(Slot::Code)
        && (wanted(FaceRole::Heading).is_none() || skin.and_then(heading).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::{Described, Fonts};
    use std::path::Path;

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
    fn a_face_that_could_not_be_used_says_so_and_another_waits_for_the_next_start() {
        let folder = Path::new("/skins/Refused.nrskin");
        let named = skin(folder, "fonts/Broken.ttf");
        assert_eq!(standing(Some(&named)), Standing::NextStart);
        refused(folder.join("fonts/Broken.ttf"));
        assert_eq!(standing(Some(&named)), Standing::Refused);
        assert_eq!(standing(None), Standing::InUse);
    }

    #[test]
    fn bundled_headings_follow_the_skin_and_style_and_yield_to_a_personal_face() {
        let folder = tempfile::tempdir().expect("folder");
        for id in crate::skin::shipped::ids() {
            let bundled = crate::skin::shipped::skin(folder.path(), id).expect("shipped skin");
            assert_eq!(standing(Some(&bundled)), Standing::InUse, "{id}");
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
            assert!(heading(&own).is_none());
            assert_eq!(standing(Some(&own)), Standing::NextStart);
        }
        assert!(heading(&Skin::default()).is_none());
    }

    #[test]
    fn the_shipped_faces_are_in_use_for_a_skin_that_names_none() {
        let folder = Path::new("/skins/Ink.nrskin");
        assert!(in_use(None));
        assert!(in_use(Some(&skin(folder, ""))));
        assert!(
            !in_use(Some(&skin(folder, "fonts/Zen.ttf"))),
            "until the next start"
        );
        let mut heading = skin(folder, "");
        heading.described.fonts.heading = "fonts/Cinzel.ttf".to_owned();
        assert!(
            !in_use(Some(&heading)),
            "a heading face waits for the next start"
        );
    }
}
