//! The phone link while the app runs: one thread that takes what devices send, answers by the
//! rules (`service`) against the app's own terminals, and a few times a second sends each device
//! what changed. A live page's requests are answered by a few threads of their own (`Fetchers`),
//! so one that waits on a database holds up none of the rest. Devices come in two ways: dialled
//! by key (`northroom_link::Host`), and through this computer's own socket
//! (`northroom_link::local`), which is how another computer reaches it over SSH.

use crate::deck::{Deck, Kind};
use crate::long::ffi::LongTable;
use crate::remote::change::{CellAt, Change, Made, Why};
use crate::remote::devices::{Devices, Key, FILE};
use crate::remote::live::Fetch;
use crate::remote::notice::Notice;
use crate::remote::pages::{Drawn, Pages};
use crate::remote::pairing::Invite;
use crate::remote::protocol::{Item, Listing, Piece, Pressed, Stamp, Tell, Wrote};
use crate::remote::screen::Screen;
use crate::remote::service::{Desk, Ends, Out, Said, Service, Sink};
use crate::remote::tables::{Head, Row};
use crate::sessions::history::{Part, Which};
use crate::sessions::Running;
use crate::sheets::layout::Table;
use crate::terminal::cells::GridSize;
use crate::terminal::input::Modifiers;
use crate::terminal::Terminal;
use crate::Relock;
use northroom_link::{Event, Host, Relays, Secret};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

/// How often connected devices are sent what changed.
const CHANGES_EVERY: Duration = Duration::from_millis(150);
/// How often the sessions are looked at for notices: they are held for seconds anyway.
const NOTICES_EVERY: Duration = Duration::from_secs(1);
/// The most notices waiting to be sent, and how long one is worth sending.
const NOTICES_MOST: usize = 32;
const NOTICE_KEPT: Duration = Duration::from_secs(60);
/// The longest a pairing link waits for a host that just started to reach its relay, and how
/// often it looks.
const RELAY_WAIT: Duration = Duration::from_secs(2);
const RELAY_ASKED_EVERY: Duration = Duration::from_millis(25);
/// What Control-C sends.
const INTERRUPT: &[u8] = &[3];
/// How many live pages' requests are answered at once, each apart from the link's thread and its
/// lock: a slow one (a query may wait up to its 10 s) holds up only the requests behind it once
/// every fetcher is busy, never the link's other answers.
const FETCHERS: usize = 4;

/// A file's size and when it last changed, which say whether what was read of it still holds.
type Version = (u64, Option<std::time::SystemTime>);

fn version_of(path: &Path) -> Option<Version> {
    let details = std::fs::metadata(path).ok()?;
    Some((details.len(), details.modified().ok()))
}

/// The file last read as pages for a device, kept so each page asked for reads it once per
/// version.
struct Opened {
    path: PathBuf,
    version: Version,
    deck: Arc<Deck>,
}

/// The picture last read for a device, kept while its bytes are sent a piece at a time.
struct PictureRead {
    path: PathBuf,
    version: Version,
    picture: usize,
    bytes: Arc<Vec<u8>>,
}

/// The model last made ready for a device to draw (`model::sent`), kept while it is read a piece
/// at a time.
struct SceneRead {
    path: PathBuf,
    version: Version,
    bytes: Arc<Vec<u8>>,
}

/// The file last read as a table for a device, kept so each window of rows asked for reads it
/// once per version.
#[derive(Clone)]
struct TableRead {
    path: PathBuf,
    version: Version,
    table: TableHeld,
}

/// A table as a device's asks are answered from it.
#[derive(Clone)]
enum TableHeld {
    Read(Arc<Table>),
    /// A delimited file too large to read whole (`long`).
    Long(LongTable),
}

impl TableHeld {
    /// The table at `path`, `size_bytes` long. `before` is what was held of it before it
    /// changed.
    fn read(path: &Path, size_bytes: u64, before: Option<Self>) -> Option<Self> {
        if let Some(table) = crate::remote::tables::read(path, size_bytes) {
            return Some(Self::Read(Arc::new(table)));
        }
        let before = match before {
            Some(Self::Long(long)) => Some(long),
            Some(Self::Read(_)) | None => None,
        };
        crate::remote::tables::read_long(path, before).map(Self::Long)
    }

    /// The table: a long file's as counted so far.
    fn table(&self) -> Arc<Table> {
        match self {
            Self::Read(table) => Arc::clone(table),
            Self::Long(long) => Arc::new(long.table()),
        }
    }
}

/// The app's running terminals (`App::sessions`) and its drive's files.
#[derive(Default)]
struct AppDesk {
    opened: Mutex<Option<Opened>>,
    picture: Mutex<Option<PictureRead>>,
    scene: Mutex<Option<SceneRead>>,
    table: Mutex<Option<TableRead>>,
}

/// The most bytes of a model's still sent to a device: a still is 640 pixels square.
const STILL_MOST_BYTES: u64 = 2 * 1024 * 1024;

/// The PNG of a model's still the core keeps, no larger than a still is.
fn read_still(path: &Path) -> Option<Vec<u8>> {
    let details = std::fs::symlink_metadata(path).ok()?;
    if !details.is_file() || details.len() > STILL_MOST_BYTES {
        return None;
    }
    std::fs::read(path).ok()
}

/// The path of the drive's file `file`.
fn path_of(file: &str) -> Option<PathBuf> {
    crate::ffi::with_columns(|columns| columns.workspace().path_of(file))?.ok()
}

/// Resolve an agent's reference relative to its folder, then the drive.
/// Only existing files in this drive can be opened from a reply.
fn resolve_in(root: &Path, folder: Option<&Path>, path: &Path) -> Option<String> {
    if path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let within = |base: &Path| {
        let candidate = base.join(path);
        candidate.strip_prefix(&root).ok()?;
        let file = candidate.canonicalize().ok()?;
        let relative = file.strip_prefix(&root).ok()?;
        file.is_file().then_some(())?;
        Some(relative.to_str()?.replace(std::path::MAIN_SEPARATOR, "/"))
    };
    folder
        .and_then(|p| p.canonicalize().ok())
        .as_deref()
        .and_then(within)
        .or_else(|| within(&root))
}

/// Resolve only listed files inside the current drive, never an arbitrary
/// absolute path supplied by the device.
fn attachment(id: &str) -> Option<String> {
    let root = crate::ffi::with_columns(|columns| columns.workspace().root().to_owned())?;
    let path = path_of(id)?.canonicalize().ok()?;
    if !path.starts_with(root.canonicalize().ok()?) || !path.is_file() {
        return None;
    }
    path.to_str().map(str::to_owned)
}

/// Reads the file at `path` as pages when its name and contents say it is a kind shown as
/// them, and it is no larger than that kind is drawn.
fn read_deck(path: &Path, version: Version) -> Option<Deck> {
    let kind = Kind::of_name(&path.file_name()?.to_string_lossy())?;
    if !kind.claims(path) || version.0 > kind.max_bytes() {
        return None;
    }
    match crate::deck::read(path, kind, &mut crate::text::typeset::width) {
        Ok(deck) => Some(deck),
        Err(failure) => {
            eprintln!("a phone's file was not read as pages: {failure}");
            None
        }
    }
}

impl AppDesk {
    /// The drive's file `file` as pages, and its path.
    fn deck_of(&self, file: &str) -> Option<(PathBuf, Version, Arc<Deck>)> {
        let path = path_of(file)?;
        let version = version_of(&path)?;
        let mut opened = self.opened.relock();
        if let Some(known) = opened.as_ref() {
            if known.path == path && known.version == version {
                return Some((path, version, Arc::clone(&known.deck)));
            }
        }
        let deck = Arc::new(read_deck(&path, version)?);
        *opened = Some(Opened {
            path: path.clone(),
            version,
            deck: Arc::clone(&deck),
        });
        Some((path, version, deck))
    }

    /// The drive's file `file` as a table, and its path.
    fn table_of(&self, file: &str) -> Option<(PathBuf, Arc<Table>)> {
        let read = self.table_read(file)?;
        Some((read.path, read.table.table()))
    }

    fn table_read(&self, file: &str) -> Option<TableRead> {
        let path = path_of(file)?;
        let version = version_of(&path)?;
        let mut read = self.table.relock();
        let known = read.take().filter(|known| known.path == path);
        if let Some(known) = known.as_ref().filter(|known| known.version == version) {
            *read = Some(known.clone());
            return Some(known.clone());
        }
        let table = TableHeld::read(&path, version.0, known.map(|known| known.table))?;
        let now = TableRead {
            path,
            version,
            table,
        };
        *read = Some(now.clone());
        Some(now)
    }

    /// The 3D model `file` made ready for a device to draw, made once per version.
    fn scene_of(&self, file: &str) -> Option<Arc<Vec<u8>>> {
        let path = path_of(file)?;
        if crate::workspace::media_of_file(&path) != Some(crate::workspace::Media::Model) {
            return None;
        }
        let version = version_of(&path)?;
        let mut read = self.scene.relock();
        if let Some(known) = read.as_ref() {
            if known.path == path && known.version == version {
                return Some(Arc::clone(&known.bytes));
            }
        }
        let bytes = match crate::model::sent::sent(&path) {
            Ok(bytes) => Arc::new(bytes),
            Err(why) => {
                eprintln!("a phone's model was not made ready to draw: {why}");
                return None;
            }
        };
        *read = Some(SceneRead {
            path,
            version,
            bytes: Arc::clone(&bytes),
        });
        Some(bytes)
    }

    /// The bytes of the picture numbered `picture` on `file`'s pages.
    fn picture_of(&self, file: &str, picture: usize) -> Option<Arc<Vec<u8>>> {
        let (path, version, deck) = self.deck_of(file)?;
        let mut read = self.picture.relock();
        if let Some(known) = read.as_ref() {
            if known.path == path && known.version == version && known.picture == picture {
                return Some(Arc::clone(&known.bytes));
            }
        }
        let bytes = match deck.pictures.get(picture)?.read(&path) {
            Ok(bytes) => Arc::new(bytes),
            Err(failure) => {
                eprintln!("a phone's picture was not read: {failure}");
                return None;
            }
        };
        *read = Some(PictureRead {
            path,
            version,
            picture,
            bytes: Arc::clone(&bytes),
        });
        Some(bytes)
    }
}

/// Up to `length` of `bytes` from byte `from`.
fn piece_of(bytes: &[u8], from: u64, length: usize) -> Piece {
    let start = usize::try_from(from).map_or(bytes.len(), |from| from.min(bytes.len()));
    let end = start.saturating_add(length).min(bytes.len());
    Piece {
        size: bytes.len() as u64,
        bytes: bytes[start..end].to_vec(),
    }
}

impl Desk for AppDesk {
    fn look(&self) -> Option<crate::remote::protocol::Looks> {
        crate::ffi::looks_for_devices()
    }

    fn resolve(&self, session: Option<&str>, path: &str) -> Option<String> {
        let (root, folder) = crate::ffi::with_columns(|columns| {
            let folder = session
                .and_then(|id| columns.session(id))
                .map(|s| s.folder.clone());
            (columns.workspace().root().to_owned(), folder)
        })?;
        resolve_in(&root, folder.as_deref(), Path::new(path))
    }

    fn compose(&self, program: &str, folder: Option<&str>) -> Option<String> {
        use crate::terminal::agent::Agent;
        crate::sessions::bridge::program()?;
        let agent = Agent::ALL
            .into_iter()
            .find(|a| a.programs()[0] == program)?;
        agent.bridged()?;
        crate::ffi::start_unshown_for(folder, Some(agent.programs()[0]))
    }

    fn import(&self, name: &str, bytes: &[u8]) -> Option<String> {
        let id = crate::ffi::with_columns(|columns| {
            columns
                .workspace()
                .create_file(&crate::workspace::Location::ROOT, name, bytes)
                .ok()
        })??;
        crate::notify_changed();
        Some(id)
    }

    fn message(&self, session: &str, bridge: &str, text: String, files: &[String]) -> bool {
        if bridge.is_empty() || files.len() > 8 || text.len() > 65536 {
            return false;
        }
        let Some(files) = files
            .iter()
            .map(|id| attachment(id))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        super::review::submit(
            session,
            bridge,
            &northroom_bridge::order::Order::Say { text, files },
        )
    }

    fn describe(&self, row: &mut super::protocol::Session) {
        let asked = crate::app()
            .sessions
            .relock()
            .get(&row.id)
            .and_then(Terminal::asked);
        row.asks = asked.as_ref().map(super::protocol::asks_word);
        super::review::describe(row);
    }

    fn decide(&self, session: &str, token: &str, allow: bool) -> bool {
        super::review::decide(session, token, allow)
    }

    fn answer(&self, session: &str, token: &str, given: &super::protocol::Given) -> bool {
        super::review::answer(session, token, given)
    }

    fn sessions(&self) -> Vec<Running> {
        crate::sessions::ffi::running_for_devices()
    }

    fn start(&self, folder: Option<&str>) -> Option<String> {
        crate::ffi::start_unshown_session(folder)
    }

    fn screen(&self, session: &str) -> Option<Screen> {
        crate::app().sessions.relock().get(session)?.remote_screen()
    }

    fn fit(&self, session: &str, grid: Option<GridSize>) {
        if let Some(terminal) = crate::app().sessions.relock().get(session) {
            terminal.hold_grid(grid);
        }
    }

    /// What a phone pastes is what its person says: to a session the app's bridge runs it
    /// is said through the bridge, where the key that sends it after is passed over.
    fn paste(&self, session: &str, text: &str) {
        let sessions = crate::app().sessions.relock();
        let Some(terminal) = sessions.get(session) else {
            return;
        };
        if terminal.bridged() {
            terminal.order(&northroom_bridge::order::Order::Say {
                text: text.to_owned(),
                files: Vec::new(),
            });
        } else {
            terminal.paste(text);
        }
    }

    fn keys(&self, session: &str, text: &str) {
        if let Some(terminal) = crate::app().sessions.relock().get(session) {
            terminal.input(text.as_bytes());
        }
    }

    fn follow(&self, session: &str, follower: u64, sink: Sink) -> bool {
        // The session is taken out of the list first: following waits for its reader.
        let terminal = crate::app()
            .sessions
            .relock()
            .get(session)
            .map(crate::terminal::Terminal::same);
        terminal.is_some_and(|terminal| {
            terminal.follow(follower, sink);
            true
        })
    }

    fn unfollow(&self, session: &str, follower: u64) {
        if let Some(terminal) = crate::app().sessions.relock().get(session) {
            terminal.unfollow(follower);
        }
    }

    fn input(&self, session: &str, bytes: &[u8]) {
        if let Some(terminal) = crate::app().sessions.relock().get(session) {
            terminal.input(bytes);
        }
    }

    fn folder(&self, folder: Option<&str>) -> Option<Listing> {
        let location = crate::workspace::Location {
            folder_id: folder.map(str::to_owned),
        };
        crate::ffi::with_columns(|columns| {
            let workspace = columns.workspace();
            let name = workspace.folder_title(&location).ok()?;
            let entries = workspace.all_contents(&location).ok()?;
            let items = entries
                .iter()
                .map(|entry| Item {
                    // When each file was written, so a computer that keeps a copy of one
                    // sees it change.
                    changed: workspace
                        .listed_path(&entry.id)
                        .and_then(Stamp::of)
                        .map(|stamp| stamp.changed),
                    ..Item::of(entry)
                })
                .collect();
            Some(Listing { name, items })
        })?
    }

    fn table(&self, file: &str) -> Option<Vec<Head>> {
        let (_, table) = self.table_of(file)?;
        crate::remote::tables::heads(&table)
    }

    fn rows(&self, file: &str, sheet: usize, from: usize, count: usize) -> Option<Vec<Row>> {
        let read = self.table_read(file)?;
        let table = match &read.table {
            TableHeld::Read(table) => table,
            TableHeld::Long(long) if sheet == 0 => {
                let rows = long.rows_now(from..from.saturating_add(count));
                return Some(
                    rows.iter()
                        .map(|row| crate::remote::tables::row_of(row))
                        .collect(),
                );
            }
            TableHeld::Long(_) => return None,
        };
        match table.as_ref() {
            Table::Sheets(workbook) => {
                let sheet = workbook.sheets.get(sheet)?;
                Some(crate::remote::tables::rows_held(sheet, from, count))
            }
            // A database's rows are read as they are asked for.
            Table::Database(_) => {
                let rows = crate::sheets::database::rows(&read.path, sheet, from..from + count);
                Some(
                    rows.iter()
                        .map(|row| crate::remote::tables::row_of(row))
                        .collect(),
                )
            }
            Table::Long(_) | Table::Unreadable(_) => None,
        }
    }

    fn pages(&self, file: &str) -> Option<Pages> {
        let (_, _, deck) = self.deck_of(file)?;
        Some(Pages::of(&deck))
    }

    fn marks(&self, file: &str, page: usize, width: f64) -> Option<Vec<Drawn>> {
        let (path, _, deck) = self.deck_of(file)?;
        let runs = crate::remote::change::holds_runs(&path);
        Some(crate::remote::pages::marks(&deck, page, width, runs))
    }

    fn fields(&self, file: &str, page: usize, width: f64) -> Vec<crate::remote::change::Field> {
        let Some((path, _, deck)) = self.deck_of(file) else {
            return Vec::new();
        };
        crate::remote::change::fields(&path, page, width / deck.width.max(1.0))
    }

    fn cell(&self, file: &str, at: CellAt) -> Result<String, Why> {
        let (path, table) = self.table_of(file).ok_or(Why::Value)?;
        crate::remote::change::cell_text(&path, &table, at)
    }

    fn run(&self, file: &str, run: &crate::deck::Origin) -> Option<String> {
        crate::remote::change::run_text(&path_of(file)?, run)
    }

    fn held(&self, file: &str) -> Option<(String, bool)> {
        crate::remote::change::held_text(&path_of(file)?)
    }

    fn change(&self, file: &str, change: &Change) -> Result<(), Why> {
        let path = changeable_path(file).ok_or(Why::Value)?;
        let table = || self.table_of(file).map(|(_, table)| table);
        let written = match crate::remote::change::made(&path, change, table)? {
            Made::File(bytes) => crate::ffi::write_file(file, &bytes),
            Made::Within(name, bytes) => crate::ffi::write_file_within(file, Some(name), &bytes),
            Made::Written => true,
        };
        if !written {
            return Err(Why::Value);
        }
        // A view of the file here shows the change, off the shell's thread.
        crate::notify_changed();
        Ok(())
    }

    fn live(&self, file: &str) -> Option<PathBuf> {
        let path = path_of(file)?;
        (crate::workspace::is_html(&path) && path.is_file()).then_some(path)
    }

    fn source(&self, file: &str) -> Option<Stamp> {
        let path = path_of(file)?;
        if !crate::remote::change::shows_source(&path) {
            return None;
        }
        Stamp::of(&path)
    }

    fn colours(
        &self,
        file: &str,
        grounds: &crate::remote::colours::Grounds,
    ) -> Option<(u64, crate::remote::colours::Colours)> {
        crate::remote::colours::of_path(&path_of(file)?, grounds)
    }

    fn scene(&self, file: &str, from: u64, length: usize) -> Option<Piece> {
        Some(piece_of(&self.scene_of(file)?, from, length))
    }

    fn model(&self, file: &str) -> Option<crate::remote::service::ModelStill> {
        use crate::remote::service::ModelStill;
        let path = path_of(file)?;
        if crate::workspace::media_of_file(&path) != Some(crate::workspace::Media::Model) {
            return None;
        }
        Some(match crate::model_still::still(&path) {
            crate::model_still::Still::Drawn(png) => match read_still(&png) {
                Some(bytes) => ModelStill::Png(bytes),
                None => ModelStill::Undrawn,
            },
            crate::model_still::Still::Drawing => ModelStill::Drawing,
            crate::model_still::Still::Undrawn => ModelStill::Undrawn,
        })
    }

    fn chart(
        &self,
        file: &str,
        at: crate::remote::service::ChartAt,
        grounds: &crate::remote::colours::Grounds,
    ) -> Option<Vec<crate::remote::charts::Drawn>> {
        let (_, table) = self.table_of(file)?;
        let Table::Sheets(workbook) = table.as_ref() else {
            return None;
        };
        let placed = workbook.sheets.get(at.sheet)?.charts.get(at.chart)?;
        let (light, dark) = grounds.parsed()?;
        let against = crate::remote::charts::Against {
            light,
            dark,
            unnamed: crate::strings::text(
                crate::ffi::interface_language(),
                crate::strings::key::CHART_SERIES,
            ),
        };
        Some(crate::remote::charts::marks(
            &placed.chart,
            at.size,
            &against,
            &mut crate::text::typeset::width,
        ))
    }

    fn page_path(&self, file: &str) -> Option<PathBuf> {
        let path = changeable_path(file)?;
        let name = path.file_name()?.to_string_lossy();
        // A page is a file named as one: its title is its name without the page's extension.
        let page = crate::workspace::format_title(&name).len() < name.len();
        (page && path.is_file()).then_some(path)
    }

    fn write_page(&self, file: &str, text: &str) -> bool {
        let written = crate::ffi::write_file(file, text.as_bytes());
        if written {
            // A view of the page here follows it, off the shell's thread.
            crate::notify_changed();
        }
        written
    }

    fn read(&self, file: &str, picture: Option<usize>, from: u64, length: usize) -> Option<Piece> {
        if let Some(picture) = picture {
            let bytes = self.picture_of(file, picture)?;
            return Some(piece_of(&bytes, from, length));
        }
        let path = path_of(file)?;
        match read_piece(&path, from, length) {
            Ok(piece) => Some(piece),
            Err(error) => {
                eprintln!("a phone's read of {} failed: {error}", path.display());
                None
            }
        }
    }

    fn history(&self, session: &str, window: Which) -> Option<Said> {
        // The terminal is asked and let go before any file is read.
        let (held, bridged, said) = {
            let sessions = crate::app().sessions.relock();
            let terminal = sessions.get(session)?;
            (terminal.conversation(), terminal.bridged(), terminal.said())
        };
        let read = held.and_then(|(agent, conversation)| {
            let read = &crate::app().conversations;
            // A session the app's bridge runs is read from the bridge's log, any other from
            // its agent's own history.
            let reading = if bridged {
                read.bridged(&crate::paths::get().bridge(), &conversation)?
            } else {
                let home = PathBuf::from(std::env::var_os("HOME")?);
                read.reading(agent, &home, &conversation)?
            };
            let mut reading = reading.relock();
            reading.catch_up();
            let all = reading.log().parts();
            let (from, parts) = crate::sessions::history::windowed(all, window);
            // A conversation cleared, or another taken up in its place, is another for the
            // device, which lets go of the one it holds; and it is what shows, empty or not,
            // since what the agent's report said last is of the one left.
            let replaced = reading.replaced();
            let conversation = match replaced {
                0 => conversation,
                _ => format!("{conversation}#{replaced}"),
            };
            (!all.is_empty() || replaced > 0).then(|| Said {
                conversation,
                from,
                total: all.len(),
                parts: parts.to_vec(),
            })
        });
        // With no history to read, what the agent's own report said last is all of it.
        read.or_else(|| {
            let parts = vec![Part::Said { text: said? }];
            let (from, parts) = crate::sessions::history::windowed(&parts, window);
            Some(Said {
                conversation: String::new(),
                from,
                total: 1,
                parts: parts.to_vec(),
            })
        })
    }

    fn press(&self, session: &str, pressed: Pressed) {
        let sessions = crate::app().sessions.relock();
        let Some(terminal) = sessions.get(session) else {
            return;
        };
        let stops = matches!(
            pressed,
            Pressed::Interrupt | Pressed::Key(crate::terminal::input::Key::Escape)
        );
        match pressed {
            // A key press has no request identity. In particular the Enter after
            // pasting a message must never grant a pending permission.
            _ if terminal.bridged() => {
                if stops {
                    terminal.order(&northroom_bridge::order::Order::Stop);
                }
            }
            Pressed::Key(key) => terminal.key(key, Modifiers::default()),
            Pressed::Interrupt => terminal.input(INTERRUPT),
        }
    }

    fn scroll(&self, session: &str, lines: i32) {
        if let Some(terminal) = crate::app().sessions.relock().get(session) {
            terminal.scroll_lines(lines);
        }
    }

    fn end(&self, session: &str) {
        crate::ffi::end_session(session);
        // The sessions lists lost a row off the shell's thread.
        crate::notify_changed();
    }

    fn write(&self, file: &str, from: u64, bytes: &[u8], ends: Option<Ends>) -> Option<Wrote> {
        let path = writable_path(file)?;
        match write_piece(&path, from, bytes, ends) {
            Ok(wrote) => Some(wrote),
            Err(error) => {
                eprintln!("a device's write of {} failed: {error}", path.display());
                None
            }
        }
    }
}

/// The path of the drive's file `file` when a change may be made to it: one the system does
/// not protect. A rich text package is a folder.
fn changeable_path(file: &str) -> Option<PathBuf> {
    crate::ffi::with_columns(|columns| {
        let path = columns.workspace().path_of(file).ok()?;
        columns
            .workspace()
            .protection_of(&path)
            .is_none()
            .then_some(path)
    })?
}

/// The largest file a device may write.
const WRITE_MOST_BYTES: u64 = 64 * 1024 * 1024;

/// The path of the drive's file `file` when it is a file that may be changed: one in the
/// drive that the system does not protect.
fn writable_path(file: &str) -> Option<PathBuf> {
    crate::ffi::with_columns(|columns| {
        let path = columns.workspace().path_of(file).ok()?;
        let free = path.is_file() && columns.workspace().protection_of(&path).is_none();
        free.then_some(path)
    })?
}

/// Where the pieces of a file being written wait, beside it and hidden, until the last.
fn waiting_path(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.nrwrite"))
}

/// Takes the piece of the file at `path` that starts at byte `from`. The pieces wait beside
/// the file and take its place together after the last (`ends`), so the file is never half
/// written, unless the file is no longer as `ends` says it was, which leaves it as it is.
pub(crate) fn write_piece(
    path: &Path,
    from: u64,
    bytes: &[u8],
    ends: Option<Ends>,
) -> std::io::Result<Wrote> {
    let waiting = waiting_path(path);
    let taken = take_piece(path, &waiting, from, bytes, ends);
    if taken.is_err() {
        let _ = std::fs::remove_file(&waiting);
    }
    taken
}

/// Adds the piece to the waiting file at `waiting`, and after the last puts it in the place
/// of the file at `path` (`write_piece`, which removes the waiting file when this fails).
fn take_piece(
    path: &Path,
    waiting: &Path,
    from: u64,
    bytes: &[u8],
    ends: Option<Ends>,
) -> std::io::Result<Wrote> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    if from == 0 {
        options.write(true).create(true).truncate(true);
    } else {
        options.append(true);
    }
    let mut out = options.open(waiting)?;
    let held = out.metadata()?.len();
    if held != from || from + bytes.len() as u64 > WRITE_MOST_BYTES {
        return Err(std::io::Error::other(
            "a piece out of place, or past the limit",
        ));
    }
    out.write_all(bytes)?;
    let Some(ends) = ends else {
        return Ok(Wrote::More);
    };
    let gone = || std::io::Error::other("the file is gone");
    let now = Stamp::of(path).ok_or_else(gone)?;
    if ends.was.is_some_and(|was| was != now) {
        drop(out);
        std::fs::remove_file(waiting)?;
        return Ok(Wrote::Kept(now));
    }
    out.sync_all()?;
    // The file keeps who may read and run it.
    if let Ok(details) = std::fs::metadata(path) {
        std::fs::set_permissions(waiting, details.permissions())?;
    }
    std::fs::rename(waiting, path)?;
    Stamp::of(path).map(Wrote::Done).ok_or_else(gone)
}

/// Up to `length` bytes of the file at `path` from byte `from`, and the file's size. A folder
/// is not a file to read.
fn read_piece(path: &Path, from: u64, length: usize) -> std::io::Result<Piece> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let details = file.metadata()?;
    if !details.is_file() {
        return Err(std::io::Error::other("not a file"));
    }
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.take(length as u64).read_to_end(&mut bytes)?;
    Ok(Piece {
        size: details.len(),
        bytes,
    })
}

/// The relays the person's `settings` choose (`settings::file::PHONE_RELAY`): the one at the
/// address written there, none for "none", and the public ones when nothing is written.
pub fn relays_of(settings: &serde_json::Map<String, serde_json::Value>) -> Relays {
    let written = settings
        .get(crate::settings::file::PHONE_RELAY)
        .and_then(serde_json::Value::as_str)
        .map(str::trim);
    match written {
        None | Some("") => Relays::Public,
        Some("none") => Relays::None,
        Some(address) => Relays::At(address.to_owned()),
    }
}

/// The socket in the app's folder that a program of this computer's own person connects to
/// (`northroom_link::local`): how another computer comes in over a connection the person made,
/// such as SSH (`remote::host`).
pub const SOCKET: &str = "host.sock";

/// What carries the link's messages: the host that devices dial by key, once any may, and this
/// computer's own socket, where it listens at one.
#[derive(Default)]
struct Carriers {
    host: OnceLock<Host>,
    #[cfg(unix)]
    local: Option<northroom_link::local::Local>,
}

impl Carriers {
    fn send(&self, link: u64, bytes: Vec<u8>) {
        #[cfg(unix)]
        if northroom_link::local::is_local(link) {
            if let Some(local) = &self.local {
                local.send(link, bytes);
            }
            return;
        }
        if let Some(host) = self.host.get() {
            host.send(link, bytes);
        }
    }

    fn close(&self, link: u64) {
        #[cfg(unix)]
        if northroom_link::local::is_local(link) {
            if let Some(local) = &self.local {
                local.close(link);
            }
            return;
        }
        if let Some(host) = self.host.get() {
            host.close(link);
        }
    }
}

/// The threads that answer live pages' requests (`live::Fetch`), and the line to them. They end
/// once every holder of the line has let it go: the link and its serving thread.
#[derive(Clone)]
struct Fetchers {
    /// `None` when no fetcher could start, and requests are answered where they are handed on.
    line: Option<Sender<(u64, Fetch)>>,
}

impl Fetchers {
    /// Starts the fetchers, which send each answer through `carriers` while the link lasts.
    fn start(carriers: &Arc<Carriers>) -> Self {
        let (line, waiting) = std::sync::mpsc::channel::<(u64, Fetch)>();
        let waiting = Arc::new(Mutex::new(waiting));
        let mut started = 0;
        for _ in 0..FETCHERS {
            let (waiting, carriers) = (Arc::clone(&waiting), Arc::downgrade(carriers));
            let spawned = std::thread::Builder::new()
                .name("northroom-live-fetch".to_owned())
                .spawn(move || answer_fetches(&waiting, &carriers));
            match spawned {
                Ok(_) => started += 1,
                Err(failed) => {
                    eprintln!("phone link\ta fetcher of live pages did not start: {failed}")
                }
            }
        }
        Self {
            line: (started > 0).then_some(line),
        }
    }

    /// Hands `fetch`, asked on `link`, to the fetchers; with none to take it, it is answered
    /// here.
    fn hand(&self, carriers: &Carriers, link: u64, fetch: Fetch) {
        let unsent = match &self.line {
            Some(line) => line.send((link, fetch)).err().map(|failed| failed.0 .1),
            None => Some(fetch),
        };
        if let Some(fetch) = unsent {
            carriers.send(link, fetch.answer().encoded());
        }
    }
}

/// Answers the live pages' requests that come down `waiting`, one at a time, and sends each
/// answer through `carriers` while the link lasts. Ends when the line is let go.
fn answer_fetches(waiting: &Mutex<Receiver<(u64, Fetch)>>, carriers: &Weak<Carriers>) {
    loop {
        // Held only while waiting for the next: the other fetchers answer meanwhile.
        let next = waiting.relock().recv();
        let Ok((link, fetch)) = next else {
            return;
        };
        let told = fetch.answer();
        let Some(carriers) = carriers.upgrade() else {
            return;
        };
        carriers.send(link, told.encoded());
    }
}

/// A running link. Dropping it ends every device's link: the serving thread sees it is the
/// carriers' last holder and lets them go.
pub struct Link {
    carriers: Arc<Carriers>,
    fetchers: Fetchers,
    service: Arc<Mutex<Service>>,
    /// Where a host started later reports what happens on its links.
    events: Sender<Event>,
    /// This computer's key as a host.
    secret: [u8; 32],
    /// This computer's name, as a pairing link gives it.
    name: String,
    /// Whether the host listens at a relay, which a pairing link then waits for.
    relayed: AtomicBool,
}

impl Link {
    /// Starts the link for the devices kept in `folder`, reachable through `relays`, serving
    /// the terminals of `desk`.
    pub fn start(
        folder: &Path,
        relays: Relays,
        name: String,
        desk: impl Desk + Send + 'static,
    ) -> Result<Self, northroom_link::Error> {
        let link = Self::open(folder, None, name, desk)?;
        link.listen(relays)?;
        Ok(link)
    }

    /// Opens the link for the devices kept in `folder`, serving the terminals of `desk` to
    /// whoever connects at `socket`, this computer's own. No device can dial it by key until
    /// `listen`: a computer nobody paired listens to no network.
    pub fn open(
        folder: &Path,
        socket: Option<&Path>,
        name: String,
        desk: impl Desk + Send + 'static,
    ) -> Result<Self, northroom_link::Error> {
        let devices = Devices::open(&folder.join(FILE), || Secret::generate().to_bytes());
        let secret = devices.secret();
        let (events, happened) = std::sync::mpsc::channel();
        let carriers = Arc::new(Carriers {
            host: OnceLock::new(),
            #[cfg(unix)]
            local: socket.and_then(|socket| listen_here(socket, &events)),
        });
        #[cfg(not(unix))]
        let _ = socket;
        let mut service = Service::new(
            name.clone(),
            devices,
            crate::sessions::bridge::program().is_some(),
        );
        // A followed session's output goes out as it is written, not with the answers. The
        // hold on the carriers is weak, so it does not keep the link alive.
        let carrying = Arc::downgrade(&carriers);
        service.carried_by(Arc::new(move |link, tell: Tell| {
            if let Some(carriers) = carrying.upgrade() {
                carriers.send(link, tell.encoded());
            }
        }));
        let service = Arc::new(Mutex::new(service));
        let fetchers = Fetchers::start(&carriers);
        let (serving, served) = (Arc::clone(&carriers), Arc::clone(&service));
        let fetching = fetchers.clone();
        // The thread is left to itself: it ends within `CHANGES_EVERY` of this link's drop.
        std::thread::Builder::new()
            .name("northroom-phone-link".to_owned())
            .spawn(move || serve(&serving, &fetching, &served, &happened, &desk))
            .map_err(|failed| northroom_link::Error(failed.to_string()))?;
        Ok(Self {
            carriers,
            fetchers,
            service,
            events,
            secret,
            name,
            relayed: AtomicBool::new(false),
        })
    }

    /// Lets devices dial this computer by its key, through `relays` where their networks need
    /// one. Nothing changes when they already can.
    pub fn listen(&self, relays: Relays) -> Result<(), northroom_link::Error> {
        if self.carriers.host.get().is_some() {
            return Ok(());
        }
        let relayed = relays != Relays::None;
        let secret = Secret::from_bytes(&self.secret);
        let host = Host::start(secret, relays, self.events.clone())?;
        // Another thread may have started one meanwhile: that one stays, and this one stops.
        if self.carriers.host.set(host).is_ok() {
            self.relayed.store(relayed, Ordering::Relaxed);
        }
        Ok(())
    }

    /// Whether this computer's own socket is listened at.
    pub fn listens_here(&self) -> bool {
        #[cfg(unix)]
        return self.carriers.local.is_some();
        #[cfg(not(unix))]
        false
    }

    /// The app's own link: its devices are kept in the app's folder, its terminals are the
    /// running sessions, and its socket is in the app's folder too.
    pub fn open_for_app() -> Result<Self, northroom_link::Error> {
        let paths = crate::paths::get();
        Self::open(
            &paths.support,
            Some(&paths.support.join(SOCKET)),
            computer_name(),
            AppDesk::default(),
        )
    }

    /// Lets devices dial the app's link by key, through the relays the person's settings
    /// choose.
    pub fn listen_for_app(&self) -> Result<(), northroom_link::Error> {
        let paths = crate::paths::get();
        let settings = crate::settings::file::read(&paths.settings_file).unwrap_or_default();
        self.listen(relays_of(&settings))
    }

    /// A pairing link to show as a QR code, good for `pairing::OFFER_LASTS`. It replaces any
    /// shown before. `None` before `listen`.
    pub fn invite(&self) -> Option<String> {
        let address = self.address_with_relay()?;
        let code = self.service.relock().offer(Instant::now());
        Some(
            Invite {
                key: address.key,
                code,
                host: self.name.clone(),
                relay: address.relay,
                direct: address.direct,
            }
            .link(),
        )
    }

    /// Where the host is, waiting up to `RELAY_WAIT` for it to reach its relay just after it
    /// started: a link without the relay only works on this computer's own network.
    fn address_with_relay(&self) -> Option<northroom_link::Address> {
        let host = self.carriers.host.get()?;
        let relayed = self.relayed.load(Ordering::Relaxed);
        let asked = Instant::now();
        loop {
            let address = host.address();
            let ready = !relayed || address.relay.is_some();
            if ready || asked.elapsed() >= RELAY_WAIT {
                return Some(address);
            }
            std::thread::sleep(RELAY_ASKED_EVERY);
        }
    }

    /// The share of its time the pairing link on screen still has. Nothing once a phone has
    /// used it or it has gone stale.
    pub fn invite_left(&self) -> f64 {
        self.service.relock().offer_left(Instant::now())
    }

    /// Takes the pairing link off screen; it no longer works.
    pub fn withdraw_invite(&self) {
        self.service.relock().withdraw_offer();
    }

    /// The paired devices, as (key, name).
    pub fn devices(&self) -> Vec<(String, String)> {
        let service = self.service.relock();
        let devices = service.devices().list().iter();
        devices
            .map(|device| (device.key.clone(), device.name.clone()))
            .collect()
    }

    /// Forgets the device with `key` among the app's own, giving a terminal it watched its size
    /// back.
    pub fn forget_for_app(&self, key: &Key) -> std::io::Result<()> {
        self.forget(key, &AppDesk::default())
    }

    /// Forgets the device with `key` and ends its links.
    pub fn forget(&self, key: &Key, desk: &dyn Desk) -> std::io::Result<()> {
        let out = self.service.relock().forget(key, desk)?;
        send(&self.carriers, &self.fetchers, out);
        Ok(())
    }
}

/// Listens at this computer's own `socket`, or says in the log why not: the path is too long
/// for a socket, or another Northroom already listens there.
#[cfg(unix)]
fn listen_here(socket: &Path, events: &Sender<Event>) -> Option<northroom_link::local::Local> {
    match northroom_link::local::Local::start(socket, events.clone()) {
        Ok(local) => Some(local),
        Err(failed) => {
            eprintln!("phone link\tthis computer's own socket is not listened at: {failed}");
            None
        }
    }
}

fn send(carriers: &Carriers, fetchers: &Fetchers, out: Vec<Out>) {
    for out in out {
        match out {
            Out::Tell(link, tell) => carriers.send(link, tell.encoded()),
            Out::Fetch(link, fetch) => fetchers.hand(carriers, link, fetch),
            Out::Close(link) => carriers.close(link),
        }
    }
}

/// Answers `event` by the rules, and tells the app when a device paired, so its menu lists it.
fn answer(service: &Mutex<Service>, event: Event, desk: &dyn Desk) -> Vec<Out> {
    let mut service = service.relock();
    let paired_before = service.devices().list().len();
    let out = answer_by_rules(&mut service, event, desk);
    if service.devices().list().len() != paired_before {
        crate::notify_changed();
    }
    out
}

fn answer_by_rules(service: &mut Service, event: Event, desk: &dyn Desk) -> Vec<Out> {
    match event {
        Event::Opened { link, peer } => {
            service.opened(link, peer);
            Vec::new()
        }
        Event::OpenedHere { link } => {
            service.opened_here(link);
            Vec::new()
        }
        Event::Message { link, bytes } => service.message(link, &bytes, desk, Instant::now()),
        Event::Closed { link } => {
            service.closed(link, desk);
            Vec::new()
        }
    }
}

/// The relay notices go to: Northroom's own, or the one a check names.
fn relay() -> String {
    std::env::var("NR_PUSH_RELAY").unwrap_or_else(|_| crate::remote::notice::RELAY.to_owned())
}

/// Sends `notice` through the relay, and forgets an address its maker says is gone.
fn post(service: &Mutex<Service>, notice: &Notice) {
    use northroom_link::notice::{post, seal, Posted};
    let Some(body) = notice.posted(seal) else {
        return;
    };
    match post(&relay(), body) {
        Posted::Taken => {}
        Posted::Gone => service.relock().forget_token(&notice.to.token),
        Posted::Failed(why) => eprintln!("phone link\ta notice was not sent: {why}"),
    }
}

/// Starts the thread that sends notices, one at a time, so a slow relay never holds up the
/// devices that are connected. It ends when the link's thread does.
fn start_posting(service: &Arc<Mutex<Service>>) -> Option<SyncSender<(Instant, Notice)>> {
    let (notices, waiting) = std::sync::mpsc::sync_channel::<(Instant, Notice)>(NOTICES_MOST);
    let service = Arc::clone(service);
    std::thread::Builder::new()
        .name("northroom-notices".to_owned())
        .spawn(move || {
            for (made, notice) in waiting {
                // One that waited behind a slow relay is old news, and is dropped.
                if made.elapsed() < NOTICE_KEPT {
                    post(&service, &notice);
                }
            }
        })
        .ok()
        .map(|_| notices)
}

/// The notices to send now: none while no device takes any.
fn notices(service: &Mutex<Service>, desk: &dyn Desk) -> Vec<Notice> {
    let mut service = service.relock();
    if service.takes_notices() {
        service.notices(desk, Instant::now())
    } else {
        Vec::new()
    }
}

/// Serves devices until the link is dropped: answers each event as it comes, and between them
/// sends what changed and the notices for devices that are away. With no device connected and
/// none taking notices it only waits.
fn serve(
    carriers: &Arc<Carriers>,
    fetchers: &Fetchers,
    service: &Arc<Mutex<Service>>,
    happened: &Receiver<Event>,
    desk: &dyn Desk,
) {
    let posting = start_posting(service);
    let mut looked = Instant::now();
    // The loop's own hold on the carriers must not keep them alive: it ends when `Link` drops
    // its one.
    while Arc::strong_count(carriers) > 1 {
        match happened.recv_timeout(CHANGES_EVERY) {
            Ok(event) => send(carriers, fetchers, answer(service, event, desk)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        send(carriers, fetchers, changes(service, desk));
        if looked.elapsed() < NOTICES_EVERY {
            continue;
        }
        looked = Instant::now();
        hand_on(posting.as_ref(), notices(service, desk));
    }
}

/// What changed for the devices connected now: nothing while none is.
fn changes(service: &Mutex<Service>, desk: &dyn Desk) -> Vec<Out> {
    let mut service = service.relock();
    if service.is_linked() {
        service.changes(desk)
    } else {
        Vec::new()
    }
}

/// Hands `notices` to the thread that posts them, when there is one.
fn hand_on(posting: Option<&SyncSender<(Instant, Notice)>>, notices: Vec<Notice>) {
    let Some(posting) = posting else {
        return;
    };
    for notice in notices {
        // A full line means the relay is not answering: more would only arrive late.
        let _ = posting.try_send((Instant::now(), notice)).is_ok();
    }
}

/// This computer's name as the person knows it, without a network suffix.
pub(crate) fn computer_name() -> String {
    let name = system_name().unwrap_or_default();
    let short = name.split('.').next().unwrap_or_default().trim();
    if short.is_empty() {
        "Computer".to_owned()
    } else {
        short.to_owned()
    }
}

#[cfg(unix)]
fn system_name() -> Option<String> {
    let mut name = [0u8; 256];
    // SAFETY: `name` is writable for its whole length, which is the length passed.
    let failed = unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0;
    if failed {
        return None;
    }
    let end = name.iter().position(|byte| *byte == 0)?;
    String::from_utf8(name[..end].to_vec()).ok()
}

#[cfg(not(unix))]
fn system_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(test)]
pub(crate) mod tests;
