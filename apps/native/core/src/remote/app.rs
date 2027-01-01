//! The app's one link for devices (ADR-0016): at launch it listens at this computer's own
//! socket, and devices dial it by key once a phone or another computer is paired, or Connect
//! Device asks, so a computer nobody paired listens to no network. With it, the app's links out
//! to the computers this one paired with (`reach`).

use crate::columns::{DriveLook, SharedTab, TabsTold};
use crate::commands::files::Walk;
use crate::remote::alike::{Kept, Wearer};
use crate::remote::devices::{key_hex, parse_key_hex, Devices, Key, FILE};
use crate::remote::reach::{
    Awaited, Events, Failed, Family, FarPage, FarSession, Reach, Seen, Standing,
};
use crate::remote::run::Link;
use crate::remote::set::Set;
use crate::sessions::begin::First;
use crate::sessions::starts::Starts;
use crate::settings::appearance::Settings;
use crate::strings::{format, key, text};
use crate::terminal::launch::Elsewhere;
use crate::terminal::{Palette, Terminal, ViewSize};
use crate::Relock;
use northroom_link::rules::Closed;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

static LINK: Mutex<Option<Link>> = Mutex::new(None);
static REACH: Mutex<Option<Arc<Reach>>> = Mutex::new(None);

/// How the app looks, for the computers it is linked with either way.
pub struct Look;

impl Wearer for Look {
    fn since(&self) -> u64 {
        crate::ffi::with_appearance(|settings| settings.since)
    }

    fn settings(&self) -> Settings {
        crate::ffi::with_appearance(|settings| settings.clone())
    }

    fn follow(&self, changed: u64, appearance: Kept) {
        crate::ffi::follow_appearance(changed, appearance);
    }
}

/// The person changed how the app looks, here or on another computer: the ones this one is linked
/// to hear of it. The ones linked to this one are told as they are of any change there
/// (`Service::changes`). Told on a thread of its own: a theme of the person's is read whole for it,
/// and they may be pressing through several.
pub fn look_changed() {
    let Some(reach) = reach_if_open() else {
        return;
    };
    apart("look", move || reach.look_changed());
}

/// Does `work` on a thread of its own, called `name`.
fn apart(name: &str, work: impl FnOnce() + Send + 'static) {
    let named = std::thread::Builder::new().name(name.to_owned());
    if let Err(failed) = named.spawn(work) {
        eprintln!("computers\t{name} did not start: {failed}");
    }
}

/// The person's devices, for the computers this one reaches: the link's own list.
struct Own;

impl Family for Own {
    fn set(&self) -> Option<Set> {
        LINK.relock().as_ref()?.set_for_app()
    }

    fn joined(&self, name: &str) {
        // From now on it is dialled itself, by every device of the person's.
        let mut link = LINK.relock();
        match started(&mut link) {
            Ok(link) => link.joins_for_app(),
            Err(failed) => eprintln!("phone link\tdid not start: {failed}"),
        }
        drop(link);
        crate::menus::ffi::leave_paired(name, true);
    }

    fn not_joined(&self, name: &str) {
        crate::menus::ffi::leave_paired(name, false);
    }

    fn heard(&self, said: &Set) {
        if let Some(link) = LINK.relock().as_ref() {
            link.hears_set_for_app(said);
        }
    }

    fn taken_out(&self, device: &str) {
        if let (Some(link), Some(key)) = (LINK.relock().as_ref(), parse_key_hex(device)) {
            link.is_left_by_for_app(&key);
        }
    }
}

/// The person's devices changed: the computers this one reaches hear of it. On a thread of its
/// own, since whoever says so holds the link.
pub(crate) fn set_changed() {
    if let Some(reach) = reach_if_open() {
        apart("devices", move || reach.say_set());
    }
}

/// The computer dialled by `key` is the person's no more. As `set_changed`.
pub(crate) fn let_go_of(key: &str) {
    let key = key.to_owned();
    apart("devices", move || {
        crate::places::forget(&key);
        if let Some(reach) = reach_if_open() {
            reach.forget(&key);
        }
    });
}

/// The links to the computers this one paired with, opened when first needed.
pub(crate) fn reach() -> Arc<Reach> {
    let mut reach = REACH.relock();
    Arc::clone(reach.get_or_insert_with(|| {
        let events = Events {
            changed: Box::new(crate::notify_changed),
            started: Box::new(|key, token, session| {
                crate::places::started(key, session);
                crate::sessions::begin::started(token, key, session);
            }),
            ended: Box::new(crate::places::ended),
            opened: Box::new(crate::places::opened_there),
            let_go: Box::new(|left| {
                crate::ffi::to_trash(left);
            }),
            failed: Box::new(failed),
            look: Box::new(Look),
            family: Box::new(Own),
        };
        let folder = crate::paths::get().support;
        Arc::new(Reach::open(
            &folder,
            crate::remote::run::computer_name(),
            events,
        ))
    }))
}

/// Something the person asked of another computer was not done: they are told, and what they
/// wrote is put back in the box it came from.
fn failed(failed: Failed) {
    use crate::sessions::begin;
    let language = crate::ffi::interface_language();
    let of = |computer: &str| {
        format(
            language,
            key::SESSIONS_NOT_SAID_DETAIL,
            &[("computer", computer)],
        )
    };
    let of_file = |computer: &str, file: &Path| {
        let file = file
            .file_name()
            .unwrap_or(file.as_os_str())
            .to_string_lossy();
        let named = [("file", &*file), ("computer", computer)];
        format(language, key::SESSIONS_NOT_SAID_FILE, &named)
    };
    let (title, detail) = match failed {
        Failed::Change { why } => (key::DIALOG_UPDATE_FAILED, why),
        Failed::File { computer, file } => (key::DIALOG_ADD_FAILED, of_file(&computer, &file)),
        Failed::Message {
            computer,
            session,
            words,
            files,
            refused,
        } => {
            let session = session.map(|(computer, session)| Elsewhere { computer, session });
            begin::give_back(session.as_ref(), First { words, files });
            let why = refused.map_or_else(|| of(&computer), |file| of_file(&computer, &file));
            (key::SESSIONS_NOT_SAID, why)
        }
        Failed::Start { computer, token } => {
            begin::refused(&token);
            let named = [("computer", computer.as_str())];
            let why = format(language, key::SESSIONS_NOT_STARTED_DETAIL, &named);
            (key::SESSIONS_NOT_STARTED, why)
        }
    };
    crate::menus::ffi::leave_notice(text(language, title), detail);
}

/// The links, if they were opened: a computer that paired with none has none to open.
fn reach_if_open() -> Option<Arc<Reach>> {
    REACH.relock().clone()
}

/// The computers this one paired with, and the sessions each lists.
pub fn computers() -> Vec<Seen> {
    reach_if_open().map_or_else(Vec::new, |reach| reach.computers())
}

/// What `far`'s computer says of it.
pub fn session(far: &Elsewhere) -> Option<FarSession> {
    reach_if_open()?.session(&far.computer, &far.session)
}

/// Pairs with the computer that showed the pairing `link`. False when the text is not one.
pub fn pair_with(link: &str) -> bool {
    reach().pair(link)
}

/// Adds the machine `ssh` reaches at what was `typed`. False when that is no SSH target.
pub fn add_machine(typed: &str) -> bool {
    reach().add_machine(typed)
}

/// Ends `far` on its computer.
pub fn end(far: &Elsewhere) {
    if let Some(reach) = reach_if_open() {
        reach.end(&far.computer, &far.session);
    }
}

/// The person has `far` before them: that computer need not say that it waits for them.
pub fn see(far: &Elsewhere) {
    if let Some(reach) = reach_if_open() {
        reach.see(&far.computer, &far.session);
    }
}

/// Asks the computer with `key` to start a session in the folder that is `here`, running
/// `command` first when it is given one. It opens here once that computer says which it is.
/// Returns what the asking goes by, or `None` when that computer can't be asked now.
pub fn start(key: &str, here: &Path, command: Option<&str>) -> Option<String> {
    reach_if_open()?.start(key, here, command)
}

/// A terminal here that shows `far`.
pub fn show(far: &Elsewhere, view: ViewSize, palette: Palette) -> Option<Terminal> {
    reach_if_open()?.show(&far.computer, &far.session, view, palette)
}

/// The folder here that is the drive of the computer with `key`, and what it is called.
pub fn drive(key: &str) -> Option<(PathBuf, String)> {
    reach_if_open()?.drive(key)
}

/// The window has these folders and files of the computer with `key` in view, by their paths
/// here.
pub fn view(key: &str, folders: Vec<PathBuf>, files: Vec<PathBuf>) {
    if let Some(reach) = reach_if_open() {
        reach.view(key, folders, files);
    }
}

/// How the drive of the computer with `key` looks, its files by their paths here, once that
/// computer said and unless another look is on its way to it.
pub fn look(key: &str) -> Option<DriveLook> {
    reach_if_open()?.look(key)
}

/// The drive of the computer with `key` was made to look so here: it is to look so there.
pub fn set_look(key: &str, look: &DriveLook) {
    if let Some(reach) = reach_if_open() {
        reach.set_look(key, look);
    }
}

/// The tabs of the drive of the computer with `key`, its files by their paths here, once that
/// computer said and unless it is asked to change them.
pub fn tabs(key: &str) -> Option<TabsTold> {
    reach_if_open()?.tabs(key)
}

/// The tabs of the drive of the computer with `key` were `was` there and here, and are `now` here:
/// the same is done to them there.
pub fn set_tabs(key: &str, was: Vec<SharedTab>, now: Vec<SharedTab>) {
    if let Some(reach) = reach_if_open() {
        reach.set_tabs(key, was, now);
    }
}

/// Whether the file `here` of the computer with `key`, which the window has open, is there as well
/// by now.
pub fn is_there(key: &str, here: &Path) -> bool {
    reach_if_open().is_some_and(|reach| reach.is_there(key, here))
}

/// What was at `from` in another computer's drive here was moved to `to`: it is moved there.
pub fn move_there(from: &Path, to: &Path) {
    if let Some(reach) = reach_if_open() {
        reach.moved(from, to);
    }
}

/// What is at `from` in another computer's drive is copied to `to` by that computer. Something
/// stands for it there until it is.
pub fn copy_there(from: &Path, to: &Path) -> std::io::Result<()> {
    let reach = reach_if_open().ok_or_else(|| std::io::Error::other("no computer is paired"))?;
    reach.copy(from, to)
}

/// These files of another computer's drive are put in one archive by that computer.
pub fn compress_there(files: Vec<PathBuf>) {
    if let Some(reach) = reach_if_open() {
        reach.compress(files);
    }
}

/// What a new session of the computer with `key` can start with, as it last said.
pub fn starts(key: &str) -> Option<Starts> {
    reach_if_open()?.starts(key)
}

/// The next conversation of `agent` on the computer with `key` starts with `option` at `value`.
pub fn starts_with(key: &str, agent: &str, option: &str, value: &str) {
    if let Some(reach) = reach_if_open() {
        reach.start_with(key, agent, option, value);
    }
}

/// Walks the drive of the computer with `key` there, for what is searched in it (`Reach::search`).
pub fn search(key: &str, hidden: bool) -> Option<Walk> {
    reach_if_open()?.search(key, hidden)
}

/// Makes what a search found at `path` in another computer's drive known here (`Reach::place`).
pub fn place(path: &Path) {
    if let Some(reach) = reach_if_open() {
        reach.place(path);
    }
}

/// Whether what is at `path` is another computer's, here or not.
pub fn is_elsewhere(path: &Path) -> bool {
    reach_if_open().is_some_and(|reach| reach.is_elsewhere(path))
}

/// Whether what is in the folder at `path`, another computer's, is not known (`Reach::unlisted`).
pub fn unlisted(path: &Path) -> Option<Standing> {
    reach_if_open()?.unlisted(path)
}

/// Whether the file at `path` is another computer's and is not here yet. It is not asked for.
pub fn stands_in(path: &Path) -> bool {
    reach_if_open().is_some_and(|reach| reach.stands_in(path))
}

/// Puts what is at `path` in another computer's drive in that computer's trash. Returns where
/// what was here of it waits, to be put back from.
pub fn trash_there(path: &Path) -> std::io::Result<Option<PathBuf>> {
    let reach = reach_if_open().ok_or_else(|| std::io::Error::other("no computer is paired"))?;
    reach.trash(path)
}

/// Copies the file at `path` here from the computer whose it is, if it is one's and not here
/// yet: `notify_changed` tells when it is.
pub fn want(path: &Path) {
    if let Some(reach) = reach_if_open() {
        reach.want(path);
    }
}

/// How the file at `path` stands while it is another computer's and is not here yet: it is asked
/// for, and `notify_changed` tells when it is. Quick enough for the window's thread.
pub fn awaited(path: &Path) -> Option<Awaited> {
    reach_if_open()?.awaited(path)
}

/// Whether the file at `path` is another computer's and is not here yet, for its picture on a
/// row. It is asked for unless it is long: a row's picture is not worth a film's copy.
pub fn row_picture_awaited(path: &Path) -> bool {
    /// About what a phone's photo takes.
    const COPIED_FOR_A_ROW_MOST_BYTES: u64 = 4 * 1024 * 1024;
    let Some(reach) = reach_if_open().filter(|reach| reach.stands_in(path)) else {
        return false;
    };
    let length = std::fs::metadata(path).map_or(0, |details| details.len());
    if length <= COPIED_FOR_A_ROW_MOST_BYTES {
        reach.want(path);
    }
    true
}

/// As `want`, and waits until it is here, or can't be. True for a file of this computer's own.
/// Not for the window's thread.
pub fn whole(path: &Path) -> bool {
    const PATIENCE: Duration = Duration::from_secs(60);
    reach_if_open().is_none_or(|reach| reach.whole(path, PATIENCE))
}

/// The page of the HTML file at `path` when it is another computer's, which then answers what the
/// page asks of its databases.
pub fn page(path: &Path) -> Option<FarPage> {
    reach_if_open()?.page(path)
}

/// Where the file at `there` on the computer with `key` is here.
pub fn here(key: &str, there: &str) -> Option<PathBuf> {
    reach_if_open()?.here(key, there)
}

/// Opens the link unless it is open. Its error is in words for a notice.
fn opened(link: &mut Option<Link>) -> Result<&Link, String> {
    if link.is_none() {
        *link = Some(Link::open_for_app().map_err(|failed| failed.to_string())?);
    }
    link.as_ref().ok_or_else(String::new)
}

/// Opens the link unless it is open, and lets devices dial it by key.
fn started(link: &mut Option<Link>) -> Result<&Link, String> {
    let link = opened(link)?;
    link.listen_for_app().map_err(|failed| failed.to_string())?;
    Ok(link)
}

/// Whether a phone was ever paired with this computer.
fn has_devices() -> bool {
    let file = crate::paths::get().support.join(FILE);
    !Devices::open(&file, || [0; 32]).list().is_empty()
}

/// Something paired with this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paired {
    pub key: Key,
    pub name: String,
    pub connected: bool,
    /// It is a computer this one connects to, whose drive is shown here.
    pub shown: bool,
    /// When it was last connected to this computer, in seconds since 1970, if that is known.
    pub seen: Option<u64>,
}

/// Everything paired with this computer, each once: the phones and the computers that only
/// connect to it, then the computers it connects to. The link for the first runs whenever one is
/// paired.
pub fn devices() -> Vec<Paired> {
    let connecting = LINK
        .relock()
        .as_ref()
        .map_or_else(Vec::new, Link::devices_seen);
    let reach = reach_if_open();
    let is_shown = |device: &str| {
        let reach = reach.as_ref();
        reach.is_some_and(|reach| reach.dialled_as(device).is_some())
    };
    let connecting = connecting.into_iter().filter_map(|(device, connected)| {
        (!is_shown(&device.key)).then_some(Paired {
            key: parse_key_hex(&device.key)?,
            name: device.name,
            connected,
            shown: false,
            seen: device.seen,
        })
    });
    let connected_to = computers().into_iter().filter_map(|computer| {
        Some(Paired {
            key: parse_key_hex(&computer.key)?,
            name: computer.name,
            connected: computer.standing == Standing::Connected,
            shown: true,
            seen: None,
        })
    });
    connecting.chain(connected_to).collect()
}

/// Whether anything connects to this computer by its key.
pub fn is_connected_to() -> bool {
    let link = LINK.relock();
    link.as_ref().is_some_and(|link| !link.devices().is_empty())
}

/// Forgets what is paired under `key`, a device of this computer or a computer it connects
/// to, and ends its links. Its error is in words.
pub fn forget(key: &Key) -> Result<(), String> {
    // A computer of the person's set is let in by another key than it is dialled by, and every
    // device hears that this one is out.
    let mut device = *key;
    if let Some(reach) = reach_if_open() {
        let key = key_hex(key);
        let dials_with = reach.dials_with(&key);
        device = dials_with
            .and_then(|key| parse_key_hex(&key))
            .unwrap_or(device);
        crate::places::forget(&key);
        reach.forget(&key);
    }
    let link = LINK.relock();
    let Some(link) = link.as_ref() else {
        return Ok(());
    };
    link.forget_for_app(&device)
        .map_err(|failed| failed.to_string())
}

/// Starts the links at launch: the one devices connect to when one is paired, so it can
/// reconnect, and the ones out to the computers this one paired with.
#[no_mangle]
pub extern "C" fn nr_phone_link_start() {
    let mut closed = CLOSED.relock();
    // Followed before they are read, so no change falls between the two.
    match crate::rules::follow(rules_changed) {
        Ok(following) => *RULES.relock() = Some(following),
        Err(why) => eprintln!("rules\ta change to them is not heard: {why}"),
    }
    *closed = crate::rules::permit().err();
    log_rules(closed.as_ref());
    open_links();
}

/// Why the rules of this computer forbid links, as those here last heard it.
static CLOSED: Mutex<Option<Closed>> = Mutex::new(None);
/// Hears of changes to the rules for as long as this program runs.
static RULES: Mutex<Option<crate::rules::Following>> = Mutex::new(None);
/// What a program that is there only to be reached does once nothing may reach it.
static ONCE_CLOSED: OnceLock<fn()> = OnceLock::new();

/// The rules of this computer may have changed. When they did, every link ends, and those they
/// allow now are made again: what is paired stays paired meanwhile.
fn rules_changed() {
    let mut was = CLOSED.relock();
    let closed = crate::rules::permit().err();
    if *was == closed {
        return;
    }
    was.clone_from(&closed);
    log_rules(closed.as_ref());
    // Let go of outside its lock: that waits for the devices to be told.
    let ended = LINK.relock().take();
    drop(ended);
    open_links();
    if let Some(reach) = reach_if_open() {
        reach.rules_changed();
    }
    crate::remote::stay::rules_changed();
    crate::notify_changed();
    if let Some(leave) = ONCE_CLOSED.get().filter(|_| closed.is_some()) {
        leave();
    }
}

/// Writes down what the rules forbid, and what they say that this version does not know.
fn log_rules(closed: Option<&Closed>) {
    let unknown = northroom_link::rules::unknown();
    if closed.is_none() && unknown.is_empty() {
        return;
    }
    let says = closed.map(ToString::to_string).unwrap_or_default();
    eprintln!("rules\t{says} not known here: {unknown:?}");
    crate::diagnostics::write_with(
        crate::diagnostics::Level::Warn,
        "this computer has rules",
        &serde_json::json!({ "closed": says, "not_known": unknown }),
    );
}

/// Opens the links to and from what is paired with this computer, those that are not open and
/// that its rules allow.
fn open_links() {
    if Reach::keeps_any(&crate::paths::get().support) {
        reach();
    }
    // This computer's own socket is listened at from the start, so another computer the
    // person signs in from reaches it (`remote::host`); devices dial it by key only once one
    // is paired.
    let mut link = LINK.relock();
    let started = if has_devices() {
        started(&mut link).map(|_| ())
    } else {
        opened(&mut link).map(|_| ())
    };
    if let Err(failed) = started {
        eprintln!("phone link\tdid not start: {failed}");
    }
}

/// Starts the link for the host with no window (`remote::host`): it listens at this
/// computer's own socket, and devices dial it by key when any is paired. False when neither can
/// be, which leaves the host nothing to serve through. Windows has no such socket. Once the rules
/// of this computer forbid all of it, `leave` is called.
pub(crate) fn start_for_host(leave: fn()) -> bool {
    let _ = ONCE_CLOSED.set(leave);
    nr_phone_link_start();
    let allowed = CLOSED.relock().is_none();
    let link = LINK.relock();
    allowed
        && link
            .as_ref()
            .is_some_and(|link| cfg!(windows) || link.listens_here())
}

/// Ends the host's links, and with them its socket.
pub(crate) fn stop_for_host() {
    *LINK.relock() = None;
}

/// A fresh pairing link to show, starting the link if it does not run.
pub fn invite() -> Result<String, String> {
    started(&mut LINK.relock())?
        .invite()
        .ok_or_else(String::new)
}

/// The share of its time the pairing link on screen still has. Nothing once a phone has used
/// it or it has gone stale.
pub fn invite_left() -> f64 {
    LINK.relock().as_ref().map_or(0.0, Link::invite_left)
}

/// Takes the pairing link off screen.
pub fn withdraw_invite() {
    if let Some(link) = LINK.relock().as_ref() {
        link.withdraw_invite();
    }
}
