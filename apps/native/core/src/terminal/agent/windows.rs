//! What runs in a terminal on Windows, which names no program that holds its foreground. It is
//! taken to be the program the shell started last that still runs: a shell waits for one before
//! it starts another. A program with windows of its own (an editor, a browser) is not waited for
//! and holds nothing.

use crate::Relock;
use std::ffi::{c_void, OsString};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Wdk::System::Threading::{
    NtQueryInformationProcess, ProcessBasicInformation, ProcessCommandLineInformation,
    PROCESSINFOCLASS,
};
use windows::Win32::Foundation::{
    LocalFree, ERROR_ACCESS_DENIED, FILETIME, HANDLE, HLOCAL, UNICODE_STRING, WAIT_TIMEOUT,
};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject,
    PROCESS_ACCESS_RIGHTS, PROCESS_BASIC_INFORMATION, PROCESS_NAME_WIN32,
    PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_VM_READ,
};
use windows::Win32::UI::Shell::CommandLineToArgvW;

/// How long one list of the computer's processes does for every session: making it is most of the
/// work of a look.
const LISTED_FOR: Duration = Duration::from_millis(150);
/// The longest path the system names a program by, and the longest command line, in letters.
const PATH_MOST: usize = 32 * 1024;

/// A process, and the one that started it.
type Started = (u32, u32);

/// Every process, and when they were listed.
static LISTED: Mutex<Option<(Instant, Vec<Started>)>> = Mutex::new(None);

/// Whether the process `id` runs.
pub fn runs(id: i32) -> bool {
    match opened(id.cast_unsigned(), PROCESS_SYNCHRONIZE) {
        // SAFETY: looks at a process this holds the handle of, waiting for nothing.
        Ok(process) => unsafe { WaitForSingleObject(handle(&process), 0) == WAIT_TIMEOUT },
        Err(error) => error.code() == ERROR_ACCESS_DENIED.to_hresult(),
    }
}

/// Has the next look list the computer's processes again, however lately they were: what is looked
/// for has just said something, and may have begun since.
pub fn list_again() {
    *LISTED.relock() = None;
}

/// The process that holds the terminal of `shell`: the program it started last that runs in the
/// terminal, else the shell itself. `None` once the shell has gone.
pub fn foreground_group(shell: i32) -> Option<i32> {
    let own = shell.cast_unsigned();
    let since = began(own).filter(|_| runs(shell))?;
    let started: Vec<u32> = {
        let mut listed = LISTED.relock();
        if listed
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= LISTED_FOR)
        {
            *listed = Some((Instant::now(), processes()));
        }
        let (_, processes) = listed.as_ref()?;
        let by_it = processes.iter().filter(|(_, by)| *by == own);
        by_it.map(|(id, _)| *id).collect()
    };
    let in_terminal = started.into_iter().filter_map(|id| {
        // A number is used again: one that began before the shell is another's.
        let began = began(id).filter(|began| *began >= since)?;
        let running = runs(id.cast_signed()) && program_of(id).is_some_and(|at| is_text(&at));
        running.then_some((began, id))
    });
    let last = in_terminal.max().map(|(_, id)| id.cast_signed());
    Some(last.unwrap_or(shell))
}

/// The arguments the process `id` was started with; `None` when it has gone or is not the
/// person's.
pub fn arguments_of(id: i32) -> Option<Vec<String>> {
    let process = opened(id.cast_unsigned(), PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    // Room for the line's length and place, and after them the line, aligned as they are.
    let mut room = vec![0_u64; size_of::<UNICODE_STRING>() / 8 + PATH_MOST / 4 + 1];
    asked(
        &process,
        ProcessCommandLineInformation,
        room.as_mut_ptr().cast(),
        size_of_val(room.as_slice()),
    )?;
    // SAFETY: the system wrote a string's length and place at the start of `room`, which is
    // aligned for it, and the string's letters after it in the same room.
    let line: Vec<u16> = unsafe {
        let said = room.as_ptr().cast::<UNICODE_STRING>().read();
        if said.Buffer.is_null() || said.Length == 0 {
            return None;
        }
        let letters = std::slice::from_raw_parts(said.Buffer.0, usize::from(said.Length) / 2);
        letters.iter().copied().chain([0]).collect()
    };
    let mut count = 0;
    // SAFETY: `line` ends with a nul. What the system makes of it is `count` strings that end
    // with one each, copied before the one block they are in is freed.
    unsafe {
        let words = CommandLineToArgvW(PCWSTR(line.as_ptr()), &mut count);
        if words.is_null() {
            return None;
        }
        let copied = std::slice::from_raw_parts(words, usize::try_from(count).unwrap_or(0))
            .iter()
            .map(|word| String::from_utf16_lossy(word.as_wide()))
            .collect();
        LocalFree(Some(HLOCAL(words.cast())));
        Some(copied)
    }
}

/// Where a process keeps its parameters, from the start of its environment block, and where they
/// keep the folder it works in: the 64-bit layout, the only one Northroom is built for. Windows
/// has no call that says a process's folder, and every tool that shows one reads it here.
const PARAMETERS_AT: usize = 0x20;
const FOLDER_AT: usize = 0x38;

/// The folder the process `id` works in; `None` when it has gone, is not the person's, or is not
/// a 64-bit program.
pub fn folder_of(id: i32) -> Option<String> {
    let asks = PROCESS_QUERY_INFORMATION | PROCESS_VM_READ;
    let process = opened(id.cast_unsigned(), asks).ok()?;
    let mut about = PROCESS_BASIC_INFORMATION::default();
    asked(
        &process,
        ProcessBasicInformation,
        std::ptr::from_mut(&mut about).cast(),
        size_of::<PROCESS_BASIC_INFORMATION>(),
    )?;
    let block = about.PebBaseAddress as usize;
    let parameters: usize = read(&process, block.checked_add(PARAMETERS_AT)?)?;
    let [lengths, place]: [usize; 2] = read(&process, parameters.checked_add(FOLDER_AT)?)?;
    // The string's length in bytes is the first two of what stands before its place.
    let mut letters = vec![0_u16; (lengths & 0xffff) / 2];
    read_into(
        &process,
        place,
        letters.as_mut_ptr().cast(),
        size_of_val(letters.as_slice()),
    )?;
    let folder = String::from_utf16(&letters).ok()?;
    // It is kept with a stroke at its end, which a drive's own folder needs and no other has.
    let plain = folder.trim_end_matches('\\');
    match plain.len() {
        0 => None,
        2 => Some(folder),
        _ => Some(plain.to_owned()),
    }
}

/// Reads a number, or some, from `place` in `process`.
fn read<T: Default>(process: &OwnedHandle, place: usize) -> Option<T> {
    let mut value = T::default();
    read_into(
        process,
        place,
        std::ptr::from_mut(&mut value).cast(),
        size_of::<T>(),
    )?;
    Some(value)
}

fn read_into(process: &OwnedHandle, place: usize, into: *mut c_void, bytes: usize) -> Option<()> {
    let mut count = 0;
    // SAFETY: the system copies at most `bytes` from the other process to `into`, which its two
    // callers have that much room at, for numbers any bytes are a value of. A place that is not
    // the other's fails.
    unsafe {
        ReadProcessMemory(
            handle(process),
            place as *const c_void,
            into,
            bytes,
            Some(&mut count),
        )
    }
    .ok()?;
    (count == bytes).then_some(())
}

/// Has the system write what it knows of `process` as `kind` to `into`, which has room for
/// `bytes`.
fn asked(
    process: &OwnedHandle,
    kind: PROCESSINFOCLASS,
    into: *mut c_void,
    bytes: usize,
) -> Option<()> {
    let bytes = u32::try_from(bytes).ok()?;
    // SAFETY: the system writes at most `bytes` to `into`, which its callers have room for.
    unsafe { NtQueryInformationProcess(handle(process), kind, into, bytes, std::ptr::null_mut()) }
        .ok()
        .ok()
}

fn handle(process: &OwnedHandle) -> HANDLE {
    HANDLE(process.as_raw_handle())
}

fn opened(id: u32, to: PROCESS_ACCESS_RIGHTS) -> windows::core::Result<OwnedHandle> {
    // SAFETY: opens the process by its number and touches no memory. The handle is this
    // program's alone, so it is closed once, by what takes it.
    unsafe {
        let opened = OpenProcess(to, false, id)?;
        Ok(OwnedHandle::from_raw_handle(opened.0))
    }
}

/// Every process on the computer.
fn processes() -> Vec<Started> {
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

/// When the process `id` began; `None` when it has gone or is not the person's.
fn began(id: u32) -> Option<u64> {
    let process = opened(id, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    let [mut began, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the system writes the four times, each in its own place.
    unsafe {
        GetProcessTimes(
            handle(&process),
            &mut began,
            &mut ended,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    Some(u64::from(began.dwHighDateTime) << 32 | u64::from(began.dwLowDateTime))
}

/// The program the process `id` was started from.
fn program_of(id: u32) -> Option<PathBuf> {
    let process = opened(id, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    let mut name = vec![0_u16; PATH_MOST];
    let mut length = PATH_MOST as u32;
    // SAFETY: the system writes at most `length` letters into `name`, which holds that many, and
    // says how many it wrote.
    unsafe {
        QueryFullProcessImageNameW(
            handle(&process),
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut length,
        )
    }
    .ok()?;
    Some(OsString::from_wide(name.get(..length as usize)?).into())
}

/// Whether the program at `file` runs in a terminal, as its file says (the subsystem of its PE
/// header). One that can't be read is taken to.
fn is_text(file: &Path) -> bool {
    const WITH_WINDOWS: u16 = 2;
    subsystem(file).is_none_or(|subsystem| subsystem != WITH_WINDOWS)
}

fn subsystem(file: &Path) -> Option<u16> {
    let mut file = std::fs::File::open(file).ok()?;
    let mut place = [0; 4];
    file.seek(SeekFrom::Start(0x3c)).ok()?;
    file.read_exact(&mut place).ok()?;
    // The header's mark and its first part, then 68 bytes into the second.
    let at = u64::from(u32::from_le_bytes(place)) + 4 + 20 + 68;
    let mut subsystem = [0; 2];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut subsystem).ok()?;
    Some(u16::from_le_bytes(subsystem))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};

    #[test]
    fn a_program_says_what_it_was_started_with_and_where() {
        let folder = tempfile::tempdir().expect("folder");
        let mut child = Command::new("cmd.exe")
            .args(["/d", "/k", "rem", "two words"])
            .current_dir(folder.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("a shell");
        let id = child.id().cast_signed();
        assert!(runs(id));
        let arguments = arguments_of(id).expect("its arguments");
        assert_eq!(arguments[1..], ["/d", "/k", "rem", "two words"]);
        let works_in = folder_of(id).expect("its folder");
        let real = |path: &Path| path.canonicalize().expect("a folder");
        assert_eq!(real(Path::new(&works_in)), real(folder.path()));
        drop(child.stdin.take());
        child.wait().expect("it ends");
        assert!(!runs(id));
        assert_eq!(foreground_group(id), None);
    }

    #[test]
    fn the_program_a_shell_started_last_holds_its_terminal() {
        let mut shell = Command::new("cmd.exe")
            .args(["/d", "/c", "ping -n 60 127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .expect("a shell");
        let own = shell.id().cast_signed();
        let since = Instant::now();
        let holds = loop {
            let holds = foreground_group(own).expect("it runs");
            if holds != own {
                break holds;
            }
            assert!(since.elapsed() < Duration::from_secs(20), "nothing started");
            std::thread::sleep(Duration::from_millis(20));
        };
        let arguments = arguments_of(holds).expect("its arguments");
        assert_eq!(super::super::started_name(&arguments), Some("ping"));
        // Ended, the shell goes on to its own end.
        let ended = Command::new("taskkill")
            .args(["/f", "/pid", &holds.to_string()])
            .stdout(Stdio::null())
            .status();
        assert!(ended.expect("asked").success());
        shell.wait().expect("it ends");
    }

    #[test]
    fn a_program_with_windows_is_told_from_one_of_a_terminal() {
        let system = PathBuf::from(std::env::var_os("SystemRoot").expect("Windows"));
        assert!(!is_text(&system.join("explorer.exe")));
        assert!(is_text(&system.join(r"System32\cmd.exe")));
        assert!(is_text(Path::new(r"C:\no\such\program.exe")));
    }
}
