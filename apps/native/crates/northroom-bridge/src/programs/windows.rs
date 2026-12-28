//! The processes a program started, found and ended.
//!
//! Only those that share this program's console are ended: the agent, its runner and what is being
//! downloaded are programs of a console, and take this one's. The person's browser, which a
//! sign-in opens and which may hold everything else they are doing, is not one, and stays.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{FILETIME, HANDLE, WAIT_TIMEOUT};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::System::Console::GetConsoleProcessList;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, TerminateProcess, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};

/// A program joins the console a moment after it begins, by its own doing. One that has not within
/// this long is not going to.
const JOINS_WITHIN: Duration = Duration::from_secs(2);
/// How long ending them all may take, should one of them not go.
const ENDS_WITHIN: Duration = Duration::from_secs(5);
/// How long until they are looked at again.
const LOOKS_EVERY: Duration = Duration::from_millis(5);
/// What the system counts time in.
const TICK_NANOSECONDS: u64 = 100;

pub(super) fn random(bytes: &mut [u8]) -> io::Result<()> {
    // SAFETY: the system fills `bytes` and nothing past it; no algorithm is named, which the flag
    // allows.
    unsafe { BCryptGenRandom(None, bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(io::Error::other)
}

/// Ends the process `root`, those it started and those they started, that share this program's
/// console. This program is not one of them.
pub(super) fn end_started_by(root: u32) {
    let mut family = Family::of(root);
    let since = Instant::now();
    // One that is ending may have started another just before. So they are looked for once more
    // after all that were found have gone.
    while (family.end_those_here() | family.finds_more()) && since.elapsed() < ENDS_WITHIN {
        std::thread::sleep(LOOKS_EVERY);
    }
}

/// A process and those it started, and those they started. One that has ended stays: the system no
/// longer lists it, and what it started is only found through it.
struct Family(Vec<Process>);

impl Family {
    fn of(root: u32) -> Self {
        Self(vec![Process::numbered(root, now())])
    }

    /// Ends those that share this program's console. Whether any was still there, or may yet join.
    fn end_those_here(&self) -> bool {
        let (own, attached) = (std::process::id(), attached());
        let others = self.0.iter().filter(|one| one.id != own);
        let mut any = false;
        for one in others.filter(|one| one.goes_on()) {
            let here = attached.contains(&one.id);
            if here {
                one.end();
            }
            any |= here || one.is_new();
        }
        any
    }

    /// Adds those that were started since. Whether there were any.
    fn finds_more(&mut self) -> bool {
        let (listed, before) = (processes(), self.0.len());
        let mut at = 0;
        while let Some(parent) = self.0.get(at) {
            let by_it = listed.iter().filter(|(_, by)| *by == parent.id);
            let started: Vec<Process> = by_it
                .filter(|(id, _)| self.0.iter().all(|one| one.id != *id))
                .map(|(id, _)| Process::numbered(*id, parent.began))
                // A number is used again once its process has gone, so one that began before what
                // is said to have started it is not its.
                .filter(|one| one.began >= parent.began)
                .collect();
            self.0.extend(started);
            at += 1;
        }
        self.0.len() > before
    }
}

/// A process, held so that its number stays its own: once nobody holds one that has gone, the
/// system gives its number to another.
struct Process {
    id: u32,
    /// `None` when it had gone or is not the person's.
    held: Option<OwnedHandle>,
    /// In the system's ticks. When the system does not say, the earliest it can have been.
    began: u64,
}

impl Process {
    /// The process `id`, taken to have begun at `earliest` when it can't be asked. Windows' own
    /// can't be, and those that started them have long gone, so a new program may be given the
    /// number of one. Everything that runs comes from Windows' own, and only that it began before
    /// the new program tells that it is not the new one's.
    fn numbered(id: u32, earliest: u64) -> Self {
        let held = opened(id);
        let began = held.as_ref().and_then(began).unwrap_or(earliest);
        Self { id, held, began }
    }

    /// Whether it began so lately that it may not have joined the console yet.
    fn is_new(&self) -> bool {
        let ago = now()
            .saturating_sub(self.began)
            .saturating_mul(TICK_NANOSECONDS);
        Duration::from_nanos(ago) < JOINS_WITHIN
    }

    fn goes_on(&self) -> bool {
        self.held.as_ref().is_some_and(|process| {
            // SAFETY: asks after the process of a handle this holds, and waits for nothing.
            unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), 0) == WAIT_TIMEOUT }
        })
    }

    fn end(&self) {
        if let Some(process) = &self.held {
            // SAFETY: ends the process of a handle this holds, opened with leave to.
            let _ = unsafe { TerminateProcess(HANDLE(process.as_raw_handle()), 1) };
        }
    }
}

fn opened(id: u32) -> Option<OwnedHandle> {
    let asks = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
    // SAFETY: opens the process by its number and touches no memory. The handle is this
    // program's alone, so it is closed once, by what takes it.
    unsafe {
        let opened = OpenProcess(asks, false, id).ok()?;
        Some(OwnedHandle::from_raw_handle(opened.0))
    }
}

/// The processes that share this program's console; none when it has none.
fn attached() -> Vec<u32> {
    let mut ids = vec![0; 64];
    loop {
        // SAFETY: the system writes at most as many numbers as `ids` holds, and says how many
        // there are.
        let count = unsafe { GetConsoleProcessList(&mut ids) } as usize;
        if count <= ids.len() {
            ids.truncate(count);
            return ids;
        }
        ids.resize(count + 16, 0);
    }
}

/// Every process on the computer, each with the one that started it.
fn processes() -> Vec<(u32, u32)> {
    let mut listed = Vec::new();
    // SAFETY: the snapshot is closed once, by `_closes`. Each entry says its own size, and the
    // system writes only that much of it.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return listed;
        };
        let _closes = OwnedHandle::from_raw_handle(snapshot.0);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(snapshot, &mut entry);
        while next.is_ok() {
            listed.push((entry.th32ProcessID, entry.th32ParentProcessID));
            next = Process32NextW(snapshot, &mut entry);
        }
    }
    listed
}

/// When `process` began, in the system's ticks.
fn began(process: &OwnedHandle) -> Option<u64> {
    let [mut began, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the system writes the four times, each in its own place.
    unsafe {
        GetProcessTimes(
            HANDLE(process.as_raw_handle()),
            &mut began,
            &mut ended,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    Some(ticks(began))
}

fn now() -> u64 {
    // SAFETY: the system says the time, and touches no memory of this program's.
    ticks(unsafe { GetSystemTimeAsFileTime() })
}

fn ticks(time: FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_number_used_again_brings_nothing_its_last_process_started() {
        // Windows' own first processes were started by ones that have gone. A program that has just
        // been given such a number started none of them, nor what they started: every program.
        let listed = processes();
        let goes_on = |id: u32| listed.iter().any(|(one, _)| *one == id);
        let gone = listed.iter().map(|(_, by)| *by).filter(|by| !goes_on(*by));
        let mut others = 0;
        for id in gone.collect::<std::collections::BTreeSet<_>>() {
            let began = now();
            let root = Process {
                id,
                held: None,
                began,
            };
            let mut family = Family(vec![root]);
            while family.finds_more() {}
            others += family.0.len() - 1;
            for one in &family.0 {
                let asked = one.held.as_ref().and_then(super::began);
                assert!(asked.is_none_or(|asked| asked >= began), "{}", one.id);
            }
        }
        assert!(
            others > 0,
            "Windows' own are among them, and can't be asked"
        );
    }

    #[test]
    fn what_a_program_started_ends_with_it() {
        // Ended the moment the first of them is there, or the second: neither has joined the
        // console yet, and the first may be about to start the second.
        for there in [1, 2].repeat(10) {
            // A shell that starts another, which starts a program that would go on for a minute.
            let mut shell = Command::new("cmd.exe")
                .args(["/d", "/c", "cmd.exe", "/d", "/c", "ping -n 60 127.0.0.1"])
                .stdout(Stdio::null())
                .spawn()
                .expect("a shell");
            let mut family = Family::of(shell.id());
            let since = Instant::now();
            while family.0.len() <= there {
                assert!(since.elapsed() < Duration::from_secs(20), "none started");
                family.finds_more();
            }
            crate::programs::ask_to_end(&mut shell);
            shell.wait().expect("ended");
            let since = Instant::now();
            while family.finds_more() || family.0.iter().any(Process::goes_on) {
                assert!(since.elapsed() < Duration::from_secs(20), "one goes on");
                std::thread::sleep(LOOKS_EVERY);
            }
        }
    }
}
