//! The drive: a folder on this computer, listed as it is.
//!
//! Every listed file and folder has an id built from its device and inode, so it survives a
//! rename by anyone and a restart, and a path that now holds a different file gets a new id.
//! Nothing about the drive's files is stored; ids live in memory only. Listing never walks a
//! subtree.

use crate::drive::replace::{place_of, replace};
use crate::strings::{key, Key, Message};
use crate::threads::{each_on_threads, Spread};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The id of the drive's root folder, the same on every drive.
pub const DRIVE_ROOT_ID: &str = "b8e7f0e8-bb86-4bad-96c9-a9434ef96001";
const PAGE_EXTENSION: &str = ".md";
/// Finder metadata, never listed even when hidden files are shown.
const NEVER_LISTED_NAME: &str = ".DS_Store";
/// Obsolete files that `Workspace::open` deletes from the metadata folder.
const RETIRED_FILES: [&str; 2] = ["catalog.json", "catalog.json.writing"];

/// Why a drive operation failed.
#[derive(Debug)]
pub enum DriveError {
    /// The drive refuses the change, with a localizable message for the person.
    Refused(Message),
    /// The system failed: the operation, the path and the system's message
    /// (`read /a/b: Permission denied (os error 13)`).
    Failed(String),
}

impl DriveError {
    /// The error in `language`; system messages stay verbatim.
    pub fn say(&self, language: &str) -> String {
        match self {
            Self::Refused(message) => message.say(language),
            Self::Failed(text) => text.clone(),
        }
    }
}

/// English, for agents and the log.
impl fmt::Display for DriveError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(message) => message.fmt(formatter),
            Self::Failed(text) => formatter.write_str(text),
        }
    }
}

impl std::error::Error for DriveError {}

pub type DriveResult<T> = Result<T, DriveError>;

fn refused<T>(key: Key) -> DriveResult<T> {
    Err(DriveError::Refused(Message::new(key)))
}

/// A refusal whose message names `name`.
fn refusal_naming(key: Key, name: impl Into<String>) -> DriveError {
    DriveError::Refused(Message::new(key).with("name", name))
}

fn io_error(action: &str, path: &Path, cause: &io::Error) -> DriveError {
    let path = northroom_bridge::plain(path);
    DriveError::Failed(format!("{action} {}: {cause}", path.display()))
}

/// Whether an entry should be skipped: it vanished between listing and reading, or is an
/// unfollowable link. Its readable siblings are still listed.
fn is_skippable(cause: &io::Error) -> bool {
    matches!(
        cause.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
    ) || crate::drive::file_stat::is_link_loop(cause)
}

/// One listed file or folder, as known to this run.
#[derive(Clone, Debug)]
struct Record {
    id: String,
    path: PathBuf,
    device: String,
    inode: String,
}

/// A folder in the drive; `None` is the root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub folder_id: Option<String>,
}

impl Location {
    pub const ROOT: Location = Location { folder_id: None };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    /// A Markdown file.
    Page,
    /// A session (ADR-0005). No file is one: it is what a tab shows of an open session
    /// (`sessions::open`).
    Terminal,
    /// A page from the web (ADR-0028). No file is one: it is what a web tab shows
    /// (`columns::web`).
    Web,
    Image,
    Video,
    Audio,
    File,
}

impl EntryKind {
    /// Whether the entry is a folder whose files the drive lists. The tree opens it in
    /// place.
    pub fn holds_files(self) -> bool {
        self == Self::Folder
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub kind: EntryKind,
    /// The display name: a page or terminal without its kind's extension, anything else as
    /// is.
    pub title: String,
    pub size_bytes: Option<u64>,
    /// Why the system protects this file from changes; `None` for an ordinary file.
    pub protection: Option<Protection>,
    /// A plain file's family by extension; `Other` otherwise.
    pub family: FileFamily,
    /// The file's extension without the dot, as written; `None` for a folder or a bare name.
    pub extension: Option<String>,
}

/// Data only the system's file index has about a file. Every field may be unknown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Indexed {
    pub added_seconds: Option<i64>,
    pub last_opened_seconds: Option<i64>,
    pub pixel_width: Option<u32>,
    pub pixel_height: Option<u32>,
    pub duration_seconds: Option<f64>,
    pub camera: Option<String>,
    pub authors: Vec<String>,
    pub comment: Option<String>,
    pub download_sources: Vec<String>,
}

impl Indexed {
    /// Parses the platform's output for one file: one `key<TAB>value` line per value, with a
    /// key repeated for multiple values. Unknown keys and malformed values are skipped.
    pub fn parse(text: &str) -> Self {
        let mut indexed = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('\t') else {
                continue;
            };
            if value.is_empty() {
                continue;
            }
            match key {
                "added" => {
                    indexed.added_seconds = value.parse::<f64>().ok().map(|seconds| seconds as i64)
                }
                "opened" => {
                    indexed.last_opened_seconds =
                        value.parse::<f64>().ok().map(|seconds| seconds as i64)
                }
                "width" => indexed.pixel_width = value.parse().ok(),
                "height" => indexed.pixel_height = value.parse().ok(),
                "duration" => {
                    indexed.duration_seconds = value
                        .parse()
                        .ok()
                        .filter(|seconds: &f64| seconds.is_finite())
                }
                "camera" => indexed.camera = Some(value.to_owned()),
                "author" => indexed.authors.push(value.to_owned()),
                "comment" => indexed.comment = Some(value.to_owned()),
                "source" => indexed.download_sources.push(value.to_owned()),
                _ => {}
            }
        }
        indexed
    }
}

/// Platform callback that queries the file index for one file.
pub type FileIndex = Box<dyn Fn(&Path) -> Option<Indexed> + Send + Sync>;

/// Platform callback returning a short description of the file at a path.
pub type FileWords = Box<dyn Fn(&Path) -> Option<String> + Send + Sync>;

/// Platform callback naming a file's kind, as Finder's Kind column does.
pub type KindDescriber = FileWords;

/// What the system prevents a person from changing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protection {
    /// A system item: browse only.
    System,
    /// A standard location: it cannot move, but its contents can be organised.
    Location,
    /// The protection could not be read, so nothing changes until it can.
    Unavailable,
}

impl Protection {
    /// The message shown for it.
    pub fn words(self) -> Key {
        match self {
            Self::System => key::DRIVE_PROTECTED_SYSTEM,
            Self::Location => key::DRIVE_PROTECTED_LOCATION,
            Self::Unavailable => key::DRIVE_PROTECTION_UNKNOWN,
        }
    }

    /// Whether the item's contents are protected as well as the item.
    pub fn protects_contents(self) -> bool {
        matches!(self, Self::System | Self::Unavailable)
    }
}

const MAC_SYSTEM_DIRECTORIES: [&str; 8] = [
    "System", "bin", "sbin", "dev", "etc", "private", "var", "usr",
];
const MAC_STANDARD_LOCATIONS: [&str; 8] = [
    "Applications",
    "Library",
    "Users",
    "Volumes",
    "opt",
    "home",
    "cores",
    "tmp",
];
const MAC_DATA_VOLUME_PREFIX: &str = "System/Volumes/Data/";
const MAC_LOCAL_DIRECTORY: &str = "usr/local";

fn contains_path(directory: &str, path: &str) -> bool {
    path == directory
        || path
            .strip_prefix(directory)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Protection by location: the drive root, the home folder and its ancestors, and the system
/// folders when the drive is the whole disk.
pub fn path_protection(path: &Path, root: &Path, home: &Path, mac: bool) -> Option<Protection> {
    if path == root {
        return Some(Protection::Location);
    }
    let location = match (mac, path.strip_prefix(root)) {
        (true, Ok(relative)) => {
            let relative = relative.to_string_lossy();
            // The writable data volume exposes the same places under a second path.
            let on_drive = relative
                .strip_prefix(MAC_DATA_VOLUME_PREFIX)
                .unwrap_or(&relative);
            if let Some(protection) = mac_disk_protection(root, on_drive) {
                return Some(protection);
            }
            root.join(on_drive)
        }
        _ => path.to_path_buf(),
    };
    (location == home || (home.starts_with(&location) && home != location))
        .then_some(Protection::Location)
}

/// Mac protection for `on_drive`, a path relative to `root`, when it is a system folder or a
/// standard place. Only a whole-disk drive has the system folders at its top.
fn mac_disk_protection(root: &Path, on_drive: &str) -> Option<Protection> {
    if root != Path::new("/") {
        return None;
    }
    if !contains_path(MAC_LOCAL_DIRECTORY, on_drive)
        && MAC_SYSTEM_DIRECTORIES
            .iter()
            .any(|directory| contains_path(directory, on_drive))
    {
        return Some(Protection::System);
    }
    (MAC_STANDARD_LOCATIONS.contains(&on_drive) || on_drive == MAC_LOCAL_DIRECTORY)
        .then_some(Protection::Location)
}

#[derive(Clone, Debug)]
pub struct Crumb {
    pub location: Location,
    pub title: String,
}

/// A file's place in the drive (`Workspace::place_of`).
#[derive(Clone, Debug)]
pub struct Placed {
    pub title: String,
    pub folder: Location,
    /// The folders from the root down to `folder`.
    pub folders: Vec<Crumb>,
}

/// Whether `directory` lists `name`. Dot-names are hidden, as in Finder, unless hidden files are
/// shown, and so are SQLite's companion files (`database::is_companion`), which belong to the
/// database and come and go with every write.
pub(crate) fn is_name_listed(directory: &Path, name: &str, hidden_shown: bool) -> bool {
    name != NEVER_LISTED_NAME
        && (hidden_shown
            || !(name.starts_with('.') || crate::sheets::database::is_companion(directory, name)))
}

/// Whether `directory` lists `name`, which has `details`: `is_name_listed`, unless the system
/// hides it (`is_marked_hidden`) and hidden files are not shown.
pub(crate) fn is_listed(
    directory: &Path,
    name: &str,
    details: impl FnOnce() -> io::Result<fs::Metadata>,
    hidden_shown: bool,
) -> bool {
    is_name_listed(directory, name, hidden_shown) && (hidden_shown || !is_marked_hidden(details))
}

/// Whether the system hides what has `details`, as its own file manager does. Windows does by a
/// mark, which it puts on what it keeps in the person's own folders: Documents holds a
/// `desktop.ini` and links to Music and Pictures that nobody may open. It gives the details with
/// a folder's names, so asking there reads nothing more. The other systems hide by the name
/// (`is_name_listed`), and are not asked.
#[cfg(windows)]
fn is_marked_hidden(details: impl FnOnce() -> io::Result<fs::Metadata>) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;
    details().is_ok_and(|details| details.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 != 0)
}

#[cfg(not(windows))]
fn is_marked_hidden(_: impl FnOnce() -> io::Result<fs::Metadata>) -> bool {
    false
}

/// Where `path` really is, when that can be found: by its name in `folder`, where its folder
/// really is, for a file that is no link, since only a link leads out of its folder. The system
/// takes longer to resolve a path than for all else a listing reads of a file, and a folder that
/// is written into is listed again and again.
fn real_path(path: &Path, folder: Option<&Path>) -> Option<PathBuf> {
    match folder.zip(path.file_name()) {
        Some((folder, name)) => Some(folder.join(name)),
        None => fs::canonicalize(path).ok(),
    }
}

fn ends_with_ignoring_case(name: &str, extension: &str) -> bool {
    name.len() >= extension.len()
        && name.is_char_boundary(name.len() - extension.len())
        && name[name.len() - extension.len()..].eq_ignore_ascii_case(extension)
}

/// The name without a Northroom kind extension.
pub(crate) fn format_title(name: &str) -> &str {
    [PAGE_EXTENSION]
        .iter()
        .find(|extension| ends_with_ignoring_case(name, extension) && name.len() > extension.len())
        .map_or(name, |extension| &name[..name.len() - extension.len()])
}

/// The media type of a drive file, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Image,
    Video,
    Audio,
    /// A 3D model: glTF (`.glb`, `.gltf`) or a mesh `mesh` reads.
    Model,
}

/// Still image extensions this platform decodes, so the app shows them as pictures: Image I/O on
/// a Mac (`kit::platform::mac::image_thumbnail`, `media::apple::picture`) and WIC on Windows
/// (`media::windows::picture`), both including HEIC, AVIF and JPEG XL (every macOS the app runs
/// on, 14 and later, and Windows with the JPEG XL extension); on Linux the `image` crate
/// (`kit::platform::portable::image_thumbnail`, `media::picture`), matching its `Cargo.toml`
/// features. A still a platform cannot decode is a plain file there.
#[cfg(any(target_os = "macos", target_os = "windows"))]
const DECODED_STILL_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "gif", "heic", "heif", "avif", "jxl", "tif", "tiff", "bmp",
];
#[cfg(target_os = "linux")]
const DECODED_STILL_EXTENSIONS: &[&str] =
    &["png", "jpg", "jpeg", "webp", "gif", "tif", "tiff", "bmp"];

/// Whether the platform decodes a still with this extension (lowercase, no dot). On Windows,
/// WebP, HEIC, AVIF and JPEG XL need optional system codecs, so they count only where WIC can
/// decode them (`media::wic_decodes_extension`); otherwise they are plain files, not blank
/// pictures.
pub(crate) fn decodes_still(extension: &str) -> bool {
    let listed = DECODED_STILL_EXTENSIONS.contains(&extension);
    #[cfg(target_os = "windows")]
    let listed = listed && crate::media::wic_decodes_extension(extension);
    listed
}

/// The media type for this extension (lowercase, no dot); `None` otherwise. A picture is any
/// decodable still, plus SVG and a Mermaid diagram's source (`diagram`), which are drawn
/// separately. `.ts` is far more often TypeScript than
/// a transport stream, so it is never media. `.mka` is Matroska audio; `.mkv` and `.webm` are
/// video by name, which `media_of_file` refines.
pub fn media_of_extension(extension: &str) -> Option<Media> {
    match extension {
        "svg" => Some(Media::Image),
        diagram if crate::diagram::EXTENSIONS.contains(&diagram) => Some(Media::Image),
        still if decodes_still(still) => Some(Media::Image),
        "mp4" | "m4v" | "mov" | "qt" | "mkv" | "webm" | "ogv" | "m2ts" => Some(Media::Video),
        "mp3" | "wav" | "m4a" | "ogg" | "opus" | "aac" | "adts" | "flac" | "mka" => {
            Some(Media::Audio)
        }
        "glb" | "gltf" => Some(Media::Model),
        mesh if crate::mesh::is_mesh_extension(mesh) => Some(Media::Model),
        _ => None,
    }
}

/// Whether to read a picture's size from its header when the file index has none: every
/// decodable still, which excludes SVG (it has no pixel size).
pub fn reads_picture_size(extension: &str) -> bool {
    decodes_still(extension)
}

/// Whether phone stills (`heic`, `heif`, `avif`) are pictures on the test machine: always on a
/// Mac, never on Linux, and on Windows when WIC has the codecs (a CI runner may not).
#[cfg(test)]
pub(crate) fn phone_still_decodes_here(extension: &str) -> bool {
    #[cfg(target_os = "windows")]
    return crate::media::wic_decodes_extension(extension);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = extension;
        cfg!(target_os = "macos")
    }
}

/// Extensions used for both Matroska video and audio-only files (a WebM voice note).
const MATROSKA_FILM_EXTENSIONS: [&str; 2] = ["mkv", "webm"];

/// The media type of `path` by its extension, case-insensitively. For `.mkv` and `.webm` the
/// headers decide: no video track means audio. Headers are read once per file version; if they
/// cannot be read, the name decides.
pub fn media_of_file(path: &Path) -> Option<Media> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let media = media_of_extension(&extension)?;
    if MATROSKA_FILM_EXTENSIONS.contains(&extension.as_str())
        && crate::media::matroska_holds_video(path) == Some(false)
    {
        return Some(Media::Audio);
    }
    Some(media)
}

/// How a listed path appears in a listing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Folder,
    /// A file, or on a Mac a folder Finder treats as one (an `.app` or a document package
    /// such as `.rtfd` or `.pages`, `is_package`).
    File,
}

impl Shape {
    /// The shape of `path` with lowercase `extension`, from `stat`.
    fn of(stat: &fs::Metadata, path: &Path, extension: &str) -> Self {
        if !stat.is_dir() || is_package(path, extension) {
            return Self::File;
        }
        Self::Folder
    }
}

/// Whether `path` is listed as a folder: a folder, and not one Finder treats as a file (an
/// `.app` or a document package), as `Shape::of` decides for the tree.
pub(crate) fn lists_as_folder(path: &Path) -> bool {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    fs::metadata(path).is_ok_and(|stat| Shape::of(&stat, path, &extension) == Shape::Folder)
}

/// Whether the folder at `path` is listed as one file (an `.app` or a document package), so
/// what is inside it is not listed. Looks at the folder only when its name could be one.
pub(crate) fn is_package_folder(path: &Path) -> bool {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    is_package(path, &extension)
}

/// The glyph of the file at `path` as the tree draws it when it shows no picture
/// (`list::file_glyph`), by its name: a page, by media, or by its family.
pub(crate) fn glyph_of_file(path: &Path) -> crate::glyph::Glyph {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let kind = file_kind(path, &extension);
    let family = match kind {
        EntryKind::File => FileFamily::of_extension(&extension),
        _ => FileFamily::Other,
    };
    crate::list::file_glyph(kind, family)
}

/// The bytes of the file at `path`. Only a file has an end to read to: a pipe or a device, which
/// a document that is a folder can hold in a file's place, would be waited on for ever.
pub(crate) fn read_whole(path: &Path) -> std::io::Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    fs::read(path)
}

/// The marker entry inside an application bundle.
const APPLICATION_MARKER: &str = "Contents";

/// Entries that mark a document package, at least one required: a rich text package's text, or
/// an iWork document's index (a zip, a folder or gzipped XML depending on the iWork version).
const DOCUMENT_PACKAGE_MARKERS: [&str; 4] = ["TXT.rtf", "Index.zip", "Index", "index.xml.gz"];

/// Whether the folder at `path` with lowercase `extension` is a single file to Finder: an
/// application or document package by both name and contents, so a plain folder named
/// `deploy.key` stays a folder. Mac only; elsewhere every folder is a folder.
fn is_package(path: &Path, extension: &str) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    if extension == "app" {
        return path.join(APPLICATION_MARKER).is_dir();
    }
    DOCUMENT_PACKAGE_EXTENSIONS.contains(&extension)
        && DOCUMENT_PACKAGE_MARKERS
            .iter()
            .any(|marker| path.join(marker).exists())
}

/// The kind of the file at `path` with lowercase `extension`: a page, or by media.
fn file_kind(path: &Path, extension: &str) -> EntryKind {
    if extension == &PAGE_EXTENSION[1..] {
        return EntryKind::Page;
    }
    media_kind(path)
}

fn media_kind(path: &Path) -> EntryKind {
    match media_of_file(path) {
        Some(Media::Image) => EntryKind::Image,
        Some(Media::Video) => EntryKind::Video,
        Some(Media::Audio) => EntryKind::Audio,
        Some(Media::Model) | None => EntryKind::File,
    }
}

/// A plain file's family by extension, which sets its row and card glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileFamily {
    Other,
    /// Source code, markup, styles or structured configuration (`is_code_extension`).
    Code,
    /// An archive, as Compress writes.
    Archive,
}

impl FileFamily {
    /// The family for this extension (lowercase, no dot).
    pub fn of_extension(extension: &str) -> Self {
        if is_code_extension(extension) {
            Self::Code
        } else if matches!(
            extension,
            "zip" | "tar" | "gz" | "tgz" | "bz2" | "tbz2" | "xz" | "txz" | "zst" | "7z" | "rar"
        ) {
            Self::Archive
        } else {
            Self::Other
        }
    }

    /// The family of the file at `path`.
    pub fn of_path(path: &Path) -> Self {
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        Self::of_extension(&extension)
    }
}

/// Whether this extension (lowercase, no dot) is source code, markup, styles or structured
/// configuration, shown with the code glyph.
pub fn is_code_extension(extension: &str) -> bool {
    matches!(
        extension,
        "ts" | "tsx"
            | "mts"
            | "cts"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "py"
            | "rb"
            | "go"
            | "rs"
            | "java"
            | "kt"
            | "swift"
            | "c"
            | "h"
            | "cc"
            | "cpp"
            | "hpp"
            | "m"
            | "mm"
            | "cs"
            | "php"
            | "lua"
            | "dart"
            | "zig"
            | "scala"
            | "ex"
            | "exs"
            | "hs"
            | "clj"
            | "r"
            | "pl"
            | "sql"
            | "sh"
            | "bash"
            | "zsh"
            | "fish"
            | "ps1"
            | "html"
            | "htm"
            | "xml"
            | "css"
            | "scss"
            | "sass"
            | "less"
            | "vue"
            | "svelte"
            | "wgsl"
            | "glsl"
            | "frag"
            | "vert"
            | "json"
            | "jsonc"
            | "json5"
            | "yaml"
            | "yml"
            | "toml"
            | "ini"
            | "graphql"
            | "gql"
            | "proto"
            | "tf"
    )
}

/// Document packages: folders on disk that Finder and the app list as one file.
pub(crate) const DOCUMENT_PACKAGE_EXTENSIONS: [&str; 4] = ["rtfd", "pages", "numbers", "key"];

/// The largest file read as text whole, to be typed in. The text view holds all of a file,
/// splits all of it into lines and writes all of it after each change, so what each change
/// costs grows with the file. A longer one is read a piece at a time and not typed in
/// (`FileRead::Long`). An HTML page is held to neither: the web view reads the file itself
/// (`FileRead::Html`).
pub const TEXT_PREVIEW_MAX_BYTES: u64 = 1024 * 1024;

/// How a plain file is read, for its card and its view. Kinds are tried in the order below, so
/// a PDF, picture or model is never read as text however plain its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileRead {
    /// A picture, video, audio or 3D model, by name.
    Media(Media),
    /// An Excel or OpenDocument workbook up to `workbook::FILE_MAX_BYTES`, by name: a table
    /// when opened.
    Workbook,
    /// A file drawn as pages (`deck::Kind`) up to its kind's `max_bytes`, by name: its pages
    /// when opened.
    Deck,
    /// An HTML page, by name (`is_html`), of any size: run live when selected or opened, glyph
    /// and name on its card. The web view reads the file, so nothing of it is read here.
    Html,
    /// A SQLite database, by contents (`database::is_database`): tables when opened. The
    /// string is the top of its first table for the card (empty when there is no table or it is
    /// unreadable).
    Database(String),
    /// Text up to `TEXT_PREVIEW_MAX_BYTES`: a page-style card and its own view when opened.
    Text(String),
    /// Text longer than that, by a look at its bytes (`is_long_text`): read a piece at a time
    /// when opened (`long`).
    Long,
    /// Anything else: glyph and name, opened in its own application.
    External,
}

impl FileRead {
    /// Whether the file uses the system thumbnail Finder or Explorer shows: a file Northroom
    /// draws nothing of, a PDF, a workbook, or anything external. Where the system has only an
    /// icon, the glyph stays.
    pub fn shows_system_thumbnail(&self) -> bool {
        match self {
            FileRead::Workbook | FileRead::Deck | FileRead::External => true,
            FileRead::Media(_)
            | FileRead::Html
            | FileRead::Text(_)
            | FileRead::Long
            | FileRead::Database(_) => false,
        }
    }
}

/// Whether `path` uses the system thumbnail (`FileRead::shows_system_thumbnail`), which a shell
/// asks before fetching one for a row. It reads the file, so call it off the main thread.
pub fn shows_system_thumbnail(path: &Path) -> bool {
    read_file(path).shows_system_thumbnail()
}

/// Reads the file at `path`; see `FileRead`.
pub fn read_file(path: &Path) -> FileRead {
    let Ok(stat) = fs::metadata(path) else {
        return FileRead::External;
    };
    if !stat.is_file() {
        return read_folder_as_file(path, &stat);
    }
    if let Some(read) = read_by_name(path, stat.len()) {
        return read;
    }
    if crate::sheets::database::is_database(path) {
        return FileRead::Database(crate::sheets::database::card_text(path));
    }
    match read_text(path, stat.len()) {
        Some(text) => FileRead::Text(text),
        None if is_long_text(path) => FileRead::Long,
        None => FileRead::External,
    }
}

/// How many bytes are looked at in each place `is_long_text` looks.
const LOOKED_BYTES: usize = 16 * 1024;

/// Whether the file at `path` is text too large to read whole (`TEXT_PREVIEW_MAX_BYTES`): no
/// NUL at its start, in its middle or at its end, which a file that is not text has within
/// those many bytes. Its encoding does not matter (`long::words`).
pub fn is_long_text(path: &Path) -> bool {
    let length = match fs::metadata(path) {
        Ok(stat) if stat.is_file() && stat.len() > TEXT_PREVIEW_MAX_BYTES => stat.len(),
        _ => return false,
    };
    let looked = |file: &mut fs::File, from: u64| -> io::Result<bool> {
        use std::io::{Read as _, Seek as _};
        let mut held = [0; LOOKED_BYTES];
        file.seek(io::SeekFrom::Start(from))?;
        file.read_exact(&mut held)?;
        Ok(!held.contains(&0))
    };
    let places = [0, length / 2, length - LOOKED_BYTES as u64];
    fs::File::open(path)
        .and_then(|mut file| {
            for from in places {
                if !looked(&mut file, from)? {
                    return Ok(false);
                }
            }
            Ok(true)
        })
        .unwrap_or(false)
}

/// A folder listed as a file (`Shape::File`): a document package the app draws shows as pages;
/// an application or anything else opens on its own.
fn read_folder_as_file(path: &Path, stat: &fs::Metadata) -> FileRead {
    let extension = path
        .extension()
        .map(|extension| extension.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let package = stat.is_dir()
        && DOCUMENT_PACKAGE_EXTENSIONS.contains(&extension.as_str())
        && is_package(path, &extension);
    let drawn = path.file_name().is_some_and(|name| {
        crate::deck::Kind::of_name(&name.to_string_lossy()).is_some_and(|kind| kind.claims(path))
    });
    if package && drawn {
        FileRead::Deck
    } else {
        FileRead::External
    }
}

/// How `path`, `length_bytes` long, is read by name alone: media, PDF, a document drawn as
/// pages, a workbook or an HTML page. `None` when the name decides nothing.
fn read_by_name(path: &Path, length_bytes: u64) -> Option<FileRead> {
    if let Some(media) = media_of_file(path) {
        return Some(FileRead::Media(media));
    }
    if is_html(path) {
        return Some(FileRead::Html);
    }
    read_document(path, length_bytes)
}

/// How a presentation or workbook, by name, is read: as its own kind when small enough to
/// show, else as a file with only its details. `None` for any other name.
fn read_document(path: &Path, length_bytes: u64) -> Option<FileRead> {
    let name = path.file_name()?.to_string_lossy();
    let drawn = crate::deck::Kind::of_name(&name).filter(|kind| kind.claims(path));
    let (shown, max_bytes) = if let Some(kind) = drawn {
        (FileRead::Deck, kind.max_bytes())
    } else if crate::sheets::workbook::is_workbook_name(&name) {
        // An archive lists from its index, so any size shows.
        let extension = crate::sheets::workbook::extension_of(path).unwrap_or_default();
        let archive = crate::sheets::archive::is_archive_name(&extension);
        let max = if archive {
            u64::MAX
        } else {
            crate::sheets::workbook::FILE_MAX_BYTES
        };
        (FileRead::Workbook, max)
    } else {
        return None;
    };
    Some(if length_bytes <= max_bytes {
        shown
    } else {
        FileRead::External
    })
}

/// The text of `path`, `length_bytes` long, when it is at most `TEXT_PREVIEW_MAX_BYTES`,
/// NUL-free and valid UTF-8.
fn read_text(path: &Path, length_bytes: u64) -> Option<String> {
    if length_bytes > TEXT_PREVIEW_MAX_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.len() as u64 > TEXT_PREVIEW_MAX_BYTES || bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Whether `path` is named as an HTML file, which runs as a live page (`page::host`), here
/// and on a paired phone (`remote::live`), whatever its size or encoding.
pub fn is_html(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "html" | "htm"))
}

/// The text of `path` whatever its name, when it is small enough, NUL-free and valid UTF-8:
/// what a file shown another way (a page, a picture, a table) says as its source.
pub fn read_raw_text(path: &Path) -> Option<String> {
    let stat = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
    read_text(path, stat.len())
}

/// The text of `path` when it opens as text (`FileRead::Text` or `Html`): at most
/// `TEXT_PREVIEW_MAX_BYTES`, NUL-free, valid UTF-8, and not a PDF, media or workbook by name.
/// An HTML page larger than that still runs live; it only has no text to show.
pub fn read_text_file(path: &Path) -> Option<String> {
    match read_file(path) {
        FileRead::Text(text) => Some(text),
        FileRead::Html => read_raw_text(path),
        FileRead::Media(_)
        | FileRead::Workbook
        | FileRead::Deck
        | FileRead::Database(_)
        | FileRead::Long
        | FileRead::External => None,
    }
}

/// How a non-page text file is shown, chosen by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextForm {
    /// Verbatim monospace text: source code and every name not listed below.
    Source,
    /// `.txt` and `.text`: writing, shown verbatim like source with its long lines wrapped to
    /// the view.
    Prose,
    /// `.csv` and `.tsv`: a table.
    Table,
}

/// The form for a text file named `name`. A name with no dot is its own extension, so `README`
/// is source.
pub fn text_form(name: &str) -> TextForm {
    let extension = name.rsplit('.').next().unwrap_or(name).to_ascii_lowercase();
    match extension.as_str() {
        "txt" | "text" => TextForm::Prose,
        delimited if crate::sheets::spreadsheet::is_delimited(delimited) => TextForm::Table,
        _ => TextForm::Source,
    }
}

/// The order names are listed in, as Finder lists a folder (`localizedStandardCompare`): the
/// Unicode Collation Algorithm's order for no language in particular, with a run of digits read
/// as its number. Case and accents count only between names otherwise the same.
static NAME_ORDER: std::sync::LazyLock<icu_collator::CollatorBorrowed<'static>> =
    std::sync::LazyLock::new(|| {
        use icu_collator::options::{CollatorOptions, Strength};
        use icu_collator::preferences::CollationNumericOrdering;
        let mut preferences = icu_collator::CollatorPreferences::default();
        preferences.numeric_ordering = Some(CollationNumericOrdering::True);
        let mut options = CollatorOptions::default();
        options.strength = Some(Strength::Tertiary);
        icu_collator::Collator::try_new(preferences, options)
            .expect("the collator's root order is compiled in")
    });

/// Name sort order (`NAME_ORDER`): "file 2" before "file 10", "apple" beside "Apple", and
/// "Ünïcödé" among the U's. Of names that order alike, the one with fewer zeros before its
/// numbers comes first ("1", "01", "001"), as in Finder, and then the one first by code point,
/// so a listing never shuffles. Checked against Finder's own compare on 5,827 names (2026-12-19):
/// the same order.
pub(crate) fn compare_names(left: &str, right: &str) -> std::cmp::Ordering {
    NAME_ORDER
        .compare(left, right)
        .then_with(|| leading_zeros(left).cmp(&leading_zeros(right)))
        .then_with(|| left.cmp(right))
}

/// What sorts `name` in name order (`compare_names`), for sorting many names at once: its
/// collation key, the zeros before its numbers, then the name itself.
fn name_key(name: &str) -> (Vec<u8>, usize, String) {
    let mut key = Vec::new();
    let Ok(()) = NAME_ORDER.write_sort_key_to(name, &mut key);
    (key, leading_zeros(name), name.to_owned())
}

/// How many zeros stand before the numbers in `name`: two in "IMG_0042", one in "00", none in
/// "0" or "file 10".
fn leading_zeros(name: &str) -> usize {
    name.split(|character: char| !character.is_ascii_digit())
        .map(|digits| {
            // A number that is all zeros keeps its last one: "00" is the number 0.
            let number = digits.trim_start_matches('0').len().max(1);
            digits.len().saturating_sub(number)
        })
        .sum()
}

/// Platform callback that moves a file or folder to the system trash; the drive never deletes
/// outright. Returns the item's new location in the trash when known.
pub type Trash = Box<dyn Fn(&Path) -> io::Result<Option<PathBuf>> + Send + Sync>;

/// Hears that a file or folder of the drive was moved from the first path to the second, or put
/// back at it out of the trash.
pub type Moved = Box<dyn Fn(&Path, &Path) + Send + Sync>;

/// Copies the first path of the drive to the second, where nothing is yet, for a drive whose files
/// are another computer's.
pub type Copies = Box<dyn Fn(&Path, &Path) -> io::Result<()> + Send + Sync>;

/// A test trash: files move into `folder` under their name, numbered if taken, and never reach
/// the system trash.
pub fn trash_into(folder: PathBuf) -> Trash {
    Box::new(move |path| {
        fs::create_dir_all(&folder)?;
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::other("the path has no name"))?;
        let mut target = folder.join(name);
        let mut number = 2;
        while target.exists() {
            target = folder.join(format!("{} {number}", name.to_string_lossy()));
            number += 1;
        }
        fs::rename(path, &target)?;
        Ok(Some(target))
    })
}

/// The ids of a trashed file and its contents, so restoring it keeps them.
#[derive(Clone, Debug)]
pub struct Kept {
    /// The file's original path in the drive.
    path: PathBuf,
    records: Vec<Record>,
    /// A database's companion files trashed with it (`database::companions`): each suffix and
    /// where the trash put it.
    companions: Vec<(&'static str, PathBuf)>,
}

/// A trashed file: where the trash put it, when known, and what the drive kept of it.
#[derive(Clone, Debug)]
pub struct Trashed {
    pub landed: Option<PathBuf>,
    pub kept: Kept,
}

/// What a copy brings: a file's bytes, a folder recursively, or a link as a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyKind {
    File,
    Folder,
    Link,
}

/// Creates a link at `link` to `target`, like the link at `source`.
#[cfg(unix)]
fn make_link(target: &Path, _source: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// Creates a link at `link` to `target`, like the link at `source`, as a directory or file link
/// since Windows distinguishes them.
#[cfg(windows)]
fn make_link(target: &Path, source: &Path, link: &Path) -> io::Result<()> {
    if fs::metadata(source).is_ok_and(|stat| stat.is_dir()) {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

/// Copies the contents of `source` into the new folder `destination`: folders recursively,
/// files with bytes and permissions, links as links. The folder's permissions are applied last,
/// so a read-only folder can still be filled.
fn copy_tree(source: &Path, destination: &Path) -> DriveResult<()> {
    let read = |cause: io::Error| io_error("read", source, &cause);
    for entry in fs::read_dir(source).map_err(read)? {
        let entry = entry.map_err(read)?;
        let (from, to) = (entry.path(), destination.join(entry.file_name()));
        let copy = |cause: io::Error| io_error("copy", &from, &cause);
        let kind = entry.file_type().map_err(copy)?;
        if kind.is_symlink() {
            let target = fs::read_link(&from).map_err(copy)?;
            make_link(&target, &from, &to).map_err(copy)?;
        } else if kind.is_dir() {
            fs::create_dir(&to).map_err(copy)?;
            copy_tree(&from, &to)?;
        } else if kind.is_file() {
            copy_file(&from, &to).map_err(copy)?;
        } else {
            return Err(refusal_naming(
                key::DRIVE_NOT_A_FILE,
                entry.file_name().to_string_lossy(),
            ));
        }
    }
    let permissions = fs::metadata(source).map_err(read)?.permissions();
    fs::set_permissions(destination, permissions)
        .map_err(|cause| io_error("copy", destination, &cause))
}

/// Copies the file `from` to `to`, its date too, which Linux alone leaves out: what was changed in
/// a copy on another computer is known to be of this one by it (`remote::reach::drive`).
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    fs::copy(from, to)?;
    #[cfg(target_os = "linux")]
    fs::File::open(to)?.set_modified(fs::metadata(from)?.modified()?)?;
    Ok(())
}

/// How many "Name N" variants a new file tries before giving up.
const NUMBERED_NAME_ATTEMPTS: u32 = 100;

fn require_name(name: &str) -> DriveResult<()> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return refused(key::DRIVE_FILENAME_HAS_PATH);
    }
    Ok(())
}

/// Listing parallelism: up to four threads with at least 64 files each, so a small folder is
/// read on the calling thread.
pub(crate) const LISTING_SPREAD: Spread = Spread {
    most_threads: 4,
    fewest_items_per_thread: 64,
};

/// The Northroom kind extension `name` ends in, if any.
fn named_file_extension(name: &str) -> Option<&'static str> {
    [PAGE_EXTENSION]
        .into_iter()
        .find(|extension| ends_with_ignoring_case(name, extension) && name.len() > extension.len())
}

/// A file id built from its system identity (`file_stat::identity`).
fn identity_id(device: &str, inode: &str) -> String {
    format!("{device}-{inode}")
}

pub struct Workspace {
    icons: crate::settings::icons::Icons,
    icon_settings: Option<PathBuf>,
    root: PathBuf,
    root_label: String,
    /// The app's per-drive data folder (view state and the like).
    metadata_directory: PathBuf,
    records: HashMap<String, Record>,
    ids_by_path: HashMap<PathBuf, String>,
    hidden_shown: bool,
    trash: Option<Trash>,
    moved: Option<Moved>,
    copies: Option<Copies>,
    /// The person's home folder, which cannot move, nor can its ancestors.
    home: PathBuf,
    /// The platform file index, queried for one file at a time (`indexed`).
    index: Option<FileIndex>,
    kind_describer: Option<KindDescriber>,
}

impl Workspace {
    /// Opens the drive at `root` with its data in `metadata_directory`, deleting obsolete files
    /// there (`RETIRED_FILES`).
    pub fn open(root: &Path, metadata_directory: &Path) -> DriveResult<Self> {
        for name in RETIRED_FILES {
            let retired = metadata_directory.join(name);
            match fs::remove_file(&retired) {
                Err(cause) if cause.kind() != io::ErrorKind::NotFound => {
                    eprintln!("{} was not deleted: {cause}", retired.display());
                }
                _ => {}
            }
        }
        let root =
            fs::canonicalize(root).map_err(|cause| io_error("open the drive at", root, &cause))?;
        let root_label = root.file_name().map_or_else(
            || root.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        Ok(Self {
            icons: Default::default(),
            icon_settings: None,
            root,
            root_label,
            metadata_directory: metadata_directory.to_path_buf(),
            records: HashMap::new(),
            ids_by_path: HashMap::new(),
            hidden_shown: false,
            trash: None,
            moved: None,
            copies: None,
            // Whole, as the root is.
            home: crate::paths::home()
                .and_then(|home| fs::canonicalize(home).ok())
                .unwrap_or_default(),
            index: None,
            kind_describer: None,
        })
    }

    /// Loads only this drive's personal choices. A malformed edit leaves the last good set.
    pub(crate) fn load_icons(&mut self, file: &Path) -> bool {
        self.icon_settings = Some(file.to_owned());
        let Ok(next) = crate::settings::icons::Icons::read(file, &self.root) else {
            return false;
        };
        let changed = next != self.icons;
        self.icons = next;
        changed
    }

    fn icon_path(&self, id: &str) -> Option<&Path> {
        let relative = self.listed_path(id)?.strip_prefix(&self.root).ok()?;
        Some(if relative.as_os_str().is_empty() {
            Path::new(".")
        } else {
            relative
        })
    }

    /// The person's icon choices for this drive's files (`settings::icons`).
    pub(crate) fn icons(&self) -> &crate::settings::icons::Icons {
        &self.icons
    }

    pub(crate) fn icon(&self, id: &str, folder: bool) -> Option<crate::glyph::Glyph> {
        self.icons.icon(self.icon_path(id)?, folder)
    }

    pub(crate) fn icon_choice(
        &self,
        id: &str,
        folder: bool,
    ) -> Option<crate::settings::icons::Choice> {
        Some(self.icons.choice(self.icon_path(id)?, folder))
    }

    pub(crate) fn set_icon(
        &mut self,
        id: &str,
        change: crate::settings::icons::Change,
        language: &str,
    ) -> Result<(), String> {
        let path = self.path_of(id).map_err(|e| e.say(language))?;
        let Some(relative) = self.icon_path(id).map(Path::to_owned) else {
            return Ok(());
        };
        let Some(file) = &self.icon_settings else {
            return Ok(());
        };
        self.icons
            .set(file, &self.root, &relative, lists_as_folder(&path), change)
    }

    /// The choices are `icons` from now on, in place of the ones there were.
    pub(crate) fn take_icons(&mut self, icons: crate::settings::icons::Icons) {
        let Some(file) = self.icon_settings.as_ref().filter(|_| icons != self.icons) else {
            return;
        };
        if let Err(error) = self.icons.replace(file, &self.root, icons) {
            eprintln!("the icon choices were not kept: {error}");
        }
    }

    fn move_icons(&mut self, from: &Path, to: &Path) {
        let Some(file) = &self.icon_settings else {
            return;
        };
        let (Ok(before), Ok(after)) = (from.strip_prefix(&self.root), to.strip_prefix(&self.root))
        else {
            return;
        };
        if let Err(error) = self.icons.moved(file, &self.root, before, after) {
            eprintln!("could not move the icon choices: {error}");
        }
    }

    /// The resolved root folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The app's per-drive data folder.
    pub fn metadata_directory(&self) -> &Path {
        &self.metadata_directory
    }

    pub fn hidden_shown(&self) -> bool {
        self.hidden_shown
    }

    pub fn root_label(&self) -> &str {
        &self.root_label
    }

    /// Calls the drive's own folder `label`, for a drive kept in a folder of another name.
    pub fn set_root_label(&mut self, label: String) {
        self.root_label = label;
    }

    pub fn set_moved(&mut self, moved: Moved) {
        self.moved = Some(moved);
    }

    pub fn set_copies(&mut self, copies: Copies) {
        self.copies = Some(copies);
    }

    fn tell_moved(&self, from: &Path, to: &Path) {
        if let Some(moved) = &self.moved {
            moved(from, to);
        }
    }

    pub fn set_hidden_shown(&mut self, shown: bool) {
        self.hidden_shown = shown;
    }

    pub fn set_file_index(&mut self, index: FileIndex) {
        self.index = Some(index);
    }

    pub fn set_kind_describer(&mut self, describer: KindDescriber) {
        self.kind_describer = Some(describer);
    }

    /// The platform's kind name for `path`, if available.
    pub fn kind_description_at(&self, path: &Path) -> Option<String> {
        self.kind_describer
            .as_ref()
            .and_then(|describe| describe(path))
    }

    /// Queries the file index for `id` now.
    pub fn indexed(&mut self, id: &str) -> Option<Indexed> {
        let path = self.path_of(id).ok()?;
        self.index_of(&path, media_kind(&path))
    }

    /// File index data for `path`, of `kind`. A video's size and duration missing from the index
    /// (in an unindexed folder) are read from the file, once per file version.
    fn index_of(&self, path: &Path, kind: EntryKind) -> Option<Indexed> {
        let indexed = self.index.as_ref()?(path);
        if kind != EntryKind::Video {
            return indexed;
        }
        let mut indexed = indexed.unwrap_or_default();
        let sized = indexed.pixel_width.is_some() && indexed.pixel_height.is_some();
        if !sized || indexed.duration_seconds.is_none() {
            let probed = crate::media::probe_once(path);
            if let Some((width, height)) = probed.dimensions.filter(|_| !sized) {
                (indexed.pixel_width, indexed.pixel_height) = (Some(width), Some(height));
            }
            indexed.duration_seconds = indexed.duration_seconds.or(probed.duration_seconds);
        }
        (indexed != Indexed::default()).then_some(indexed)
    }

    pub fn set_trash(&mut self, trash: Trash) {
        self.trash = Some(trash);
    }

    /// The record for `id`, which must be directly in `directory`.
    fn require_child(&mut self, id: &str, directory: &Path) -> DriveResult<Record> {
        let record = self.require_record(id)?;
        if record.path.parent() != Some(directory) {
            return refused(key::DRIVE_FILE_MOVED_OUT);
        }
        Ok(record)
    }

    fn require_vacant(path: &Path) -> DriveResult<()> {
        match fs::symlink_metadata(path) {
            Err(cause) if cause.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(cause) => Err(io_error("read", path, &cause)),
            Ok(_) => Err(refusal_naming(
                key::DRIVE_NAME_TAKEN,
                path.file_name().unwrap_or_default().to_string_lossy(),
            )),
        }
    }

    /// Moves a listed file to `destination`, keeping its id and its contents' ids.
    fn move_record(&mut self, record: &Record, destination: &Path) -> DriveResult<()> {
        if record.path == destination {
            return Ok(());
        }
        self.assert_contained(destination)?;
        if destination.starts_with(&record.path) {
            return refused(key::DRIVE_FOLDER_INTO_ITSELF);
        }
        Self::require_vacant(destination)?;
        self.require_record(&record.id)?;
        self.assert_mutable(record)?;
        let source = record.path.clone();
        // A database moves with its SQLite companion files.
        let companions = self.companions_to_take(&source, destination)?;
        fs::rename(&source, destination).map_err(|cause| io_error("move", &source, &cause))?;
        for (suffix, companion) in &companions {
            fs::rename(
                companion,
                crate::sheets::database::beside(destination, suffix),
            )
            .map_err(|cause| io_error("move", companion, &cause))?;
        }
        self.tell_moved(&source, destination);
        let moved: Vec<String> = self
            .records
            .values()
            .filter(|current| current.path.starts_with(&source))
            .map(|current| current.id.clone())
            .collect();
        for id in moved {
            if let Some(current) = self.records.get_mut(&id) {
                self.ids_by_path.remove(&current.path);
                let below = current.path.strip_prefix(&source).unwrap_or(Path::new(""));
                current.path = if below.as_os_str().is_empty() {
                    destination.to_path_buf()
                } else {
                    destination.join(below)
                };
                self.ids_by_path.insert(current.path.clone(), id);
            }
        }
        self.move_icons(&source, destination);
        // Recorded after each move so a later failure cannot lose a moved file's id.
        Ok(())
    }

    /// The companion files that move with the database at `source` to the vacant `destination`;
    /// none when `source` is not a database. Clears the way first (`clear_stale_companions`).
    fn companions_to_take(
        &self,
        source: &Path,
        destination: &Path,
    ) -> DriveResult<Vec<(&'static str, PathBuf)>> {
        if !crate::sheets::database::is_database(source) {
            return Ok(Vec::new());
        }
        self.clear_stale_companions(destination)?;
        Ok(crate::sheets::database::companions(source))
    }

    /// Trashes stale companion files at the vacant `destination` before a database arrives.
    /// They were left by a database moved or deleted outside the drive, and SQLite would replay
    /// a stale write-ahead log over the new one.
    fn clear_stale_companions(&self, destination: &Path) -> DriveResult<()> {
        let stale = crate::sheets::database::companions(destination);
        if stale.is_empty() {
            return Ok(());
        }
        let Some(trash) = &self.trash else {
            return refused(key::DRIVE_NO_TRASH);
        };
        for (_, file) in stale {
            trash(&file).map_err(|cause| io_error("move to the trash", &file, &cause))?;
        }
        Ok(())
    }

    /// Why `path` may not be changed, or `None`. A link leading outside the drive may be listed,
    /// but neither read nor changed.
    pub fn protection_of(&self, path: &Path) -> Option<Protection> {
        self.protection_at(path, fs::canonicalize(path).ok())
    }

    /// Why `path`, which is really at `canonical`, may not be changed (`protection_of`). `None`
    /// for `canonical` when it could not be found.
    fn protection_at(&self, path: &Path, canonical: Option<PathBuf>) -> Option<Protection> {
        let Some(canonical) = canonical else {
            return Some(Protection::Unavailable);
        };
        if !canonical.starts_with(&self.root) {
            return Some(Protection::Unavailable);
        }
        let mac = cfg!(target_os = "macos");
        let found = [
            path_protection(path, &self.root, &self.home, mac),
            path_protection(&canonical, &self.root, &self.home, mac),
        ];
        if found.contains(&Some(Protection::System)) {
            return Some(Protection::System);
        }
        found
            .contains(&Some(Protection::Location))
            .then_some(Protection::Location)
    }

    /// Why no new file may be created in `directory` (such as the archive Compress writes), or
    /// `None` when allowed. Fails when the folder's contents are protected.
    pub fn refusal_in(&self, directory: &Path) -> Option<Protection> {
        self.protection_of(directory)
            .filter(|protection| protection.protects_contents())
    }

    /// Refuses a change to the file itself: rename, move or trash.
    fn assert_mutable(&self, record: &Record) -> DriveResult<()> {
        match self.protection_of(&record.path) {
            Some(protection) => refused(protection.words()),
            None => Ok(()),
        }
    }

    /// Refuses a metadata change for a file whose contents are protected.
    fn assert_metadata_writable(&self, path: &Path) -> DriveResult<()> {
        match self.protection_of(path) {
            Some(protection) if protection.protects_contents() => refused(protection.words()),
            _ => Ok(()),
        }
    }

    /// The folder at `location`, failing when its contents are protected.
    fn require_writable_directory(&mut self, location: &Location) -> DriveResult<PathBuf> {
        let directory = self.require_directory(location)?;
        self.assert_metadata_writable(&directory)?;
        Ok(directory)
    }

    /// Copies files and folders from anywhere, the drive included, into `location`: folders
    /// recursively, links as links. A taken name is numbered ("stem 2.ext"); nothing is replaced.
    /// Copying a folder into itself or a descendant is refused. Every source is checked before
    /// copying starts. Returns the copies' ids in `sources` order.
    pub fn copy_in(
        &mut self,
        location: &Location,
        sources: &[PathBuf],
    ) -> DriveResult<Vec<String>> {
        let directory = self.require_writable_directory(location)?;
        let inside = fs::canonicalize(&directory)
            .map_err(|cause| io_error("resolve", &directory, &cause))?;
        let planned = sources
            .iter()
            .map(|source| Self::plan_copy(source, &inside))
            .collect::<DriveResult<Vec<_>>>()?;
        let mut ids = Vec::with_capacity(planned.len());
        let mut copied = Ok(());
        for (source, name, kind) in planned {
            let there = self.place_copy_there(&directory, source, &name);
            let is_here = there.is_none();
            let placed = there.unwrap_or_else(|| Self::place_copy(&directory, source, &name, kind));
            let made = placed.and_then(|destination| {
                if kind == CopyKind::File && is_here {
                    self.copy_companions(source, &destination)?;
                }
                self.remember(&destination)
                    .map_err(|cause| io_error("read", &destination, &cause))
            });
            match made {
                Ok(record) => ids.push(record.id),
                Err(error) => {
                    copied = Err(error);
                    break;
                }
            }
        }
        // Copies made before a failure stay and keep their ids.
        copied.map(|()| ids)
    }

    /// Copies a database's journal and write-ahead log beside `destination` so the copy holds
    /// all its data. Does nothing for other files.
    fn copy_companions(&self, source: &Path, destination: &Path) -> DriveResult<()> {
        if !crate::sheets::database::is_database(source) {
            return Ok(());
        }
        self.clear_stale_companions(destination)?;
        for (suffix, companion) in crate::sheets::database::copied_companions(source) {
            fs::copy(
                &companion,
                crate::sheets::database::beside(destination, suffix),
            )
            .map_err(|cause| io_error("copy", &companion, &cause))?;
        }
        Ok(())
    }

    /// What copying `source` into the resolved folder `inside` brings, and under which name;
    /// fails when it cannot be copied there.
    fn plan_copy<'a>(source: &'a Path, inside: &Path) -> DriveResult<(&'a Path, String, CopyKind)> {
        let name = source
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        require_name(&name)?;
        let stat =
            fs::symlink_metadata(source).map_err(|cause| io_error("read", source, &cause))?;
        let kind = if stat.file_type().is_symlink() {
            CopyKind::Link
        } else if stat.is_dir() {
            CopyKind::Folder
        } else if stat.is_file() {
            CopyKind::File
        } else {
            return Err(refusal_naming(key::DRIVE_NOT_A_FILE, name));
        };
        if kind == CopyKind::Folder {
            let folder =
                fs::canonicalize(source).map_err(|cause| io_error("resolve", source, &cause))?;
            if inside.starts_with(&folder) {
                return Err(refusal_naming(key::DRIVE_COPY_INTO_ITSELF, name));
            }
        }
        Ok((source, name, kind))
    }

    /// As `place_copy`, where the drive's files are another computer's, for one of them: that
    /// computer copies it (`Copies`). `None` for any other.
    fn place_copy_there(
        &self,
        directory: &Path,
        source: &Path,
        name: &str,
    ) -> Option<DriveResult<PathBuf>> {
        let inside = |_: &&Copies| source.starts_with(&self.root);
        let copies = self.copies.as_ref().filter(inside)?;
        let placed = Self::place_numbered(directory, name, |candidate| copies(source, candidate));
        Some(placed.map(|(destination, ())| destination))
    }

    /// Copies what is at `source`, a folder with all in it, to `destination` in the drive, which
    /// gets a number when it is taken.
    pub fn copy_path(&mut self, source: &Path, destination: &Path) -> DriveResult<()> {
        let parent = destination.parent().unwrap_or(destination);
        let location = self.location_at(parent)?;
        let directory = self.require_writable_directory(&location)?;
        let inside = fs::canonicalize(&directory)
            .map_err(|cause| io_error("resolve", &directory, &cause))?;
        let (source, _, kind) = Self::plan_copy(source, &inside)?;
        let name = destination.file_name().unwrap_or_default();
        let placed = Self::place_copy(&directory, source, &name.to_string_lossy(), kind)?;
        if kind == CopyKind::File {
            self.copy_companions(source, &placed)?;
        }
        Ok(())
    }

    /// Copies `source`, a `kind`, into `directory` as `name`, numbered when taken. Returns the
    /// copy's path. A partial copy is removed on failure.
    fn place_copy(
        directory: &Path,
        source: &Path,
        name: &str,
        kind: CopyKind,
    ) -> DriveResult<PathBuf> {
        match kind {
            CopyKind::File => {
                let (destination, _) = Self::place_numbered(directory, name, |candidate| {
                    fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(candidate)
                })?;
                if let Err(cause) = fs::copy(source, &destination) {
                    Self::take_away(&destination, |copy| fs::remove_file(copy));
                    return Err(io_error("copy", source, &cause));
                }
                Ok(destination)
            }
            CopyKind::Folder => {
                let (destination, ()) =
                    Self::place_numbered(directory, name, |candidate| fs::create_dir(candidate))?;
                if let Err(error) = copy_tree(source, &destination) {
                    Self::take_away(&destination, |copy| fs::remove_dir_all(copy));
                    return Err(error);
                }
                Ok(destination)
            }
            CopyKind::Link => {
                let target =
                    fs::read_link(source).map_err(|cause| io_error("read", source, &cause))?;
                let (destination, ()) = Self::place_numbered(directory, name, |candidate| {
                    make_link(&target, source, candidate)
                })?;
                Ok(destination)
            }
        }
    }

    /// Removes a partial copy with `remove`. A removal failure is only logged, since the original
    /// failure is what gets reported.
    fn take_away(copy: &Path, remove: impl FnOnce(&Path) -> io::Result<()>) {
        if let Err(cause) = remove(copy) {
            eprintln!("a failed copy was left at {}: {cause}", copy.display());
        }
    }

    /// Creates `name` in `directory` with `make`, trying "stem 2.ext", "stem 3.ext"… while `make`
    /// reports `AlreadyExists`. Never replaces anything. Returns the path and `make`'s result.
    fn place_numbered<T>(
        directory: &Path,
        name: &str,
        make: impl FnMut(&Path) -> io::Result<T>,
    ) -> DriveResult<(PathBuf, T)> {
        let extension = Path::new(name)
            .extension()
            .map(|extension| format!(".{}", extension.to_string_lossy()))
            .unwrap_or_default();
        let stem = &name[..name.len() - extension.len()];
        Self::place_numbered_parts(directory, (stem, &extension), make)
    }

    /// `place_numbered` with the name already split into stem and extension ("" for none).
    fn place_numbered_parts<T>(
        directory: &Path,
        (stem, extension): (&str, &str),
        mut make: impl FnMut(&Path) -> io::Result<T>,
    ) -> DriveResult<(PathBuf, T)> {
        let name = format!("{stem}{extension}");
        require_name(&name)?;
        for attempt in 1..=NUMBERED_NAME_ATTEMPTS {
            let candidate = if attempt == 1 {
                name.to_owned()
            } else {
                format!("{stem} {attempt}{extension}")
            };
            let destination = directory.join(candidate);
            match make(&destination) {
                Ok(made) => return Ok((destination, made)),
                Err(cause) if cause.kind() == io::ErrorKind::AlreadyExists => {}
                Err(cause) => return Err(io_error("create", &destination, &cause)),
            }
        }
        Err(refusal_naming(key::DRIVE_NAMES_TAKEN, &name))
    }

    /// Creates a new file named `name`, numbered when taken, and fills it with `write`. Never
    /// replaces a file. Returns its path.
    fn place_numbered_file(
        directory: &Path,
        name: &str,
        write: impl FnOnce(&mut fs::File) -> io::Result<()>,
    ) -> DriveResult<PathBuf> {
        let (destination, mut file) = Self::place_numbered(directory, name, |candidate| {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(candidate)
        })?;
        write(&mut file).map_err(|cause| io_error("write", &destination, &cause))?;
        Ok(destination)
    }

    /// Creates a folder named `title` in `location`. Returns its id.
    pub fn create_folder(&mut self, location: &Location, title: &str) -> DriveResult<String> {
        let directory = self.require_writable_directory(location)?;
        require_name(title)?;
        let destination = directory.join(title);
        fs::create_dir(&destination).map_err(|cause| {
            if cause.kind() == io::ErrorKind::AlreadyExists {
                refusal_naming(key::DRIVE_NAME_TAKEN, title)
            } else {
                io_error("create", &destination, &cause)
            }
        })?;
        let id = self
            .remember(&destination)
            .map_err(|cause| io_error("read", &destination, &cause))?
            .id;
        Ok(id)
    }

    /// Creates a folder named `title`, or "title 2", "title 3"… when taken, as Finder does; a
    /// dot is part of the name. Returns its id.
    pub fn create_numbered_folder(
        &mut self,
        location: &Location,
        title: &str,
    ) -> DriveResult<String> {
        let directory = self.require_writable_directory(location)?;
        let (destination, ()) = Self::place_numbered_parts(&directory, (title, ""), |candidate| {
            fs::create_dir(candidate)
        })?;
        let id = self
            .remember(&destination)
            .map_err(|cause| io_error("read", &destination, &cause))?
            .id;
        Ok(id)
    }

    /// Writes a new file named `name`, numbered when taken. Never replaces a file. Returns its
    /// id.
    pub fn create_file(
        &mut self,
        location: &Location,
        name: &str,
        bytes: &[u8],
    ) -> DriveResult<String> {
        use std::io::Write;
        let directory = self.require_writable_directory(location)?;
        let destination =
            Self::place_numbered_file(&directory, name, |file| file.write_all(bytes))?;
        let id = self
            .remember(&destination)
            .map_err(|cause| io_error("read", &destination, &cause))?
            .id;
        Ok(id)
    }

    /// Replaces a listed text file's contents, keeping its name and id (`write_bytes`).
    pub fn write_text(&mut self, id: &str, text: &str) -> DriveResult<()> {
        self.write_bytes(id, text.as_bytes())
    }

    /// Replaces a listed file's contents, keeping its name and id, and all else it is
    /// (`replace::replace`).
    pub fn write_bytes(&mut self, id: &str, bytes: &[u8]) -> DriveResult<()> {
        self.write_bytes_within(id, None, bytes)
    }

    /// Replaces the contents of a listed file, or of the file named `within` it when it is a
    /// package folder, as `write_bytes` does.
    pub fn write_bytes_within(
        &mut self,
        id: &str,
        within: Option<&str>,
        bytes: &[u8],
    ) -> DriveResult<()> {
        let record = self.require_record(id)?;
        if let Some(name) = within {
            require_name(name)?;
            let path = place_of(&record.path.join(name), self.root());
            return replace(&path, bytes).map_err(|cause| io_error("replace", &path, &cause));
        }
        replace(&place_of(&record.path, self.root()), bytes)
            .map_err(|cause| io_error("replace", &record.path, &cause))?;
        // The file has a new inode but is the same listed file.
        let stat = fs::symlink_metadata(&record.path)
            .map_err(|cause| io_error("read", &record.path, &cause))?;
        if let Some(saved) = self.records.get_mut(id) {
            (saved.device, saved.inode) = crate::drive::file_stat::identity(&record.path, &stat);
        }
        Ok(())
    }

    /// Renames a file in `location` to `title`. A page or terminal is renamed by its display
    /// name and keeps its kind.
    pub fn rename(&mut self, location: &Location, id: &str, title: &str) -> DriveResult<()> {
        let directory = self.require_directory(location)?;
        let record = self.require_child(id, &directory)?;
        require_name(title)?;
        let current = record
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let name = match named_file_extension(&current) {
            Some(extension) if !ends_with_ignoring_case(title, extension) => {
                format!("{title}{extension}")
            }
            _ => title.to_owned(),
        };
        self.move_record(&record, &directory.join(name))
    }

    /// Moves files from `source` into `destination`, each keeping its name.
    pub fn move_items(
        &mut self,
        source: &Location,
        ids: &[String],
        destination: &Location,
    ) -> DriveResult<()> {
        let directory = self.require_writable_directory(source)?;
        let target = self.require_writable_directory(destination)?;
        for id in ids {
            let record = self.require_child(id, &directory)?;
            let name = record.path.file_name().unwrap_or_default().to_owned();
            self.move_record(&record, &target.join(name))?;
        }
        Ok(())
    }

    /// Trashes a file in `location` and forgets it and its contents. Returns where it went and
    /// what `restore` needs.
    pub fn delete(&mut self, location: &Location, id: &str) -> DriveResult<Trashed> {
        let directory = self.require_directory(location)?;
        let record = self.require_child(id, &directory)?;
        self.trash_record(&record)
    }

    /// Trashes the file at `path` inside the drive, as `delete` does.
    pub fn trash_path(&mut self, path: &Path) -> DriveResult<Trashed> {
        let record = self.record_at(path)?;
        self.trash_record(&record)
    }

    fn trash_record(&mut self, record: &Record) -> DriveResult<Trashed> {
        self.assert_mutable(record)?;
        let Some(trash) = &self.trash else {
            return refused(key::DRIVE_NO_TRASH);
        };
        // Trash a database with its companion files; left behind, the next database of that
        // name would read them as its own.
        let companions = if crate::sheets::database::is_database(&record.path) {
            crate::sheets::database::companions(&record.path)
        } else {
            Vec::new()
        };
        let landed = trash(&record.path)
            .map_err(|cause| io_error("move to the trash", &record.path, &cause))?;
        let mut companions_landed = Vec::with_capacity(companions.len());
        for (suffix, companion) in companions {
            let landed = trash(&companion)
                .map_err(|cause| io_error("move to the trash", &companion, &cause))?;
            companions_landed.extend(landed.map(|landed| (suffix, landed)));
        }
        let gone: Vec<String> = self
            .records
            .values()
            .filter(|current| current.path.starts_with(&record.path))
            .map(|current| current.id.clone())
            .collect();
        let mut records = Vec::with_capacity(gone.len());
        for id in gone {
            if let Some(removed) = self.records.remove(&id) {
                self.ids_by_path.remove(&removed.path);
                records.push(removed);
            }
        }
        Ok(Trashed {
            landed,
            kept: Kept {
                path: record.path.clone(),
                records,
                companions: companions_landed,
            },
        })
    }

    /// Restores the trashed file at `landed` to `to` in the drive, with what the drive `kept`:
    /// the ids of it and its unchanged contents, and a database's companion files.
    pub fn restore(&mut self, landed: &Path, kept: &Kept, to: &Path) -> DriveResult<()> {
        self.require_vacant_place(to)?;
        if crate::sheets::database::is_database(landed) {
            self.clear_stale_companions(to)?;
        }
        fs::rename(landed, to).map_err(|cause| io_error("put back", landed, &cause))?;
        self.tell_moved(landed, to);
        for (suffix, companion) in &kept.companions {
            fs::rename(companion, crate::sheets::database::beside(to, suffix))
                .map_err(|cause| io_error("put back", companion, &cause))?;
        }
        for record in &kept.records {
            let below = record
                .path
                .strip_prefix(&kept.path)
                .unwrap_or(Path::new(""));
            let path = if below.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(below)
            };
            self.readopt(record, path);
        }
        self.remember(to)
            .map_err(|cause| io_error("read", to, &cause))?;
        Ok(())
    }

    /// Reattaches `record` to the file now at `path` when it is the same file and the id is
    /// free; otherwise it gets a new record when next listed.
    fn readopt(&mut self, record: &Record, path: PathBuf) {
        let Ok(stat) = fs::symlink_metadata(&path) else {
            return;
        };
        let (device, inode) = crate::drive::file_stat::identity(&path, &stat);
        if record.device != device || record.inode != inode || self.records.contains_key(&record.id)
        {
            return;
        }
        if let Some(previous) = self.ids_by_path.remove(&path) {
            self.records.remove(&previous);
        }
        self.ids_by_path.insert(path.clone(), record.id.clone());
        self.records.insert(
            record.id.clone(),
            Record {
                path,
                ..record.clone()
            },
        );
    }

    /// Moves `from` to `to` within the drive, keeping its id and its contents' ids, as a drag or
    /// rename does.
    pub fn move_path(&mut self, from: &Path, to: &Path) -> DriveResult<()> {
        let record = self.record_at(from)?;
        if let Some(parent) = from.parent() {
            self.assert_metadata_writable(parent)?;
        }
        self.require_vacant_place(to)?;
        self.move_record(&record, to)
    }

    /// The record for `path`, created if the drive has none.
    fn record_at(&mut self, path: &Path) -> DriveResult<Record> {
        self.assert_contained(path)?;
        self.remember(path)
            .map_err(|cause| io_error("read", path, &cause))
    }

    /// Fails unless `path` is vacant and inside a drive folder whose contents may change.
    fn require_vacant_place(&self, path: &Path) -> DriveResult<()> {
        self.assert_contained(path)?;
        let Some(parent) = path.parent() else {
            return refused(key::DRIVE_OUTSIDE);
        };
        self.require_folder(parent)?;
        self.assert_metadata_writable(parent)?;
        Self::require_vacant(path)
    }

    fn assert_contained(&self, path: &Path) -> DriveResult<()> {
        if path.starts_with(&self.root) {
            Ok(())
        } else {
            refused(key::DRIVE_OUTSIDE)
        }
    }

    /// The record for `path`: the one this run assigned, the same file's record from before a
    /// rename, or a new one for an unseen file.
    fn remember(&mut self, path: &Path) -> Result<Record, io::Error> {
        self.remember_in(path, &mut None)
    }

    /// Share the check for renamed siblings across one directory listing. Only a save over
    /// an existing path needs it. Never reuse the result for a later listing.
    fn remember_in(
        &mut self,
        path: &Path,
        siblings: &mut Option<HashSet<(String, String)>>,
    ) -> Result<Record, io::Error> {
        let stat = fs::symlink_metadata(path)?;
        let (device, inode) = crate::drive::file_stat::identity(path, &stat);
        let previous = self
            .ids_by_path
            .get(path)
            .and_then(|id| self.records.get(id));
        if let Some(previous) = previous {
            if previous.device == device && previous.inode == inode {
                return Ok(previous.clone());
            }
            // Another program saved the file by writing a new one over it, as most editors
            // and agents do: it is the same listed file and keeps its id, so the tab that
            // shows it stays. A file still in the folder under another name was renamed, and
            // the id is its own.
            if !stat.is_dir() && !Self::still_beside(previous, siblings) {
                let saved = Record {
                    device,
                    inode,
                    ..previous.clone()
                };
                self.records.insert(saved.id.clone(), saved.clone());
                return Ok(saved);
            }
            let id = previous.id.clone();
            self.records.remove(&id);
        }
        let record = match self.renamed(&device, &inode) {
            Some(mut renamed) => {
                self.ids_by_path.remove(&renamed.path);
                renamed.path = path.to_path_buf();
                renamed
            }
            None => Record {
                id: self.new_id(path, &device, &inode),
                path: path.to_path_buf(),
                device,
                inode,
            },
        };
        self.ids_by_path
            .insert(path.to_path_buf(), record.id.clone());
        self.records.insert(record.id.clone(), record.clone());
        Ok(record)
    }

    /// Whether the file `record` was listed as is still in its folder under another name. Read
    /// only when a path is found holding a different file, which is seldom.
    fn still_beside(record: &Record, siblings: &mut Option<HashSet<(String, String)>>) -> bool {
        if record.device.is_empty() || record.inode.is_empty() {
            return false;
        }
        let Some(folder) = record.path.parent() else {
            return false;
        };
        // Include hidden names too. A file moved to a hidden name is still a rename.
        let identities = siblings.get_or_insert_with(|| {
            fs::read_dir(folder)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let path = entry.path();
                    let stat = fs::symlink_metadata(&path).ok()?;
                    Some(crate::drive::file_stat::identity(&path, &stat))
                })
                .collect()
        });
        identities.contains(&(record.device.clone(), record.inode.clone()))
    }

    /// The record for this identity when its known path no longer holds it, meaning the file
    /// was renamed or moved by anything.
    fn renamed(&self, device: &str, inode: &str) -> Option<Record> {
        if device.is_empty() || inode.is_empty() {
            return None;
        }
        let known = self.records.get(&identity_id(device, inode))?;
        let still_there = fs::symlink_metadata(&known.path).is_ok_and(|stat| {
            crate::drive::file_stat::identity(&known.path, &stat)
                == (device.to_owned(), inode.to_owned())
        });
        (known.device == device && known.inode == inode && !still_there).then(|| known.clone())
    }

    /// The id for an unseen file: its identity, so the next run assigns the same one. Numbered
    /// when another file holds that id (a hard link, or a file rewritten in place that kept its
    /// id), or when the system gives no identity.
    fn new_id(&self, path: &Path, device: &str, inode: &str) -> String {
        if path == self.root {
            return DRIVE_ROOT_ID.to_owned();
        }
        let base = identity_id(device, inode);
        if !self.records.contains_key(&base) {
            return base;
        }
        (2..)
            .map(|number| format!("{base}-{number}"))
            .find(|id| !self.records.contains_key(id))
            .expect("an unused id")
    }

    /// The record for `id`, failing if its file is gone or replaced since listing. A file
    /// another program saved over is looked at again first, since it keeps its id (`remember`)
    /// whether or not its folder has been listed since.
    fn require_record(&mut self, id: &str) -> DriveResult<Record> {
        if id == DRIVE_ROOT_ID {
            let root = self.root.clone();
            return self
                .remember(&root)
                .map_err(|cause| io_error("read", &root, &cause));
        }
        let found = self.listed_record(id);
        if found.is_err() {
            if let Some(path) = self.listed_path(id).map(Path::to_path_buf) {
                if self.remember(&path).is_ok_and(|record| record.id == id) {
                    return self.listed_record(id);
                }
            }
        }
        found
    }

    /// The record for listed `id` (not the root), failing if its file is gone or replaced since
    /// listing. Read-only.
    fn listed_record(&self, id: &str) -> DriveResult<Record> {
        let Some(record) = self.records.get(id).cloned() else {
            return refused(key::DRIVE_FILE_GONE);
        };
        let stat = fs::symlink_metadata(&record.path)
            .map_err(|_| DriveError::Refused(Message::new(key::DRIVE_FILE_GONE)))?;
        let (device, inode) = crate::drive::file_stat::identity(&record.path, &stat);
        if record.device != device || record.inode != inode {
            return refused(key::DRIVE_FILE_REPLACED);
        }
        let canonical = fs::canonicalize(&record.path)
            .map_err(|cause| io_error("resolve", &record.path, &cause))?;
        self.assert_contained(&canonical)?;
        Ok(record)
    }

    /// The path of `location`. A linked folder keeps its link path, but the target must be a
    /// folder inside the drive.
    pub fn require_directory(&mut self, location: &Location) -> DriveResult<PathBuf> {
        let record = self.require_record(location.folder_id.as_deref().unwrap_or(DRIVE_ROOT_ID))?;
        self.require_folder(&record.path)?;
        Ok(record.path)
    }

    /// Fails unless `path` resolves to a folder inside the drive.
    fn require_folder(&self, path: &Path) -> DriveResult<()> {
        let canonical =
            fs::canonicalize(path).map_err(|cause| io_error("resolve", path, &cause))?;
        self.assert_contained(&canonical)?;
        if !canonical.is_dir() {
            return refused(key::DRIVE_NOT_A_FOLDER);
        }
        Ok(())
    }

    /// The tab title for `location`: the drive label for the root, else the folder name. Reads
    /// the disk without changing state.
    pub fn folder_title(&self, location: &Location) -> DriveResult<String> {
        let id = location.folder_id.as_deref().unwrap_or(DRIVE_ROOT_ID);
        if id == DRIVE_ROOT_ID {
            return Ok(self.root_label.clone());
        }
        let record = self.listed_record(id)?;
        self.require_folder(&record.path)?;
        Ok(format_title(
            &record
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
        )
        .to_owned())
    }

    /// The location for `path`, when it is a folder inside the drive.
    pub fn location_at(&mut self, path: &Path) -> DriveResult<Location> {
        let canonical =
            fs::canonicalize(path).map_err(|cause| io_error("resolve", path, &cause))?;
        self.assert_contained(&canonical)?;
        if !canonical.is_dir() {
            return refused(key::DRIVE_NOT_A_FOLDER);
        }
        if canonical == self.root {
            return Ok(Location::ROOT);
        }
        let record = self
            .remember(&canonical)
            .map_err(|cause| io_error("read", &canonical, &cause))?;
        Ok(Location {
            folder_id: Some(record.id),
        })
    }

    /// The id for `path`, when it is inside the drive.
    pub fn id_at(&mut self, path: &Path) -> DriveResult<String> {
        let canonical =
            fs::canonicalize(path).map_err(|cause| io_error("resolve", path, &cause))?;
        self.assert_contained(&canonical)?;
        if lists_as_folder(&canonical) {
            return Err(refusal_naming(
                key::DRIVE_NOT_A_FILE,
                canonical.to_string_lossy().into_owned(),
            ));
        }
        Ok(self
            .remember(&canonical)
            .map_err(|cause| io_error("read", &canonical, &cause))?
            .id)
    }

    /// The id of the file listed at `path`: of a link to a file itself, where `id_at` gives the file
    /// it leads to. `path_of` checks where it leads.
    pub(crate) fn id_listed_at(&mut self, path: &Path) -> DriveResult<String> {
        let is_link = fs::symlink_metadata(path).is_ok_and(|stat| stat.is_symlink());
        let Some((folder, name)) = path.parent().zip(path.file_name()).filter(|_| is_link) else {
            return self.id_at(path);
        };
        let folder =
            fs::canonicalize(folder).map_err(|cause| io_error("resolve", folder, &cause))?;
        Ok(self.record_at(&folder.join(name))?.id)
    }

    /// The current path for `id`.
    pub fn path_of(&mut self, id: &str) -> DriveResult<PathBuf> {
        Ok(self.require_record(id)?.path)
    }

    /// The path `id` was listed at, without checking the file still exists. A cheap peek before
    /// `path_of`.
    pub fn listed_path(&self, id: &str) -> Option<&Path> {
        if id == DRIVE_ROOT_ID {
            return Some(&self.root);
        }
        self.records.get(id).map(|record| record.path.as_path())
    }

    /// Where `id` is, for lists of files from across the drive: its card name, its folder, and
    /// the folders from the root down.
    pub fn place_of(&mut self, id: &str) -> DriveResult<Placed> {
        let path = self.path_of(id)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let directory = path.parent().unwrap_or(&self.root).to_path_buf();
        let folder = self.location_at(&directory)?;
        let folders = self.path(&folder)?;
        Ok(Placed {
            title: format_title(&name).to_owned(),
            folder,
            folders,
        })
    }

    /// The details of the file `record`, whose folder is really at `folder` when that is known.
    fn read_entry(&self, record: &Record, folder: Option<&Path>) -> Result<Entry, io::Error> {
        let own = fs::symlink_metadata(&record.path)?;
        let canonical = real_path(&record.path, folder.filter(|_| !own.is_symlink()));
        let stat = if own.is_symlink() {
            fs::metadata(&record.path)?
        } else {
            own
        };
        let name = record
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let extension = record
            .path
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let shape = Shape::of(&stat, &record.path, &extension);
        let kind = match shape {
            Shape::Folder => EntryKind::Folder,
            Shape::File => file_kind(&record.path, &extension),
        };
        Ok(Entry {
            id: record.id.clone(),
            kind,
            title: if record.path == self.root {
                self.root_label.clone()
            } else {
                format_title(&name).to_owned()
            },
            // A folder listed as a file (an application, a document package) has no single
            // size.
            size_bytes: stat.is_file().then_some(stat.len()),
            protection: self.protection_at(&record.path, canonical),
            family: match kind {
                EntryKind::File => FileFamily::of_extension(&extension),
                _ => FileFamily::Other,
            },
            extension: (shape != Shape::Folder)
                .then(|| {
                    record
                        .path
                        .extension()
                        .map(|written| written.to_string_lossy().into_owned())
                })
                .flatten()
                .filter(|written| !written.is_empty()),
        })
    }

    /// One listed child, with fresh details. When its identity or parent has changed,
    /// let a listing reconcile renames, replacements and links as usual.
    pub(crate) fn entry_in(&mut self, parent: &Location, id: &str) -> DriveResult<Option<Entry>> {
        let directory = self.require_directory(parent)?;
        if let Ok(record) = self.listed_record(id) {
            if record.path.parent() == Some(directory.as_path()) {
                let name = record
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                let details = || fs::symlink_metadata(&record.path);
                if !is_listed(&directory, &name, details, self.hidden_shown) {
                    return Ok(None);
                }
                return match self.read_entry(&record, None) {
                    Ok(entry) => Ok(Some(entry)),
                    Err(cause) if is_skippable(&cause) => Ok(None),
                    Err(cause) => Err(io_error("read", &record.path, &cause)),
                };
            }
        }
        let entries = self.all_contents(parent)?;
        Ok(entries.into_iter().find(|entry| entry.id == id))
    }

    /// The contents of `location` in name order, from a single read of the folder.
    pub fn all_contents(&mut self, location: &Location) -> DriveResult<Vec<Entry>> {
        let directory = self.require_directory(location)?;
        // Read only this directory; never walk a subtree to count or size a folder.
        let mut names: Vec<String> = fs::read_dir(&directory)
            .map_err(|cause| io_error("list", &directory, &cause))?
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let details = || entry.metadata();
                is_listed(&directory, &name, details, self.hidden_shown).then_some(name)
            })
            .collect();
        names.sort_by_cached_key(|name| name_key(name));
        // Assign records first, in order, since only this changes known ids. Then read each
        // file's details, which hit the disk and platform readers once per file, in parallel.
        let mut records = Vec::with_capacity(names.len());
        let mut siblings = None;
        for name in &names {
            let path = directory.join(name);
            match self.remember_in(&path, &mut siblings) {
                Ok(record) => records.push(record),
                Err(cause) if is_skippable(&cause) => {}
                Err(cause) => return Err(io_error("read", &path, &cause)),
            }
        }
        let this = &*self;
        let folder = fs::canonicalize(&directory).ok();
        let read = each_on_threads(&records, LISTING_SPREAD, |record| {
            this.read_entry(record, folder.as_deref())
        });
        let mut entries = Vec::with_capacity(records.len());
        for (record, read) in records.iter().zip(read) {
            match read {
                Ok(entry) => entries.push(entry),
                Err(cause) if is_skippable(&cause) => {}
                Err(cause) => return Err(io_error("read", &record.path, &cause)),
            }
        }
        Ok(entries)
    }

    /// The id and kind of the media file `directory` lists under exactly `name`; `None` if there
    /// is none or it is not media. Only names are read, so a page with pictures costs the same in
    /// a folder of any size.
    pub fn media_named(&mut self, directory: &Path, name: &str) -> Option<(String, EntryKind)> {
        let extension = Path::new(name)
            .extension()?
            .to_string_lossy()
            .to_lowercase();
        if !is_name_listed(directory, name, self.hidden_shown)
            || !matches!(
                media_of_extension(&extension),
                Some(Media::Image | Media::Video | Media::Audio)
            )
        {
            return None;
        }
        // Match the folder's exact spelling; a case-insensitive volume would accept others.
        let listed = fs::read_dir(directory)
            .ok()?
            .filter_map(Result::ok)
            .any(|entry| entry.file_name().to_string_lossy() == name);
        let path = directory.join(name);
        if !listed || !fs::metadata(&path).ok()?.is_file() {
            return None;
        }
        let kind = media_kind(&path);
        let known = self.ids_by_path.contains_key(&path);
        let record = self.remember(&path).ok()?;
        if !known {
            // A file first seen here keeps its id, as in a listing.
        }
        Some((record.id, kind))
    }

    /// The folders from the root down to `location`.
    pub fn path(&mut self, location: &Location) -> DriveResult<Vec<Crumb>> {
        let mut directory = self.require_directory(location)?;
        let mut crumbs = Vec::new();
        loop {
            let record = self
                .remember(&directory)
                .map_err(|cause| io_error("read", &directory, &cause))?;
            let is_root = directory == self.root;
            crumbs.push(Crumb {
                location: Location {
                    folder_id: (!is_root).then(|| record.id.clone()),
                },
                title: if is_root {
                    self.root_label.clone()
                } else {
                    format_title(&directory.file_name().unwrap_or_default().to_string_lossy())
                        .to_owned()
                },
            });
            if is_root {
                break;
            }
            let Some(parent) = directory.parent() else {
                break;
            };
            directory = parent.to_path_buf();
        }
        crumbs.reverse();
        Ok(crumbs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_resolves_the_path_of_a_link_and_of_no_other_listed_file() {
        // Neither is there: a path that was not resolved is worked out from the folder's.
        let (file, folder) = (
            Path::new("/tmp/nowhere/a.txt"),
            Path::new("/private/tmp/there"),
        );
        assert_eq!(real_path(file, Some(folder)), Some(folder.join("a.txt")));
        assert_eq!(real_path(file, None), None);
    }

    #[test]
    fn protection_is_said_in_the_interface_language() {
        let say =
            |protection: Protection, language| crate::strings::text(language, protection.words());
        assert_eq!(
            say(Protection::System, "en"),
            "This system item is protected. You can browse it, but cannot change it in Northroom."
        );
        assert_eq!(
            say(Protection::Location, "en"),
            "This standard location cannot be renamed, moved, or sent to Trash. You can organize its contents."
        );
        assert_eq!(
            say(Protection::Unavailable, "en"),
            "Northroom couldn’t verify this item’s protection. Refresh the folder before changing it."
        );
    }

    #[test]
    fn the_persons_home_folder_is_protected_in_a_drive_that_holds_it() {
        let home = crate::paths::home().expect("a home folder");
        let home = fs::canonicalize(home).expect("it is there");
        let metadata = tempfile::tempdir().expect("metadata");
        let around = home.parent().expect("a folder around it");
        let workspace = Workspace::open(around, metadata.path()).expect("open");
        assert_eq!(workspace.protection_of(&home), Some(Protection::Location));
    }

    #[test]
    fn a_text_files_name_says_how_it_is_shown() {
        assert_eq!(text_form("main.rs"), TextForm::Source);
        assert_eq!(text_form("README"), TextForm::Source);
        assert_eq!(text_form("notes.TXT"), TextForm::Prose);
        assert_eq!(text_form("a.b.text"), TextForm::Prose);
        assert_eq!(text_form("rows.csv"), TextForm::Table);
        assert_eq!(text_form("rows.tsv"), TextForm::Table);
        assert_eq!(text_form(".gitignore"), TextForm::Source);
    }

    #[test]
    fn only_small_valid_text_without_a_nul_reads_as_text() {
        let folder = tempfile::tempdir().expect("folder");
        let write = |name: &str, bytes: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, bytes).expect("write");
            path
        };
        assert_eq!(
            read_text_file(&write("main.rs", b"fn main() {}\n")).as_deref(),
            Some("fn main() {}\n")
        );
        assert_eq!(read_text_file(&write("nul.rs", b"fn\0main")), None);
        assert_eq!(
            read_text_file(&write("latin.rs", &[b'a', 0xE9, b'b'])),
            None,
            "not UTF-8"
        );
        let large = vec![b'a'; (TEXT_PREVIEW_MAX_BYTES + 1) as usize];
        assert_eq!(read_text_file(&write("large.rs", &large)), None);
        let most = vec![b'a'; TEXT_PREVIEW_MAX_BYTES as usize];
        assert!(read_text_file(&write("most.rs", &most)).is_some());
    }

    #[test]
    fn a_checks_trash_keeps_what_it_is_sent_in_its_own_folder() {
        let root = tempfile::tempdir().expect("root");
        let kept = root.path().join("kept");
        let trash = trash_into(kept.clone());
        for _ in 0..2 {
            let file = root.path().join("note.txt");
            fs::write(&file, b"x").expect("file");
            trash(&file).expect("trashed");
            assert!(!file.exists());
        }
        assert!(kept.join("note.txt").exists() && kept.join("note.txt 2").exists());
    }

    fn drive() -> (tempfile::TempDir, tempfile::TempDir, Workspace) {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        for name in [
            "AGENTS.md",
            "Claude Code.nterm",
            "clip.MP4",
            ".hidden",
            ".DS_Store",
            "notes.txt",
        ] {
            fs::write(root.path().join(name), b"x").expect("file");
        }
        fs::create_dir(root.path().join("Northroom")).expect("folder");
        fs::create_dir(root.path().join("Cut.timeline")).expect("timeline");
        fs::create_dir(root.path().join("Northroom").join("Inner")).expect("inner");
        let workspace = Workspace::open(root.path(), metadata.path()).expect("open");
        (root, metadata, workspace)
    }

    #[test]
    fn an_id_follows_a_file_renamed_outside_and_nothing_is_written() {
        let (root, metadata, mut workspace) = drive();
        let first = workspace.all_contents(&Location::ROOT).expect("contents");
        let notes = first
            .iter()
            .find(|entry| entry.title == "notes.txt")
            .expect("notes")
            .id
            .clone();
        // Renamed by an agent, not through the drive.
        fs::rename(root.path().join("notes.txt"), root.path().join("ideas.txt")).expect("rename");
        let after = workspace.all_contents(&Location::ROOT).expect("contents");
        let ideas = after
            .iter()
            .find(|entry| entry.title == "ideas.txt")
            .expect("ideas");
        assert_eq!(ideas.id, notes);
        assert!(after.iter().all(|entry| entry.title != "notes.txt"));
        // The same id after a restart, with nothing stored.
        let mut reopened = Workspace::open(root.path(), metadata.path()).expect("reopen");
        let again = reopened.all_contents(&Location::ROOT).expect("contents");
        assert!(again
            .iter()
            .any(|entry| entry.id == notes && entry.title == "ideas.txt"));
        assert_eq!(fs::read_dir(metadata.path()).expect("metadata").count(), 0);
    }

    #[test]
    fn an_earlier_versions_catalog_is_deleted_and_what_else_is_kept_stays() {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        for name in RETIRED_FILES.into_iter().chain(["view.json"]) {
            fs::write(metadata.path().join(name), b"{}").expect("kept");
        }
        Workspace::open(root.path(), metadata.path()).expect("open");
        let left: Vec<String> = fs::read_dir(metadata.path())
            .expect("metadata")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(left, ["view.json"]);
    }

    #[test]
    fn lists_a_folder_by_name_as_finder_does() {
        let (_root, _metadata, mut workspace) = drive();
        let entries = workspace.all_contents(&Location::ROOT).expect("contents");
        let listed: Vec<(&str, EntryKind)> = entries
            .iter()
            .map(|entry| (entry.title.as_str(), entry.kind))
            .collect();
        assert_eq!(
            listed,
            [
                ("AGENTS", EntryKind::Page),
                // What was a terminal file is a file like any other (ADR-0005).
                ("Claude Code.nterm", EntryKind::File),
                ("clip.MP4", EntryKind::Video),
                ("Cut.timeline", EntryKind::Folder),
                ("Northroom", EntryKind::Folder),
                ("notes.txt", EntryKind::File),
            ]
        );
        assert_eq!(entries[3].size_bytes, None);
        assert_eq!(entries[5].size_bytes, Some(1));
    }

    #[test]
    fn shows_hidden_files_when_asked_but_never_finder_bookkeeping() {
        let (_root, _metadata, mut workspace) = drive();
        workspace.set_hidden_shown(true);
        let titles: Vec<String> = workspace
            .all_contents(&Location::ROOT)
            .expect("contents")
            .into_iter()
            .map(|entry| entry.title)
            .collect();
        assert!(titles.contains(&".hidden".to_owned()));
        assert!(!titles.contains(&".DS_Store".to_owned()));
    }

    #[cfg(windows)]
    #[test]
    fn what_windows_marks_hidden_shows_only_when_asked() {
        let (root, _metadata, mut workspace) = drive();
        let kept = root.path().join("desktop.ini");
        fs::write(&kept, "[.ShellClassInfo]").expect("a file");
        let marked = std::process::Command::new("attrib")
            .args(["+h", "+s"])
            .arg(&kept)
            .status()
            .expect("attrib");
        assert!(marked.success(), "the mark");
        let mut lists = |shown| {
            workspace.set_hidden_shown(shown);
            let entries = workspace.all_contents(&Location::ROOT).expect("contents");
            entries.iter().any(|entry| entry.title == "desktop.ini")
        };
        assert_eq!((lists(false), lists(true)), (false, true));
    }

    /// A database at `file` with one table and one row, as an agent makes one.
    fn make_database(file: &Path) {
        let run = crate::sheets::database::asked(&serde_json::json!([
            ["CREATE TABLE people (name, age)", []],
            ["INSERT INTO people VALUES ('Ada', 36)", []]
        ]))
        .expect("a call");
        crate::sheets::database::ask(file, &run, crate::sheets::database::Access::Creates)
            .expect("a database");
    }

    #[test]
    fn a_database_is_read_as_one_whatever_its_name_and_is_no_text() {
        let folder = tempfile::tempdir().expect("folder");
        for name in ["people.sqlite", "people.db", "People"] {
            let file = folder.path().join(name);
            make_database(&file);
            assert_eq!(
                read_file(&file),
                FileRead::Database("name  age\nAda   36".to_owned()),
                "{name}"
            );
            assert_eq!(read_text_file(&file), None);
            assert!(!read_file(&file).shows_system_thumbnail());
        }
        // A file with a database name but other bytes is not a database.
        let words = folder.path().join("words.sqlite");
        fs::write(&words, "plain words").expect("file");
        assert_eq!(read_file(&words), FileRead::Text("plain words".to_owned()));
    }

    /// The names in the drive's root that are `name` or one of its companions.
    fn with_companions(root: &Path, name: &str) -> Vec<String> {
        let mut found: Vec<String> = fs::read_dir(root)
            .expect("root")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|listed| listed.starts_with(name))
            .collect();
        found.sort();
        found
    }

    #[test]
    fn a_database_takes_its_companion_files_where_it_goes() {
        let (root, _metadata, mut workspace) = drive();
        let bin = tempfile::tempdir().expect("bin");
        workspace.set_trash(trash_into(bin.path().to_path_buf()));
        make_database(&root.path().join("shop.sqlite"));
        for suffix in ["-wal", "-shm"] {
            fs::write(root.path().join(format!("shop.sqlite{suffix}")), suffix).expect("file");
        }
        // Left by a database of the new name deleted outside the drive.
        fs::write(root.path().join("store.sqlite-wal"), "stale").expect("file");
        let id = id_of(&mut workspace, &Location::ROOT, "shop.sqlite");
        workspace
            .rename(&Location::ROOT, &id, "store.sqlite")
            .expect("rename");
        assert!(with_companions(root.path(), "shop.sqlite").is_empty());
        assert_eq!(
            with_companions(root.path(), "store.sqlite"),
            ["store.sqlite", "store.sqlite-shm", "store.sqlite-wal"]
        );
        // Its own log moved with it; the stale one was trashed.
        assert_eq!(
            fs::read_to_string(root.path().join("store.sqlite-wal")).expect("log"),
            "-wal"
        );
        assert_eq!(
            fs::read_to_string(bin.path().join("store.sqlite-wal")).expect("stale"),
            "stale"
        );
        // Into a folder, then back by path as a drag's undo does.
        let folder = Location {
            folder_id: Some(id_of(&mut workspace, &Location::ROOT, "Northroom")),
        };
        workspace
            .move_items(&Location::ROOT, std::slice::from_ref(&id), &folder)
            .expect("move");
        // The drive's paths start from the resolved root.
        let home = fs::canonicalize(root.path()).expect("root");
        let inside = home.join("Northroom");
        assert!(with_companions(root.path(), "store.sqlite").is_empty());
        assert_eq!(with_companions(&inside, "store.sqlite").len(), 3);
        workspace
            .move_path(&inside.join("store.sqlite"), &home.join("back.sqlite"))
            .expect("move back");
        assert_eq!(with_companions(root.path(), "back.sqlite").len(), 3);
        assert_eq!(
            workspace.path_of(&id).expect("path"),
            home.join("back.sqlite")
        );
        // A non-database moves alone, whatever lies beside it.
        fs::write(root.path().join("notes.txt-wal"), "x").expect("file");
        let notes = id_of(&mut workspace, &Location::ROOT, "notes.txt");
        workspace
            .rename(&Location::ROOT, &notes, "words.txt")
            .expect("rename");
        assert!(root.path().join("notes.txt-wal").exists());
        assert!(!root.path().join("words.txt-wal").exists());
    }

    #[test]
    fn a_database_goes_to_the_trash_comes_back_and_is_copied_with_its_companions() {
        let (root, _metadata, mut workspace) = drive();
        let bin = tempfile::tempdir().expect("bin");
        workspace.set_trash(trash_into(bin.path().to_path_buf()));
        let file = fs::canonicalize(root.path())
            .expect("root")
            .join("shop.sqlite");
        make_database(&file);
        for suffix in ["-journal", "-wal", "-shm"] {
            fs::write(root.path().join(format!("shop.sqlite{suffix}")), suffix).expect("file");
        }
        // A copy takes the journal and log; SQLite rebuilds the log index.
        let copies = workspace
            .copy_in(&Location::ROOT, std::slice::from_ref(&file))
            .expect("copy");
        assert_eq!(copies.len(), 1);
        assert_eq!(
            with_companions(root.path(), "shop 2.sqlite"),
            [
                "shop 2.sqlite",
                "shop 2.sqlite-journal",
                "shop 2.sqlite-wal"
            ]
        );
        // Everything is trashed, so a later database of that name finds nothing of this one.
        let id = id_of(&mut workspace, &Location::ROOT, "shop.sqlite");
        let trashed = workspace.delete(&Location::ROOT, &id).expect("delete");
        assert!(with_companions(root.path(), "shop.sqlite").is_empty());
        assert_eq!(with_companions(bin.path(), "shop.sqlite").len(), 4);
        // Restored, as undo does, it is complete again.
        let landed = trashed.landed.expect("where it landed");
        workspace
            .restore(&landed, &trashed.kept, &file)
            .expect("restore");
        assert_eq!(
            with_companions(root.path(), "shop.sqlite"),
            [
                "shop.sqlite",
                "shop.sqlite-journal",
                "shop.sqlite-shm",
                "shop.sqlite-wal"
            ]
        );
        assert!(with_companions(bin.path(), "shop.sqlite").is_empty());
        assert_eq!(workspace.path_of(&id).expect("path"), file);
    }

    #[test]
    fn a_database_s_companion_files_are_hidden_files() {
        let (root, _metadata, mut workspace) = drive();
        make_database(&root.path().join("shop.sqlite"));
        for name in [
            "shop.sqlite-journal",
            "shop.sqlite-wal",
            "shop.sqlite-shm",
            "notes.txt-wal",
        ] {
            fs::write(root.path().join(name), b"x").expect("file");
        }
        let titles = |workspace: &mut Workspace| -> Vec<String> {
            workspace
                .all_contents(&Location::ROOT)
                .expect("contents")
                .into_iter()
                .map(|entry| entry.title)
                .filter(|title| title.contains("-") || title.starts_with("shop"))
                .collect()
        };
        // Beside a non-database, a companion-like name is an ordinary file.
        assert_eq!(titles(&mut workspace), ["notes.txt-wal", "shop.sqlite"]);
        workspace.set_hidden_shown(true);
        assert_eq!(
            titles(&mut workspace),
            [
                "notes.txt-wal",
                "shop.sqlite",
                "shop.sqlite-journal",
                "shop.sqlite-shm",
                "shop.sqlite-wal"
            ]
        );
    }

    #[test]
    fn one_entry_obeys_the_listing_and_follows_changes_before_a_refresh() {
        let (root, _metadata, mut workspace) = drive();
        let notes = root.path().join("notes.txt");
        let id = workspace.id_at(&notes).expect("notes");
        let hidden = workspace
            .id_at(&root.path().join(".hidden"))
            .expect("hidden");
        let other = workspace
            .location_at(&root.path().join("Northroom"))
            .expect("folder");
        assert!(workspace
            .entry_in(&other, &id)
            .expect("other folder")
            .is_none());
        assert!(workspace
            .entry_in(&Location::ROOT, &hidden)
            .expect("hidden")
            .is_none());
        workspace.set_hidden_shown(true);
        assert!(workspace
            .entry_in(&Location::ROOT, &hidden)
            .expect("shown")
            .is_some());

        fs::write(&notes, "updated").expect("write");
        let entry = workspace
            .entry_in(&Location::ROOT, &id)
            .expect("read")
            .expect("notes");
        assert_eq!(entry.size_bytes, Some(7));
        let moved = root.path().join("new.md");
        fs::rename(&notes, &moved).expect("rename");
        let entry = workspace
            .entry_in(&Location::ROOT, &id)
            .expect("read")
            .expect("page");
        assert_eq!(entry.kind, EntryKind::Page);
        assert_eq!(entry.title, "new");
        fs::remove_file(&moved).expect("remove");
        assert!(workspace
            .entry_in(&Location::ROOT, &id)
            .expect("gone")
            .is_none());
    }

    #[test]
    fn a_batch_of_saves_distinguishes_a_file_moved_to_a_hidden_name() {
        let (root, _metadata, mut workspace) = drive();
        let path = |name: &str| root.path().join(name);
        fs::write(path("a.txt"), "a").expect("first");
        let first = workspace.id_at(&path("a.txt")).expect("a");
        let notes = workspace.id_at(&path("notes.txt")).expect("notes");
        fs::write(path("staged"), "saved").expect("staged");
        fs::rename(path("notes.txt"), path(".backup")).expect("move aside");
        fs::write(path("notes.txt"), "other").expect("new notes");
        fs::rename(path("staged"), path("a.txt")).expect("save");
        let files = workspace.all_contents(&Location::ROOT).expect("list");
        let listed = |name: &str| &files.iter().find(|e| e.title == name).expect("file").id;
        assert_eq!(listed("a.txt"), &first);
        assert_ne!(listed("notes.txt"), &notes);
    }

    #[test]
    fn a_file_another_program_saved_over_keeps_its_id() {
        let (root, _metadata, mut workspace) = drive();
        let first = workspace.all_contents(&Location::ROOT).expect("contents");
        let id = |entries: &[Entry]| {
            let notes = entries.iter().find(|entry| entry.title == "notes.txt");
            notes.expect("notes").id.clone()
        };
        let before = id(&first);
        let path = root.path().join("notes.txt");
        let identity = |path: &Path| {
            let stat = fs::symlink_metadata(path).expect("stat");
            crate::drive::file_stat::identity(path, &stat)
        };
        let was = identity(&path);

        // Saved as editors and agents save: a new file written beside it, then put in its place.
        let staged = root.path().join("notes.txt.tmp");
        fs::write(&staged, b"saved again").expect("staged");
        fs::rename(&staged, &path).expect("replace");
        assert_ne!(identity(&path), was, "the save made a new file");

        // Asked for by its id before its folder is listed again, and after.
        let found = workspace.path_of(&before).expect("still known");
        assert_eq!(found.file_name(), path.file_name());
        let after = workspace.all_contents(&Location::ROOT).expect("contents");
        assert_eq!(id(&after), before);
        assert_eq!(after.len(), first.len());
    }

    #[test]
    fn keeps_ids_across_listings_and_restarts_and_renews_them_for_replaced_files() {
        let (root, metadata, mut workspace) = drive();
        let first = workspace.all_contents(&Location::ROOT).expect("contents");
        let again = workspace.all_contents(&Location::ROOT).expect("contents");
        assert_eq!(first[0].id, again[0].id);
        drop(workspace);

        let mut reopened = Workspace::open(root.path(), metadata.path()).expect("reopen");
        let after_restart = reopened.all_contents(&Location::ROOT).expect("contents");
        assert_eq!(first[0].id, after_restart[0].id);

        // Keep the old file's inode in use so the new file cannot be given the same one.
        fs::rename(
            root.path().join("notes.txt"),
            root.path().join("notes-old.txt"),
        )
        .expect("move away");
        fs::write(root.path().join("notes.txt"), b"other").expect("recreate");
        let replaced = reopened.all_contents(&Location::ROOT).expect("contents");
        let old = first
            .iter()
            .find(|entry| entry.title == "notes.txt")
            .expect("old");
        let new = replaced
            .iter()
            .find(|entry| entry.title == "notes.txt")
            .expect("new");
        assert_ne!(old.id, new.id);
    }

    #[test]
    fn walks_the_path_from_the_drive_down() {
        let (_root, _metadata, mut workspace) = drive();
        let top = workspace.all_contents(&Location::ROOT).expect("contents");
        let folder = top
            .iter()
            .find(|entry| entry.title == "Northroom")
            .expect("folder");
        let location = Location {
            folder_id: Some(folder.id.clone()),
        };
        let inner = workspace.all_contents(&location).expect("inner contents");
        let inner_location = Location {
            folder_id: Some(inner[0].id.clone()),
        };
        let crumbs = workspace.path(&inner_location).expect("path");
        let titles: Vec<&str> = crumbs.iter().map(|crumb| crumb.title.as_str()).collect();
        assert_eq!(titles.len(), 3);
        assert_eq!(&titles[1..], ["Northroom", "Inner"]);
        assert_eq!(crumbs[0].location, Location::ROOT);
        assert_eq!(crumbs[2].location, inner_location);
    }

    #[test]
    fn names_a_folder_by_its_own_name_and_the_drive_by_its_label() {
        let (root, _metadata, mut workspace) = drive();
        let top = workspace.all_contents(&Location::ROOT).expect("contents");
        let folder = top
            .iter()
            .find(|entry| entry.title == "Northroom")
            .expect("folder");
        let location = Location {
            folder_id: Some(folder.id.clone()),
        };
        let inner = workspace.all_contents(&location).expect("inner contents");
        let inner_location = Location {
            folder_id: Some(inner[0].id.clone()),
        };
        // Takes `&self`, so it cannot record folders.
        let label = workspace.root_label().to_owned();
        assert_eq!(
            workspace.folder_title(&Location::ROOT).expect("drive"),
            label
        );
        assert_eq!(
            workspace.folder_title(&location).expect("folder"),
            "Northroom"
        );
        assert_eq!(
            workspace.folder_title(&inner_location).expect("inner"),
            "Inner"
        );
        fs::remove_dir_all(root.path().join("Northroom")).expect("remove");
        assert!(workspace.folder_title(&inner_location).is_err());
    }

    fn id_of(workspace: &mut Workspace, location: &Location, title: &str) -> String {
        workspace
            .all_contents(location)
            .expect("contents")
            .into_iter()
            .find(|entry| entry.title == title)
            .unwrap_or_else(|| panic!("no {title}"))
            .id
    }

    #[test]
    fn creates_folders_and_numbers_new_files_instead_of_replacing() {
        let (root, _metadata, mut workspace) = drive();
        let folder = workspace
            .create_folder(&Location::ROOT, "Shots")
            .expect("create");
        assert!(root.path().join("Shots").is_dir());
        assert_eq!(id_of(&mut workspace, &Location::ROOT, "Shots"), folder);
        let taken = workspace
            .create_folder(&Location::ROOT, "Shots")
            .expect_err("taken");
        assert_eq!(
            taken.to_string(),
            "A file named “Shots” already exists",
            "agents and the log read English"
        );
        assert_eq!(taken.say("en"), "A file named “Shots” already exists");
        let path = workspace
            .create_folder(&Location::ROOT, "a/b")
            .expect_err("a path");
        assert_eq!(path.say("en"), "A filename cannot contain a path");
        assert!(workspace.create_folder(&Location::ROOT, "..").is_err());

        workspace
            .create_file(&Location::ROOT, "notes.txt", b"second")
            .expect("numbered");
        workspace
            .create_file(&Location::ROOT, "notes.txt", b"third")
            .expect("numbered again");
        assert_eq!(
            fs::read(root.path().join("notes.txt")).expect("first"),
            b"x"
        );
        assert_eq!(
            fs::read(root.path().join("notes 2.txt")).expect("second"),
            b"second"
        );
        assert_eq!(
            fs::read(root.path().join("notes 3.txt")).expect("third"),
            b"third"
        );
    }

    #[test]
    fn a_document_package_is_read_as_the_single_file_finder_shows() {
        let root = tempfile::tempdir().expect("root");
        let package = root.path().join("Letter.rtfd");
        std::fs::create_dir(&package).expect("package");
        std::fs::write(package.join("TXT.rtf"), b"{\\rtf1 A}").expect("its text");
        // A package the app draws shows as pages, on a Mac where it is a package.
        let drawn = if cfg!(target_os = "macos") {
            FileRead::Deck
        } else {
            FileRead::External
        };
        assert_eq!(read_file(&package), drawn);
        assert!(
            is_package(&package, "rtfd") == cfg!(target_os = "macos"),
            "a package only on a Mac"
        );
        // A plain folder with a package name but no package contents stays a folder.
        let keys = root.path().join("deploy.key");
        std::fs::create_dir(&keys).expect("folder");
        std::fs::write(keys.join("server.pem"), b"pem").expect("a key");
        assert!(!is_package(&keys, "key"));
    }

    #[test]
    fn a_file_is_read_as_what_its_name_and_bytes_make_it() {
        let root = tempfile::tempdir().expect("root");
        let write = |name: &str, bytes: &[u8]| {
            fs::write(root.path().join(name), bytes).expect("write");
            root.path().join(name)
        };
        assert_eq!(
            read_text_file(&write("notes.txt", b"plain text\n")).as_deref(),
            Some("plain text\n")
        );
        assert_eq!(
            read_text_file(&write("Makefile", b"all:\n")).as_deref(),
            Some("all:\n")
        );
        assert_eq!(
            read_text_file(&write("empty.log", b"")).as_deref(),
            Some("")
        );
        assert_eq!(read_text_file(&write("binary.dat", b"a\0b")), None);
        assert_eq!(
            read_text_file(&write("latin.txt", &[0xe9, 0x74, 0xe9])),
            None
        );
        assert_eq!(read_text_file(&write("scene.glb", b"glTF")), None);
        assert_eq!(read_text_file(&write("book.XLSX", b"text")), None);
        assert_eq!(
            media_of_extension("ts"),
            None,
            "TypeScript, not a transport stream"
        );
        assert_eq!(media_of_extension("m2ts"), Some(Media::Video));
        assert_eq!(media_of_extension("opus"), Some(Media::Audio));
        // A still is a picture where the platform decodes it: HEIC on a Mac, on Windows with
        // the HEIF and HEVC extensions, never on Linux.
        let heic = if decodes_still("heic") {
            EntryKind::Image
        } else {
            EntryKind::File
        };
        assert_eq!(decodes_still("heic"), phone_still_decodes_here("heic"));
        assert_eq!(media_kind(Path::new("photo.HEIC")), heic);
        assert_eq!(media_kind(Path::new("scan.tiff")), EntryKind::Image);
        assert_eq!(media_kind(Path::new("icon.bmp")), EntryKind::Image);
        assert!(!reads_picture_size("svg"), "SVG has no size in pixels");
        assert!(reads_picture_size("tif"));
        assert_eq!(media_kind(Path::new("scene.glb")), EntryKind::File);
        // JPEG XL is a picture where the system decodes it: every Mac the app runs on.
        if cfg!(target_os = "macos") {
            assert_eq!(media_kind(Path::new("scan.JXL")), EntryKind::Image);
        }
        if cfg!(target_os = "linux") {
            assert_eq!(media_kind(Path::new("scan.jxl")), EntryKind::File);
        }
        assert_eq!(
            read_text_file(&write(
                "big.txt",
                &vec![b'a'; TEXT_PREVIEW_MAX_BYTES as usize + 1]
            )),
            None
        );
        assert!(read_text_file(&write(
            "full.txt",
            &vec![b'a'; TEXT_PREVIEW_MAX_BYTES as usize]
        ))
        .is_some());
        assert_eq!(read_text_file(root.path()), None);
        // A PDF or a picture is never text, however plain its bytes.
        assert_eq!(
            read_file(&write("Brief.pdf", b"%PDF-1.4\nBT (A page) Tj ET\n%%EOF\n")),
            FileRead::Deck
        );
        assert_eq!(read_text_file(&root.path().join("Brief.pdf")), None);
        assert_eq!(
            read_file(&write("vector.SVG", b"<svg/>")),
            FileRead::Media(Media::Image)
        );
        assert_eq!(
            read_file(&write("scene.glb", b"glTF")),
            FileRead::Media(Media::Model)
        );
        assert_eq!(read_file(&write("book.xlsx", b"text")), FileRead::Workbook);
        assert_eq!(read_file(&write("book.ods", b"text")), FileRead::Workbook);
        assert_eq!(read_file(&write("Pitch.PPTX", b"text")), FileRead::Deck);
        // A model is never read as text, however plain its bytes.
        assert_eq!(
            read_file(&write("Scene.abc", b"text")),
            FileRead::Media(Media::Model)
        );
        assert_eq!(read_text_file(&root.path().join("Scene.abc")), None);
        assert_eq!(
            read_file(&write("Bag.obj", b"v 0 0 0")),
            FileRead::Media(Media::Model)
        );
        // A glTF model written as text is a model, its text shown by Show Source.
        assert_eq!(
            read_file(&write("Lamp.gltf", br#"{"asset":{"version":"2.0"}}"#)),
            FileRead::Media(Media::Model)
        );
        // A Keynote file is a zip; a private key with the same extension is text.
        assert_eq!(
            read_file(&write("Pitch.key", b"PK\x03\x04")),
            FileRead::Deck
        );
        assert_eq!(
            read_file(&write("deploy.key", b"-----BEGIN KEY-----")),
            FileRead::Text("-----BEGIN KEY-----".to_owned())
        );
        assert_eq!(
            read_file(&write("Card.html", b"<h1>A</h1>")),
            FileRead::Html
        );
        assert_eq!(
            read_text_file(&root.path().join("Card.html")).as_deref(),
            Some("<h1>A</h1>"),
            "opened as its source"
        );
        assert_eq!(
            read_file(&write("types.ts", b"let a = 1;")),
            FileRead::Text("let a = 1;".to_owned())
        );
        // An iPhone photo is a picture where the platform decodes it, else external.
        assert_eq!(
            read_file(&write("photo.heic", b"ftyp\0")),
            if phone_still_decodes_here("heic") {
                FileRead::Media(Media::Image)
            } else {
                FileRead::External
            }
        );
        assert_eq!(read_file(&write("scenes.html", b"<p>")), FileRead::Html);
    }

    #[test]
    fn an_html_page_runs_live_whatever_its_size_or_encoding() {
        let root = tempfile::tempdir().expect("root");
        let write = |name: &str, bytes: &[u8]| {
            let path = root.path().join(name);
            fs::write(&path, bytes).expect("write");
            path
        };
        // A plan with its screenshots inline is well over the text limit.
        let mut large = b"<!doctype html><p>".to_vec();
        large.resize(TEXT_PREVIEW_MAX_BYTES as usize * 2, b'a');
        let large = write("Plan.html", &large);
        assert_eq!(read_file(&large), FileRead::Html);
        assert!(!read_file(&large).shows_system_thumbnail());
        assert_eq!(
            read_text_file(&large),
            None,
            "too large for the text view, so not shown as text"
        );
        assert_eq!(read_raw_text(&large), None);
        // The web view decodes what the page says it is written in.
        let latin = write("Latin.HTM", b"<meta charset=\"windows-1252\"><p>caf\xE9");
        assert_eq!(read_file(&latin), FileRead::Html);
        assert_eq!(read_text_file(&latin), None, "not UTF-8");
        let wide = write("Wide.html", b"\xFF\xFE<\0p\0>\0");
        assert_eq!(read_file(&wide), FileRead::Html);
    }

    #[test]
    fn text_too_large_to_read_whole_is_read_a_piece_at_a_time_and_anything_else_is_not() {
        let root = tempfile::tempdir().expect("root");
        let write = |name: &str, bytes: &[u8]| {
            let path = root.path().join(name);
            fs::write(&path, bytes).expect("write");
            path
        };
        let size = TEXT_PREVIEW_MAX_BYTES as usize + 1;
        let log = write("run.log", &vec![b'a'; size]);
        assert_eq!(read_file(&log), FileRead::Long);
        assert!(!read_file(&log).shows_system_thumbnail());
        assert_eq!(read_text_file(&log), None, "nothing holds its whole text");
        // Whatever it is written in, so long as it is written.
        assert!(is_long_text(&write("latin.csv", &vec![0xE9; size])));
        // One byte less is read whole, as it always was.
        let whole = write("whole.log", &vec![b'a'; size - 1]);
        assert!(matches!(read_file(&whole), FileRead::Text(_)));
        assert!(!is_long_text(&whole));
        // A file that is not text has a NUL at its start, in its middle or at its end.
        for at in [0, size / 2 + 100, size - 1] {
            let mut bytes = vec![b'a'; size];
            bytes[at] = 0;
            let other = write("other.bin", &bytes);
            assert_eq!(read_file(&other), FileRead::External, "a NUL at {at}");
        }
        // What a file is by its name is not asked again: a film of that size is a film.
        let film = write("film.mov", &vec![b'a'; size]);
        assert!(matches!(read_file(&film), FileRead::Media(_)));
        assert!(!is_long_text(root.path()));
    }

    #[test]
    fn renaming_keeps_the_kind_and_the_id_and_refuses_a_taken_name() {
        let (root, _metadata, mut workspace) = drive();
        let page = id_of(&mut workspace, &Location::ROOT, "AGENTS");
        workspace
            .rename(&Location::ROOT, &page, "Rules")
            .expect("rename");
        assert!(root.path().join("Rules.md").exists());
        assert_eq!(id_of(&mut workspace, &Location::ROOT, "Rules"), page);

        let text = id_of(&mut workspace, &Location::ROOT, "notes.txt");
        assert!(workspace
            .rename(&Location::ROOT, &text, "clip.MP4")
            .is_err());
        assert!(root.path().join("notes.txt").exists());
    }

    #[test]
    fn moving_a_folder_keeps_the_ids_of_what_it_holds() {
        let (root, _metadata, mut workspace) = drive();
        let folder = id_of(&mut workspace, &Location::ROOT, "Northroom");
        let folder_location = Location {
            folder_id: Some(folder.clone()),
        };
        let inner = id_of(&mut workspace, &folder_location, "Inner");
        let destination = workspace
            .create_folder(&Location::ROOT, "Archive")
            .expect("create");
        let destination_location = Location {
            folder_id: Some(destination),
        };

        workspace
            .move_items(
                &Location::ROOT,
                std::slice::from_ref(&folder),
                &destination_location,
            )
            .expect("move");
        assert!(root
            .path()
            .join("Archive")
            .join("Northroom")
            .join("Inner")
            .is_dir());
        assert_eq!(
            id_of(&mut workspace, &destination_location, "Northroom"),
            folder
        );
        assert_eq!(id_of(&mut workspace, &folder_location, "Inner"), inner);

        // A folder cannot move inside itself, and a file must be where the caller says it is.
        let inner_location = Location {
            folder_id: Some(inner),
        };
        assert!(workspace
            .move_items(
                &destination_location,
                std::slice::from_ref(&folder),
                &inner_location
            )
            .is_err());
        assert!(workspace
            .move_items(&Location::ROOT, &[folder], &destination_location)
            .is_err());
    }

    #[test]
    fn writing_a_text_file_keeps_its_id() {
        let (root, _metadata, mut workspace) = drive();
        let page = id_of(&mut workspace, &Location::ROOT, "AGENTS");
        workspace.write_text(&page, "# New words\n").expect("write");
        assert_eq!(
            fs::read_to_string(root.path().join("AGENTS.md")).expect("read"),
            "# New words\n"
        );
        assert_eq!(id_of(&mut workspace, &Location::ROOT, "AGENTS"), page);
        assert!(workspace.path_of(&page).is_ok());
    }

    #[test]
    fn deleting_goes_through_the_trash_and_forgets_the_file() {
        let (root, _metadata, mut workspace) = drive();
        let text = id_of(&mut workspace, &Location::ROOT, "notes.txt");
        assert!(
            workspace.delete(&Location::ROOT, &text).is_err(),
            "no trash, no delete"
        );
        assert!(root.path().join("notes.txt").exists());

        let bin = tempfile::tempdir().expect("bin");
        workspace.set_trash(trash_into(bin.path().to_path_buf()));
        let trashed = workspace.delete(&Location::ROOT, &text).expect("delete");
        assert!(!root.path().join("notes.txt").exists());
        assert_eq!(trashed.landed, Some(bin.path().join("notes.txt")));
        assert!(workspace.path_of(&text).is_err());
    }

    #[test]
    fn a_file_put_back_from_the_trash_keeps_its_id_and_those_of_what_it_holds() {
        let (_root, _metadata, mut workspace) = drive();
        let bin = tempfile::tempdir().expect("bin");
        workspace.set_trash(trash_into(bin.path().to_path_buf()));
        let folder = id_of(&mut workspace, &Location::ROOT, "Northroom");
        let inner = id_of(
            &mut workspace,
            &Location {
                folder_id: Some(folder.clone()),
            },
            "Inner",
        );
        let path = workspace.root().join("Northroom");
        let trashed = workspace.trash_path(&path).expect("trash");
        let landed = trashed.landed.clone().expect("the check's trash says");
        assert!(workspace.path_of(&inner).is_err());
        workspace
            .restore(&landed, &trashed.kept, &path)
            .expect("restore");
        assert_eq!(workspace.path_of(&folder).expect("folder"), path);
        assert_eq!(
            workspace.path_of(&inner).expect("inner"),
            path.join("Inner")
        );
        let entries = workspace.all_contents(&Location::ROOT).expect("contents");
        assert!(entries.iter().any(|entry| entry.id == folder));
        // A destination taken since is refused, and nothing moves.
        let again = workspace.trash_path(&path).expect("trash again");
        fs::create_dir(&path).expect("taken");
        assert!(workspace
            .restore(again.landed.as_deref().expect("landed"), &again.kept, &path)
            .is_err());
        assert!(again.landed.expect("landed").exists());
    }

    /// A folder outside the drive holding `Album/`: a file, a folder with a file, and a link.
    fn album() -> tempfile::TempDir {
        let outside = tempfile::tempdir().expect("outside");
        let album = outside.path().join("Album");
        fs::create_dir_all(album.join("Inner")).expect("album");
        fs::write(album.join("a.txt"), b"a").expect("a");
        fs::write(album.join("Inner").join("b.txt"), b"b").expect("b");
        #[cfg(unix)]
        std::os::unix::fs::symlink("a.txt", album.join("link")).expect("link");
        outside
    }

    #[test]
    fn copies_files_and_whole_folders_in_numbered_never_replacing() {
        let (root, _metadata, mut workspace) = drive();
        let outside = album();
        let album_path = outside.path().join("Album");
        fs::write(outside.path().join("notes.txt"), b"new").expect("notes");
        let ids = workspace
            .copy_in(
                &Location::ROOT,
                &[album_path.clone(), outside.path().join("notes.txt")],
            )
            .expect("copy");
        assert_eq!(ids.len(), 2);
        let copied = workspace.root().join("Album");
        assert_eq!(workspace.path_of(&ids[0]).expect("album"), copied);
        assert_eq!(fs::read(copied.join("a.txt")).expect("a"), b"a");
        assert_eq!(fs::read(copied.join("Inner/b.txt")).expect("b"), b"b");
        #[cfg(unix)]
        assert_eq!(
            fs::read_link(copied.join("link")).expect("a link stays a link"),
            Path::new("a.txt")
        );
        // "notes.txt" was taken, so the copy is numbered and the original kept.
        assert_eq!(fs::read(root.path().join("notes.txt")).expect("old"), b"x");
        assert_eq!(
            fs::read(root.path().join("notes 2.txt")).expect("numbered"),
            b"new"
        );
        assert_eq!(
            workspace.path_of(&ids[1]).expect("notes"),
            workspace.root().join("notes 2.txt")
        );
        // A folder copied again is numbered too, before any extension.
        workspace
            .copy_in(
                &Location::ROOT,
                &[album_path, root.path().join("Cut.timeline")],
            )
            .expect("again");
        assert!(root.path().join("Album 2/Inner/b.txt").exists());
        assert!(root.path().join("Cut 2.timeline").is_dir());
    }

    #[test]
    fn a_copy_in_another_computer_s_drive_is_left_to_that_computer() {
        let (root, _metadata, mut workspace) = drive();
        let asked: std::sync::Arc<std::sync::Mutex<Vec<(PathBuf, PathBuf)>>> = Default::default();
        let asks = std::sync::Arc::clone(&asked);
        workspace.set_copies(Box::new(move |from, to| {
            // Something that stands for it is here until that computer has copied it.
            fs::File::create_new(to)?;
            asks.lock()
                .expect("asked")
                .push((from.to_owned(), to.to_owned()));
            Ok(())
        }));
        let base = fs::canonicalize(root.path()).expect("base");
        let notes = base.join("notes.txt");
        workspace
            .copy_in(&Location::ROOT, std::slice::from_ref(&notes))
            .expect("copied there");
        let to = base.join("notes 2.txt");
        assert_eq!(*asked.lock().expect("asked"), [(notes.clone(), to.clone())]);
        assert_eq!(fs::read(&to).expect("a stand-in"), b"", "nothing is copied");

        // One from this computer is copied into the folder here, and sent from there.
        let to = base.join("notes 3.txt");
        let outside = tempfile::tempdir().expect("outside");
        fs::write(outside.path().join("notes.txt"), b"mine").expect("file");
        workspace
            .copy_in(&Location::ROOT, &[outside.path().join("notes.txt")])
            .expect("copied");
        assert_eq!(fs::read(&to).expect("copy"), b"mine");
        assert_eq!(asked.lock().expect("asked").len(), 1);
    }

    #[test]
    fn a_copy_asked_for_by_name_takes_the_next_free_one_and_a_whole_folder() {
        let (root, _metadata, mut workspace) = drive();
        let base = fs::canonicalize(root.path()).expect("base");
        fs::write(base.join("Northroom/Inner/a.txt"), b"a").expect("file");
        let (from, to) = (base.join("Northroom"), base.join("Northroom 2"));
        workspace.copy_path(&from, &to).expect("copied");
        workspace.copy_path(&from, &to).expect("again");
        for name in ["Northroom 2", "Northroom 2 2"] {
            let copy = base.join(name).join("Inner/a.txt");
            assert_eq!(fs::read(copy).expect(name), b"a");
        }
        assert!(workspace.copy_path(&from, &from.join("Inner/in")).is_err());
        assert!(workspace
            .copy_path(&from, Path::new("/tmp/elsewhere"))
            .is_err());
    }

    #[test]
    fn copies_from_inside_the_drive_and_never_a_folder_into_itself() {
        let (root, _metadata, mut workspace) = drive();
        let folder = id_of(&mut workspace, &Location::ROOT, "Northroom");
        let northroom = Location {
            folder_id: Some(folder.clone()),
        };
        let inner = Location {
            folder_id: Some(id_of(&mut workspace, &northroom, "Inner")),
        };
        workspace
            .copy_in(&northroom, &[root.path().join("notes.txt")])
            .expect("into a folder");
        assert!(root.path().join("Northroom/notes.txt").exists());
        assert!(root.path().join("notes.txt").exists(), "a copy, not a move");

        let source = root.path().join("Northroom");
        for (into, what) in [(&northroom, "itself"), (&inner, "a folder inside it")] {
            let refused = workspace
                .copy_in(into, &[root.path().join("notes.txt"), source.clone()])
                .expect_err(what);
            assert_eq!(
                refused.to_string(),
                "“Northroom” can’t be copied into itself"
            );
        }
        assert!(
            !root.path().join("Northroom/notes 2.txt").exists(),
            "nothing is copied before every source is checked"
        );
        // Beside itself, as Duplicate does, it is numbered.
        workspace
            .copy_in(&Location::ROOT, &[source])
            .expect("beside itself");
        assert!(root.path().join("Northroom 2/Inner").is_dir());
    }

    #[test]
    fn refuses_a_file_as_a_folder_and_lists_long_folders_whole() {
        let (root, _metadata, mut workspace) = drive();
        let top = workspace.all_contents(&Location::ROOT).expect("contents");
        let page = top
            .iter()
            .find(|entry| entry.kind == EntryKind::Page)
            .expect("page");
        assert!(workspace
            .all_contents(&Location {
                folder_id: Some(page.id.clone())
            })
            .is_err());

        let many = root.path().join("Northroom").join("Inner");
        let count = 405;
        for index in 0..count {
            fs::write(many.join(format!("file-{index:04}.txt")), b"x").expect("file");
        }
        let folder = top
            .iter()
            .find(|entry| entry.title == "Northroom")
            .expect("folder");
        let inner = workspace
            .all_contents(&Location {
                folder_id: Some(folder.id.clone()),
            })
            .expect("inner");
        let inner_location = Location {
            folder_id: Some(inner[0].id.clone()),
        };
        let listed = workspace.all_contents(&inner_location).expect("all");
        assert_eq!(listed.len(), count);
        assert!(listed
            .windows(2)
            .all(|pair| compare_names(&pair[0].title, &pair[1].title).is_lt()));
    }

    /// The order Finder gives these names (`localizedStandardCompare`, macOS 27, en_US).
    const FINDER_ORDER: [&str; 42] = [
        "_notes",
        "(draft)",
        "😀 faces",
        "1",
        "01",
        "2",
        "10",
        "apple",
        "Apple",
        "Banana",
        "eclair",
        "Éclair",
        "école",
        "File 1",
        "file 2",
        "file 02",
        "file 10",
        "IMG_42",
        "IMG_0042",
        "img_43",
        "naive",
        "naïve",
        "resume",
        "Résumé",
        "Screenshot 2026-12-19 at 9.59.59",
        "Screenshot 2026-12-19 at 10.02.03",
        "Space 1",
        "Space 01",
        "Space 2",
        "Space 10",
        "Unicode",
        "Ünïcödé Café",
        "v1.2.3",
        "v1.9.9",
        "v1.10.0",
        "x",
        "zebra",
        "Zurich",
        "Zürich",
        "Ελληνικά",
        "Русский",
        "日本語",
    ];

    #[test]
    fn names_sort_as_finder_sorts_them() {
        let mut shuffled = FINDER_ORDER.to_vec();
        shuffled.reverse();
        shuffled.swap(3, 30);
        let mut compared = shuffled.clone();
        compared.sort_by(|left, right| compare_names(left, right));
        assert_eq!(compared, FINDER_ORDER);
        let mut keyed = shuffled;
        keyed.sort_by_cached_key(|name| name_key(name));
        assert_eq!(keyed, FINDER_ORDER, "the keys sort as the comparison does");
        let zeros = ["IMG_0042", "00", "0", ""].map(leading_zeros);
        assert_eq!(zeros, [2, 1, 0, 0]);
        assert_eq!(leading_zeros("v01.002 and 10"), 3);
    }

    #[test]
    fn a_folder_lists_numbers_as_numbers_and_ignores_case() {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        for name in [
            "file 10.txt",
            "file 2.txt",
            "Zebra.md",
            "apple.md",
            "Banana",
        ] {
            fs::write(root.path().join(name), b"x").expect("file");
        }
        let mut workspace = Workspace::open(root.path(), metadata.path()).expect("open");
        let listed: Vec<String> = workspace
            .all_contents(&Location::ROOT)
            .expect("contents")
            .into_iter()
            .map(|entry| entry.title)
            .collect();
        assert_eq!(
            listed,
            ["apple", "Banana", "file 2.txt", "file 10.txt", "Zebra"]
        );
    }
}
