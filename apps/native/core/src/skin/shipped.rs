//! The skins the app ships with pictures (ADR-0027): original themes drawn for Northroom, each
//! with its scenes, materials, frames, marks, glyphs, heading face and sounds. They are kept in
//! the app and written out as skin folders in `skins/.shipped` the first time they are listed or
//! put on, so each is read as any other skin is. A file there that is missing, or not the size the
//! app's is, is written again, so a later version's art reaches everyone, and a skin the app no
//! longer ships is taken out of the folder (`retire`); to change one, copy its folder into `skins`
//! under another name.

use super::{read, Skin, EXTENSION};
use std::path::{Path, PathBuf};

/// The folder in `skins` the shipped skins are written to; it is no skin of its own, since its
/// name does not end `.nrskin`.
pub const FOLDER: &str = ".shipped";

/// One file of a shipped skin: its path in the skin's folder and its bytes.
type File = (&'static str, &'static [u8]);

macro_rules! shipped_file {
    ($skin:literal, $path:literal) => {
        (
            $path,
            include_bytes!(concat!("../../assets/skins/", $skin, ".nrskin/", $path)),
        )
    };
}

/// Each shipped skin: its id, the name of its folder, and its files.
const SHIPPED: [(&str, &str, &[File]); 3] = [
    (
        "kingdom",
        "Kingdom",
        &[
            shipped_file!("Kingdom", "fonts/Cinzel.ttf"),
            shipped_file!("Kingdom", "fonts/OFL.txt"),
            shipped_file!("Kingdom", "frames/knot-day.svg"),
            shipped_file!("Kingdom", "frames/knot-night.svg"),
            shipped_file!("Kingdom", "frames/rule-day.svg"),
            shipped_file!("Kingdom", "frames/rule-night.svg"),
            shipped_file!("Kingdom", "frames/studs-day.svg"),
            shipped_file!("Kingdom", "frames/studs-night.svg"),
            shipped_file!("Kingdom", "icons/file.svg"),
            shipped_file!("Kingdom", "icons/fileText.svg"),
            shipped_file!("Kingdom", "icons/folder.svg"),
            shipped_file!("Kingdom", "icons/folderOpen.svg"),
            shipped_file!("Kingdom", "icons/image.svg"),
            shipped_file!("Kingdom", "icons/terminalWindow.svg"),
            shipped_file!("Kingdom", "marks/finished.svg"),
            shipped_file!("Kingdom", "marks/idle.svg"),
            shipped_file!("Kingdom", "marks/needs-you.svg"),
            shipped_file!("Kingdom", "marks/working-1.svg"),
            shipped_file!("Kingdom", "marks/working-2.svg"),
            shipped_file!("Kingdom", "marks/working-3.svg"),
            shipped_file!("Kingdom", "marks/working-4.svg"),
            shipped_file!("Kingdom", "materials/oak.svg"),
            shipped_file!("Kingdom", "materials/parchment.svg"),
            shipped_file!("Kingdom", "materials/stone-day.svg"),
            shipped_file!("Kingdom", "materials/stone-night.svg"),
            shipped_file!("Kingdom", "scenes/day.svg"),
            shipped_file!("Kingdom", "scenes/night.svg"),
            shipped_file!("Kingdom", "skin.json"),
            shipped_file!("Kingdom", "sounds/bell.m4a"),
            shipped_file!("Kingdom", "sounds/horn.m4a"),
        ],
    ),
    (
        "matchday",
        "Matchday",
        &[
            shipped_file!("Matchday", "fonts/OFL.txt"),
            shipped_file!("Matchday", "fonts/Oswald.ttf"),
            shipped_file!("Matchday", "frames/centre.svg"),
            shipped_file!("Matchday", "frames/stripe.svg"),
            shipped_file!("Matchday", "frames/trim.svg"),
            shipped_file!("Matchday", "icons/file.svg"),
            shipped_file!("Matchday", "icons/fileText.svg"),
            shipped_file!("Matchday", "icons/folder.svg"),
            shipped_file!("Matchday", "icons/folderOpen.svg"),
            shipped_file!("Matchday", "icons/image.svg"),
            shipped_file!("Matchday", "icons/terminalWindow.svg"),
            shipped_file!("Matchday", "marks/finished.svg"),
            shipped_file!("Matchday", "marks/idle.svg"),
            shipped_file!("Matchday", "marks/needs-you.svg"),
            shipped_file!("Matchday", "marks/working.svg"),
            shipped_file!("Matchday", "materials/bar-day.svg"),
            shipped_file!("Matchday", "materials/bar-night.svg"),
            shipped_file!("Matchday", "materials/mesh-day.svg"),
            shipped_file!("Matchday", "materials/mesh-night.svg"),
            shipped_file!("Matchday", "scenes/day.svg"),
            shipped_file!("Matchday", "scenes/night.svg"),
            shipped_file!("Matchday", "skin.json"),
            shipped_file!("Matchday", "sounds/cheer.m4a"),
            shipped_file!("Matchday", "sounds/whistle.m4a"),
        ],
    ),
    (
        "comic-hero",
        "Comic Hero",
        &[
            shipped_file!("Comic Hero", "fonts/Bangers.ttf"),
            shipped_file!("Comic Hero", "fonts/OFL.txt"),
            shipped_file!("Comic Hero", "frames/burst.svg"),
            shipped_file!("Comic Hero", "frames/gutter.svg"),
            shipped_file!("Comic Hero", "frames/ink.svg"),
            shipped_file!("Comic Hero", "icons/file.svg"),
            shipped_file!("Comic Hero", "icons/fileText.svg"),
            shipped_file!("Comic Hero", "icons/folder.svg"),
            shipped_file!("Comic Hero", "icons/folderOpen.svg"),
            shipped_file!("Comic Hero", "icons/image.svg"),
            shipped_file!("Comic Hero", "icons/terminalWindow.svg"),
            shipped_file!("Comic Hero", "marks/finished.svg"),
            shipped_file!("Comic Hero", "marks/idle.svg"),
            shipped_file!("Comic Hero", "marks/needs-you.svg"),
            shipped_file!("Comic Hero", "marks/working.svg"),
            shipped_file!("Comic Hero", "materials/bar-day.svg"),
            shipped_file!("Comic Hero", "materials/bar-night.svg"),
            shipped_file!("Comic Hero", "materials/dots-day.svg"),
            shipped_file!("Comic Hero", "materials/dots-night.svg"),
            shipped_file!("Comic Hero", "scenes/day.svg"),
            shipped_file!("Comic Hero", "scenes/night.svg"),
            shipped_file!("Comic Hero", "skin.json"),
            shipped_file!("Comic Hero", "sounds/tada.m4a"),
            shipped_file!("Comic Hero", "sounds/zap.m4a"),
        ],
    ),
];

/// Whether `id` names one of the skins the app ships with a picture.
pub fn is_shipped(id: &str) -> bool {
    SHIPPED.iter().any(|(each, ..)| *each == id)
}

/// The name of the shipped skin `id`.
pub fn name(id: &str) -> Option<&'static str> {
    SHIPPED
        .iter()
        .find(|(each, ..)| *each == id)
        .map(|(_, name, _)| *name)
}

/// The ids of the shipped skins, in their order.
pub fn ids() -> impl Iterator<Item = &'static str> {
    SHIPPED.iter().map(|(id, ..)| *id)
}

/// Takes out of `skins/.shipped` every folder that is no skin the app ships now: one an earlier
/// version wrote out. The folder is the app's own; a person's copies live beside it.
pub fn retire(skins: &Path) {
    let shipped: Vec<String> = SHIPPED
        .iter()
        .map(|(_, name, _)| format!("{name}.{EXTENSION}"))
        .collect();
    let Ok(entries) = std::fs::read_dir(skins.join(FOLDER)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if shipped.contains(&name) {
            continue;
        }
        // A link is taken away itself, never what it points at.
        let gone = match entry.file_type() {
            Ok(kind) if kind.is_dir() => std::fs::remove_dir_all(entry.path()),
            _ => std::fs::remove_file(entry.path()),
        };
        if let Err(error) = gone {
            eprintln!("a skin the app no longer ships was not taken out: {error}");
        }
    }
}

/// The shipped skin `id`, its folder written out in `skins` where it is not as the app has it.
pub fn skin(skins: &Path, id: &str) -> Option<Skin> {
    let (id, name, files) = SHIPPED.iter().find(|(each, ..)| *each == id)?;
    let folder = skins.join(FOLDER).join(format!("{name}.{EXTENSION}"));
    for (path, bytes) in *files {
        write_if_changed(&folder.join(path), bytes)?;
    }
    let mut skin = read(&folder)?;
    skin.id = (*id).to_owned();
    Some(skin)
}

/// A file up to this size is compared byte for byte; a larger one (a picture) by its size.
const COMPARED: usize = 64 * 1024;

fn write_if_changed(at: &PathBuf, bytes: &[u8]) -> Option<()> {
    // A link where a shipped file goes is taken away, not written through: writing through it
    // would change whatever file it points at.
    if std::fs::symlink_metadata(at).is_ok_and(|found| found.file_type().is_symlink()) {
        std::fs::remove_file(at).ok()?;
    }
    let kept = if bytes.len() <= COMPARED {
        std::fs::read(at).is_ok_and(|kept| kept == bytes)
    } else {
        std::fs::metadata(at).is_ok_and(|kept| kept.len() == bytes.len() as u64)
    };
    if !kept {
        std::fs::create_dir_all(at.parent()?).ok()?;
        std::fs::write(at, bytes).ok()?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shipped_skin_is_written_out_once_and_again_when_a_file_goes_missing() {
        let skins = tempfile::tempdir().expect("folder");
        let kingdom = skin(skins.path(), "kingdom").expect("Kingdom");
        assert_eq!(kingdom.id, "kingdom");
        assert_eq!(kingdom.name, "Kingdom");
        let picture = kingdom
            .picture(crate::theme::Mode::Dark)
            .expect("its picture");
        assert!(picture.starts_with(skins.path().join(FOLDER)));
        assert!(std::fs::metadata(&picture).expect("written").len() > 10_000);
        assert_eq!(kingdom.colors(crate::theme::Mode::Dark).accent, "#E2B44F");
        let described = kingdom.inside(super::super::FILE).expect("its description");
        std::fs::write(&described, "{ \"name\": \"Changed by hand\" }").expect("changed");
        assert_eq!(
            skin(skins.path(), "kingdom").expect("again").name,
            "Kingdom"
        );
        std::fs::remove_file(&picture).expect("removed");
        assert!(skin(skins.path(), "kingdom").is_some());
        assert!(picture.exists(), "written again");
        assert!(skin(skins.path(), "no-such-skin").is_none());
        for id in ids() {
            let each = skin(skins.path(), id).expect("each shipped skin");
            for mode in [crate::theme::Mode::Light, crate::theme::Mode::Dark] {
                let named = [
                    each.picture(mode),
                    each.material(mode, super::super::Surface::TitleBar),
                    each.material(mode, super::super::Surface::Sidebar),
                    each.frame(mode, super::super::Frame::TitleBar),
                    each.frame(mode, super::super::Frame::Sidebar),
                    each.frame(mode, super::super::Frame::Divider),
                ];
                assert!(
                    named
                        .iter()
                        .all(|path| path.as_ref().is_some_and(|path| path.exists())),
                    "{id} {mode:?}"
                );
            }
            assert!(each.has_sounds(), "{id}");
            assert!(
                each.inside(&each.described.fonts.heading)
                    .is_some_and(|path| path.exists()),
                "{id}"
            );
        }
    }

    #[test]
    fn a_skin_an_earlier_version_shipped_is_taken_out_and_the_person_s_own_left_alone() {
        let skins = tempfile::tempdir().expect("folder");
        let retired = skins.path().join(FOLDER).join("Sakura Dusk.nrskin");
        std::fs::create_dir_all(&retired).expect("folder");
        std::fs::write(retired.join(super::super::FILE), "{}").expect("written");
        let own = skins.path().join("Sakura Dusk.nrskin");
        std::fs::create_dir_all(&own).expect("the person's copy");
        assert!(skin(skins.path(), "kingdom").is_some());
        retire(skins.path());
        assert!(!retired.exists(), "an earlier version's");
        assert!(own.exists(), "the person's own");
        assert!(skins.path().join(FOLDER).join("Kingdom.nrskin").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_where_a_shipped_file_goes_is_replaced_and_what_it_points_at_left_alone() {
        let skins = tempfile::tempdir().expect("folder");
        let elsewhere = skins.path().join("notes.txt");
        std::fs::write(&elsewhere, "the person's own").expect("written");
        let folder = skins.path().join(FOLDER).join("Kingdom.nrskin");
        std::fs::create_dir_all(&folder).expect("folder");
        let described = folder.join(super::super::FILE);
        std::os::unix::fs::symlink(&elsewhere, &described).expect("link");
        let kingdom = skin(skins.path(), "kingdom").expect("Kingdom");
        assert_eq!(kingdom.name, "Kingdom");
        assert_eq!(
            std::fs::read_to_string(&elsewhere).expect("kept"),
            "the person's own"
        );
        let found = std::fs::symlink_metadata(&described).expect("written");
        assert!(found.file_type().is_file());
    }
}
