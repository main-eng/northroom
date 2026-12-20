//! The skins the app ships with pictures (ADR-0027): original art drawn for Northroom, each with
//! its own marks. They are kept in the app and written out as skin folders in `skins/.shipped`
//! the first time they are listed or put on, so each is read as any other skin is. A file there
//! that is missing, or not the size the app's is, is written again, so a later version's art
//! reaches everyone; to change one, copy its folder into `skins` under another name.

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
        "sakura-dusk",
        "Sakura Dusk",
        &[
            shipped_file!("Sakura Dusk", "icons/folder.svg"),
            shipped_file!("Sakura Dusk", "marks/finished.svg"),
            shipped_file!("Sakura Dusk", "marks/needs-you.svg"),
            shipped_file!("Sakura Dusk", "marks/working-1.svg"),
            shipped_file!("Sakura Dusk", "marks/working-2.svg"),
            shipped_file!("Sakura Dusk", "marks/working-3.svg"),
            shipped_file!("Sakura Dusk", "marks/working-4.svg"),
            shipped_file!("Sakura Dusk", "picture.jpg"),
            shipped_file!("Sakura Dusk", "skin.json"),
        ],
    ),
    (
        "neon-rain",
        "Neon Rain",
        &[
            shipped_file!("Neon Rain", "marks/finished.svg"),
            shipped_file!("Neon Rain", "marks/needs-you.svg"),
            shipped_file!("Neon Rain", "marks/working-1.svg"),
            shipped_file!("Neon Rain", "marks/working-2.svg"),
            shipped_file!("Neon Rain", "marks/working-3.svg"),
            shipped_file!("Neon Rain", "marks/working-4.svg"),
            shipped_file!("Neon Rain", "picture.jpg"),
            shipped_file!("Neon Rain", "skin.json"),
        ],
    ),
    (
        "matcha-morning",
        "Matcha Morning",
        &[
            shipped_file!("Matcha Morning", "marks/finished.svg"),
            shipped_file!("Matcha Morning", "marks/needs-you.svg"),
            shipped_file!("Matcha Morning", "marks/working-1.svg"),
            shipped_file!("Matcha Morning", "marks/working-2.svg"),
            shipped_file!("Matcha Morning", "marks/working-3.svg"),
            shipped_file!("Matcha Morning", "marks/working-4.svg"),
            shipped_file!("Matcha Morning", "picture.jpg"),
            shipped_file!("Matcha Morning", "skin.json"),
        ],
    ),
];

/// Whether `id` names one of the skins the app ships with a picture.
pub fn is_shipped(id: &str) -> bool {
    SHIPPED.iter().any(|(each, ..)| *each == id)
}

/// The ids of the shipped skins, in their order.
pub fn ids() -> impl Iterator<Item = &'static str> {
    SHIPPED.iter().map(|(id, ..)| *id)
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
        let dusk = skin(skins.path(), "sakura-dusk").expect("Sakura Dusk");
        assert_eq!(dusk.id, "sakura-dusk");
        assert_eq!(dusk.name, "Sakura Dusk");
        let picture = dusk.picture(crate::theme::Mode::Dark).expect("its picture");
        assert!(picture.starts_with(skins.path().join(FOLDER)));
        assert!(std::fs::metadata(&picture).expect("written").len() > 10_000);
        assert_eq!(dusk.colors(crate::theme::Mode::Dark).accent, "#FF8FB1");
        let described = picture.with_file_name(super::super::FILE);
        std::fs::write(&described, "{ \"name\": \"Changed by hand\" }").expect("changed");
        assert_eq!(
            skin(skins.path(), "sakura-dusk").expect("again").name,
            "Sakura Dusk"
        );
        std::fs::remove_file(&picture).expect("removed");
        assert!(skin(skins.path(), "sakura-dusk").is_some());
        assert!(picture.exists(), "written again");
        assert!(skin(skins.path(), "no-such-skin").is_none());
        for id in ids() {
            let each = skin(skins.path(), id).expect("each shipped skin");
            assert!(
                each.picture(crate::theme::Mode::Dark)
                    .is_some_and(|path| path.exists()),
                "{id}"
            );
            assert!(!super::super::art::STATES.is_empty());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_where_a_shipped_file_goes_is_replaced_and_what_it_points_at_left_alone() {
        let skins = tempfile::tempdir().expect("folder");
        let elsewhere = skins.path().join("notes.txt");
        std::fs::write(&elsewhere, "the person's own").expect("written");
        let folder = skins.path().join(FOLDER).join("Sakura Dusk.nrskin");
        std::fs::create_dir_all(&folder).expect("folder");
        let described = folder.join(super::super::FILE);
        std::os::unix::fs::symlink(&elsewhere, &described).expect("link");
        let dusk = skin(skins.path(), "sakura-dusk").expect("Sakura Dusk");
        assert_eq!(dusk.name, "Sakura Dusk");
        assert_eq!(
            std::fs::read_to_string(&elsewhere).expect("kept"),
            "the person's own"
        );
        let found = std::fs::symlink_metadata(&described).expect("written");
        assert!(found.file_type().is_file());
    }
}
