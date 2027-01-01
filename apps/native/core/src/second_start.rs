//! A second start of the app while its window is open. What it was to open goes to that window, and
//! the second start ends, so a person has one window for their drive on every system (ADR-0024). A
//! Mac does this by itself for what `open` and the Finder open; Windows and Linux start the program
//! again, and two windows would write the same tabs over each other.
//!
//! The open window listens at a door only the person's programs can enter (`northroom_bridge::door`),
//! named for the program and the folder it keeps its files in, so a build of one's own beside the
//! installed app, and a check in folders of its own, each open a window as before. A second start
//! says what it was given in a line of JSON and ends once it hears that the window has it. When it
//! hears nothing in time, or that the window is closing, it opens a window itself: what a person
//! opens is never lost to an app that hangs.
//!
//! The two may be of different versions, so the line only grows, and what one end does not know it
//! passes over.
//!
//! With no window open, a start while the setup replaces the program on Windows opens none either
//! (`setup`).

use crate::columns::Arrival;
use crate::Relock;
use northroom_bridge::door::{self, Door, Stream};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the open window has to take what it is handed. It may itself be just starting.
const TAKEN_WITHIN: Duration = Duration::from_secs(10);
/// How long a second start waits to hear: longer, so that it hears of a window that did not.
const HEARD_WITHIN: Duration = Duration::from_secs(12);
/// How long a window that closes, or was just opened, has to let go of the door or to answer at it.
const SETTLES_WITHIN: Duration = Duration::from_secs(3);
const ASKED_AGAIN_AFTER: Duration = Duration::from_millis(20);
/// The longest line either end reads. No path or address is near it.
const LINE_MOST_BYTES: u64 = 256 * 1024;
/// How much of its digest names a door.
const NAME_LETTERS: usize = 16;

/// Who started the app a second time, as far as the system says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartedBy {
    /// The person, from the program they are in: a file pressed in File Explorer.
    Person,
    /// Something out of the person's sight, such as an agent or a scheduled job, or nobody knows.
    Program,
}

/// What a second start hands to the open window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handed {
    /// What it was given to open, if anything.
    pub arrival: Option<Arrival>,
    pub by: StartedBy,
}

impl Handed {
    /// What this start was given: `said`, its first argument, a web address or a path from the
    /// folder it was started in.
    pub fn of(said: Option<&str>) -> Self {
        Self {
            arrival: said.map(arrival_of),
            by: started_by(),
        }
    }

    /// Whether the window comes forward for it. A start with nothing to open asks for the window
    /// itself. A file an agent opens leaves the person where they are, and waits in its tab.
    pub fn comes_forward(&self) -> bool {
        self.arrival.is_none() || self.by == StartedBy::Person
    }

    fn line(&self) -> String {
        let mut line = match &self.arrival {
            Some(Arrival::File(path)) => json!({ "file": path.to_string_lossy() }),
            Some(Arrival::Page(address)) => json!({ "page": address }),
            None => json!({}),
        };
        line["person"] = json!(self.by == StartedBy::Person);
        format!("{line}\n")
    }

    fn read(line: &str) -> Option<Self> {
        let said: Value = serde_json::from_str(line).ok()?;
        let text = |key: &str| said.get(key)?.as_str().map(str::to_owned);
        let file = text("file").map(|path| Arrival::File(PathBuf::from(path)));
        let person = said.get("person")?.as_bool()?;
        Some(Self {
            arrival: file.or_else(|| text("page").map(Arrival::Page)),
            by: if person {
                StartedBy::Person
            } else {
                StartedBy::Program
            },
        })
    }
}

/// `said` as what it names. The open window works in another folder, so a path is told whole.
fn arrival_of(said: &str) -> Arrival {
    if crate::web::follow(said, true, false) == crate::web::Follow::Tab {
        return Arrival::Page(said.to_owned());
    }
    let path = Path::new(said);
    Arrival::File(std::path::absolute(path).unwrap_or_else(|_| path.to_owned()))
}

/// The person, when the program that started this one is the one they are in: its window is in
/// front, or it is the system's own, which draws the desktop, the taskbar and the folders. What the
/// system lets come forward says less: a program out of sight may too, when what started it might,
/// and any may once the person has touched nothing for a while.
#[cfg(windows)]
fn started_by() -> StartedBy {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetShellWindow};
    // SAFETY: each asks the system for one of its windows.
    let theirs = unsafe { [GetForegroundWindow(), GetShellWindow()] };
    let mut theirs = theirs.into_iter().filter_map(program_of);
    match starter() {
        Some(starter) if theirs.any(|program| program == starter) => StartedBy::Person,
        _ => StartedBy::Program,
    }
}

/// The process whose window `window` is; `None` for no window.
#[cfg(windows)]
fn program_of(window: windows::Win32::Foundation::HWND) -> Option<u32> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut process = 0;
    // SAFETY: the system writes the number to `process`, and nothing for a window that is gone.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    (process != 0).then_some(process)
}

/// The process that started this one.
#[cfg(windows)]
fn starter() -> Option<u32> {
    use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
    use windows::Win32::System::Threading::{GetCurrentProcess, PROCESS_BASIC_INFORMATION};
    let mut about = PROCESS_BASIC_INFORMATION::default();
    // SAFETY: the system writes at most the size it is told to `about`, which has it.
    unsafe {
        NtQueryInformationProcess(
            GetCurrentProcess(),
            ProcessBasicInformation,
            (&raw mut about).cast(),
            size_of::<PROCESS_BASIC_INFORMATION>() as u32,
            std::ptr::null_mut(),
        )
    }
    .ok()
    .ok()?;
    u32::try_from(about.InheritedFromUniqueProcessId).ok()
}

/// A Mac's own openings come another way, and Linux offers the app for no file, so what starts it
/// with one is a command.
#[cfg(not(windows))]
fn started_by() -> StartedBy {
    StartedBy::Program
}

/// What became of a start.
pub enum Start {
    /// The open window has what this one was given: there is nothing left to do.
    HandedOver,
    /// This one opens a window, and listens for later starts when it can.
    Opens(Option<Listening>),
}

/// Hands what this start was given to the window this program already has open, or listens for
/// later starts. `wake` is called, on another thread, when there is something to `take`.
pub fn start(said: Option<&str>, wake: fn()) -> Start {
    let Some(program) = crate::update::package::started_from() else {
        return Start::Opens(None);
    };
    let place = Place::of(&crate::paths::get().support, &program);
    place.start(&Handed::of(said), wake, setup::is_told)
}

/// The setup that replaces this program (`scripts/windows/northroom.iss`). It holds an event of the
/// system's for as long as it does, named for the folder it installs into. A start meanwhile would
/// run from files half of one version and half of another, and keep the rest from being replaced: it
/// sets the event and ends, and the setup opens the app once it is done. What that start was to open
/// is not kept.
///
/// The setup is the next version's, so this name and what setting it means are never changed.
#[cfg(windows)]
mod setup {
    use std::path::Path;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};

    /// The event of a setup that installs into `folder`. Its name has no `\`, which would stand for
    /// a folder of the system's own, and only ASCII letters made small, as Inno Setup makes them.
    pub(super) fn event_for(folder: &Path) -> HSTRING {
        let folder = folder.to_string_lossy().to_ascii_lowercase();
        format!("Local\\northroom-setup-{}", folder.replace('\\', "/")).into()
    }

    /// Tells the setup that works in this program's folder that the app was started. False when
    /// none does.
    pub(super) fn is_told() -> bool {
        let program = std::env::current_exe().ok();
        let folder = program.as_deref().and_then(Path::parent);
        folder.is_some_and(|folder| tell(&event_for(folder)))
    }

    pub(super) fn tell(event: &HSTRING) -> bool {
        // SAFETY: opens an event by its name, sets it and lets it go.
        unsafe {
            let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, event) else {
                return false;
            };
            let told = SetEvent(event).is_ok();
            let _ = CloseHandle(event);
            told
        }
    }
}

#[cfg(not(windows))]
mod setup {
    /// Another system's update is in place at once.
    pub(super) fn is_told() -> bool {
        false
    }
}

/// Where the starts of one program that keeps its files in one folder find each other.
struct Place {
    keeps_in: PathBuf,
    name: String,
}

impl Place {
    fn of(keeps_in: &Path, program: &Path) -> Self {
        let both = format!("{}\n{}", keeps_in.display(), program.display());
        let mut name = crate::digest::sha256_hex(both.as_bytes());
        name.truncate(NAME_LETTERS);
        Self {
            keeps_in: keeps_in.to_owned(),
            name,
        }
    }

    /// Hands `handed` over, or listens here. A window that closes says so a moment before it lets go
    /// of the door, and of two starts in a row the second finds the first at it: both are asked
    /// again. One that hangs has had its time by then. `is_replaced` says whether the setup replaces
    /// the program and opens it after. A window that is open takes what comes all the same: the
    /// setup waits for it.
    fn start(&self, handed: &Handed, wake: fn(), is_replaced: fn() -> bool) -> Start {
        let until = Instant::now() + SETTLES_WITHIN;
        loop {
            if self.hand_over(handed, HEARD_WITHIN) || is_replaced() {
                return Start::HandedOver;
            }
            match self.listen(TAKEN_WITHIN, wake) {
                Ok(listening) => return Start::Opens(Some(listening)),
                Err(_) if Instant::now() < until => std::thread::sleep(ASKED_AGAIN_AFTER),
                Err(failed) => {
                    eprintln!("a second start will open a second window: {failed}");
                    return Start::Opens(None);
                }
            }
        }
    }

    /// Gives `handed` to the window that listens here. False when there is none, and when it did
    /// not take it `within` that time.
    fn hand_over(&self, handed: &Handed, within: Duration) -> bool {
        let entered = door::address(&self.keeps_in, &self.name).and_then(|at| door::enter(&at));
        let Ok(mut stream) = entered else {
            return false;
        };
        let line = handed.line();
        let (says, hears) = channel();
        // A pipe has no limit of its own on how long it is read for.
        std::thread::spawn(move || {
            let answer = stream
                .write_all(line.as_bytes())
                .ok()
                .and_then(|()| read_line(&stream));
            let _ = says.send(answer.is_some_and(|answer| is_taken(&answer)));
        });
        hears.recv_timeout(within).unwrap_or(false)
    }

    /// Listens here for later starts, each of which waits `patience` for what it hands to be taken.
    fn listen(&self, patience: Duration, wake: fn()) -> std::io::Result<Listening> {
        let asked = Arc::new(Asked::default());
        let hears = Arc::clone(&asked);
        let door = Door::open(&self.keeps_in, &self.name, move |stream| {
            let asked = Arc::clone(&hears);
            // One that says nothing keeps nobody else waiting.
            std::thread::spawn(move || answer(stream, &asked, patience, wake));
        })?;
        Ok(Listening { asked, _door: door })
    }
}

fn read_line(stream: &Stream) -> Option<String> {
    let mut line = String::new();
    let mut reads = BufReader::new(stream.take(LINE_MOST_BYTES));
    reads.read_line(&mut line).ok()?;
    line.ends_with('\n').then_some(line)
}

fn is_taken(answer: &str) -> bool {
    let answer: Option<Value> = serde_json::from_str(answer).ok();
    answer.is_some_and(|answer| answer["taken"] == json!(true))
}

/// Hears what one start hands over, and tells it whether the window took it.
fn answer(mut stream: Stream, asked: &Asked, patience: Duration, wake: fn()) {
    let Some(handed) = read_line(&stream).and_then(|line| Handed::read(&line)) else {
        return;
    };
    let taken = asked.ask(handed, patience, wake);
    let said = stream.write_all(format!("{}\n", json!({ "taken": taken })).as_bytes());
    // On Windows what is still in a pipe that closes may be lost.
    if let Err(failed) = said.and_then(|()| stream.flush()) {
        eprintln!("a second start was not told that taken is {taken}: {failed}");
    }
}

/// What was handed over and not taken yet.
#[derive(Default)]
struct Asked(Mutex<Queue>);

#[derive(Default)]
struct Queue {
    waiting: Vec<Waiting>,
    /// The number the next one gets.
    next: u64,
    /// The window closes: it takes nothing more.
    closed: bool,
}

struct Waiting {
    number: u64,
    handed: Handed,
    /// Tells the start that brought it that the window has it.
    tells: Sender<()>,
}

impl Asked {
    /// Leaves `handed` for the window. True once it was taken; false when it was not within
    /// `patience`, or the window closes, and then it never will be.
    fn ask(&self, handed: Handed, patience: Duration, wake: fn()) -> bool {
        let (tells, hears) = channel();
        let Some(number) = self.leave(handed, tells) else {
            return false;
        };
        wake();
        if hears.recv_timeout(patience).is_ok() {
            return true;
        }
        self.0.relock().waiting.retain(|one| one.number != number);
        // It may have been taken as the time ran out: it is told under the lock just held.
        hears.try_recv().is_ok()
    }

    /// Puts `handed` with the others and returns its number; `None` once the window closes.
    fn leave(&self, handed: Handed, tells: Sender<()>) -> Option<u64> {
        let mut queue = self.0.relock();
        if queue.closed {
            return None;
        }
        let number = queue.next;
        queue.next += 1;
        queue.waiting.push(Waiting {
            number,
            handed,
            tells,
        });
        Some(number)
    }

    fn take(&self) -> Vec<Handed> {
        let mut queue = self.0.relock();
        let told = |one: Waiting| one.tells.send(()).ok().map(|()| one.handed);
        queue.waiting.drain(..).filter_map(told).collect()
    }

    fn close(&self) {
        let mut queue = self.0.relock();
        queue.closed = true;
        queue.waiting.clear();
    }
}

/// The open window's ear for later starts. Dropping it ends that, and lets go of the door.
pub struct Listening {
    asked: Arc<Asked>,
    _door: Door,
}

impl Listening {
    /// What later starts handed over since the last call, the first first.
    pub fn take(&self) -> Vec<Handed> {
        self.asked.take()
    }

    /// The window closes and takes nothing more: what was not taken by now goes back to the start
    /// that brought it. That one opens a window once this one lets go of the door, so what the
    /// window has yet to keep, such as its tabs, is kept before that.
    pub fn refuse(&self) {
        self.asked.close();
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.asked.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Longer than a slow machine takes for what is to happen at once.
    const LONG: Duration = Duration::from_secs(20);
    const SHORT: Duration = Duration::from_millis(50);

    fn nobody() {}

    fn no_setup() -> bool {
        false
    }

    fn a_file(by: StartedBy) -> Handed {
        Handed {
            arrival: Some(Arrival::File(PathBuf::from("/drive/Plans/a plan é.html"))),
            by,
        }
    }

    /// A folder whose path is short enough for a socket on a Mac.
    fn folder() -> tempfile::TempDir {
        let short = if cfg!(unix) {
            PathBuf::from("/tmp")
        } else {
            std::env::temp_dir()
        };
        let named = tempfile::Builder::new().prefix("nr").tempdir_in(short);
        named.expect("a folder")
    }

    /// Takes what comes, as the window does when it is woken.
    fn taken(listening: &Listening) -> Vec<Handed> {
        let until = Instant::now() + LONG;
        loop {
            let handed = listening.take();
            if !handed.is_empty() || Instant::now() > until {
                return handed;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn listens(start: Start) -> Listening {
        match start {
            Start::Opens(Some(listening)) => listening,
            Start::Opens(None) => panic!("it opens a window that no later start finds"),
            Start::HandedOver => panic!("nobody took its file"),
        }
    }

    /// What runs the tests has no window, as an agent's shell and a scheduled job have none.
    #[test]
    fn a_start_by_a_program_with_no_window_is_not_the_persons() {
        assert_eq!(Handed::of(Some("a plan.md")).by, StartedBy::Program);
    }

    #[test]
    fn a_second_start_ends_once_the_open_window_has_its_file() {
        let folder = folder();
        let place = || Place::of(folder.path(), Path::new("/apps/Northroom"));
        assert!(
            !place().hand_over(&a_file(StartedBy::Program), LONG),
            "no window is open"
        );
        let listening = place().listen(LONG, nobody).expect("listening");
        for handed in [
            a_file(StartedBy::Person),
            a_file(StartedBy::Program),
            Handed {
                arrival: Some(Arrival::Page("https://example.com/a?b=c".to_owned())),
                by: StartedBy::Person,
            },
            Handed {
                arrival: None,
                by: StartedBy::Program,
            },
        ] {
            let (second, gives) = (place(), handed.clone());
            let second = std::thread::spawn(move || second.hand_over(&gives, LONG));
            assert_eq!(taken(&listening), [handed]);
            assert!(second.join().expect("the second start"));
        }
    }

    #[test]
    fn a_start_opens_a_window_itself_when_the_open_one_hangs_or_closes() {
        let folder = folder();
        let place = || Place::of(folder.path(), Path::new("/apps/Northroom"));
        let hangs = place().listen(SHORT, nobody).expect("listening");
        assert!(!place().hand_over(&a_file(StartedBy::Person), LONG));
        assert_eq!(hangs.take(), [], "what went back is not opened twice");
        drop(hangs);

        // One that closes keeps the door until it has kept its tabs. Windows has a door held a
        // moment after it closes, some of the time, so each here starts as the app does.
        let closes = listens(place().start(&a_file(StartedBy::Person), nobody, no_setup));
        closes.refuse();
        assert!(!place().hand_over(&a_file(StartedBy::Person), LONG));
        assert!(place().listen(LONG, nobody).is_err());
        drop(closes);

        // Each start must listen all the same: later ones would open windows of their own.
        let mut open = listens(place().start(&a_file(StartedBy::Person), nobody, no_setup));
        for _ in 0..10 {
            let asked = Arc::clone(&open.asked);
            let next = place();
            let next = std::thread::spawn(move || {
                next.start(&a_file(StartedBy::Person), nobody, no_setup)
            });
            while asked.0.relock().waiting.is_empty() {
                std::thread::sleep(Duration::from_millis(2));
            }
            drop(open);
            open = listens(next.join().expect("the next start"));
            assert!(!asked.ask(a_file(StartedBy::Person), LONG, nobody));
        }
    }

    #[test]
    fn a_start_while_the_setup_works_ends_and_an_open_window_still_has_its_file() {
        let folder = folder();
        let place = || Place::of(folder.path(), Path::new("/apps/Northroom"));
        let start = |place: Place| place.start(&a_file(StartedBy::Person), nobody, || true);
        assert!(matches!(start(place()), Start::HandedOver));
        // The setup waits for a window that was opened before it began.
        let listening = place().listen(LONG, nobody).expect("listening");
        let second = place();
        let second = std::thread::spawn(move || matches!(start(second), Start::HandedOver));
        assert_eq!(taken(&listening), [a_file(StartedBy::Person)]);
        assert!(second.join().expect("the second start"));
    }

    #[cfg(windows)]
    #[test]
    fn a_start_while_the_setup_replaces_the_program_ends_and_the_setup_hears_of_it() {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
        // As `northroom.iss` names it, for a folder written in other letters.
        let folder = Path::new(r"C:\Users\Ada\AppData\Local\Programs\Northroom Test");
        let name = setup::event_for(folder);
        let named = "Local\\northroom-setup-c:/users/ada/appdata/local/programs/northroom test";
        assert_eq!(name, named);
        assert!(!setup::tell(&name), "no setup works there");
        // SAFETY: makes an event, asks whether it is set and lets it go.
        unsafe {
            let held = CreateEventW(None, true, false, &name).expect("an event");
            assert_eq!(WaitForSingleObject(held, 0), WAIT_TIMEOUT);
            assert!(setup::tell(&name));
            assert_eq!(WaitForSingleObject(held, 0), WAIT_OBJECT_0);
            CloseHandle(held).expect("let go");
        }
        assert!(!setup::tell(&name), "it is done");
    }

    /// Each has tabs, or a build, of its own.
    #[test]
    fn another_program_and_another_folder_have_windows_of_their_own() {
        let folder = folder();
        let installed = Place::of(folder.path(), Path::new("/apps/Northroom"));
        let _listening = installed.listen(LONG, nobody).expect("listening");
        let build = Place::of(folder.path(), Path::new("/code/target/northroom-gpui"));
        assert!(!build.hand_over(&a_file(StartedBy::Person), LONG));
        let elsewhere = Place::of(&folder.path().join("other"), Path::new("/apps/Northroom"));
        assert_ne!(elsewhere.name, installed.name);
        assert!(
            installed.listen(LONG, nobody).is_err(),
            "one listens at a time"
        );
    }

    #[test]
    fn a_path_is_told_whole_and_an_address_as_it_is() {
        let here = std::env::current_dir().expect("a folder");
        assert_eq!(arrival_of("Plan.md"), Arrival::File(here.join("Plan.md")));
        let page = "https://example.com/Plan.md";
        let is_a_page = arrival_of(page) == Arrival::Page(page.to_owned());
        assert_eq!(is_a_page, crate::web::TABS);
    }

    #[test]
    fn only_the_person_and_a_start_with_nothing_to_open_bring_the_window_forward() {
        assert!(a_file(StartedBy::Person).comes_forward());
        assert!(!a_file(StartedBy::Program).comes_forward());
        let nothing = Handed {
            arrival: None,
            by: StartedBy::Program,
        };
        assert!(nothing.comes_forward());
    }

    /// The two ends may be of different versions.
    #[test]
    fn a_line_says_more_or_other_than_this_version_knows() {
        let later = r#"{"file":"/a","person":true,"beside":{"tab":3}}"#;
        let read = Handed::read(later).expect("read");
        assert_eq!(read.arrival, Some(Arrival::File(PathBuf::from("/a"))));
        for wrong in ["", "[]", r#"{"file":"/a"}"#, r#"{"person":"yes"}"#] {
            assert_eq!(Handed::read(wrong), None, "{wrong}");
        }
        assert!(is_taken(r#"{"taken":true,"tab":3}"#));
        assert!(!is_taken(r#"{"taken":false}"#) && !is_taken("later"));
    }
}
