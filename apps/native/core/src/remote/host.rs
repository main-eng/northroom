//! Northroom with no window (ADR-0019): the program `northroom-host`, for a computer nobody
//! sits at. It is the core with no shell: it opens the drive, runs the sessions under their
//! keepers and answers devices by the same rules the app does (`service`), so a session there
//! is listed, followed, typed into and ended from another computer or a phone.
//!
//! Another computer reaches it over a connection the person makes themselves: `ssh <machine>
//! northroom-host connect` joins that connection to the host's own socket (`run::SOCKET`), and
//! the link's messages cross it as they are (`docs/phone-link.md`). Nothing listens to a
//! network for it. `connect` starts the host when none runs, and the host stays until it is
//! told to stop, so sessions are read and their agents heard while nobody is connected.
//!
//! One program serves a computer's sessions at a time: the app while its window is open, or
//! the host. Whichever serves holds a lock in the app's folder (`Serving`). The app takes the
//! host's place when it starts, and the sessions pass from one to the other under their
//! keepers with nothing ended (ADR-0017).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// The lock an app that is open shares with any other, in the app's folder: a host that is to
/// serve whenever the app does not waits for it (`stay`).
const OPEN: &str = "app-open.lock";
/// Where the host says what went wrong, in the app's logs folder.
const LOG: &str = "host.log";
/// The folder a copy of the host is installed in from another computer, under the home folder
/// (`remote::install`). A copy there is replaced by that computer when it is older.
pub const COPY_FOLDER: &str = ".local/share/northroom/host";
/// The program's name, beside the keeper's. Windows' has its ending after it.
pub const PROGRAM: &str = "northroom-host";

/// What `connect` says, and ends with `OLDER_STATUS`, when the computer that connects asks for
/// a newer host than this copy. That computer then installs its own and connects again.
pub const OLDER: &str = "northroom-host here is older than";
pub const OLDER_STATUS: u8 = 126;
/// What the line a computer runs over SSH says, ending with `MISSING_STATUS`, when no host is
/// installed there.
pub const MISSING: &str = "northroom-host is not installed here";
pub const MISSING_STATUS: u8 = 127;

/// How long `connect` waits for a host it started to listen.
#[cfg(unix)]
const START_WAIT: Duration = Duration::from_secs(20);
/// How long a host that was told to stop has to leave its sessions and go.
const STOP_WAIT: Duration = Duration::from_secs(10);
const LOOKED_EVERY: Duration = Duration::from_millis(50);

/// This build's version, as `welcome` gives it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Whether version `one` is older than `other`, each read as numbers between dots. A version
/// that is not such numbers is older than any that is, so a host that can't say what it is
/// gets replaced.
pub fn older(one: &str, other: &str) -> bool {
    fn numbers(version: &str) -> Option<Vec<u64>> {
        version
            .trim()
            .split('.')
            .map(|part| part.parse().ok())
            .collect()
    }
    match (numbers(one), numbers(other)) {
        (Some(one), Some(other)) => one < other,
        (None, Some(_)) => true,
        (_, None) => false,
    }
}

/// Who serves a computer's sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    /// The app, with its window.
    App,
    /// The program with no window.
    Host,
}

impl Who {
    const fn word(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Host => "host",
        }
    }
}

/// What the lock's file says of the program that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub who: Who,
    pub process: i32,
    pub version: String,
}

fn read_holder(text: &str) -> Option<Holder> {
    let mut words = text.split_whitespace();
    let who = match words.next()? {
        "app" => Who::App,
        "host" => Who::Host,
        _ => return None,
    };
    Some(Holder {
        who,
        process: words.next()?.parse().ok()?,
        version: words.next().unwrap_or_default().to_owned(),
    })
}

/// A lock in the app's folder that one program at a time holds, and the file that says who does.
struct Lock {
    file: &'static str,
    says: &'static str,
}

/// The lock of the program that serves this computer's sessions.
const SERVES: Lock = Lock {
    file: "serving.lock",
    // On Windows nobody else can read a file while it is locked.
    says: if cfg!(windows) {
        "serving.txt"
    } else {
        "serving.lock"
    },
};

/// The lock of the host that stays (`stay`), which Windows does not see to being one, as the
/// other systems do.
#[cfg(windows)]
const STAYS: Lock = Lock {
    file: "stay.lock",
    says: "stay.txt",
};

impl Lock {
    fn take(&self, support: &Path, who: Who) -> Option<Serving> {
        let file = lock_file(&support.join(self.file)).ok()?;
        file.try_lock().ok()?;
        let says = format!("{} {} {VERSION}\n", who.word(), std::process::id());
        std::fs::write(support.join(self.says), says).ok()?;
        Some(Serving { _file: file })
    }

    fn holder(&self, support: &Path) -> Option<Holder> {
        // Free to take means its last holder is gone, whatever the file still says. A lock taken
        // here goes when the file closes at the return.
        let file = File::open(support.join(self.file)).ok()?;
        if file.try_lock().is_ok() {
            return None;
        }
        read_holder(&std::fs::read_to_string(support.join(self.says)).ok()?)
    }

    /// Tells the host that holds it to stop, and waits for it to go. True when none holds it any
    /// more; the app is never told to stop.
    fn stop(&self, support: &Path) -> bool {
        let asked = Instant::now();
        while asked.elapsed() < STOP_WAIT {
            let Some(holder) = self.holder(support) else {
                return true;
            };
            if holder.who != Who::Host || holder.process <= 1 {
                return false;
            }
            tell_to_stop(holder.process);
            std::thread::sleep(LOOKED_EVERY);
        }
        false
    }
}

/// The hold on serving a computer's sessions: a lock on a file in the app's folder, which the
/// system lets go when its program ends however it ends. Dropping it lets it go.
pub struct Serving {
    _file: File,
}

impl Serving {
    /// Takes the hold for `who`, writing who holds it. `None` while another program does.
    pub fn take(support: &Path, who: Who) -> Option<Self> {
        SERVES.take(support, who)
    }

    /// Who holds it now, when a program does.
    pub fn holder(support: &Path) -> Option<Holder> {
        SERVES.holder(support)
    }
}

fn lock_file(path: &Path) -> std::io::Result<File> {
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(false);
    options.open(path)
}

/// Locks the file at `path` once nobody else has it. Dropping it lets it go.
fn locked(path: &Path) -> std::io::Result<File> {
    let file = lock_file(path)?;
    loop {
        match file.lock() {
            Ok(()) => return Ok(file),
            Err(failed) if failed.kind() == std::io::ErrorKind::Interrupted => {}
            Err(failed) => return Err(failed),
        }
    }
}

/// Asks the host that runs as `process` to stop.
#[cfg(unix)]
fn tell_to_stop(process: i32) {
    // SAFETY: a signal to one process, the one the lock names.
    unsafe { libc::kill(process, libc::SIGTERM) };
}

#[cfg(windows)]
use told::{tell_to_stop, Told};

/// Tells the host that serves `support`'s sessions to stop, and waits for it to go. True when
/// no host serves any more; the app is never told to stop.
pub fn stop_host(support: &Path) -> bool {
    SERVES.stop(support)
}

/// Ends the host that stays, and the one it runs. True when none is there any more.
#[cfg(windows)]
pub fn stop_staying(support: &Path) -> bool {
    STAYS.stop(support)
}

/// The app's hold, for as long as the app runs.
static APP_SERVES: std::sync::Mutex<Option<Serving>> = std::sync::Mutex::new(None);

/// Says the app is open, for as long as it runs. A host that waits for it to quit holds the lock
/// for a moment as it looks, and no longer.
fn app_is_open(support: &Path) {
    use crate::Relock;
    static APP_OPEN: std::sync::Mutex<Option<File>> = std::sync::Mutex::new(None);
    const LOOKS_MOST: usize = 20;
    let mut open = APP_OPEN.relock();
    for _ in 0..LOOKS_MOST {
        if open.is_some() {
            return;
        }
        let file = lock_file(&support.join(OPEN)).ok();
        *open = file.filter(|file| file.try_lock_shared().is_ok());
        if open.is_none() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The app starts: a host that serves this computer's sessions stops, and the app serves them
/// from here on. Call before the drive opens, so the sessions the host left are joined once it
/// has let them go.
pub fn app_takes_over() {
    use crate::Relock;
    let support = crate::paths::get().support;
    if std::fs::create_dir_all(&support).is_err() {
        return;
    }
    let mut serves = APP_SERVES.relock();
    if serves.is_some() {
        return;
    }
    app_is_open(&support);
    crate::remote::stay::app_opened();
    *serves = Serving::take(&support, Who::App);
    if serves.is_none() && stop_host(&support) {
        *serves = Serving::take(&support, Who::App);
    }
}

/// What the program was asked, from its arguments.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Serve { drive: Option<PathBuf> },
    Connect { wants: Option<String> },
    Stay,
    Stop,
    Version,
}

fn asked(arguments: &[String]) -> Option<Asked> {
    let (first, rest) = arguments.split_first()?;
    let named = |name: &str| match rest {
        [] => Some(None),
        [flag, value] if flag == name => Some(Some(value.clone())),
        _ => None,
    };
    match first.as_str() {
        "serve" => Some(Asked::Serve {
            drive: named("--drive")?.map(PathBuf::from),
        }),
        "connect" => Some(Asked::Connect {
            wants: named("--wants")?,
        }),
        "stay" if rest.is_empty() => Some(Asked::Stay),
        "stop" if rest.is_empty() => Some(Asked::Stop),
        "version" if rest.is_empty() => Some(Asked::Version),
        _ => None,
    }
}

const USAGE: &str = "northroom-host connect [--wants <version>]
    joins this program's input and output to the host that serves this computer's
    sessions, starting it when none runs. Another computer runs this over SSH.
northroom-host serve [--drive <folder>]
    serves this computer's sessions with no window until told to stop.
northroom-host stay
    serves this computer's sessions whenever the app is not open. The system runs this for a
    computer that is to stay reachable.
northroom-host stop
    stops the host. Its sessions run on, and the next one joins them.
northroom-host version";

/// Runs the program `northroom-host` with `arguments`, the ones after its name.
pub fn run(arguments: &[String]) -> ExitCode {
    match asked(arguments) {
        Some(Asked::Serve { drive }) => serve(drive.as_deref()),
        Some(Asked::Connect { wants }) => connect(wants.as_deref()),
        Some(Asked::Stay) => stay(),
        Some(Asked::Stop) => {
            let support = crate::paths::get().support;
            // Windows would not start it again, but it would start another host.
            #[cfg(windows)]
            stop_staying(&support);
            if stop_host(&support) {
                ExitCode::SUCCESS
            } else {
                eprintln!("the app serves this computer's sessions, or the host did not stop");
                ExitCode::FAILURE
            }
        }
        Some(Asked::Version) => {
            println!("{VERSION}");
            ExitCode::SUCCESS
        }
        None => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(unix)]
static STOPPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn stopping(_signal: libc::c_int) {
    STOPPING.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Waits until told to stop.
#[cfg(unix)]
fn wait_to_be_told() {
    while !STOPPING.load(std::sync::atomic::Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits until the app is not open and no other host serves: for their locks, which the system
/// lets go as they end; and until the rules of this computer let it be reached. Returns what serves
/// then. It is the program there is by then: the app may have been updated meanwhile.
fn next_to_serve(support: &Path) -> std::io::Result<Vec<String>> {
    for lock in [OPEN, SERVES.file] {
        // Let go at once: only the wait is wanted.
        drop(locked(&support.join(lock))?);
    }
    // A host that nothing may reach would leave at once, and the system start it over and over.
    crate::rules::wait_for_links();
    crate::remote::stay::host("serve").map_err(std::io::Error::other)
}

/// Becomes the host (`serve`) once the app is not open and no other host serves. The system runs
/// this again when that ends.
#[cfg(unix)]
fn stay() -> ExitCode {
    use std::os::unix::process::CommandExt;
    let support = crate::paths::get().support;
    let serves = std::fs::create_dir_all(&support).and_then(|()| next_to_serve(&support));
    let failed = match serves.as_deref() {
        Ok([program, words @ ..]) => std::process::Command::new(program).args(words).exec(),
        Ok([]) => std::io::ErrorKind::NotFound.into(),
        Err(failed) => std::io::Error::other(failed.to_string()),
    };
    eprintln!("this computer is not reachable: {failed}");
    ExitCode::FAILURE
}

/// Runs a host (`serve`) whenever the app is not open and no other host serves, until told to
/// stop: Windows starts this as the person signs in, and nothing again when it ends.
#[cfg(windows)]
fn stay() -> ExitCode {
    use crate::Relock;
    use std::sync::Mutex;
    /// A host that ends sooner than this is not started again at once.
    const LASTS: Duration = Duration::from_secs(10);
    /// The host that runs now. It stays locked once this was told to stop: no other starts.
    static RUNS: Mutex<Option<u32>> = Mutex::new(None);
    let told = Told::here();
    let paths = crate::paths::get();
    let _ = std::fs::create_dir_all(&paths.support);
    let Some(_stays) = STAYS.take(&paths.support, Who::Host) else {
        return ExitCode::SUCCESS;
    };
    std::thread::spawn(move || {
        told.wait();
        let mut runs = RUNS.relock();
        let asked = Instant::now();
        while let Some(host) = runs.filter(|_| asked.elapsed() < STOP_WAIT) {
            tell_to_stop(host.cast_signed());
            drop(runs);
            std::thread::sleep(LOOKED_EVERY);
            runs = RUNS.relock();
        }
        std::process::exit(0);
    });
    loop {
        let serves = next_to_serve(&paths.support);
        let began = Instant::now();
        let ran = serves.and_then(|serves| {
            let mut runs = RUNS.relock();
            let mut host = start_apart(&serves, &paths.logs)?;
            *runs = Some(host.id());
            drop(runs);
            let ran = host.wait();
            *RUNS.relock() = None;
            ran
        });
        if let Err(failed) = ran {
            eprintln!("this computer is not reachable: {failed}");
        }
        std::thread::sleep(LASTS.saturating_sub(began.elapsed()));
    }
}

/// Being told to stop, on Windows, where a program with no window can't be sent a signal: an event
/// of the system's, named by the process that waits for it.
#[cfg(windows)]
mod told {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Threading::{
        CreateEventW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
    };

    fn name(process: u32) -> HSTRING {
        format!("Local\\northroom-host-{process}").into()
    }

    pub(super) struct Told(Option<OwnedHandle>);

    impl Told {
        /// This process can be told from here on.
        pub(super) fn here() -> Self {
            // SAFETY: makes an event that stays set once it is, which this then owns.
            let event = unsafe {
                CreateEventW(None, true, false, &name(std::process::id()))
                    .map(|event| OwnedHandle::from_raw_handle(event.0))
            };
            Self(
                event
                    .inspect_err(|why| eprintln!("the host can't be told to stop: {why}"))
                    .ok(),
            )
        }

        /// Waits until it was.
        pub(super) fn wait(&self) {
            let Some(event) = &self.0 else {
                return std::thread::park();
            };
            // SAFETY: only waits, for an event this holds.
            unsafe { WaitForSingleObject(HANDLE(event.as_raw_handle()), INFINITE) };
        }
    }

    /// Asks the host that runs as `process` to stop. Nothing when it can't be told yet.
    pub(super) fn tell_to_stop(process: i32) {
        // SAFETY: opens an event by its name, sets it and lets it go.
        unsafe {
            if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &name(process.cast_unsigned()))
            {
                let _ = SetEvent(event);
                let _ = CloseHandle(event);
            }
        }
    }
}

/// Has this host stop, as if it was told to.
fn leave() {
    #[cfg(unix)]
    STOPPING.store(true, std::sync::atomic::Ordering::Relaxed);
    #[cfg(windows)]
    tell_to_stop(std::process::id().cast_signed());
}

/// Whether the rules of this computer let it be reached; when not, says so to whoever asked, which
/// is another computer over SSH or the log.
fn may_be_reached() -> bool {
    let closed = crate::rules::permit().err();
    if let Some(closed) = &closed {
        eprintln!("{}: {closed}", crate::remote::run::computer_name());
    }
    closed.is_none()
}

/// Serves this computer's sessions until told to stop, or until its rules let nothing reach them.
fn serve(drive: Option<&Path>) -> ExitCode {
    if !may_be_reached() {
        return ExitCode::FAILURE;
    }
    #[cfg(windows)]
    let told = Told::here();
    crate::start();
    let paths = crate::paths::get();
    if let Err(failed) = std::fs::create_dir_all(&paths.support) {
        eprintln!("the app's folder could not be made: {failed}");
        return ExitCode::FAILURE;
    }
    let Some(_serving) = Serving::take(&paths.support, Who::Host) else {
        // The app or another host serves already: `connect` reaches that one.
        return ExitCode::SUCCESS;
    };
    #[cfg(unix)]
    if serves_the_person_s_own_folder() && older_app_is_open(&running_programs()) {
        eprintln!(
            "Northroom is open on this computer in a version from before it could be reached \
             this way. Update it or quit it, then connect again."
        );
        return ExitCode::FAILURE;
    }
    #[cfg(unix)]
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only stores to an atomic, which a signal may do.
        unsafe {
            libc::signal(
                signal,
                stopping as extern "C" fn(libc::c_int) as libc::sighandler_t,
            )
        };
    }
    if let Err(why) = crate::ffi::open_drive_for_host(drive) {
        eprintln!("the drive did not open: {why}");
        return ExitCode::FAILURE;
    }
    crate::ffi::open_look_for_host();
    if !crate::remote::app::start_for_host(leave) {
        eprintln!("nothing can reach this computer's sessions");
        return ExitCode::FAILURE;
    }
    if crate::remote::stay::is_on() {
        crate::remote::stay::keep_awake();
    }
    #[cfg(unix)]
    wait_to_be_told();
    #[cfg(windows)]
    told.wait();
    // As the app does when it quits: every session is left to its keeper, and what the next
    // program to serve needs of it is kept.
    crate::ffi::nr_tabs_keep();
    crate::ffi::nr_terminals_quit();
    crate::remote::app::stop_for_host();
    let _ = std::fs::remove_file(paths.support.join(crate::remote::run::SOCKET));
    ExitCode::SUCCESS
}

/// Whether the folder served is the person's own and not a check's, whose app is its own.
pub(crate) fn serves_the_person_s_own_folder() -> bool {
    std::env::var_os("NR_SUPPORT").is_none_or(|named| named.is_empty())
}

/// The programs this person runs, each by its path on a line, as `ps` lists them. A Mac's
/// `comm` is the whole path, spaces and all; Linux cuts it short, so there the path is the
/// first word of the command.
#[cfg(unix)]
fn running_programs() -> String {
    let mac = cfg!(target_os = "macos");
    let column = if mac { "comm=" } else { "args=" };
    let listed = std::process::Command::new("ps")
        .args(["-x", "-o", column])
        .output()
        .map(|ran| String::from_utf8_lossy(&ran.stdout).into_owned())
        .unwrap_or_default();
    if mac {
        return listed;
    }
    listed
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether the app is among `programs` (`running_programs`). Called by a host that holds the
/// lock, so an app that is open did not take it: it is a version from before the lock (1.5.2
/// or earlier), which serves this computer's sessions all the same. A host that joined them
/// would take every one from its window. This check can go once nobody still runs such a
/// version.
#[cfg(any(unix, test))]
fn older_app_is_open(programs: &str) -> bool {
    programs.lines().map(str::trim).any(|program| {
        program.ends_with("/Northroom.app/Contents/MacOS/Northroom")
            || program.ends_with("/app/northroom")
    })
}

/// Whether this program is a copy another computer installed, which that computer keeps
/// current, and not one that came with the app here.
#[cfg(unix)]
fn is_installed_copy() -> bool {
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };
    let copies = Path::new(&home).join(COPY_FOLDER);
    std::env::current_exe()
        .ok()
        .and_then(|program| Some(program.parent()? == copies))
        .unwrap_or(false)
}

/// Starts `command` as a program of its own, apart from whatever started this one, so it stays when
/// this one's connection ends. What it says goes to the host's log in `logs`.
pub(crate) fn start_apart(
    command: &[impl AsRef<std::ffi::OsStr>],
    logs: &Path,
) -> std::io::Result<std::process::Child> {
    use std::process::{Command, Stdio};
    std::fs::create_dir_all(logs)?;
    let log = File::options()
        .create(true)
        .append(true)
        .open(logs.join(LOG))?;
    let (program, words) = command.split_first().ok_or(std::io::ErrorKind::NotFound)?;
    let mut command = Command::new(program);
    command
        .args(words)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log.try_clone()?))
        .stderr(Stdio::from(log));
    // Windows renames and deletes no folder a program works in: it works in its own, and not in one
    // of the person's that the app was started from.
    #[cfg(windows)]
    if let Some(folder) = Path::new(program).parent() {
        command.current_dir(folder);
    }
    #[cfg(unix)]
    // SAFETY: `setsid` is safe to call between fork and exec; it only detaches the new
    // process from this one's terminal and session.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut command, || {
            libc::setsid();
            Ok(())
        });
    }
    command.spawn()
}

/// The socket of whoever serves this computer's sessions, starting the host when nobody does.
#[cfg(unix)]
fn reach_host(paths: &crate::paths::Paths) -> Result<std::os::unix::net::UnixStream, String> {
    use std::os::unix::net::UnixStream;
    let socket = paths.support.join(crate::remote::run::SOCKET);
    if let Ok(stream) = UnixStream::connect(&socket) {
        return Ok(stream);
    }
    if Serving::holder(&paths.support).is_none() {
        // This very program, which may be a copy another computer keeps here.
        std::env::current_exe()
            .and_then(|program| {
                start_apart(&[program.into_os_string(), "serve".into()], &paths.logs)
            })
            .map_err(|failed| format!("the host did not start: {failed}"))?;
    }
    let asked = Instant::now();
    while asked.elapsed() < START_WAIT {
        if let Ok(stream) = UnixStream::connect(&socket) {
            return Ok(stream);
        }
        std::thread::sleep(LOOKED_EVERY);
    }
    Err(format!(
        "nothing listens at {}; see {}",
        socket.display(),
        paths.logs.join(LOG).display()
    ))
}

/// Windows' own SSH server is seldom there: a computer that runs it is reached by its key, once
/// paired.
#[cfg(windows)]
fn connect(_: Option<&str>) -> ExitCode {
    eprintln!("this computer is reached by pairing with it, not through SSH");
    ExitCode::FAILURE
}

/// Joins this program's input and output to the socket of whoever serves this computer's
/// sessions, until either side ends.
#[cfg(unix)]
fn connect(wants: Option<&str>) -> ExitCode {
    use std::net::Shutdown;
    if !may_be_reached() {
        return ExitCode::FAILURE;
    }
    let paths = crate::paths::get();
    if let Some(wants) = wants {
        if is_installed_copy() && older(VERSION, wants) {
            eprintln!("{OLDER} {wants}");
            return ExitCode::from(OLDER_STATUS);
        }
    }
    // A host left running by an older copy of this program gives way to this one.
    let outdated = Serving::holder(&paths.support)
        .is_some_and(|holder| holder.who == Who::Host && older(&holder.version, VERSION));
    if outdated {
        stop_host(&paths.support);
    }
    let stream = match reach_host(&paths) {
        Ok(stream) => stream,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    let (Ok(mut to_host), Ok(from_host)) = (stream.try_clone(), stream.try_clone()) else {
        return ExitCode::FAILURE;
    };
    // What comes in goes to the host on a thread of its own; when the connection ends, the
    // host's side is closed, which ends the copy the other way.
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut to_host);
        let _ = to_host.shutdown(Shutdown::Both);
    });
    write_out(from_host);
    let _ = stream.shutdown(Shutdown::Both);
    ExitCode::SUCCESS
}

/// Writes what the host sends to this program's output, until either side ends.
#[cfg(unix)]
fn write_out(mut from_host: std::os::unix::net::UnixStream) {
    use std::io::{Read, Write};
    let mut out = std::io::stdout().lock();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match from_host.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                if out.write_all(&buffer[..read]).is_err() || out.flush().is_err() {
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &[&str]) -> Vec<String> {
        text.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_program_does_one_of_five_things_and_nothing_it_was_not_asked() {
        assert_eq!(
            asked(&words(&["connect"])),
            Some(Asked::Connect { wants: None })
        );
        assert_eq!(
            asked(&words(&["connect", "--wants", "1.6.0"])),
            Some(Asked::Connect {
                wants: Some("1.6.0".to_owned())
            })
        );
        assert_eq!(
            asked(&words(&["serve", "--drive", "/srv/app"])),
            Some(Asked::Serve {
                drive: Some(PathBuf::from("/srv/app"))
            })
        );
        assert_eq!(asked(&words(&["stay"])), Some(Asked::Stay));
        assert_eq!(asked(&words(&["stop"])), Some(Asked::Stop));
        assert_eq!(asked(&words(&["version"])), Some(Asked::Version));
        assert_eq!(asked(&words(&[])), None);
        assert_eq!(asked(&words(&["connect", "--drive", "/"])), None);
        assert_eq!(asked(&words(&["stop", "now"])), None);
        assert_eq!(asked(&words(&["format-disk"])), None);
    }

    #[test]
    fn versions_compare_as_numbers_and_one_that_is_not_numbers_is_older() {
        assert!(older("1.5.2", "1.6.0"));
        assert!(older("1.9.0", "1.10.0"));
        assert!(!older("1.6.0", "1.6.0"));
        assert!(!older("2.0.0", "1.6.0"));
        assert!(older("", "1.6.0"));
        assert!(!older("1.6.0", "soon"));
    }

    #[test]
    fn the_lock_s_file_names_who_holds_it() {
        assert_eq!(
            read_holder("host 4821 1.6.0\n"),
            Some(Holder {
                who: Who::Host,
                process: 4821,
                version: "1.6.0".to_owned()
            })
        );
        assert_eq!(
            read_holder("app 77\n").map(|holder| holder.who),
            Some(Who::App)
        );
        assert_eq!(read_holder("someone 77 1.0.0"), None);
        assert_eq!(read_holder(""), None);
    }

    #[test]
    fn an_app_from_before_the_lock_is_seen_among_the_running_programs() {
        let mac = "/sbin/launchd\n/Applications/Northroom.app/Contents/MacOS/Northroom\n\
                   /Applications/Northroom.app/Contents/MacOS/northroom-keeper\n";
        assert!(older_app_is_open(mac));
        assert!(older_app_is_open("/tmp/.mount_NorthrXyZ/app/northroom\n"));
        // Keepers and the host itself are not the app.
        let host_only = "/Users/ada/.local/share/northroom/host/northroom-host\n\
                         /Users/ada/.local/share/northroom/host/northroom-keeper\n-zsh\n";
        assert!(!older_app_is_open(host_only));
        assert!(!older_app_is_open(""));
    }

    #[test]
    fn a_host_that_stays_waits_until_the_app_and_every_other_host_are_gone() {
        let folder = tempfile::tempdir().unwrap();
        let (open, lock) = (folder.path().join(OPEN), folder.path().join(SERVES.file));
        // Two windows of the app, each a program.
        let apps = [(); 2].map(|()| {
            let app = lock_file(&open).unwrap();
            app.try_lock_shared().unwrap();
            app
        });
        let host = Serving::take(folder.path(), Who::Host).unwrap();
        let (says, said) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for path in [open, lock] {
                drop(locked(&path).unwrap());
                says.send(()).unwrap();
            }
        });
        let waits = || said.recv_timeout(Duration::from_millis(50)).is_err();
        // A busy machine takes its time to wake who waited, Windows more than 50 ms.
        let goes_on = || said.recv_timeout(Duration::from_secs(20)).is_ok();
        let [one, other] = apps;
        assert!(waits());
        drop(one);
        assert!(waits(), "the other window is still open");
        drop(other);
        assert!(goes_on());
        assert!(waits(), "a host serves");
        drop(host);
        assert!(goes_on());
    }

    #[test]
    fn one_program_serves_at_a_time_and_the_hold_goes_with_it() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(Serving::holder(folder.path()), None);
        let held = Serving::take(folder.path(), Who::Host).expect("nobody serves yet");
        assert!(Serving::take(folder.path(), Who::App).is_none());
        let holder = Serving::holder(folder.path()).expect("it is held");
        assert_eq!(holder.who, Who::Host);
        assert_eq!(holder.process, std::process::id() as i32);
        assert_eq!(holder.version, VERSION);
        drop(held);
        // The file still names the last holder, but nobody holds it: at the latest when a program
        // another test is just starting runs, which holds it too until then.
        let until = Instant::now() + Duration::from_secs(5);
        let soon = |is_so: &dyn Fn() -> bool| {
            while !is_so() {
                assert!(Instant::now() < until, "it is still held");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        soon(&|| Serving::holder(folder.path()).is_none());
        soon(&|| Serving::take(folder.path(), Who::App).is_some());
    }
}
