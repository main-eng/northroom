//! A real keeper, started as the app starts it, holding a real shell.

use northroom_keeper::link::{self, Ended, Link};
use northroom_keeper::order::Order;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

const KEEPER: &str = env!("CARGO_BIN_EXE_northroom-keeper");
const PATIENCE: Duration = Duration::from_secs(20);

/// A keeper running a plain shell, at a socket in a folder of its own.
struct Kept {
    folder: PathBuf,
    socket: PathBuf,
}

impl Kept {
    fn start() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        // Short, since a socket's path has little room.
        let own = format!("nrk-{}-{number}", std::process::id());
        let folder = shell::short_folder().join(own);
        let socket = folder.join("s.sock");
        shell::start(&order(&socket)).expect("the keeper starts");
        Self { folder, socket }
    }

    /// Joins and returns the link with what the keeper had kept.
    fn join(&self) -> (Link, String) {
        let mut link = link::join(&self.socket).expect("the keeper is joined");
        let kept = link.take_kept().expect("what was kept");
        (link, String::from_utf8_lossy(&kept).into_owned())
    }
}

fn order(socket: &Path) -> Order {
    Order {
        socket: socket.to_owned(),
        columns: 80,
        lines: 24,
        folder: shell::short_folder(),
        program: shell::PROGRAM.iter().map(Into::into).collect(),
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        if let Ok(link) = link::join(&self.socket) {
            let _ = link.says().and_then(|says| says.end());
        }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Types `commands`, one after the other, on one line.
fn type_in(link: &mut Link, commands: &[&str]) {
    let line = commands.join(shell::THEN) + shell::ENTER;
    let (mut data, _) = link.connections();
    data.write_all(line.as_bytes()).expect("typed");
}

/// The shell of each system, and how it is told the same.
#[cfg(unix)]
mod shell {
    use super::*;
    pub use std::os::unix::net::UnixStream as Stream;

    pub const PROGRAM: &[&str] = &["/usr/bin/env", "-i", "PS1=ready> ", "/bin/sh"];
    pub const ENTER: &str = "\n";
    pub const THEN: &str = "; ";
    pub const WAITS_A_SECOND: &str = "sleep 1";
    pub const RUNS_ON: &str = "sleep 600";

    /// Has the shell write `word` with `-1` after it, which what is typed does not hold itself.
    pub fn says(word: &str) -> String {
        format!("echo {word}-$((0+1))")
    }

    pub fn short_folder() -> PathBuf {
        PathBuf::from("/tmp")
    }

    pub fn start(order: &Order) -> std::io::Result<()> {
        link::start(KEEPER.as_ref(), order)
    }

    pub fn connect(socket: &Path) -> Stream {
        Stream::connect(socket).expect("connected")
    }

    pub fn runs(process: i32) -> bool {
        // SAFETY: signal 0 only checks that the process exists.
        unsafe { libc::kill(process, 0) == 0 }
    }
}

#[cfg(windows)]
mod shell {
    use super::*;
    use socket2::{Domain, SockAddr, Socket, Type};
    pub use std::net::TcpStream as Stream;
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::WAIT_TIMEOUT;
    use windows::Win32::System::Threading::{
        OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
    };

    pub const PROGRAM: &[&str] = &["cmd.exe", "/D", "/K", "prompt ready$G$S"];
    pub const ENTER: &str = "\r";
    pub const THEN: &str = " & ";
    pub const WAITS_A_SECOND: &str = "ping -n 2 127.0.0.1 >nul";
    pub const RUNS_ON: &str = "ping -n 600 127.0.0.1 >nul";

    /// Has the shell write `word` with `-1` after it, which what is typed does not hold itself.
    pub fn says(word: &str) -> String {
        format!("echo {word}^-1")
    }

    pub fn short_folder() -> PathBuf {
        std::env::temp_dir()
    }

    pub fn start(order: &Order) -> std::io::Result<()> {
        let sets = [("NR_SET".to_owned(), "it-is".to_owned())];
        link::start(KEEPER.as_ref(), order, &sets)
    }

    pub fn connect(socket: &Path) -> Stream {
        let connection = Socket::new(Domain::UNIX, Type::STREAM, None).expect("a socket");
        let place = SockAddr::unix(socket).expect("its place");
        connection.connect(&place).expect("connected");
        connection.into()
    }

    pub fn runs(process: i32) -> bool {
        // SAFETY: looks at a process by its number, waiting for nothing, and closes it.
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, process.cast_unsigned())
            else {
                return false;
            };
            let _closes = OwnedHandle::from_raw_handle(process.0);
            WaitForSingleObject(process, 0) == WAIT_TIMEOUT
        }
    }
}

/// Reads the shell's output until it has shown `wanted`, and returns all that was read.
fn read_until(link: &mut Link, wanted: &str) -> String {
    read_from(link.connections().0, wanted)
}

fn read_from(mut data: &shell::Stream, wanted: &str) -> String {
    let started = Instant::now();
    let mut shown = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        match data.read(&mut buffer) {
            Ok(count) if count > 0 => shown.extend_from_slice(&buffer[..count]),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
        let text = String::from_utf8_lossy(&shown);
        if text.contains(wanted) {
            return text.into_owned();
        }
        assert!(
            started.elapsed() < PATIENCE,
            "never showed {wanted:?}: {text:?}"
        );
    }
}

fn ended_in_time(link: &mut Link) -> Ended {
    let started = Instant::now();
    loop {
        if let Some(ended) = link.ended() {
            return ended;
        }
        assert!(started.elapsed() < PATIENCE, "the session never ended");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn what_is_typed_reaches_the_shell_and_its_answer_comes_back() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    type_in(&mut link, &[&shell::says("sum")]);
    read_until(&mut link, "sum-1");
    assert_ne!(link.shell, 0);
}

#[test]
fn the_shell_runs_on_with_nobody_joined_and_the_next_to_join_sees_what_it_wrote() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    let [first, later] = ["first", "later"].map(shell::says);
    type_in(&mut link, &[&first, shell::WAITS_A_SECOND, &later]);
    read_until(&mut link, "first-1");
    let shell = link.shell;
    // The app goes away while the shell is still at work.
    drop(link);
    std::thread::sleep(Duration::from_millis(1800));
    assert!(shell::runs(shell), "the shell outlives the app that left");
    let (mut link, shown) = kept.join();
    assert!(shown.contains("first-1"), "{shown:?}");
    assert!(shown.contains("later-1"), "{shown:?}");
    assert_eq!(link.shell, shell);
    // And it is the same shell, still taking what is typed.
    type_in(&mut link, &[&shell::says("again")]);
    read_until(&mut link, "again-1");
}

#[test]
fn the_app_that_started_a_shell_hears_all_it_wrote_as_it_writes_it() {
    let kept = Kept::start();
    let started = Instant::now();
    while kept.join().1.is_empty() {
        assert!(started.elapsed() < PATIENCE, "the shell never wrote");
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut link = link::join(&kept.socket).expect("joined").from_the_start();
    assert_eq!(link.end, 0);
    assert!(link.take_kept().expect("nothing").is_empty());
    read_until(&mut link, "ready> ");
}

#[test]
fn ctrl_c_ends_what_the_shell_runs_and_not_the_shell() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    type_in(&mut link, &[&shell::says("runs"), shell::RUNS_ON]);
    read_until(&mut link, "runs-1");
    std::thread::sleep(Duration::from_millis(700));
    let (mut data, _) = link.connections();
    data.write_all(b"\x03").expect("typed");
    std::thread::sleep(Duration::from_millis(300));
    type_in(&mut link, &[&shell::says("freed")]);
    read_until(&mut link, "freed-1");
}

#[test]
fn a_head_stands_in_for_the_output_before_it() {
    let kept = Kept::start();
    let (mut link, before) = kept.join();
    type_in(&mut link, &[&shell::says("early")]);
    let shown = read_until(&mut link, "early-1");
    let read = link.end + shown.len() as u64;
    assert!(before.len() as u64 <= link.end);
    link.says()
        .expect("says")
        .head(read, b"[the screen so far]")
        .expect("head");
    type_in(&mut link, &[&shell::says("after")]);
    read_until(&mut link, "after-1");
    drop(link);
    let (_link, shown) = kept.join();
    assert!(shown.starts_with("[the screen so far]"), "{shown:?}");
    assert!(!shown.contains("early-1"), "{shown:?}");
    assert!(shown.contains("after-1"), "{shown:?}");
}

#[test]
fn the_shell_ending_is_told_with_its_status_and_the_keeper_goes() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    type_in(&mut link, &[&shell::says("last"), "exit 3"]);
    let ended = ended_in_time(&mut link);
    let Ended::Exited(status) = ended else {
        panic!("the keeper was lost: {ended:?}");
    };
    assert_eq!(status.code(), Some(3));
    // Its last output came before the keeper went.
    read_until(&mut link, "last-1");
    assert!(
        !kept.socket.exists(),
        "nothing listens once the shell ended"
    );
    assert!(link::join(&kept.socket).is_err());
}

#[test]
fn ending_a_session_ends_its_shell_and_what_it_runs() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    type_in(&mut link, &[shell::RUNS_ON]);
    std::thread::sleep(Duration::from_millis(300));
    let shell = link.shell;
    link.says().expect("says").end().expect("end");
    assert!(matches!(ended_in_time(&mut link), Ended::Exited(_)));
    assert!(!shell::runs(shell));
    assert!(!kept.socket.exists());
}

#[cfg(unix)]
#[test]
fn the_terminal_that_comes_with_a_link_is_the_shells_own() {
    use std::os::fd::AsRawFd;
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    read_until(&mut link, "ready> ");
    // The shell holds its terminal while it waits at its prompt.
    // SAFETY: asks which group holds a terminal the link has open.
    let holder = unsafe { libc::tcgetpgrp(link.terminal.as_raw_fd()) };
    assert_eq!(holder, link.shell);
    link::fit(link.terminal.as_raw_fd(), 100, 30, (8, 16));
    type_in(&mut link, &["stty size"]);
    read_until(&mut link, "30 100");
    assert_eq!(link::size(link.terminal.as_raw_fd()), Some((100, 30)));
}

/// Whoever joins next lays out what was kept for the size it was written at.
#[cfg(windows)]
#[test]
fn a_console_is_sized_by_the_app_and_says_its_size_to_the_next() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    assert_eq!(link.size, Some((80, 24)));
    link.says().expect("says").size(100, 30).expect("sized");
    type_in(&mut link, &["mode con"]);
    let shown = read_until(&mut link, "Code page");
    assert!(shown.contains("100"), "{shown:?}");
    drop(link);
    assert_eq!(kept.join().0.size, Some((100, 30)));
}

#[cfg(windows)]
#[test]
fn the_shell_has_the_apps_environment_and_what_is_set_in_it() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    type_in(&mut link, &["echo [%NR_SET%] [%SystemRoot%]"]);
    let root = std::env::var("SystemRoot").expect("Windows");
    read_until(&mut link, &format!("[it-is] [{root}]"));
}

#[cfg(windows)]
#[test]
fn a_keeper_that_can_t_start_its_shell_says_why_and_leaves_nothing() {
    let folder = shell::short_folder().join(format!("nrk-none-{}", std::process::id()));
    let mut order = order(&folder.join("s.sock"));
    order.program = vec!["northroom-no-such-program.exe".into()];
    let why = shell::start(&order).expect_err("no such program");
    assert_eq!(why.kind(), std::io::ErrorKind::NotFound, "{why}");
    assert!(link::join(&order.socket).is_err());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_app_that_says_end_and_leaves_at_once_is_still_obeyed() {
    let kept = Kept::start();
    let (link, _) = kept.join();
    let shell = link.shell;
    link.says().expect("says").end().expect("end");
    drop(link);
    let started = Instant::now();
    while shell::runs(shell) {
        assert!(started.elapsed() < PATIENCE, "the shell was never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_second_app_takes_the_firsts_place() {
    let kept = Kept::start();
    let (mut first, _) = kept.join();
    let (mut second, _) = kept.join();
    assert_eq!(ended_in_time(&mut first), Ended::Lost);
    type_in(&mut second, &[&shell::says("mine")]);
    read_until(&mut second, "mine-1");
}

#[test]
fn an_apps_connection_is_never_given_to_the_next_app() {
    let kept = Kept::start();
    let connect = || shell::connect(&kept.socket);
    let say = |mut to: &shell::Stream, what: &[u8]| to.write_all(what).expect("said");
    let is_greeted = |mut app: &shell::Stream| {
        let count = app.read(&mut [0; 256]).expect("greeted");
        assert_ne!(count, 0);
    };
    let first = connect();
    say(&first, b"C");
    is_greeted(&first);
    // Its data connection is slow to say what it is, and a second app joins meanwhile.
    let firsts_data = connect();
    let second = connect();
    say(&second, b"C");
    std::thread::sleep(Duration::from_millis(100));
    say(&firsts_data, b"D");
    is_greeted(&second);
    std::thread::sleep(Duration::from_millis(100));
    let seconds_data = connect();
    say(&seconds_data, b"D");
    say(
        &seconds_data,
        (shell::says("mine") + shell::ENTER).as_bytes(),
    );
    read_from(&seconds_data, "mine-1");
}

#[test]
fn only_one_keeper_holds_a_socket() {
    let kept = Kept::start();
    let refused = shell::start(&order(&kept.socket)).expect_err("a second keeper");
    assert!(refused.to_string().contains("already holds"), "{refused}");
}
