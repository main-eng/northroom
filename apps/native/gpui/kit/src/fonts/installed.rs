//! The fonts of the person's computer, which they may set the app's words in
//! (`northroom_core::skin::fonts`). Reading them all means opening hundreds of files, so it is
//! done on a thread of its own, again each time one is installed, replaced or taken away
//! (`follow`). The app starts before that from the files the chosen family was last found in.

use super::{Tables, any_tables, write};
use northroom_core::Relock;
use northroom_core::skin::fonts::{File, Installed, MOST_BYTES, take_installed};
use notify::event::ModifyKind;
use notify::{EventKind, RecursiveMode, Watcher};
use resvg::usvg::fontdb::{Database, Family, ID, Query, Source, Stretch, Style, Weight};
use skrifa::instance::{LocationRef, Size};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, MetadataProvider};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once, mpsc};
use std::time::Duration;

/// What the computer had when last read, and how many times it has been.
static READ: Mutex<(Option<Arc<Database>>, u64)> = Mutex::new((None, 0));

/// How many times the computer's fonts have been read: what was found in one reading may not be
/// there in the next.
pub(super) fn reading() -> u64 {
    READ.relock().1
}

pub(super) fn read() -> Arc<Database> {
    let mut database = Database::new();
    database.load_system_fonts();
    let database = Arc::new(database);
    let mut read = READ.relock();
    *read = (Some(database.clone()), read.1 + 1);
    database
}

/// Reads the computer's fonts and tells the core of them, now and whenever they change, for as
/// long as the app runs. Asking again does nothing.
pub fn follow() {
    static FOLLOWED: Once = Once::new();
    FOLLOWED.call_once(|| {
        let thread = std::thread::Builder::new().name("fonts".into());
        let followed =
            thread.spawn(|| read_as_they_change(&places(), || take_installed(families())));
        if let Err(why) = followed {
            eprintln!("the computer's fonts are not read: {why}");
        }
    });
}

/// How long nothing more changes before the fonts are read again: installing one is many changes.
const SETTLED: Duration = Duration::from_millis(300);

/// Whether `event` changed something in `places`. A folder is also watched for one of them to be
/// made in it, whatever else happens there.
fn is_of(event: &notify::Event, places: &[PathBuf]) -> bool {
    // One made on the way to a place: the place is waited for in that one from then on.
    let made = matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
    );
    let changes = |path: &PathBuf, place: &PathBuf| {
        path.starts_with(place) || (made && place.starts_with(path))
    };
    let mut paths = event.paths.iter();
    !matches!(event.kind, EventKind::Access(_))
        && paths.any(|path| places.iter().any(|place| changes(path, place)))
}

/// Runs `read`, and again each time something in `places` changed.
fn read_as_they_change(places: &[PathBuf], mut read: impl FnMut()) {
    let (tell, told) = mpsc::channel();
    let places: Vec<PathBuf> = places.iter().map(|place| real(place)).collect();
    let ours = places.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let changed = event.is_ok_and(|event| is_of(&event, &ours));
        if changed {
            let _ = tell.send(());
        }
    })
    .inspect_err(|why| eprintln!("fonts installed from now on are not seen: {why}"))
    .ok();
    let mut watched = BTreeSet::new();
    loop {
        // Watched first, so that nothing is missed between the two.
        if let Some(watcher) = &mut watcher {
            watch(watcher, &places, &mut watched);
        }
        read();
        if told.recv().is_err() {
            return;
        }
        while told.recv_timeout(SETTLED).is_ok() {}
    }
}

/// `place` with no links in it, as far as it is there: what changes in it is told by that path.
fn real(place: &Path) -> PathBuf {
    let there = place.ancestors().find_map(|folder| {
        let rest = place.strip_prefix(folder).ok()?;
        Some(folder.canonicalize().ok()?.join(rest))
    });
    there.unwrap_or_else(|| place.to_path_buf())
}

/// Has `watcher` watch `places` and all in them, but those it has `watched` already. One that is
/// not there yet is waited for in the nearest folder that is.
fn watch(watcher: &mut impl Watcher, places: &[PathBuf], watched: &mut BTreeSet<PathBuf>) {
    watched.retain(|folder| folder.is_dir());
    for place in places {
        let Some(folder) = place.ancestors().find(|folder| folder.is_dir()) else {
            continue;
        };
        let mode = if folder == place {
            RecursiveMode::Recursive
        } else {
            RecursiveMode::NonRecursive
        };
        if !watched.contains(folder) && watcher.watch(folder, mode).is_ok() {
            watched.insert(folder.to_path_buf());
        }
    }
}

/// The folders fonts are installed in, of those `Database::load_system_fonts` reads. The system's
/// own change only with the system.
fn places() -> Vec<PathBuf> {
    let folder = |variable: &str| std::env::var_os(variable).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        // The system's own that the person downloads each go in one of these.
        const DOWNLOADED: &str = "/System/Library/AssetsV2";
        let downloaded = std::fs::read_dir(DOWNLOADED)
            .into_iter()
            .flatten()
            .flatten();
        let downloaded = downloaded.filter(|entry| {
            let name = entry.file_name();
            name.to_string_lossy()
                .starts_with("com_apple_MobileAsset_Font")
        });
        let own = folder("HOME").map(|home| home.join("Library/Fonts"));
        let places = own.into_iter().chain([PathBuf::from("/Library/Fonts")]);
        return places.chain(downloaded.map(|entry| entry.path())).collect();
    }
    if cfg!(windows) {
        let system = folder("SYSTEMROOT").map(|root| root.join("Fonts"));
        let own = folder("USERPROFILE")
            .map(|home| home.join("AppData\\Local\\Microsoft\\Windows\\Fonts"));
        return system.into_iter().chain(own).collect();
    }
    let home = folder("HOME").unwrap_or_default();
    let data = folder("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
    vec![
        home.join(".fonts"),
        data.join("fonts"),
        PathBuf::from("/usr/local/share/fonts"),
        PathBuf::from("/usr/share/fonts"),
    ]
}

/// The families the computer has now that words can be set in. Reads every font's directory:
/// call it off the thread that draws.
pub(super) fn families() -> Vec<Installed> {
    let database = read();
    let mut found: BTreeMap<&str, Option<bool>> = BTreeMap::new();
    for face in database.faces() {
        let upright = face.style == Style::Normal && face.stretch == Stretch::Normal;
        let Some((name, _)) = face.families.first().filter(|_| upright) else {
            continue;
        };
        // One with a dot first is the system's alone.
        if !name.starts_with('.') && !found.contains_key(name.as_str()) {
            let fixed = database.with_face_data(face.id, fixed);
            found.insert(name, fixed.flatten());
        }
    }
    found
        .into_iter()
        .filter_map(|(name, fixed)| {
            Some(Installed {
                name: name.to_owned(),
                fixed: fixed?,
            })
        })
        .collect()
}

/// Whether every letter of face `index` of the font `data` is as wide as every other, or `None`
/// for a face that has not the letters and digits words here are written in (a script of its own,
/// or signs where the letters go) or is too large to use.
fn fixed(data: &[u8], index: u32) -> Option<bool> {
    let face = FontRef::from_index(data, index).ok()?;
    let tables = face.table_directory().table_records();
    let bytes: u64 = tables.iter().map(|table| u64::from(table.length())).sum();
    if says_signs(&face) || bytes > MOST_BYTES {
        return None;
    }
    let (letters, metrics) = (
        face.charmap(),
        face.glyph_metrics(Size::unscaled(), LocationRef::default()),
    );
    let advance = |letter: char| {
        let glyph = letters.map(letter)?;
        let ink = metrics.bounds(glyph)?;
        let advance = metrics.advance_width(glyph)?;
        (ink.x_max > ink.x_min).then_some(advance)
    };
    let mut advances = Vec::new();
    for letter in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
        advances.push(advance(letter)?);
    }
    Some(advances.iter().all(|each| *each == advances[0]))
}

/// Whether the face says it holds signs, such as Webdings: bit 31 of `OS/2`'s code pages.
fn says_signs(face: &FontRef) -> bool {
    let pages = face
        .os2()
        .ok()
        .and_then(|table| table.ul_code_page_range_1());
    pages.is_some_and(|pages| pages >> 31 == 1)
}

/// The files a family is in at the weights words are set in: each face's file as it was, its
/// place in it, and which of them each weight takes.
#[derive(PartialEq)]
pub(super) struct Found {
    family: String,
    weights: &'static [f32],
    files: Vec<(File, u32)>,
    at: Vec<usize>,
}

impl Found {
    fn of(database: &Database, family: &str, weights: &'static [f32]) -> Option<(Self, Vec<ID>)> {
        let mut ids: Vec<ID> = Vec::new();
        let mut at = Vec::new();
        for &weight in weights {
            let id = database.query(&Query {
                families: &[Family::Name(family)],
                weight: Weight(weight as u16),
                stretch: Stretch::Normal,
                style: Style::Normal,
            })?;
            let place = ids.iter().position(|each| *each == id);
            at.push(place.unwrap_or_else(|| {
                ids.push(id);
                ids.len() - 1
            }));
        }
        let files = ids.iter().map(|id| {
            let (source, index) = database.face_source(*id)?;
            Some((File::at(path_of(&source)?.to_path_buf()), index))
        });
        let found = Self {
            family: family.to_owned(),
            weights,
            files: files.collect::<Option<_>>()?,
            at,
        };
        Some((found, ids))
    }

    /// Whether the computer had the family in the same files when last read.
    pub(super) fn is_still(&self) -> bool {
        let read = READ.relock().0.clone();
        read.is_none_or(|all| {
            let now = Self::of(&all, &self.family, self.weights);
            now.is_some_and(|(now, _)| now == *self)
        })
    }
}

fn path_of(source: &Source) -> Option<&Path> {
    match source {
        Source::File(path) | Source::SharedFile(path, _) => Some(path),
        Source::Binary(_) => None,
    }
}

/// Whether `family` can be looked for: the computer's fonts are read, or it is where it was last
/// found. The one who asks wants it, so the fonts are followed from now on, and once they are
/// read the app looks again (`take_installed`).
pub(super) fn at_hand(family: &str) -> bool {
    follow();
    look_in(&kept_file(), family).is_some()
}

/// The fonts to look for `family` in: the computer's as last read, and before that the files it
/// was last found in, so that a start does not wait for hundreds of others.
fn look_in(kept: &Path, family: &str) -> Option<Arc<Database>> {
    if let Some(all) = READ.relock().0.clone() {
        return Some(all);
    }
    last_found(kept, family).map(Arc::new)
}

/// Where each family that was put in place was last found (`Fonts.json` in the app's caches).
type LastFound = BTreeMap<String, Vec<PathBuf>>;

fn kept_file() -> PathBuf {
    northroom_core::paths::get().caches.join("Fonts.json")
}

fn all_last_found(kept: &Path) -> LastFound {
    let written = std::fs::read(kept).unwrap_or_default();
    serde_json::from_slice(&written).unwrap_or_default()
}

/// The fonts in the files `family` was last found in; none when it is not in them now.
fn last_found(kept: &Path, family: &str) -> Option<Database> {
    let mut database = Database::new();
    for file in all_last_found(kept).get(family)? {
        database.load_font_file(file).ok()?;
    }
    let there = is_in(&database, family).next().is_some();
    there.then_some(database)
}

/// Keeps where `family` is, for the next start. Before the computer's fonts are read, it is where
/// it was kept to be.
pub(super) fn keep(family: &str) {
    let read = READ.relock().0.clone();
    if let Some(all) = read {
        keep_found(&kept_file(), &all, family);
    }
}

fn keep_found(kept: &Path, database: &Database, family: &str) {
    let mut files: Vec<PathBuf> = is_in(database, family).map(Path::to_path_buf).collect();
    files.dedup();
    let mut all = all_last_found(kept);
    if all.get(family) == Some(&files) {
        return;
    }
    all.insert(family.to_owned(), files);
    let write = || {
        std::fs::create_dir_all(kept.parent().unwrap_or(kept))?;
        std::fs::write(kept, serde_json::to_vec(&all)?)
    };
    if let Err(why) = write() {
        eprintln!("the next start will look for {family} anew: {why}");
    }
}

/// The files `family` has a face in, in the order they were read.
fn is_in<'a>(database: &'a Database, family: &str) -> impl Iterator<Item = &'a Path> {
    let faces = database.faces().filter(move |face| {
        let mut names = face.families.iter();
        names.any(|(name, _)| name == family)
    });
    faces.filter_map(|face| path_of(&face.source))
}

/// The font files `family` sets words in at each of `weights`: each face's own OpenType file and
/// tables once, and which of them each weight takes.
pub(super) fn faces(family: &str, weights: &'static [f32]) -> Option<super::Files> {
    let reading = reading();
    let database = look_in(&kept_file(), family)?;
    let (found, ids) = Found::of(&database, family, weights)?;
    let files = ids
        .into_iter()
        .map(|id| database.with_face_data(id, alone).flatten())
        .collect::<Option<Vec<(Vec<u8>, Tables)>>>()?;
    Some(super::Files {
        files,
        at: weights.iter().copied().zip(found.at.clone()).collect(),
        found: Some((found, reading.into())),
    })
}

/// Face `index` of the font `data` as a file of its own, and its tables.
fn alone(data: &[u8], index: u32) -> Option<(Vec<u8>, Tables)> {
    let tables = any_tables(data, index)?;
    Some((write(&tables), tables))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    static INTER: &[u8] = include_bytes!("../../../../core/assets/fonts/Inter-latin.woff2");

    /// An empty folder, gone when the test ends. A Mac's temporary ones are reached by a link.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("nr-fonts-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A font file of the family Inter.
    fn font() -> Vec<u8> {
        super::super::write(&super::super::font_tables(INTER))
    }

    #[test]
    fn a_start_finds_the_chosen_family_where_it_last_was_or_not_at_all() {
        let folder = Folder::new("found");
        let (kept, file) = (folder.0.join("Fonts.json"), folder.0.join("Inter.ttf"));
        std::fs::write(&file, font()).expect("a font");
        assert!(last_found(&kept, "Inter").is_none(), "never found");
        let mut database = Database::new();
        database.load_font_file(&file).expect("it loads");
        keep_found(&kept, &database, "Inter");
        assert_eq!(all_last_found(&kept)["Inter"], std::slice::from_ref(&file));
        let again = last_found(&kept, "Inter").expect("where it was");
        let found = |database: &Database| Found::of(database, "Inter", &[400.0, 700.0]);
        let (first, _) = found(&database).expect("Inter");
        assert!(found(&again).expect("Inter").0 == first);
        assert!(last_found(&kept, "Another").is_none());
        // Another font in its place is no longer the one that was found.
        std::fs::write(&file, [font(), vec![0; 4]].concat()).expect("another");
        assert!(found(&again).expect("Inter").0 != first);
        std::fs::remove_file(&file).expect("taken away");
        assert!(last_found(&kept, "Inter").is_none());
        std::fs::write(&kept, "not what the app wrote").expect("written");
        assert!(last_found(&kept, "Inter").is_none());
    }

    /// As on a new Linux computer, where neither `~/.local/share` nor the `fonts` in it is there.
    #[test]
    fn fonts_are_read_again_when_their_folder_is_made_one_part_at_a_time() {
        let folder = Folder::new("parts");
        let share = folder.0.join("share");
        let place = share.join("fonts");
        let (tell, told) = mpsc::channel();
        let places = vec![place.clone()];
        std::thread::spawn(move || {
            read_as_they_change(&places, || {
                let _ = tell.send(());
            });
        });
        let reads = |when: &str| {
            let read = told.recv_timeout(Duration::from_secs(20));
            assert!(read.is_ok(), "{when}");
        };
        reads("at the start");
        for part in [&share, &place] {
            std::fs::create_dir(part).expect("a folder");
            reads("a folder is made");
        }
        std::fs::write(place.join("Inter.ttf"), "a font").expect("installed");
        reads("a font is installed");
    }

    /// Also in a folder that was not there, as the first font a person installs makes one.
    #[test]
    fn fonts_are_read_again_when_one_is_installed_and_when_one_goes() {
        let folder = Folder::new("change");
        let root = &folder.0;
        let place = root.join("Fonts");
        let times = Arc::new(AtomicUsize::new(0));
        let (counted, places) = (times.clone(), vec![place.clone()]);
        std::thread::spawn(move || {
            read_as_they_change(&places, || {
                counted.fetch_add(1, Ordering::SeqCst);
            });
        });
        let reaches = |more: usize| {
            let deadline = Instant::now() + Duration::from_secs(20);
            while times.load(Ordering::SeqCst) < more && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(times.load(Ordering::SeqCst) >= more, "{more}");
        };
        // What happens until nothing more is told.
        let rests = || loop {
            let before = times.load(Ordering::SeqCst);
            std::thread::sleep(Duration::from_secs(1));
            if times.load(Ordering::SeqCst) == before {
                return before;
            }
        };
        reaches(1);
        rests();
        let before = times.load(Ordering::SeqCst);
        std::fs::write(root.join("Notes.txt"), "not a font").expect("a file beside");
        assert_eq!(rests(), before, "the folder it is waited for in");
        std::fs::create_dir(&place).expect("the folder");
        std::fs::write(place.join("Inter.ttf"), "a font").expect("installed");
        reaches(before + 1);
        let before = rests();
        std::fs::create_dir(place.join("More")).expect("a folder in it");
        std::fs::write(place.join("More/Other.ttf"), "a font").expect("installed");
        reaches(before + 1);
        let before = rests();
        std::fs::remove_file(place.join("More/Other.ttf")).expect("taken away");
        reaches(before + 1);
    }
}
