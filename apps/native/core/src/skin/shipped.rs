//! Northroom's illustrated themes (ADR-0027). The gallery reads the embedded descriptions
//! and only the pictures on screen. Choosing or sharing a skin writes a complete, independent
//! .nrskin folder in skins/.shipped. To customise one, copy that folder under another name.

mod catalog;
use super::{Described, Skin, EXTENSION, FILE};
use crate::strings::Key;
use crate::theme::Mode;
use catalog::SHIPPED;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const FOLDER: &str = ".shipped";
type File = (&'static str, &'static [u8]);

struct Bundle {
    id: &'static str,
    name: &'static str,
    collection: Key,
    heading_source: &'static str,
    files: &'static [File],
    /// Its paintings small, by day and by night, for its tile. A skin written out has none.
    small: [&'static [u8]; 2],
}

impl Bundle {
    fn file(&self, named: &str) -> Option<File> {
        self.files.iter().find(|(path, _)| *path == named).copied()
    }

    fn folder(&self, skins: &Path) -> PathBuf {
        skins
            .join(FOLDER)
            .join(format!("{}.{EXTENSION}", self.name))
    }
}

fn find(id: &str) -> Option<&'static Bundle> {
    SHIPPED.iter().find(|skin| skin.id == id)
}

pub fn is_shipped(id: &str) -> bool {
    find(id).is_some()
}

pub fn name(id: &str) -> Option<&'static str> {
    Some(find(id)?.name)
}

pub fn collection(id: &str) -> Option<Key> {
    Some(find(id)?.collection)
}

pub fn ids() -> impl Iterator<Item = &'static str> {
    SHIPPED.iter().map(|skin| skin.id)
}

/// Every theme's id, its name and how that stands in its painting (`title`).
pub fn titles() -> impl Iterator<Item = (&'static str, &'static str, &'static super::title::Title)>
{
    LIBRARY
        .iter()
        .map(|(bundle, described)| (bundle.id, bundle.name, &described.title))
}

/// The original source folders identify the faces. Several skins can use one
/// registration without relying on coincidentally identical filenames.
pub fn heading_sources() -> impl Iterator<Item = &'static str> {
    SHIPPED
        .iter()
        .filter(|b| b.heading_source == b.name)
        .map(|b| b.heading_source)
}

type Library = Vec<(&'static Bundle, Described)>;
static LIBRARY: LazyLock<Library> = LazyLock::new(|| {
    SHIPPED
        .iter()
        .filter_map(|bundle| {
            let (_, bytes) = bundle.file(FILE)?;
            let described = serde_json::from_slice(bytes).ok()?;
            Some((bundle, described))
        })
        .collect()
});

/// Paths identify the files a selection will write. A preview never opens those paths.
pub(super) fn listed(skins: &Path) -> impl Iterator<Item = Skin> + '_ {
    LIBRARY.iter().map(|(bundle, described)| Skin {
        id: bundle.id.to_owned(),
        name: bundle.name.to_owned(),
        folder: Some(bundle.folder(skins)),
        described: described.clone(),
        style: None,
    })
}

/// The visible tiles' worker reads these bytes directly, even on a read-only disk.
pub fn scene(id: &str, mode: Mode) -> Option<File> {
    let (bundle, described) = LIBRARY.iter().find(|(bundle, _)| bundle.id == id)?;
    let colors = match mode {
        Mode::Dark => &described.dark,
        Mode::Light => &described.light,
    };
    let named = &colors.drawn.picture;
    bundle.file(if named.is_empty() {
        &described.drawn.picture
    } else {
        named
    })
}

/// The painting of `mode` at 640 pixels wide, for a tile. The one the window shows is 3840 wide,
/// and all of it has to be decoded before any of it can be made smaller.
pub fn small(id: &str, mode: Mode) -> Option<&'static [u8]> {
    let [day, night] = find(id)?.small;
    Some(match mode {
        Mode::Light => day,
        Mode::Dark => night,
    })
}

/// The heading named by a shipped skin, including one borrowed as a style. Only
/// embedded files get a live family. A person's own heading takes precedence.
pub(super) fn heading(skin: &Skin) -> Option<super::fonts::Heading> {
    let source = if skin.inside(&skin.described.fonts.heading).is_some() {
        skin
    } else {
        skin.style.as_deref()?
    };
    let bundle = find(&source.id)?;
    let (_, bytes) = bundle.file(&source.described.fonts.heading)?;
    Some(super::fonts::Heading::Bundled {
        source: bundle.heading_source,
        bytes,
    })
}

/// Takes out of `skins/.shipped` every folder that is no skin the app ships now: one an earlier
/// version wrote out. The folder is the app's own; a person's copies live beside it.
pub fn retire(skins: &Path) {
    let cache = skins.join(FOLDER);
    if !std::fs::symlink_metadata(&cache).is_ok_and(|found| found.is_dir()) {
        return;
    }
    static KNOWN: LazyLock<std::collections::HashSet<String>> = LazyLock::new(|| {
        SHIPPED
            .iter()
            .map(|skin| format!("{}.{EXTENSION}", skin.name))
            .collect()
    });
    let Ok(entries) = std::fs::read_dir(cache) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if KNOWN.contains(&name) {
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

/// Put a complete skin on disk for use, copying and sharing. A missing file is repaired.
pub fn skin(skins: &Path, id: &str) -> Option<Skin> {
    let bundle = find(id)?;
    let folder = bundle.folder(skins);
    // Check the cache directories too. An extracted link in place of a subfolder
    // must never redirect the repair of a bundled asset into a personal folder.
    directory(folder.parent()?)?;
    directory(&folder)?;
    let mut checked = std::collections::HashSet::new();
    for (path, bytes) in bundle.files {
        let parent = Path::new(path).parent()?;
        if !parent.as_os_str().is_empty() && checked.insert(parent) {
            directory(&folder.join(parent))?;
        }
        write_if_changed(&folder.join(path), bytes)?;
    }
    tidy(&folder, Path::new(""), bundle);
    let mut skin = super::read(&folder)?;
    skin.id = bundle.id.to_owned();
    Some(skin)
}

/// Takes out of `folder`, a shipped skin's, what the skin no longer has under `within`: an
/// earlier version's icons and marks would go on being drawn. A link is taken away itself.
fn tidy(folder: &Path, within: &Path, bundle: &Bundle) {
    let Ok(entries) = std::fs::read_dir(folder.join(within)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = within.join(entry.file_name());
        if bundle.files.iter().any(|(path, _)| Path::new(path) == name) {
            continue;
        }
        let holds = bundle
            .files
            .iter()
            .any(|(path, _)| Path::new(path).starts_with(&name));
        let gone = match entry.file_type() {
            Ok(kind) if kind.is_dir() && holds => {
                tidy(folder, &name, bundle);
                Ok(())
            }
            Ok(kind) if kind.is_dir() => std::fs::remove_dir_all(entry.path()),
            _ => std::fs::remove_file(entry.path()),
        };
        if let Err(error) = gone {
            eprintln!("what a skin no longer has was not taken out: {error}");
        }
    }
}

fn directory(path: &Path) -> Option<()> {
    match std::fs::symlink_metadata(path) {
        Ok(found) => found.is_dir().then_some(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(path).ok()
        }
        Err(_) => None,
    }
}

/// A file up to this size is compared byte for byte; a larger one (a picture) by its size.
const COMPARED: usize = 64 * 1024;

fn write_if_changed(at: &Path, bytes: &[u8]) -> Option<()> {
    if let Ok(found) = std::fs::symlink_metadata(at) {
        if found.is_file()
            && found.len() == bytes.len() as u64
            && (bytes.len() > COMPARED
                || super::file_at_most(at, COMPARED as u64).is_some_and(|kept| kept == bytes))
        {
            return Some(());
        }
        // Unlink stale cache files, including links, without writing through them.
        std::fs::remove_file(at).ok()?;
    }
    use std::io::Write;
    std::fs::File::create_new(at).ok()?.write_all(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shipped_skins_folder_holds_only_what_it_has_now() {
        let folder = tempfile::tempdir().expect("temporary skins");
        let home = skin(folder.path(), "kingdom")
            .expect("shipped")
            .folder
            .expect("a folder");
        std::fs::create_dir_all(home.join("icons")).expect("an old folder");
        std::fs::write(home.join("icons/folder.svg"), "old").expect("an old icon");
        std::fs::write(home.join("sounds/old.m4a"), "old").expect("an old sound");
        skin(folder.path(), "kingdom").expect("shipped");
        assert!(!home.join("icons").exists() && !home.join("sounds/old.m4a").exists());
        let bundle = find("kingdom").expect("shipped");
        assert!(bundle
            .files
            .iter()
            .all(|(path, _)| home.join(path).is_file()));
    }

    #[test]
    fn every_gallery_entry_has_one_identity_and_both_of_its_own_scenes() {
        use std::collections::HashSet;
        let folder = tempfile::tempdir().expect("temporary skins");
        let mut ids: HashSet<_> = crate::settings::appearance::PRESETS
            .iter()
            .map(|preset| preset.id)
            .collect();
        let mut names = HashSet::new();
        let mut groups = HashSet::new();
        let mut previous = None;
        assert_eq!(LIBRARY.len(), SHIPPED.len(), "every description parses");
        for (bundle, description) in LIBRARY.iter() {
            let id = bundle.id;
            assert!(ids.insert(id), "{id} collides with another skin or preset");
            assert!(
                names.insert(bundle.name.to_lowercase()),
                "{id} reuses a folder"
            );
            assert_eq!(description.name, bundle.name);
            assert_eq!(description.id, id, "it is known by one name everywhere");
            assert!(
                description.version.is_some(),
                "{id} can be brought up to date"
            );
            let original = SHIPPED
                .iter()
                .find(|b| b.name == bundle.heading_source)
                .expect("original face");
            assert_eq!(original.heading_source, original.name);
            let font = &description.fonts.heading;
            assert!(
                original.file(font).is_some() && original.file(font) == bundle.file(font),
                "{id} heading"
            );
            assert!(description.style.is_empty(), "bundled skins stand alone");
            if previous != Some(bundle.collection) {
                assert!(
                    groups.insert(bundle.collection.name()),
                    "{id} would split its collection"
                );
                previous = Some(bundle.collection);
            }
            let day = scene(id, Mode::Light).expect("light scene");
            let night = scene(id, Mode::Dark).expect("dark scene");
            assert!(day.1 != night.1, "{id} needs both modes");
            let mut paths = HashSet::new();
            for (file, bytes) in bundle.files {
                assert!(paths.insert(file) && !bytes.is_empty(), "{id} {file}");
                assert!(
                    Path::new(file).components().count() <= 2,
                    "{id} {file} has a deeper directory"
                );
            }
            assert!(bundle.file("fonts/OFL.txt").is_some(), "{id} licence");
            assert!(
                bundle.file(&description.sounds.finished).is_some(),
                "{id} completion"
            );
            assert!(
                bundle.file(&description.sounds.needs_you).is_some(),
                "{id} notice"
            );
        }
        assert_eq!(listed(folder.path()).count(), SHIPPED.len());
        assert!(!folder.path().join(FOLDER).exists());
    }

    #[test]
    fn one_choice_unpacks_only_that_skin_and_travels_with_its_shared_files() {
        let folder = tempfile::tempdir().expect("sender");
        let other = tempfile::tempdir().expect("receiver");
        let chosen = skin(folder.path(), "koi-pond").expect("bundled choice");
        let source = chosen.folder.as_deref().expect("its folder");
        let entries = std::fs::read_dir(folder.path().join(FOLDER)).expect("gallery cache");
        assert_eq!(entries.count(), 1);
        // One that has not this theme takes in the whole of it.
        let received = crate::skin::share::unpack(other.path(), source, |_, _| Ok(()));
        let received = received
            .and_then(|arrived| arrived.install())
            .expect("copy");
        let imported = super::super::read(&other.path().join(received)).expect("the copy");
        let bundle = find(&chosen.id).expect("the bundled data");
        assert_eq!(imported.name, bundle.name);
        for (path, bytes) in bundle.files.iter().filter(|(path, _)| *path != FILE) {
            let actual = std::fs::read(imported.inside(path).expect("inside")).expect("present");
            assert!(
                actual == *bytes,
                "{path} changed or missing from the shared skin"
            );
        }
    }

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
        assert_eq!(kingdom.colors(crate::theme::Mode::Dark).accent, "#F0B65A");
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
                assert!(
                    each.picture(mode).is_some_and(|path| path.exists()),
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
    fn a_link_in_the_cache_path_never_redirects_a_repair_or_retirement() {
        let skins = tempfile::tempdir().expect("skins");
        let personal = tempfile::tempdir().expect("personal");
        let kept = personal.path().join("Private.nrskin");
        std::fs::create_dir(&kept).expect("personal folder");
        let cache = skins.path().join(FOLDER);
        std::os::unix::fs::symlink(personal.path(), &cache).expect("linked cache");
        retire(skins.path());
        assert!(kept.is_dir());
        assert!(skin(skins.path(), "koi-pond").is_none());
        std::fs::remove_file(&cache).expect("unlink");
        let folder = cache.join("Koi Pond.nrskin");
        std::fs::create_dir_all(&folder).expect("cache");
        std::os::unix::fs::symlink(personal.path(), folder.join("sounds")).expect("linked sounds");
        assert!(skin(skins.path(), "koi-pond").is_none());
        assert!(!personal.path().join("done.m4a").exists());
        assert!(kept.is_dir());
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
