//! The app's own tools, as the agent of a conversation calls them (ADR-0030): the bridge asks
//! for each through the session's terminal (`northroom_bridge::desk`), and is answered with an
//! order. A file is opened in a tab that waits (`Opening::Behind`); a widget to look at is left
//! for the shell to draw (`take_looks`); and Home's widgets are changed as its menu and a
//! drag change them, and told as they then are. The settings file is the agent's to edit
//! (ADR-0014), and it is told where that is and how it is read.
//!
//! Only a session whose agent the app's bridge runs here is listened to: any program can write
//! the same words to its terminal.
//!
//! What is said here is for the agent to read, and it is not the interface's: it is English.

use crate::columns::{Arrangement, Columns, Opening, WidgetAction};
use crate::terminal::Terminal;
use crate::window::widgets::{Background, Cells, ACROSS, DOWN, LEAST, PAGES};
use crate::Relock;
use northroom_bridge::order::Order;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How old a request may be: the bridge waits no longer than this for its answer
/// (`northroom_bridge::tools`), so one done later would be done with nobody told.
const FRESH: Duration = Duration::from_secs(30);

/// The most of a page's errors the agent is told of, and the most of each: a page can throw
/// words without end, and what is told goes through the session's terminal.
const ERRORS_MOST: usize = 5;
const ERROR_MOST_CHARS: usize = 500;

const OUTSIDE: &str = "There is no such file in the folder the person has open in Northroom.";
const NOT_SHOWN: &str = "Northroom can't show that kind of file.";
const NOT_A_PAGE: &str =
    "A widget is one HTML file in the folder the person has open in Northroom, \
    and there is none there.";
const FULL: &str =
    "Every page of Home has eight widgets, the most there can be. Ask the person which \
    to take out, then use unpin_widget. Pinned now: ";
const TOO_LONG: &str =
    "That background is too long to keep. Name a picture's file in place of writing it out.";
const NOT_PINNED: &str = "That is not pinned.";
const NONE_PINNED: &str = "No widget is pinned.";
const NOT_SO: &str =
    "They can't be arranged so: each has to be pinned, all of it on the grid, no smaller than the \
    least, and over no other. Nothing was changed. Pinned now: ";
const INTERRUPTED: &str =
    "Northroom closed while it did this, so it may be done already. See how things are, and ask \
    again only if it is not.";
const NO_ROOM: &str = "It is pinned, but there is no room for it there. Pinned now: ";

/// What the bridge asks, as it writes it (`northroom_bridge::desk`).
#[derive(Deserialize)]
struct Asked {
    request: u64,
    at: u64,
    #[serde(flatten)]
    does: Does,
}

#[derive(Debug, Deserialize, PartialEq)]
#[serde(tag = "tool", content = "with", rename_all = "snake_case")]
enum Does {
    OpenFile { path: PathBuf },
    SeeWidget { path: PathBuf },
    PinWidget { path: PathBuf, place: Option<Cells> },
    UnpinWidget { path: PathBuf },
    PutWidgetBack { path: PathBuf, at: Option<String> },
    ArrangeWidgets(Arrange),
    SettingsGuide {},
}

#[derive(Debug, Default, Deserialize, PartialEq)]
struct Arrange {
    #[serde(default)]
    widgets: Vec<Placed>,
    space: Option<u16>,
    hidden: Option<bool>,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Placed {
    path: PathBuf,
    place: Option<Cells>,
    background: Option<String>,
}

/// A widget an agent asks to see, for the shell to draw and `answer`.
pub struct Look {
    pub path: PathBuf,
    /// What it stands on, when it is pinned.
    pub background: Background,
    request: u64,
    by: Asker,
}

/// The bridge that asked, by the terminal it runs in and its process there. An answer is typed
/// into that terminal, so there is none once the bridge is gone: the shell would run it, and
/// what the person has at its prompt.
struct Asker {
    terminal: Terminal,
    bridge: Option<i32>,
}

impl Asker {
    fn hears(&self) -> bool {
        self.terminal.bridged() && self.terminal.bridge() == self.bridge
    }
}

/// The sizes a widget is drawn at for an agent to see, across and down in points, and what each
/// is of those the person can give it.
pub const SEEN_AT: [(u32, u32, &str); 3] =
    [(180, 140, "small"), (340, 300, "usual"), (700, 300, "wide")];

/// How one that reads files or databases is drawn once more: as somebody has it who was just given
/// it, or the person has it once one of those is gone.
pub const SEEN_ALONE: (u32, u32, &str) = (
    340,
    300,
    "usual, with none of the files and databases it reads",
);

/// How a widget looks at one size.
pub struct Seen {
    /// Its size in points, and when a widget has it.
    pub width: u32,
    pub height: u32,
    pub when: &'static str,
    /// How much of the page is out of sight, in points: below its foot and past its side.
    pub below: u32,
    pub beside: u32,
    /// The picture, as a PNG file holds it.
    pub png: Vec<u8>,
}

/// The folder of the pictures' files, among the bridge's, which are the person's own, and how long
/// one is left there.
const PICTURES: &str = "pictures";
const LEFT: Duration = Duration::from_secs(120);

/// The folder that says which changes were begun (`begins`), each in an empty file left for as
/// long, which is longer than a request is `FRESH`.
const BEGUN: &str = "begun";

static LOOKS: Mutex<Vec<Look>> = Mutex::new(Vec::new());

/// The widgets agents asked to see since this was last asked, for the shell to draw.
pub fn take_looks() -> Vec<Look> {
    std::mem::take(&mut *LOOKS.relock())
}

impl Look {
    /// Answers with how the widget looks and the `errors` its scripts reported, or why it
    /// could not be drawn. The pictures are written on a thread of their own.
    pub fn answer(self, drew: Result<(Vec<Seen>, Vec<String>), String>) {
        std::thread::spawn(move || {
            let pictures = crate::paths::get().bridge().join(PICTURES);
            let done =
                drew.and_then(|(seen, errors)| told(&pictures, &seen, &errors, self.request));
            reply(&self.by, self.request, done);
        });
    }
}

/// `seen` as the bridge is told of it: each picture in a file of its own, which the program
/// the agent asked removes as it reads it (`northroom_bridge::tools`).
fn told(folder: &Path, seen: &[Seen], errors: &[String], request: u64) -> Result<Value, String> {
    let refused = |why: std::io::Error| format!("The picture could not be kept: {why}");
    std::fs::create_dir_all(folder).map_err(refused)?;
    tidy(folder, LEFT);
    let stamp = format!("{}-{request}", since_1970().as_micros());
    let mut pictures = Vec::with_capacity(seen.len());
    for (index, one) in seen.iter().enumerate() {
        let file = folder.join(format!("{stamp}-{index}.png"));
        keep(&file, &one.png).map_err(refused)?;
        pictures.push(json!({
            "file": file.to_string_lossy(),
            "width": one.width,
            "height": one.height,
            "when": one.when,
            "below": one.below,
            "beside": one.beside,
        }));
    }
    let errors = errors.iter().take(ERRORS_MOST);
    let errors: Vec<_> = errors
        .map(|error| crate::sessions::shortened(error, ERROR_MOST_CHARS))
        .collect();
    Ok(json!({ "pictures": pictures, "errors": errors }))
}

/// Writes `picture` to the new `file`, which only the person can read: it shows their own data.
fn keep(file: &Path, picture: &[u8]) -> std::io::Result<()> {
    let mut made = std::fs::File::options();
    made.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut made, 0o600);
    std::io::Write::write_all(&mut made.open(file)?, picture)
}

/// Removes the pictures in `folder` made longer than `left` ago: a program that ended first never
/// took them, or the disk was full before one was whole.
fn tidy(folder: &Path, left: Duration) {
    for found in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let made = found.metadata().and_then(|about| about.modified()).ok();
        if made.is_some_and(|made| made.elapsed().is_ok_and(|age| age >= left)) {
            let _ = std::fs::remove_file(found.path());
        }
    }
}

/// Whether the change `name` was not begun before, which is written in `folder` before it is
/// made: the app may close after it and before the bridge heard, and is asked again when it is
/// opened. One that cannot be written down is made.
fn begins(folder: &Path, name: &str) -> bool {
    let made = std::fs::create_dir_all(folder).and_then(|()| {
        tidy(folder, LEFT);
        std::fs::File::create_new(folder.join(name))
    });
    match made {
        Ok(_) => true,
        Err(why) if why.kind() == std::io::ErrorKind::AlreadyExists => false,
        Err(why) => {
            eprintln!("an agent's request was not written down: {why}");
            true
        }
    }
}

fn since_1970() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

/// The bridge that runs in `terminal` asks for each of `tools`. Done apart from the thread
/// that reads the terminal, which must not wait for the window's tabs.
pub(crate) fn asked(terminal: Terminal, tools: Vec<String>) {
    if !terminal.runs_here() || !terminal.bridged() {
        return;
    }
    let bridge = terminal.bridge();
    let by = Asker { terminal, bridge };
    std::thread::spawn(move || {
        for tool in tools {
            does(&by, &tool);
        }
    });
}

fn does(by: &Asker, tool: &str) {
    let Some(Asked { request, at, does }) = read(tool, since_1970()) else {
        return;
    };
    let begun = crate::paths::get().bridge().join(BEGUN);
    // What changes nothing can be done again.
    let once = !matches!(does, Does::SeeWidget { .. } | Does::SettingsGuide {});
    if once
        && !begins(
            &begun,
            &format!("{at}-{request}-{}", by.bridge.unwrap_or(0)),
        )
    {
        return reply(by, request, Err(INTERRUPTED.to_owned()));
    }
    let done = match does {
        Does::OpenFile { path } => in_drive(|columns| open(columns, &path)),
        Does::PinWidget { path, place } => {
            let asker = crate::ffi::session_in(&by.terminal);
            in_drive(|columns| pin_first(columns, &path, place, asker.as_deref()))
        }
        Does::UnpinWidget { path } => in_drive(|columns| unpin(columns, &path)),
        Does::PutWidgetBack { path, at } => {
            in_drive(|columns| put_back(columns, &path, at.as_deref()))
        }
        Does::ArrangeWidgets(to) => in_drive(|columns| arrange(columns, to)),
        Does::SettingsGuide {} => return reply(by, request, Ok(settings_now())),
        Does::SeeWidget { path } => match in_drive(|columns| seen_at(columns, &path)) {
            Ok(path) => {
                let background = in_drive(|columns| {
                    let mut pins = columns.widgets().iter();
                    let pin = pins.find(|page| page.path == path);
                    Ok(pin.map(|page| page.background.clone()))
                });
                LOOKS.relock().push(Look {
                    path,
                    background: background.ok().flatten().unwrap_or_default(),
                    request,
                    by: Asker {
                        terminal: by.terminal.same(),
                        bridge: by.bridge,
                    },
                });
                return crate::notify_changed();
            }
            Err(why) => Err(why),
        },
    };
    crate::notify_changed();
    reply(by, request, done);
}

/// Where the settings file is, what is wrong with it, and what an agent can't know from it: the
/// themes there are and the keys each command has now.
fn settings_now() -> Value {
    let file = crate::paths::get().settings_file;
    let language = crate::ffi::interface_language();
    // Read now: the watch on the file may not have told of the agent's own change yet.
    let read = crate::menus::ffi::load_shortcuts(&file);
    if read == Ok(true) {
        crate::notify_changed();
    }
    let (keys, mut problems) = crate::menus::ffi::shortcuts_now();
    problems.extend(read.err());
    let skins = crate::skin::folder_beside(&file);
    let themes: Vec<String> = crate::skin::list(skins.as_deref(), language)
        .into_iter()
        .map(|skin| skin.id)
        .collect();
    json!({
        "file": northroom_bridge::plain(&file).to_string_lossy(),
        "problems": problems,
        "keys": keys,
        "themes": themes,
    })
}

/// Runs `action` on this computer's drive, which its agents work in, whichever computer's the
/// window shows; or says that none is open.
fn in_drive<T>(action: impl FnOnce(&mut Columns) -> Result<T, String>) -> Result<T, String> {
    crate::places::with_own(action)
        .unwrap_or_else(|| Err("No folder is open in Northroom.".to_owned()))
}

/// What `tool` asks at `now`. `None` for one that does not read as a request, or is old.
fn read(tool: &str, now: Duration) -> Option<Asked> {
    let asked: Asked = serde_json::from_str(tool).ok()?;
    // One from a time to come was not written by a bridge: it would never be old.
    let age = now.abs_diff(Duration::from_millis(asked.at));
    (age <= FRESH).then_some(asked)
}

/// The number the bridge gave the request `tool`, as it is written.
pub(crate) fn request_of(tool: &str) -> Option<String> {
    let asks: Value = serde_json::from_str(tool).ok()?;
    asks["request"].as_u64().map(|request| request.to_string())
}

fn reply(to: &Asker, request: u64, done: Result<Value, String>) {
    if !to.hears() {
        return;
    }
    let done = done.unwrap_or_else(|why| json!({ "wrong": why }));
    to.terminal.order(&Order::Done { request, done });
}

/// Opens the file at `path` in a tab beside the one in use, marked until the person goes to it.
fn open(columns: &mut Columns, path: &Path) -> Result<Value, String> {
    let outside = |_| OUTSIDE.to_owned();
    let id = columns.workspace().id_at(path).map_err(outside)?;
    // What was found is opened: a link to it can have a name that says less.
    let path = columns.workspace().path_of(&id).map_err(outside)?;
    columns
        .open_from_outside(&path, Opening::Behind)
        .map_err(outside)?;
    match columns.shows(&path) {
        true => {
            crate::places::note_opened(&path);
            Ok(json!({}))
        }
        false => Err(NOT_SHOWN.to_owned()),
    }
}

/// The page at `path` by its id, and what can be done with it as a widget.
fn page(columns: &mut Columns, path: &Path) -> Result<(String, WidgetAction), String> {
    let id = columns.workspace().id_at(path).ok();
    id.and_then(|id| columns.widget_action(&id).map(|action| (id, action)))
        .ok_or_else(|| NOT_A_PAGE.to_owned())
}

/// Where the page at `path` is, for a picture of it: the file that was found to be in the drive,
/// which the path as it was asked for can lead away from.
fn seen_at(columns: &mut Columns, path: &Path) -> Result<PathBuf, String> {
    let (id, _) = page(columns, path)?;
    let found = columns.workspace().path_of(&id);
    found.map_err(|_| NOT_A_PAGE.to_owned())
}

/// Pins the page at `path`, at `place` when one is asked for, the others making way. One pinned
/// already is moved there.
fn pin(columns: &mut Columns, path: &Path, place: Option<Cells>) -> Result<Value, String> {
    let (id, action) = page(columns, path)?;
    if place.is_some_and(|place| !place.can_be()) {
        return Err(format!("{NOT_SO}{}", pinned(columns)));
    }
    let there = match (action, place) {
        (WidgetAction::Pin, _) => columns.pin_widget(&id, place),
        (WidgetAction::Remove, Some(place)) => columns.put_widget(&id, place),
        (WidgetAction::Remove, None) => true,
        (WidgetAction::Full, _) => return Err(format!("{FULL}{}", pinned(columns))),
    };
    match there {
        true => Ok(pinned(columns)),
        false => Err(format!("{NO_ROOM}{}", pinned(columns))),
    }
}

/// As `pin`. A person with no widgets has not seen where one goes, so the first shows itself:
/// Home comes in place of the conversation of the session `asker` that made it, while that is
/// what they look at. Anything else they went on to stays in front of them.
fn pin_first(
    columns: &mut Columns,
    path: &Path,
    place: Option<Cells>,
    asker: Option<&str>,
) -> Result<Value, String> {
    let first = columns.widgets().is_empty();
    let done = pin(columns, path, place)?;
    let shown = columns.opened().map(|opened| opened.id.as_str());
    if first && !columns.at_home() && shown.is_some() && shown == asker {
        columns.open_home();
    }
    Ok(done)
}

fn unpin(columns: &mut Columns, path: &Path) -> Result<Value, String> {
    match page(columns, path)? {
        (id, WidgetAction::Remove) => columns.change_widget(&id, WidgetAction::Remove),
        (_, WidgetAction::Pin | WidgetAction::Full) => return Err(NOT_PINNED.to_owned()),
    }
    Ok(pinned(columns))
}

/// Puts the widget at `path` back as it was before it last changed, or `at` a time.
fn put_back(columns: &mut Columns, path: &Path, at: Option<&str>) -> Result<Value, String> {
    let path = seen_at(columns, path)?;
    let back = crate::page::versions::go_back(columns, &path, at)?;
    Ok(json!({ "now": back.now, "kept": back.kept }))
}

/// Arranges the widgets as the agent asks; asked for nothing, it only says how they are.
fn arrange(columns: &mut Columns, to: Arrange) -> Result<Value, String> {
    if to == Arrange::default() {
        return Ok(pinned(columns));
    }
    if columns.widgets().is_empty() {
        return Err(NONE_PINNED.to_owned());
    }
    let (mut widgets, mut backgrounds) = (Vec::new(), Vec::new());
    for asked in to.widgets {
        let (id, _) = page(columns, &asked.path)?;
        if let Some(place) = asked.place {
            widgets.push((id.clone(), place));
        }
        if let Some(said) = asked.background {
            let background = Background::read(&said).ok_or(TOO_LONG)?;
            backgrounds.push((id, background));
        }
    }
    let arrangement = Arrangement {
        widgets,
        backgrounds,
        space: to.space,
        hidden: to.hidden,
    };
    match columns.arrange_widgets(arrangement) {
        true => Ok(pinned(columns)),
        false => Err(format!("{NOT_SO}{}", pinned(columns))),
    }
}

/// How the widgets are arranged, as the agent is told and as it says how they are to be.
fn pinned(columns: &Columns) -> Value {
    let pages = columns.widgets().iter();
    let widgets: Vec<Value> = pages
        .map(|page| {
            let path = northroom_bridge::plain(&page.path);
            let mut told = json!({ "path": path.to_string_lossy(), "place": page.cells });
            if !page.background.is_theme() {
                told["background"] = json!(page.background);
            }
            told
        })
        .collect();
    let least = [LEAST.0, LEAST.1];
    let grid = json!({ "across": ACROSS, "down": DOWN, "least": least, "pages": PAGES });
    match columns.widgets_hidden() {
        Some(hidden) => json!({
            "widgets": widgets,
            "space": columns.widget_space(),
            "hidden": hidden,
            "grid": grid,
        }),
        None => json!({ "widgets": widgets, "grid": grid }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::widgets;
    use crate::workspace::Workspace;
    use northroom_bridge::guide;

    #[test]
    fn a_request_is_read_and_an_old_one_is_not() {
        let now = Duration::from_millis(1_766_430_000_000);
        let asks = |at: u64| {
            format!(
                r#"{{"request":3,"at":{at},"tool":"open_file","with":{{"path":"/a/\u00c9t\u00e9.html"}}}}"#
            )
        };
        let asked = read(&asks(1_766_429_999_000), now).expect("read");
        assert_eq!(asked.request, 3);
        assert_eq!(
            asked.does,
            Does::OpenFile {
                path: "/a/Été.html".into()
            }
        );
        assert!(read(&asks(1_766_429_900_000), now).is_none());
        // A clock set back since is not an old request.
        assert!(read(&asks(1_766_430_009_000), now).is_some());
        for other in [
            "",
            "{}",
            r#"{"request":3,"at":1766430000000,"tool":"rm","with":{"path":"/a"}}"#,
        ] {
            assert!(read(other, now).is_none(), "{other}");
        }
    }

    /// A drive with `pages`, each a file of its own.
    fn drive(pages: &[&str]) -> (tempfile::TempDir, tempfile::TempDir, Columns) {
        let root = tempfile::tempdir().expect("root");
        let metadata = tempfile::tempdir().expect("metadata");
        for name in pages {
            std::fs::write(root.path().join(name), "words").expect("a file");
        }
        let drive = Workspace::open(root.path(), metadata.path()).expect("open");
        (root, metadata, Columns::open(drive).expect("columns"))
    }

    /// A path that climbs out of a link's folder names one file to the disk and another to who
    /// only reads the path: the one that is seen is the one in the drive.
    #[cfg(unix)]
    #[test]
    fn what_is_seen_is_the_file_that_was_found_in_the_drive() {
        let (root, _metadata, mut columns) = drive(&["card.html"]);
        std::fs::create_dir_all(root.path().join("a/b")).expect("folders");
        std::os::unix::fs::symlink(root.path().join("a/b"), root.path().join("link"))
            .expect("a link");
        let found = seen_at(&mut columns, &root.path().join("link/../../card.html"));
        let real = std::fs::canonicalize(root.path().join("card.html")).expect("real");
        assert_eq!(found, Ok(real));
    }

    /// A Mac shows some folders as one file, and so does the app.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_agent_opens_a_document_that_is_a_folder_and_no_other_folder() {
        let (root, _metadata, mut columns) = drive(&["a.html"]);
        let letter = root.path().join("Letter.rtfd");
        std::fs::create_dir(&letter).expect("a folder");
        std::fs::write(letter.join("TXT.rtf"), b"{\\rtf1 A}").expect("its text");
        let plain = root.path().join("plain");
        std::fs::create_dir(&plain).expect("a folder");
        assert_eq!(open(&mut columns, &letter), Ok(json!({})));
        assert_eq!(open(&mut columns, &plain), Err(OUTSIDE.into()));
    }

    /// Linux lets a file's name be any bytes.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_widget_whose_name_is_no_text_is_still_told() {
        use std::os::unix::ffi::OsStrExt;
        let (root, _metadata, mut columns) = drive(&[]);
        let page = root.path().join(std::ffi::OsStr::from_bytes(b"a\xff.html"));
        std::fs::write(&page, "words").expect("a file");
        let now = pin(&mut columns, &page, None).expect("pinned");
        assert_eq!(now["widgets"].as_array().map(Vec::len), Some(1));
    }

    #[cfg(unix)]
    #[test]
    fn a_picture_is_the_persons_alone() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join("1-0.png");
        keep(&file, b"seen").expect("kept");
        let mode = std::fs::metadata(&file)
            .expect("about")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(keep(&file, b"again").is_err(), "one that is there is left");
    }

    #[test]
    fn a_file_opens_in_a_tab_that_waits_and_only_from_the_drive() {
        let (root, _metadata, mut columns) = drive(&["Notes.txt"]);
        let notes = root.path().join("Notes.txt");
        assert_eq!(open(&mut columns, &notes), Ok(json!({})));
        assert!(columns.shows(&notes));
        assert!(
            columns.opened().is_none(),
            "the tab in use is left as it was"
        );
        let none = root.path().join("None.html");
        assert_eq!(open(&mut columns, &none), Err(OUTSIDE.into()));
        let elsewhere = tempfile::tempdir().expect("folder");
        let outside = elsewhere.path().join("a.html");
        std::fs::write(&outside, "").expect("a page");
        assert_eq!(open(&mut columns, &outside), Err(OUTSIDE.into()));
        assert_eq!(pin(&mut columns, &outside, None), Err(NOT_A_PAGE.into()));
        assert_eq!(pin(&mut columns, &notes, None), Err(NOT_A_PAGE.into()));
    }

    #[test]
    fn an_agent_pins_arranges_and_takes_out_widgets() {
        let most = widgets::LIMIT * usize::from(PAGES);
        let pages: Vec<String> = (1..=most + 1).map(|n| format!("{n}.html")).collect();
        let names: Vec<&str> = pages.iter().map(String::as_str).collect();
        let (root, metadata, mut columns) = drive(&names);
        let at = |n: usize| root.path().join(format!("{n}.html"));
        let place = |x, y, width, height| Cells::new(x, y, width, height);
        let is = |now: &Value, pins: &[(usize, Cells)]| {
            // The agent is told a path as people write it.
            let root = northroom_bridge::resolved(root.path());
            let widget = |(n, cells): &(usize, Cells)| json!({ "path": root.join(format!("{n}.html")), "place": cells });
            assert_eq!(now["widgets"], pins.iter().map(widget).collect::<Value>());
        };
        let asks = |with: Value| serde_json::from_value::<Arrange>(with).expect("asks");
        let hide = || asks(json!({ "hidden": true }));
        let none = arrange(&mut columns, asks(json!({}))).expect("told");
        is(&none, &[]);
        assert_eq!(none["grid"]["across"], 48);
        assert_eq!(arrange(&mut columns, hide()), Err(NONE_PINNED.into()));

        let (first, next) = (place(0, 0, 16, 16), place(16, 0, 16, 16));
        is(
            &pin(&mut columns, &at(1), None).expect("pinned"),
            &[(1, first)],
        );
        // One pinned where another is has it make way; pinned again, it is moved.
        let now = pin(&mut columns, &at(2), Some(first)).expect("pinned");
        is(&now, &[(1, next), (2, first)]);
        let tall = place(40, 0, 8, 32);
        let now = pin(&mut columns, &at(1), Some(tall)).expect("moved");
        is(&now, &[(1, tall), (2, first)]);
        let off = place(40, 0, 16, 16);
        assert!(pin(&mut columns, &at(3), Some(off)).is_err());
        assert_eq!(columns.widgets().len(), 2);
        // One pinned in a free place moves and shrinks no other.
        let wide = place(0, 0, 40, 32);
        pin(&mut columns, &at(2), Some(wide)).expect("moved");
        unpin(&mut columns, &at(1)).expect("taken out");
        let now = pin(&mut columns, &at(1), Some(tall)).expect("pinned");
        is(&now, &[(2, wide), (1, tall)]);
        unpin(&mut columns, &at(2)).expect("taken out");
        let now = pin(&mut columns, &at(2), Some(first)).expect("pinned");
        is(&now, &[(1, tall), (2, first)]);

        // Only what is named is changed, and nothing is done by half.
        let to = asks(json!({ "space": 24, "widgets": [{ "path": at(2), "place": next }] }));
        let now = arrange(&mut columns, to).expect("arranged");
        is(&now, &[(1, tall), (2, next)]);
        assert_eq!((&now["space"], &now["hidden"]), (&json!(24), &json!(false)));
        let hidden = arrange(&mut columns, hide()).expect("hidden");
        is(&hidden, &[(1, tall), (2, next)]);
        assert_eq!(hidden["hidden"], true);
        for not in [
            json!([{ "path": at(1), "place": next }]),
            json!([{ "path": at(1), "place": off }]),
            json!([{ "path": at(3), "place": first }]),
        ] {
            let to = asks(json!({ "hidden": false, "widgets": not }));
            assert!(arrange(&mut columns, to).is_err());
            assert_eq!(pinned(&columns), hidden);
        }
        // What one stands on is changed alone, and told only where it is not the theme's.
        for (said, told) in [
            ("none", json!("none")),
            ("#123", json!("#123")),
            ("theme", json!(null)),
        ] {
            let to = asks(json!({ "widgets": [{ "path": at(2), "background": said }] }));
            let now = arrange(&mut columns, to).expect("changed");
            assert_eq!(now["widgets"][1]["background"], told);
            assert_eq!(now["widgets"][1]["place"], json!(next));
            let again = Workspace::open(root.path(), metadata.path()).expect("open");
            assert_eq!(pinned(&Columns::open(again).expect("columns")), now);
        }
        let to = asks(json!({ "widgets": [{ "path": at(3), "background": "none" }] }));
        assert!(arrange(&mut columns, to).is_err());
        // It is kept as the person's own arranging is.
        let again = Workspace::open(root.path(), metadata.path()).expect("open");
        assert_eq!(pinned(&Columns::open(again).expect("columns")), hidden);

        // One pinned shows them all.
        for n in 3..=most {
            let now = pin(&mut columns, &at(n), None).expect("pinned");
            assert_eq!(now["hidden"], false);
        }
        let full = pin(&mut columns, &at(most + 1), None).expect_err("full");
        assert!(full.starts_with(FULL) && full.contains("8.html"));
        // One can be looked at though there is no room for it.
        assert!(page(&mut columns, &at(most + 1)).is_ok());
        assert_eq!(unpin(&mut columns, &at(most + 1)), Err(NOT_PINNED.into()));
        let now = unpin(&mut columns, &at(2)).expect("taken out");
        assert_eq!(now["widgets"].as_array().map(Vec::len), Some(most - 1));
        assert!(at(2).exists());
    }

    #[test]
    fn the_first_widget_shows_home_in_place_of_the_conversation_that_made_it() {
        let (root, _metadata, mut columns) = drive(&["a.html", "b.html", "Notes.md"]);
        let at = |name: &str| root.path().join(name);
        let session = columns.start_terminal("en").expect("a session");
        assert!(!columns.at_home());
        // One another session made leaves the person where they are.
        pin_first(&mut columns, &at("a.html"), None, Some("another")).expect("pinned");
        assert!(!columns.at_home());
        unpin(&mut columns, &at("a.html")).expect("taken out");
        pin_first(&mut columns, &at("a.html"), None, Some(&session)).expect("pinned");
        assert!(columns.at_home());
        // They know where the next one goes.
        columns.show_session(&session);
        pin_first(&mut columns, &at("b.html"), None, Some(&session)).expect("pinned");
        assert!(!columns.at_home());
    }

    #[test]
    fn a_change_is_begun_once_and_forgotten_when_it_is_too_old_to_be_asked_again() {
        let kept = tempfile::tempdir().expect("folder");
        let folder = &kept.path().join(BEGUN);
        assert!(begins(folder, "9-1-40"));
        assert!(!begins(folder, "9-1-40"));
        assert!(begins(folder, "9-2-40"));
        assert!(LEFT > FRESH);
        tidy(folder, Duration::ZERO);
        assert!(begins(folder, "9-1-40"));
    }

    #[test]
    fn a_picture_is_left_in_a_file_for_the_agent() {
        let seen = Seen {
            width: 356,
            height: 170,
            when: "medium",
            below: 4,
            beside: 0,
            png: b"png".to_vec(),
        };
        let mut errors = vec!["x is not defined".to_owned()];
        errors.resize(ERRORS_MOST + 1, "é".repeat(1 << 20));
        let kept = tempfile::tempdir().expect("folder");
        let folder = &kept.path().join(PICTURES);
        let told = told(folder, &[seen], &errors, 7).expect("told");
        let file = told["pictures"][0]["file"].as_str().expect("a file");
        assert_eq!(std::fs::read(file).expect("the picture"), b"png");
        assert_eq!(told["pictures"][0]["below"], 4);
        // One no one took goes, once it was left long enough.
        tidy(folder, LEFT);
        assert!(Path::new(file).exists());
        tidy(folder, Duration::ZERO);
        assert!(!Path::new(file).exists());
        assert_eq!(told["errors"][0], "x is not defined");
        let errors = told["errors"].as_array().expect("errors");
        assert_eq!(errors.len(), ERRORS_MOST);
        let long = errors[1].as_str().expect("words");
        assert!(
            long.chars().count() <= ERROR_MOST_CHARS + 1,
            "{}",
            long.len()
        );
    }

    /// The bridge can't read the grid's numbers: the core is built on it.
    #[cfg(unix)]
    #[test]
    fn the_tools_say_the_grid_and_the_space_there_are() {
        let tools = northroom_bridge::tools::listed();
        let takes = |name: &str| {
            let mut tools = tools.as_array().expect("tools").iter();
            let tool = tools.find(|tool| tool["name"] == name).expect("a tool");
            tool["inputSchema"]["properties"].clone()
        };
        let place = &takes(guide::PIN_WIDGET)["place"];
        assert_eq!(
            place["description"],
            format!("On Home's grid of {ACROSS} cells across and {DOWN} down.")
        );
        let least = |side: &str| place["properties"][side]["description"].clone();
        assert_eq!(
            least("width"),
            format!("Cells across, {} or more.", LEAST.0)
        );
        assert_eq!(least("height"), format!("Cells down, {} or more.", LEAST.1));
        assert_eq!((widgets::LIMIT, PAGES), (8, 5));
        let space = &takes(guide::ARRANGE_WIDGETS)["space"];
        assert_eq!(space["maximum"], widgets::MOST_SPACE);
    }

    /// The guide is the bridge's to say and the app's to keep to.
    #[test]
    fn the_guide_says_the_sizes_and_colours_widgets_have() {
        let guide = guide::GUIDE;
        for (width, height, name) in SEEN_AT {
            let said = format!("**{name}** {width} × {height}");
            assert!(guide.contains(&said), "{said}");
        }
        assert!(guide.contains(&format!("{ACROSS} cells across and {DOWN} down")));
        assert!(guide.contains(&format!("{} by {}", LEAST.0, LEAST.1)));
        assert_eq!(widgets::LIMIT, 8);
        assert!(guide.contains("up to eight"));
        let names: Vec<&str> = crate::theme::Token::ALL
            .iter()
            .map(|token| token.name())
            .collect();
        let mut told = 0;
        for after in guide.split("--nr-").skip(1) {
            let end = after.find(|c: char| !c.is_ascii_lowercase() && c != '-');
            let name = after[..end.unwrap_or(after.len())].trim_end_matches('-');
            assert!(names.contains(&name), "--nr-{name}");
            told += 1;
        }
        assert!(told > 10);
    }

    /// A link to a document that is a folder opens the document, whatever the link is called.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_agent_opens_a_document_that_is_a_folder_by_a_link_of_another_name() {
        let (root, _metadata, mut columns) = drive(&["a.html"]);
        let letter = root.path().join("Letter.rtfd");
        std::fs::create_dir(&letter).expect("a folder");
        std::fs::write(letter.join("TXT.rtf"), b"{\\rtf1 A}").expect("its text");
        let link = root.path().join("Letter");
        std::os::unix::fs::symlink(&letter, &link).expect("a link");
        assert!(columns.workspace().id_at(&link).is_ok(), "it is found");
        assert_eq!(open(&mut columns, &link), Ok(json!({})));
    }
}
