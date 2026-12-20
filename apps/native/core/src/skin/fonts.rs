//! A skin's faces (ADR-0027): the files its `skin.json` names for the interface, for code and for
//! headings (`"fonts": { "interface": "fonts/X.ttf", "code": "fonts/Y.otf", "heading": … }`), in
//! its own folder. They
//! are read as the app starts, before anything is laid out, since every word on screen was
//! measured in the face it was laid out in; a skin chosen later brings its faces at the next
//! start, as a new drive does (ADR-0014). The shell proves each face can be drawn and the core
//! that it can be set (`text::typeface::use_skin_face`); one that fails either is left out and
//! the app's own is used.

use super::Skin;
use std::path::{Component, Path, PathBuf};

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
        interface: read(face_path(&skin, &skin.described.fonts.interface)),
        code: read(face_path(&skin, &skin.described.fonts.code)),
        heading: read(face_path(&skin, &skin.described.fonts.heading)),
    }
}

/// The path of the face `named` in `skin`'s folder; `None` for none, or for a name that leads out
/// of the folder.
pub fn face_path(skin: &Skin, named: &str) -> Option<PathBuf> {
    let folder = skin.folder.as_ref()?;
    let inside = !named.is_empty()
        && Path::new(named)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    inside.then(|| folder.join(named))
}

/// Faces a skin named that could not be drawn or set as the app started.
static REFUSED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
/// The file the heading face in use came from, which the platform sets alone.
static HEADING: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Notes that the platform put the heading face from `path` in place as the app started.
pub fn heading_in_use(path: PathBuf) {
    use crate::Relock;
    *HEADING.relock() = Some(path);
}

/// Notes that the face at `path` could not be used.
pub fn refused(path: PathBuf) {
    use crate::Relock;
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
    use crate::Relock;
    let named = [
        skin.and_then(|skin| face_path(skin, &skin.described.fonts.interface)),
        skin.and_then(|skin| face_path(skin, &skin.described.fonts.code)),
        skin.and_then(|skin| face_path(skin, &skin.described.fonts.heading)),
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

/// Whether the faces `skin` names are the ones in use, which they become only at a start.
pub fn in_use(skin: Option<&Skin>) -> bool {
    use crate::text::typeface::{skin_face_source, Slot};
    use crate::Relock;
    let wanted = |named: fn(&Skin) -> &str| skin.and_then(|skin| face_path(skin, named(skin)));
    wanted(|skin| &skin.described.fonts.interface) == skin_face_source(Slot::Interface)
        && wanted(|skin| &skin.described.fonts.code) == skin_face_source(Slot::Code)
        && wanted(|skin| &skin.described.fonts.heading) == *HEADING.relock()
}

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
        }
    }

    #[test]
    fn a_face_is_named_inside_the_skin_s_folder_or_not_at_all() {
        let folder = Path::new("/skins/Ink.nrskin");
        assert_eq!(
            face_path(&skin(folder, "fonts/Zen.ttf"), "fonts/Zen.ttf"),
            Some(folder.join("fonts/Zen.ttf"))
        );
        for named in ["", "../Zen.ttf", "/Library/Fonts/Zen.ttf"] {
            assert_eq!(face_path(&skin(folder, named), named), None, "{named}");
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
