//! The phone link while the app runs: one thread that takes what devices send, answers by the
//! rules (`service`) against the app's own terminals, and a few times a second sends each device
//! what changed. A live page's requests are answered by a few threads of their own (`Fetchers`),
//! so one that waits on a database holds up none of the rest. Devices come in two ways: dialled
//! by key (`northroom_link::Host`), and through this computer's own socket
//! (`northroom_link::local`), which is how another computer reaches it over SSH.

use crate::columns::{Columns, DriveLook, SharedTab};
use crate::commands::files::{DotNames, Walk};
use crate::deck::{Deck, Kind};
use crate::drive::replace::{keep_nature, place_of, reach_disk};
use crate::long::ffi::LongTable;
use crate::places::with_own;
use crate::remote::alike::Wearer;
use crate::remote::change::{CellAt, Change, Made, Why};
use crate::remote::devices::{Devices, Key, FILE};
use crate::remote::done::{self, Done};
use crate::remote::folders::{ViewSink, Views};
use crate::remote::live::Fetch;
use crate::remote::logs::{opened, Follows, LogSink};
use crate::remote::notice::Notice;
use crate::remote::pages::{Drawn, Pages};
use crate::remote::pairing::Invite;
use crate::remote::protocol::{Arrange, Item, Listing, Piece, Pressed, Stamp, Tell, Wrote};
use crate::remote::reach::Reach;
use crate::remote::screen::Screen;
use crate::remote::service::{told_path, Desk, Ends, Out, Said, Service, Sink};
use crate::remote::set::{At, Set};
use crate::remote::tables::{Head, Row};
use crate::sessions::history::{Part, Voice, Which};
use crate::sessions::starts::Starts;
use crate::sessions::Running;
use crate::sheets::layout::Table;
use crate::terminal::cells::GridSize;
use crate::terminal::input::Modifiers;
use crate::terminal::{Extent, Terminal};
use crate::workspace::{DriveResult, Trashed, Workspace};
use crate::Relock;
use northroom_link::{Event, Host, Relays, Secret, Waiting};
use std::io::Write;
use std::path::{Path, PathBuf, MAIN_SEPARATOR_STR};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

/// How often connected devices are sent what changed.
const CHANGES_EVERY: Duration = Duration::from_millis(150);
/// How often a watched screen is looked at just after its device typed (`Service::awaits_echo`).
const ECHO_EVERY: Duration = Duration::from_millis(15);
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

/// The conversations' logs other computers follow: one for the app, since a link ends through
/// another desk than the one it began on (`Link::forget_for_app`).
static LOGS: LazyLock<Follows> = LazyLock::new(Follows::default);
/// The folders other computers have in view, for the same reason one for the app.
static VIEWS: LazyLock<Views> = LazyLock::new(Views::default);

/// The folder in the bridge's that holds the files said with messages from other computers, each
/// in a folder of its own, so it keeps its name and never takes another's place. Only the person
/// can open them, as the conversations' logs.
const BROUGHT: &str = "brought";

fn bring_into(brought: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = since.map_or(0, |since| since.as_nanos());
    let path = brought.join(now.to_string()).join(name);
    opened(&path, true)?.write_all(bytes)?;
    Ok(path)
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

/// The path `file` is, when it is one from the root that goes nowhere but down. A device writes `/`
/// between names (`service::told_path`), which Windows does not read in the paths it gives whole.
pub(super) fn path_from_root(file: &str) -> Option<PathBuf> {
    let path = PathBuf::from(file.replace('/', MAIN_SEPARATOR_STR));
    let mut parts = path.components();
    let down = parts.all(|part| !matches!(part, std::path::Component::ParentDir));
    (path.is_absolute() && down).then_some(path)
}

/// `tabs` as a device names their files, by the paths those have here.
fn tabs_from_root(tabs: Vec<SharedTab>) -> Vec<SharedTab> {
    let tabs = tabs.into_iter();
    tabs.filter_map(|tab| tab.placed(|path| path_from_root(path.to_str()?)))
        .collect()
}

/// What devices put in the trash lately, by where it was, the last last.
pub(crate) type Taken = Vec<(PathBuf, Trashed)>;
static TAKEN: Mutex<Taken> = Mutex::new(Vec::new());
const TAKEN_KEPT: usize = 100;

/// Makes `change` to the drive `workspace`. What was `taken` to the trash can be put back.
pub(crate) fn arrange_in(
    workspace: &mut Workspace,
    taken: &mut Taken,
    change: &Arrange,
) -> DriveResult<()> {
    let from_root = |path: &str| {
        path_from_root(path).ok_or_else(|| {
            crate::workspace::DriveError::Failed(format!("{path} is no path from the root"))
        })
    };
    match change {
        Arrange::MakeFolder { path } => {
            let path = from_root(path)?;
            // Asked for again after the link went with the answer, or made there meanwhile.
            if path.is_dir() {
                return workspace.location_at(&path).map(drop);
            }
            let parent = path.parent().unwrap_or(&path);
            let location = workspace.location_at(parent)?;
            let title = path.file_name().unwrap_or_default().to_string_lossy();
            workspace.create_folder(&location, &title).map(drop)
        }
        Arrange::Move { path, to } => workspace.move_path(&from_root(path)?, &from_root(to)?),
        Arrange::Copy { path, to } => workspace.copy_path(&from_root(path)?, &from_root(to)?),
        // It is written on a thread of its own (`compress`).
        Arrange::Compress { .. } => Ok(()),
        Arrange::Trash { path, was } => {
            let path = from_root(path)?;
            if was.is_some() && Stamp::of(&path) != *was {
                let changed = format!("{} is another file by now", path.display());
                return Err(crate::workspace::DriveError::Failed(changed));
            }
            let trashed = workspace.trash_path(&path)?;
            taken.push((path, trashed));
            taken.drain(..taken.len().saturating_sub(TAKEN_KEPT));
            Ok(())
        }
        Arrange::Restore { path, to } => {
            let (path, to) = (from_root(path)?, from_root(to)?);
            let gone = || crate::workspace::DriveError::Failed("it was not taken".to_owned());
            let at = taken.iter().rposition(|(from, _)| *from == path);
            let (_, trashed) = taken.remove(at.ok_or_else(gone)?);
            let landed = trashed.landed.ok_or_else(gone)?;
            workspace.restore(&landed, &trashed.kept, &to)
        }
    }
}

/// Writes the archive of the files at `paths`, as Compress does here.
fn compress(paths: &[String]) -> DriveResult<()> {
    let sources = paths
        .iter()
        .filter_map(|path| path_from_root(path))
        .collect();
    let language = crate::ffi::interface_language();
    let plan = with_own(|columns| columns.plan_archive(sources, language)).transpose()?;
    let Some(plan) = plan.flatten() else {
        return Ok(());
    };
    let started = std::thread::Builder::new()
        .name("compress".to_owned())
        .spawn(move || {
            let written = plan.run().map(|archive| {
                with_own(|columns| columns.record_made(archive));
            });
            if let Err(failed) = written {
                eprintln!("{} was not written: {failed}", plan.name);
            }
            crate::notify_changed();
        });
    let refused = |failed| crate::workspace::DriveError::Failed(format!("compress: {failed}"));
    started.map(drop).map_err(refused)
}

/// The path of the drive's file `file`, or of any file named by its path: a device that asks
/// for one may type in this computer's terminals, and so can read it anyway.
fn path_of(file: &str) -> Option<PathBuf> {
    if let Some(path) = path_from_root(file) {
        return Some(path);
    }
    with_own(|columns| columns.workspace().path_of(file))?.ok()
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
    let root = with_own(|columns| columns.workspace().root().to_owned())?;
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

    /// The bytes of the picture numbered `picture` on `file`'s pages, or of `file` small when it
    /// has no pages and is a picture itself, its only one.
    fn picture_of(&self, file: &str, picture: usize) -> Option<Arc<Vec<u8>>> {
        let (path, version, deck) = match self.deck_of(file) {
            Some((path, version, deck)) => (path, version, Some(deck)),
            None => {
                let path = path_of(file).filter(|_| picture == 0)?;
                let version = version_of(&path)?;
                (path, version, None)
            }
        };
        let mut read = self.picture.relock();
        if let Some(known) = read.as_ref() {
            if known.path == path && known.version == version && known.picture == picture {
                return Some(Arc::clone(&known.bytes));
            }
        }
        let bytes = match deck {
            Some(deck) => match deck.pictures.get(picture)?.read(&path) {
                Ok(bytes) => Arc::new(bytes),
                Err(failure) => {
                    eprintln!("a phone's picture was not read: {failure}");
                    return None;
                }
            },
            None => Arc::new(super::pictures::small(&path)?),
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
pub(crate) fn piece_of(bytes: &[u8], from: u64, length: usize) -> Piece {
    let start = usize::try_from(from).map_or(bytes.len(), |from| from.min(bytes.len()));
    let end = start.saturating_add(length).min(bytes.len());
    Piece {
        size: bytes.len() as u64,
        changed: None,
        bytes: bytes[start..end].to_vec(),
    }
}

/// Whether what is at `path` is a folder, and its stamp; `None` when there is nothing.
fn found_at(path: &str) -> Option<(bool, super::protocol::Stamp)> {
    let details = std::fs::metadata(path_from_root(path)?).ok()?;
    if details.is_dir() {
        return Some((true, super::protocol::Stamp::default()));
    }
    Some((false, super::protocol::Stamp::of_details(&details)?))
}

impl Desk for AppDesk {
    fn reach(&self) -> Option<Arc<Reach>> {
        Some(crate::remote::app::reach())
    }

    fn paired(&self, name: &str) {
        crate::menus::ffi::leave_paired(name, true);
    }

    fn set_changed(&self) {
        crate::remote::app::set_changed();
    }

    fn let_go_of(&self, key: &str) {
        crate::remote::app::let_go_of(key);
    }

    fn look(&self) -> Option<Arc<crate::remote::protocol::Looks>> {
        crate::remote::dress::looks()
    }

    fn art(&self, name: &str, from: u64, length: usize) -> Option<Piece> {
        crate::remote::dress::piece(name, from, length)
    }

    fn resolve(&self, session: Option<&str>, path: &str) -> Option<String> {
        let (root, folder) = with_own(|columns| {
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
        let id = with_own(|columns| {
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

    fn bring(&self, name: &str, bytes: &[u8]) -> Option<String> {
        let brought = crate::paths::get().bridge().join(BROUGHT);
        match bring_into(&brought, name, bytes) {
            Ok(path) => path.to_str().map(str::to_owned),
            Err(failed) => {
                eprintln!("a file said with a message was not kept: {failed}");
                None
            }
        }
    }

    fn order(&self, session: &str, conversation: &str, line: &str) -> bool {
        // Read and written again: only an order reaches the terminal, whatever was sent.
        northroom_bridge::order::Order::read(line)
            .is_some_and(|order| super::review::submit(session, conversation, &order))
    }

    fn log(
        &self,
        (session, conversation): (&str, &str),
        from: u64,
        follower: u64,
        sink: LogSink,
    ) -> bool {
        let logged = crate::app()
            .sessions
            .relock()
            .get(session)
            .and_then(Terminal::logged);
        let is_it = logged.as_deref() == Some(conversation)
            && crate::terminal::resume::is_conversation_id(conversation);
        if is_it {
            let keeps_in = crate::paths::get().bridge();
            let path = northroom_bridge::log::file(&keeps_in, conversation);
            LOGS.follow(path, session, follower, from, sink);
        }
        is_it
    }

    fn log_taken(&self, session: &str, follower: u64, upto: u64) {
        LOGS.taken(session, follower, upto);
    }

    fn leave_log(&self, session: &str, follower: u64) {
        LOGS.leave(session, follower);
    }

    fn find(&self, path: &str) -> Option<(bool, super::protocol::Stamp)> {
        found_at(path)
    }

    fn checks(&self, session: &str) -> Option<crate::sessions::conversation::gap::Checks> {
        let sessions = crate::app().sessions.relock();
        let folder = sessions.get(session)?.started_in()?;
        drop(sessions);
        let drive = with_own(|columns| columns.workspace().root().to_owned());
        let ceiling = drive.unwrap_or_else(|| folder.clone());
        crate::sessions::conversation::gap::find(&folder, &ceiling)
    }

    fn home(&self) -> Option<String> {
        crate::paths::home().map(|home| home.to_string_lossy().into_owned())
    }

    fn describe(&self, row: &mut super::protocol::Session) {
        let (asked, folders) = {
            let sessions = crate::app().sessions.relock();
            let terminal = sessions.get(&row.id);
            let folders = terminal.map(Terminal::works_in);
            (terminal.and_then(Terminal::asked), folders)
        };
        let folders = folders.unwrap_or_default().into_iter();
        row.works_in = folders.filter_map(|folder| told_path(&folder)).collect();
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

    fn start(&self, folder: Option<&str>, command: Option<&str>) -> Option<String> {
        crate::ffi::start_unshown_for(folder, command)
    }

    fn seen(&self, session: &str) {
        if let Some(terminal) = crate::app().sessions.relock().get(session) {
            terminal.seen();
        }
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

    fn follow(&self, session: &str, follower: u64, extent: Extent, sink: Sink) -> bool {
        // The session is taken out of the list first: following waits for its reader.
        let terminal = crate::app()
            .sessions
            .relock()
            .get(session)
            .map(crate::terminal::Terminal::same);
        terminal.is_some_and(|terminal| {
            terminal.follow(follower, extent, sink);
            true
        })
    }

    fn is_full_screen(&self, session: &str) -> bool {
        // Taken out of the list first, as to follow it.
        let terminal = crate::app()
            .sessions
            .relock()
            .get(session)
            .map(crate::terminal::Terminal::same);
        terminal.is_some_and(|terminal| terminal.is_full_screen())
    }

    fn unfollow(&self, session: &str, follower: u64) {
        if let Some(terminal) = crate::app().sessions.relock().get(session) {
            terminal.unfollow(follower);
        }
    }

    fn show_folders(&self, link: u64, folders: Vec<String>, sink: ViewSink) -> bool {
        let Some(root) = self.drive() else {
            return false;
        };
        let place = |folder: String| match folder.is_empty() {
            true => Some((folder, root.clone())),
            false => path_from_root(&folder).map(|path| (folder, path)),
        };
        VIEWS.show(link, folders.into_iter().filter_map(place).collect(), sink);
        true
    }

    fn drive(&self) -> Option<PathBuf> {
        with_own(|columns| columns.workspace().root().to_owned())
    }

    fn arranged(&self, link: u64) {
        VIEWS.arranged(link);
    }

    fn leave_folders(&self, link: u64) {
        VIEWS.leave(link);
    }

    fn walk(&self, dot_names: DotNames) -> Option<(PathBuf, Walk)> {
        let drive = self.drive()?;
        // What was found is looked at a few times a second (`Service::changes`).
        let walk = Walk::start(drive.clone(), dot_names, || ());
        Some((drive, walk))
    }

    fn arrange(&self, change: &Arrange) -> Result<(), String> {
        if let Arrange::Compress { paths } = change {
            return compress(paths).map_err(|why| why.say(crate::ffi::interface_language()));
        }
        let mut taken = TAKEN.relock();
        let made = with_own(|columns| arrange_in(columns.workspace(), &mut taken, change));
        crate::notify_changed();
        made.unwrap_or(Ok(()))
            .map_err(|refused| refused.say(crate::ffi::interface_language()))
    }

    fn wearer(&self) -> Option<&dyn Wearer> {
        Some(&crate::remote::app::Look)
    }

    fn drive_look(&self) -> Option<DriveLook> {
        with_own(|columns| columns.look())
    }

    fn starts(&self) -> Option<Arc<Starts>> {
        Some(crate::sessions::starts::here())
    }

    fn start_with(&self, agent: &str, option: &str, value: &str) {
        let keeps_in = crate::paths::get().bridge();
        if let Err(error) = northroom_bridge::next::pick(&keeps_in, agent, option, value) {
            eprintln!("what a new session starts with was not kept: {error}");
        }
    }

    fn opened_since(&self, count: usize) -> (Vec<PathBuf>, usize) {
        crate::places::opened_since(count)
    }

    fn tabs(&self) -> Option<Vec<SharedTab>> {
        with_own(Columns::tabs_to_tell)
    }

    fn take_tabs(&self, was: Vec<SharedTab>, now: Vec<SharedTab>) -> bool {
        let (was, now) = (tabs_from_root(was), tabs_from_root(now));
        let taken = with_own(|columns| columns.take_tabs(was, now)).is_some();
        crate::notify_changed();
        taken
    }

    fn set_drive_look(&self, look: DriveLook) -> bool {
        let taken = with_own(|columns| columns.take_look(look)).is_some();
        crate::notify_changed();
        taken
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
        with_own(|columns| {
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
        let read = read_piece(&path, from, length).map(|piece| Piece {
            changed: piece.changed.filter(|_| path_from_root(file).is_some()),
            ..piece
        });
        match read {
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
                read.reading(agent, &crate::paths::home()?, &conversation)?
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
            // One with nothing said yet can be begun with a call.
            let voice = reading.live().voice.clone();
            (!all.is_empty() || replaced > 0 || voice.offers).then(|| Said {
                conversation,
                from,
                total: all.len(),
                parts: parts.to_vec(),
                grows_from: reading.log().grows_from(),
                voice,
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
                grows_from: 0,
                voice: Voice::default(),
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

    fn leave_writes(&self, link: u64) {
        WAITING.relock().retain(|(one, waiting)| {
            if *one == link {
                let _ = std::fs::remove_file(waiting);
            }
            *one != link
        });
    }

    fn write(
        &self,
        link: u64,
        file: &str,
        from: u64,
        bytes: &[u8],
        ends: Option<Ends>,
    ) -> Option<Wrote> {
        let path = writable_path(file).or_else(|| writable_place(file))?;
        let path = with_own(|columns| place_of(&path, columns.workspace().root()))?;
        let wrote = write_piece(&path, link, from, bytes, ends);
        note_waiting(&path, link, ends.is_some() || wrote.is_err());
        match wrote {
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
    with_own(|columns| {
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
    with_own(|columns| {
        let named = path_from_root(file);
        let path = named.or_else(|| columns.workspace().path_of(file).ok())?;
        let free = path.is_file() && columns.workspace().protection_of(&path).is_none();
        free.then_some(path)
    })?
}

/// The path from the root `file` when a new file may be made there: nothing is there yet, and
/// its folder is one of the drive's that may be changed.
fn writable_place(file: &str) -> Option<PathBuf> {
    let path = path_from_root(file).filter(|path| !path.exists())?;
    with_own(|columns| {
        let workspace = columns.workspace();
        let folder = path.parent().filter(|folder| folder.is_dir())?;
        workspace
            .refusal_in(folder)
            .is_none()
            .then_some(path.clone())
    })?
}

/// Where the pieces of a file that `link`'s device writes wait, beside it and hidden, until the
/// last: two devices may write one file at once.
fn waiting_path(path: &Path, link: u64) -> PathBuf {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut named = DefaultHasher::new();
    path.file_name().hash(&mut named);
    path.with_file_name(format!(".{link}-{:x}.nrwrite", named.finish()))
}

/// The files whose pieces wait, each with the link they came on.
static WAITING: Mutex<Vec<(u64, PathBuf)>> = Mutex::new(Vec::new());

/// Notes that pieces of the file at `path` wait, or, when it is `over`, that none do.
fn note_waiting(path: &Path, link: u64, over: bool) {
    let waits = (link, waiting_path(path, link));
    let mut waiting = WAITING.relock();
    if over {
        waiting.retain(|one| *one != waits);
    } else if !waiting.contains(&waits) {
        waiting.push(waits);
    }
}

/// Whether the files at `one` and `other` hold the same.
fn hold_the_same(one: &Path, other: &Path) -> std::io::Result<bool> {
    if std::fs::metadata(one)?.len() != std::fs::metadata(other)?.len() {
        return Ok(false);
    }
    Ok(std::fs::read(one)? == std::fs::read(other)?)
}

/// Takes the piece of the file at `path` that starts at byte `from`. The pieces wait beside
/// the file and take its place together after the last (`ends`), so the file is never half
/// written, unless the file is no longer as `ends` says it was, which leaves it as it is.
pub(crate) fn write_piece(
    path: &Path,
    link: u64,
    from: u64,
    bytes: &[u8],
    ends: Option<Ends>,
) -> std::io::Result<Wrote> {
    let waiting = waiting_path(path, link);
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
    let out = add_piece(waiting, from, bytes, path.exists())?;
    match ends {
        Some(_) if is_database_in_use(path) => {
            Err(std::io::Error::other("a program has the database open"))
        }
        Some(ends) => put_in_place(path, waiting, out, &ends),
        None => Ok(Wrote::More),
    }
}

/// Whether a program has the database at `path` open, by the files SQLite keeps beside it
/// meanwhile: written over, the database would be broken.
fn is_database_in_use(path: &Path) -> bool {
    ["-wal", "-journal"]
        .iter()
        .any(|suffix| crate::sheets::database::beside(path, suffix).exists())
}

/// Adds `bytes` to the waiting file at `waiting`, which holds the `from` bytes before them.
/// While it `stands_in` for a file, only the person may read it: that one may be private. It is
/// begun as a file nothing had made before: its name can be worked out, and a folder from someone
/// else could hold a link by it to a file of the person's.
fn add_piece(
    waiting: &Path,
    from: u64,
    bytes: &[u8],
    stands_in: bool,
) -> std::io::Result<std::fs::File> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    if stands_in {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    #[cfg(not(unix))]
    let _ = stands_in;
    if from == 0 {
        match std::fs::remove_file(waiting) {
            Err(why) if why.kind() != std::io::ErrorKind::NotFound => return Err(why),
            _ => options.write(true).create_new(true),
        };
    } else {
        options.append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
    }
    let mut out = options.open(waiting)?;
    let held = out.metadata()?.len();
    if held != from || from + bytes.len() as u64 > WRITE_MOST_BYTES {
        return Err(std::io::Error::other(
            "a piece out of place, or past the limit",
        ));
    }
    out.write_all(bytes)?;
    Ok(out)
}

/// Puts the whole file `out`, which waits at `waiting`, in the place of the one at `path`, unless
/// that is no longer as `ends` says.
fn put_in_place(
    path: &Path,
    waiting: &Path,
    out: std::fs::File,
    ends: &Ends,
) -> std::io::Result<Wrote> {
    let gone = || std::io::Error::other("the file is gone");
    // What takes long comes before the look at the file, so next to nothing can be written to it
    // between that and its being replaced.
    reach_disk(&out)?;
    let now = Stamp::of(path);
    if now.is_none() && !ends.new {
        return Err(gone());
    }
    let stays = |now: &Stamp| ends.new || ends.was.is_some_and(|was| was != *now);
    if let Some(now) = now.filter(stays) {
        drop(out);
        // Written already, when the link went with the answer: it is what the device has.
        let same = hold_the_same(waiting, path)?;
        std::fs::remove_file(waiting)?;
        return Ok(if same {
            Wrote::Done(now)
        } else {
            Wrote::Kept(now)
        });
    }
    keep_nature(path, &out)?;
    // Said of what was written, not of what is at `path` after: a program there may have written
    // to the file by then, and that change would pass for one the device knows. And said last:
    // an old Mac file's resource fork moves the date as it is copied.
    let stamp = Stamp::of_details(&out.metadata()?).ok_or_else(gone)?;
    std::fs::rename(waiting, path)?;
    Ok(Wrote::Done(stamp))
}

/// Up to `length` bytes of the file at `path` from byte `from`, and the file's size. A folder
/// is not a file to read.
pub(crate) fn read_piece(path: &Path, from: u64, length: usize) -> std::io::Result<Piece> {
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
        changed: Stamp::of_details(&details).map(|stamp| stamp.changed),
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
    fn tell(&self, link: u64, tell: &Tell) {
        let (lane, bytes) = (tell.lane(), tell.encoded());
        #[cfg(unix)]
        if northroom_link::local::is_local(link) {
            if let Some(local) = &self.local {
                local.send(link, lane, bytes);
            }
            return;
        }
        if let Some(host) = self.host.get() {
            host.send(link, lane, bytes);
        }
    }

    /// What `link`'s device was told that has not gone yet.
    fn waiting(&self, link: u64) -> Waiting {
        #[cfg(unix)]
        if northroom_link::local::is_local(link) {
            let local = self.local.as_ref();
            return local.map(|local| local.waiting(link)).unwrap_or_default();
        }
        let host = self.host.get();
        host.map(|host| host.waiting(link)).unwrap_or_default()
    }

    /// Takes back the terminals' output that waits to go to `link`'s device.
    fn skip_output(&self, link: u64) {
        #[cfg(unix)]
        if northroom_link::local::is_local(link) {
            if let Some(local) = &self.local {
                local.skip_output(link);
            }
            return;
        }
        if let Some(host) = self.host.get() {
            host.skip_output(link);
        }
    }

    /// Where devices dial this computer, once it is listened for them.
    fn address(&self) -> Option<northroom_link::Address> {
        self.host.get().map(Host::address)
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
            carriers.tell(link, &fetch.answer());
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
        carriers.tell(link, &told);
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
        service.after(Done::open(&folder.join(done::FILE)));
        // A followed session's output goes out as it is written, not with the answers. The
        // hold on the carriers is weak, so it does not keep the link alive.
        let carrying = Arc::downgrade(&carriers);
        let (waiting, skipping) = (Weak::clone(&carrying), Weak::clone(&carrying));
        service.carried_by(
            Arc::new(move |link, tell: Tell| {
                if let Some(carriers) = carrying.upgrade() {
                    carriers.tell(link, &tell);
                }
            }),
            Arc::new(move |link| {
                let carriers = waiting.upgrade();
                carriers.map(|on| on.waiting(link)).unwrap_or_default()
            }),
            Arc::new(move |link| {
                if let Some(carriers) = skipping.upgrade() {
                    carriers.skip_output(link);
                }
            }),
        );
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
        let permit = crate::rules::permit()?;
        let host = Host::start(permit, secret, relays, self.events.clone())?;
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
        let listened = self.carriers.host.get().is_some();
        self.listen(relays_of(&settings))?;
        if !listened {
            self.tells_where(AppDesk::default());
        }
        Ok(())
    }

    /// Finds where devices dial this computer, on a thread of its own since a relay takes a moment
    /// to reach, for the person's other devices to be told (`remote::set`).
    pub fn tells_where(&self, desk: impl Desk + Send + 'static) {
        // Weak, so the wait does not keep the link alive.
        let (carriers, service) = (Arc::downgrade(&self.carriers), Arc::clone(&self.service));
        let relayed = self.relayed.load(Ordering::Relaxed);
        let find = move || {
            let asked = Instant::now();
            while let Some(address) = carriers.upgrade().and_then(|carriers| carriers.address()) {
                if !relayed || address.relay.is_some() || asked.elapsed() >= RELAY_WAIT {
                    return service.relock().stands_at(at_of(&address), &desk);
                }
                std::thread::sleep(RELAY_ASKED_EVERY);
            }
        };
        let started = std::thread::Builder::new()
            .name("northroom-where".to_owned())
            .spawn(find);
        if let Err(failed) = started {
            eprintln!("phone link\twhere this computer is was not looked up: {failed}");
        }
    }

    /// The person's devices, for one of the computers this one reaches (`Service::set`).
    pub fn set(&self, desk: &dyn Desk) -> Option<Set> {
        self.service.relock().set(desk)
    }

    /// Takes over what a computer this one reaches `said` of the person's devices
    /// (`Service::hears_set`).
    pub fn hears_set(&self, said: &Set, desk: &dyn Desk) {
        let out = self.service.relock().hears_set(said, desk);
        send(&self.carriers, &self.fetchers, out);
        crate::notify_changed();
    }

    /// The person just paired this computer with another, by that one's code.
    pub fn joins(&self, desk: &dyn Desk) {
        self.service.relock().joins(desk);
    }

    /// The device with `key` took this computer out of the set (`Service::is_left_by`).
    pub fn is_left_by(&self, key: &Key, desk: &dyn Desk) {
        let out = self.service.relock().is_left_by(key, desk);
        send(&self.carriers, &self.fetchers, out);
        crate::notify_changed();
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

    /// Every paired device, and whether it is connected.
    pub fn devices_seen(&self) -> Vec<(crate::remote::devices::Device, bool)> {
        let service = self.service.relock();
        let devices = service.devices().list().iter();
        devices
            .map(|device| (device.clone(), service.is_connected(&device.key)))
            .collect()
    }

    /// Forgets the device with `key` among the app's own, giving a terminal it watched its size
    /// back.
    pub fn forget_for_app(&self, key: &Key) -> std::io::Result<()> {
        self.forget(key, &AppDesk::default())
    }

    /// `set`, `hears_set`, `joins` and `is_left_by` for the app's own link.
    pub fn set_for_app(&self) -> Option<Set> {
        self.set(&AppDesk::default())
    }

    pub fn hears_set_for_app(&self, said: &Set) {
        self.hears_set(said, &AppDesk::default());
    }

    pub fn joins_for_app(&self) {
        self.joins(&AppDesk::default());
    }

    pub fn is_left_by_for_app(&self, key: &Key) {
        self.is_left_by(key, &AppDesk::default());
    }

    /// Forgets the device with `key` and ends its links. An error says it could not be saved
    /// (`Service::forget`).
    pub fn forget(&self, key: &Key, desk: &dyn Desk) -> std::io::Result<()> {
        let (out, saved) = self.service.relock().forget(key, desk);
        send(&self.carriers, &self.fetchers, out);
        saved
    }
}

/// Listens at this computer's own `socket`, or says in the log why not: the path is too long
/// for a socket, or another Northroom already listens there.
#[cfg(unix)]
fn listen_here(socket: &Path, events: &Sender<Event>) -> Option<northroom_link::local::Local> {
    let started = crate::rules::permit().map_err(northroom_link::Error::from);
    let started = started
        .and_then(|permit| northroom_link::local::Local::start(permit, socket, events.clone()));
    match started {
        Ok(local) => Some(local),
        Err(failed) => {
            eprintln!("phone link\tthis computer's own socket is not listened at: {failed}");
            None
        }
    }
}

/// `address` as the person's other devices are told it, the same however its parts are listed.
fn at_of(address: &northroom_link::Address) -> At {
    let mut direct: Vec<String> = address.direct.iter().map(ToString::to_string).collect();
    #[cfg(test)]
    tests::on_this_machine(&mut direct);
    direct.sort_unstable();
    At {
        key: crate::remote::devices::key_hex(&address.key),
        relay: address.relay.clone(),
        direct,
    }
}

fn send(carriers: &Carriers, fetchers: &Fetchers, out: Vec<Out>) {
    for out in out {
        match out {
            Out::Tell(link, tell) => carriers.tell(link, &tell),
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
    let Ok(permit) = crate::rules::permit() else {
        return;
    };
    match post(permit, &relay(), body) {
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
    let (mut looked, mut told) = (Instant::now(), Instant::now());
    // The loop's own hold on the carriers must not keep them alive: it ends when `Link` drops
    // its one.
    while Arc::strong_count(carriers) > 1 {
        let echoes = service.relock().awaits_echo(Instant::now());
        match happened.recv_timeout(if echoes { ECHO_EVERY } else { CHANGES_EVERY }) {
            Ok(event) => {
                stands(carriers, service, &event, desk);
                send(carriers, fetchers, answer(service, event, desk));
            }
            Err(RecvTimeoutError::Timeout) if echoes && told.elapsed() < CHANGES_EVERY => {
                let out = service.relock().echoes(desk, Instant::now());
                send(carriers, fetchers, out);
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        told = Instant::now();
        send(carriers, fetchers, changes(service, desk));
        if looked.elapsed() < NOTICES_EVERY {
            continue;
        }
        looked = Instant::now();
        hand_on(posting.as_ref(), notices(service, desk));
    }
    // The app may run on: a terminal a device watched gets its own size back.
    service.relock().all_closed(desk);
}

/// Has `service` know where this computer is reached now, when `event` is a device that comes in: it
/// may come by a network this computer was not on before.
fn stands(carriers: &Carriers, service: &Mutex<Service>, event: &Event, desk: &dyn Desk) {
    let came = matches!(event, Event::Opened { .. });
    if let Some(address) = came.then(|| carriers.address()).flatten() {
        service.relock().stands_at(at_of(&address), desk);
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
