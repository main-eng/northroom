//! A real keeper, started as the app starts it, holding a real shell.
#![cfg(unix)]

use northroom_keeper::keep::Order;
use northroom_keeper::link::{self, Ended, Link};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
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
        let folder = PathBuf::from(format!("/tmp/nrk-{}-{number}", std::process::id()));
        let socket = folder.join("s.sock");
        let program = ["/usr/bin/env", "-i", "PS1=ready> ", "/bin/sh"];
        let order = Order {
            socket: socket.clone(),
            columns: 80,
            lines: 24,
            folder: PathBuf::from("/"),
            program: program.iter().map(Into::into).collect(),
        };
        link::start(KEEPER.as_ref(), &order).expect("the keeper starts");
        Self { folder, socket }
    }

    /// Joins and returns the link with what the keeper had kept.
    fn join(&self) -> (Link, String) {
        let mut link = link::join(&self.socket).expect("the keeper is joined");
        let kept = link.take_kept().expect("what was kept");
        (link, String::from_utf8_lossy(&kept).into_owned())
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

fn type_in(link: &mut Link, text: &str) {
    link.data().write_all(text.as_bytes()).expect("typed");
}

/// Reads the shell's output until it has shown `wanted`, and returns all that was read.
fn read_until(link: &mut Link, wanted: &str) -> String {
    let started = Instant::now();
    let mut shown = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        match link.data().read(&mut buffer) {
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

fn runs(process: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(process, 0) == 0 }
}

#[test]
fn what_is_typed_reaches_the_shell_and_its_answer_comes_back() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    type_in(&mut link, "echo sum-$((40+2))\n");
    assert!(read_until(&mut link, "sum-42").contains("sum-42"));
    assert_ne!(link.shell, 0);
}

#[test]
fn the_shell_runs_on_with_nobody_joined_and_the_next_to_join_sees_what_it_wrote() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    type_in(
        &mut link,
        "echo first-$((1+1)); sleep 1; echo later-$((2+2))\n",
    );
    read_until(&mut link, "first-2");
    let shell = link.shell;
    // The app goes away while the shell is still at work.
    drop(link);
    std::thread::sleep(Duration::from_millis(1600));
    assert!(runs(shell), "the shell outlives the app that left");
    let (mut link, shown) = kept.join();
    assert!(shown.contains("first-2"), "{shown:?}");
    assert!(shown.contains("later-4"), "{shown:?}");
    assert_eq!(link.shell, shell);
    // And it is the same shell, still taking what is typed.
    type_in(&mut link, "echo again-$((3+3))\n");
    read_until(&mut link, "again-6");
}

#[test]
fn a_head_stands_in_for_the_output_before_it() {
    let kept = Kept::start();
    let (mut link, before) = kept.join();
    type_in(&mut link, "echo early-$((5+5))\n");
    let shown = read_until(&mut link, "early-10\r\nready> ");
    let read = link.end + shown.len() as u64;
    assert!(before.len() as u64 <= link.end);
    link.says()
        .expect("says")
        .head(read, b"[the screen so far]")
        .expect("head");
    type_in(&mut link, "echo after-$((6+6))\n");
    read_until(&mut link, "after-12");
    drop(link);
    let (_link, shown) = kept.join();
    assert!(shown.starts_with("[the screen so far]"), "{shown:?}");
    assert!(!shown.contains("early-10"), "{shown:?}");
    assert!(shown.contains("after-12"), "{shown:?}");
}

#[test]
fn the_shell_ending_is_told_with_its_status_and_the_keeper_goes() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    type_in(&mut link, "echo last-$((7+7)); exit 3\n");
    let ended = ended_in_time(&mut link);
    let Ended::Exited(status) = ended else {
        panic!("the keeper was lost: {ended:?}");
    };
    assert_eq!(status.code(), Some(3));
    // Its last output came before the keeper went.
    assert!(read_until(&mut link, "last-14").contains("last-14"));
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
    type_in(&mut link, "sleep 600\n");
    std::thread::sleep(Duration::from_millis(300));
    let shell = link.shell;
    link.says().expect("says").end().expect("end");
    assert!(matches!(ended_in_time(&mut link), Ended::Exited(_)));
    assert!(!runs(shell));
    assert!(!kept.socket.exists());
}

#[test]
fn the_terminal_that_comes_with_a_link_is_the_shells_own() {
    let kept = Kept::start();
    let (mut link, _) = kept.join();
    read_until(&mut link, "ready> ");
    // The shell holds its terminal while it waits at its prompt.
    // SAFETY: asks which group holds a terminal the link has open.
    let holder = unsafe { libc::tcgetpgrp(link.terminal.as_raw_fd()) };
    assert_eq!(holder, link.shell);
    link::fit(link.terminal.as_raw_fd(), 100, 30, (8, 16));
    type_in(&mut link, "stty size\n");
    read_until(&mut link, "30 100");
    assert_eq!(link::size(link.terminal.as_raw_fd()), Some((100, 30)));
}

#[test]
fn an_app_that_says_end_and_leaves_at_once_is_still_obeyed() {
    let kept = Kept::start();
    let (link, _) = kept.join();
    let shell = link.shell;
    link.says().expect("says").end().expect("end");
    drop(link);
    let started = Instant::now();
    while runs(shell) {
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
    type_in(&mut second, "echo mine-$((8+8))\n");
    read_until(&mut second, "mine-16");
}

#[test]
fn only_one_keeper_holds_a_socket() {
    let kept = Kept::start();
    let order = Order {
        socket: kept.socket.clone(),
        columns: 80,
        lines: 24,
        folder: PathBuf::from("/"),
        program: vec!["/bin/sh".into()],
    };
    let refused = link::start(KEEPER.as_ref(), &order).expect_err("a second keeper");
    assert!(refused.to_string().contains("already holds"), "{refused}");
}
