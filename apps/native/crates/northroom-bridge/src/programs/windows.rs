//! The processes a program started, found and ended.
//!
//! Only those that share this program's console are ended: the agent, its runner and what is being
//! downloaded are programs of a console, and take this one's. The person's browser, which a
//! sign-in opens and which may hold everything else they are doing, is not one, and stays.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
use windows::Win32::System::Console::GetConsoleProcessList;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE,
};

/// How often what a program started is looked for again: one of them may have started another
/// between being seen and being ended.
const LOOKS: usize = 4;

pub(super) fn random(bytes: &mut [u8]) -> io::Result<()> {
    // SAFETY: the system fills `bytes` and nothing past it; no algorithm is named, which the flag
    // allows.
    unsafe { BCryptGenRandom(None, bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(io::Error::other)
}

/// Ends the processes the process `root` started, and those they started, that share this
/// program's console. This program is not one of them.
pub(super) fn end_started_by(root: u32) {
    let own = std::process::id();
    for _ in 0..LOOKS {
        let attached = attached();
        let started = started_by(root, &processes());
        let ending: Vec<u32> = started
            .into_iter()
            .filter(|id| *id != own && attached.contains(id))
            .collect();
        if ending.is_empty() {
            return;
        }
        ending.into_iter().for_each(end);
    }
}

fn end(id: u32) {
    if let Some(process) = opened(id) {
        // SAFETY: ends the process of a handle this holds, opened with leave to.
        let _ = unsafe { TerminateProcess(HANDLE(process.as_raw_handle()), 1) };
    }
}

fn opened(id: u32) -> Option<OwnedHandle> {
    let asks = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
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

/// Those of `processes` that `root` started, and those they started. A number is used again once
/// its process has gone, so one that began before what is said to have started it is not its.
fn started_by(root: u32, processes: &[(u32, u32)]) -> Vec<u32> {
    let mut found = vec![root];
    let mut at = 0;
    while let Some(&parent) = found.get(at) {
        let since = began(parent);
        let by_it = processes.iter().filter(|(_, by)| *by == parent);
        let started = by_it
            .map(|(id, _)| *id)
            .filter(|id| !found.contains(id) && began_after(since, *id));
        let started: Vec<u32> = started.collect();
        found.extend(started);
        at += 1;
    }
    found.split_off(1)
}

/// Whether the process `id` began after `since`, as far as is known: of one that has gone, nothing
/// more is.
fn began_after(since: Option<u64>, id: u32) -> bool {
    since
        .zip(began(id))
        .is_none_or(|(since, began)| began >= since)
}

/// When the process `id` began; `None` when it has gone or is not the person's.
fn began(id: u32) -> Option<u64> {
    let process = opened(id)?;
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
    Some(u64::from(began.dwHighDateTime) << 32 | u64::from(began.dwLowDateTime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn what_a_program_started_ends_with_it() {
        // A shell that starts another, which starts a program that would go on for a minute.
        let mut shell = Command::new("cmd.exe")
            .args(["/d", "/c", "cmd.exe", "/d", "/c", "ping -n 60 127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .expect("a shell");
        let since = Instant::now();
        let started = loop {
            let started = started_by(shell.id(), &processes());
            if started.len() >= 2 {
                break started;
            }
            assert!(since.elapsed() < Duration::from_secs(20), "{started:?}");
            std::thread::sleep(Duration::from_millis(20));
        };
        crate::programs::ask_to_end(&mut shell);
        shell.wait().expect("ended");
        let since = Instant::now();
        while processes().iter().any(|(id, _)| started.contains(id)) {
            assert!(since.elapsed() < Duration::from_secs(20), "one goes on");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
