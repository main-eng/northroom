//! Starting a program with nothing of this one's: neither its open files nor its console.
//! Rust's `Command` passes every handle on that may be passed on, and a keeper would hold those
//! open for as long as its shell runs: a pipe so held never ends for whoever reads it.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, WAIT_TIMEOUT, WIN32_ERROR};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevationType, TokenElevationTypeFull, TOKEN_ELEVATION_TYPE,
    TOKEN_QUERY,
};
use windows::Win32::System::Console::{SetConsoleCtrlHandler, HPCON};
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, GetExitCodeProcess,
    InitializeProcThreadAttributeList, OpenProcessToken, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject, CREATE_UNICODE_ENVIRONMENT,
    EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_CREATION_FLAGS,
    PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    STARTUPINFOW,
};

/// The system's own `error`, by the number the system knows it by: the library has it as another,
/// which Rust knows nothing of.
pub(super) fn system_s(error: windows::core::Error) -> io::Error {
    match WIN32_ERROR::from_error(&error) {
        Some(number) => io::Error::from_raw_os_error(number.0.cast_signed()),
        None => error.into(),
    }
}

/// Whether this program has an administrator's rights that the person's others lack.
pub(super) fn is_raised() -> io::Result<bool> {
    let mut token = HANDLE::default();
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut size = size_of::<TOKEN_ELEVATION_TYPE>() as u32;
    // SAFETY: opens this program's token, owned here alone, and writes no more than `size` bytes
    // into `kind`.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(system_s)?;
        let _closes = OwnedHandle::from_raw_handle(token.0);
        let into = Some((&raw mut kind).cast());
        GetTokenInformation(token, TokenElevationType, into, size, &mut size).map_err(system_s)?;
    }
    Ok(kind == TokenElevationTypeFull)
}

/// Has Ctrl+C reach what this program starts, whatever started this one said of it.
pub(super) fn hears_ctrl_c() {
    // SAFETY: names no function: it sets how this program takes Ctrl+C, which what it starts has
    // from it.
    unsafe {
        let _ = SetConsoleCtrlHandler(None, false);
    }
}

/// A program that was started, whether or not it still runs.
pub(super) struct Process {
    handle: OwnedHandle,
    pub id: u32,
}

/// What a program is started with.
pub(super) struct Starts<'a> {
    /// The program and its arguments.
    pub program: &'a [OsString],
    pub folder: &'a Path,
    /// The environment; this program's own without one.
    pub environment: Option<Vec<u16>>,
    pub flags: PROCESS_CREATION_FLAGS,
    /// The console it runs in.
    pub console: Option<HPCON>,
}

impl Process {
    pub fn start(starts: Starts) -> io::Result<Self> {
        let mut line = command_line(starts.program);
        let folder = ended(starts.folder.as_os_str());
        let mut room = Vec::new();
        let (list, size, flags) = match starts.console {
            Some(console) => {
                let list = in_console(console, &mut room).map_err(system_s)?;
                let flags = starts.flags | EXTENDED_STARTUPINFO_PRESENT;
                (list, size_of::<STARTUPINFOEXW>(), flags)
            }
            None => (
                LPPROC_THREAD_ATTRIBUTE_LIST::default(),
                size_of::<STARTUPINFOW>(),
                starts.flags,
            ),
        };
        let about = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: size as u32,
                // With the three left empty, it is given none of this program's own.
                dwFlags: STARTF_USESTDHANDLES,
                ..Default::default()
            },
            lpAttributeList: list,
        };
        let environment = starts
            .environment
            .as_deref()
            .map(|block| block.as_ptr().cast());
        let mut started = PROCESS_INFORMATION::default();
        // SAFETY: the line, the folder and the environment end as the call has them end, and all
        // that `about` points at lives until it returns. The two handles it gives are owned here
        // alone.
        unsafe {
            let made = CreateProcessW(
                PCWSTR::null(),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                false,
                flags | CREATE_UNICODE_ENVIRONMENT,
                environment,
                PCWSTR(folder.as_ptr()),
                &about.StartupInfo,
                &mut started,
            );
            if starts.console.is_some() {
                DeleteProcThreadAttributeList(list);
            }
            made.map_err(system_s)?;
            drop(OwnedHandle::from_raw_handle(started.hThread.0));
            Ok(Self {
                handle: OwnedHandle::from_raw_handle(started.hProcess.0),
                id: started.dwProcessId,
            })
        }
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.handle.as_raw_handle())
    }

    /// The number it ended with; `None` while it runs, once `milliseconds` have passed.
    fn ended_within(&self, milliseconds: u32) -> Option<u32> {
        let mut status = 0;
        // SAFETY: waits for and asks about a process whose handle this owns.
        unsafe {
            if WaitForSingleObject(self.handle(), milliseconds) == WAIT_TIMEOUT {
                return None;
            }
            let _ = GetExitCodeProcess(self.handle(), &mut status);
        }
        Some(status)
    }

    /// The number it ended with, if it has.
    pub fn ended(&self) -> Option<u32> {
        self.ended_within(0)
    }

    /// Waits for it to end. The number it ended with.
    pub fn wait(&self) -> u32 {
        self.ended_within(INFINITE).unwrap_or_default()
    }

    pub fn kill(&self) {
        // SAFETY: ends a process whose handle this owns. One that has ended is left as it is.
        unsafe {
            let _ = TerminateProcess(self.handle(), 1);
        }
    }
}

/// Has a program run in `console`: what its start is told of it, kept in `room`.
fn in_console(
    console: HPCON,
    room: &mut Vec<usize>,
) -> windows::core::Result<LPPROC_THREAD_ATTRIBUTE_LIST> {
    let mut bytes = 0;
    // SAFETY: the first call only says how much room one entry takes, and is said to fail. The
    // second makes the list in that much room, aligned for it, and the third writes the console in
    // it, which is passed by its value.
    unsafe {
        let _ = InitializeProcThreadAttributeList(None, 1, None, &mut bytes);
        room.resize(bytes.div_ceil(size_of::<usize>()), 0);
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(room.as_mut_ptr().cast());
        InitializeProcThreadAttributeList(Some(list), 1, None, &mut bytes)?;
        UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            Some(console.0 as *const _),
            size_of::<HPCON>(),
            None,
            None,
        )?;
        Ok(list)
    }
}

/// This program's environment with `sets` in it, as a program is given one. Two names that differ
/// only by their case are one, and the system has them in order.
pub(super) fn environment_with(sets: &[(String, String)]) -> Vec<u16> {
    let own = std::env::vars_os();
    let sets = sets.iter().map(|(name, value)| (name.into(), value.into()));
    let mut all: BTreeMap<OsString, (OsString, OsString)> = BTreeMap::new();
    for (name, value) in own.chain(sets) {
        all.insert(name.to_ascii_uppercase(), (name, value));
    }
    let mut block = Vec::new();
    for (name, value) in all.values() {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(ended(value));
    }
    block.push(0);
    block
}

/// `text` with the nul the system finds its end by.
fn ended(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

/// The one line `program` and its arguments are started as, which a program takes apart again by
/// the rules of Microsoft's C runtime.
fn command_line(program: &[OsString]) -> Vec<u16> {
    let mut line = Vec::new();
    for (index, word) in program.iter().enumerate() {
        if index > 0 {
            line.push(u16::from(b' '));
        }
        add_word(&mut line, word);
    }
    line.push(0);
    line
}

fn add_word(line: &mut Vec<u16>, word: &OsStr) {
    const SPACE: u16 = b' ' as u16;
    const TAB: u16 = b'\t' as u16;
    const QUOTE: u16 = b'"' as u16;
    const STROKE: u16 = b'\\' as u16;
    let letters: Vec<u16> = word.encode_wide().collect();
    let quoted = letters.is_empty() || letters.iter().any(|one| [SPACE, TAB].contains(one));
    line.extend(quoted.then_some(QUOTE));
    let mut strokes = 0;
    for letter in letters {
        // Strokes count for two only before a quote.
        if letter == QUOTE {
            line.extend(std::iter::repeat_n(STROKE, strokes + 1));
        }
        strokes = if letter == STROKE { strokes + 1 } else { 0 };
        line.push(letter);
    }
    if quoted {
        line.extend(std::iter::repeat_n(STROKE, strokes));
        line.push(QUOTE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_taken_apart_into_the_words_it_was_made_of() {
        let line = |words: &[&str]| {
            let words: Vec<OsString> = words.iter().map(Into::into).collect();
            let line = command_line(&words);
            String::from_utf16(&line[..line.len() - 1]).expect("text")
        };
        assert_eq!(line(&["a.exe", "-b", "c"]), "a.exe -b c");
        assert_eq!(line(&[r"C:\A B\c.exe", ""]), r#""C:\A B\c.exe" """#);
        assert_eq!(line(&["x", r"C:\A B\"]), r#"x "C:\A B\\""#);
        assert_eq!(line(&["x", r#"say "hi""#]), r#"x "say \"hi\"""#);
        assert_eq!(line(&["x", r#"a\"b"#, r"c\d"]), r#"x a\\\"b c\d"#);
    }

    #[test]
    fn a_name_is_set_once_whatever_its_case() {
        let sets = [("pAtH".to_owned(), "only".to_owned())];
        let block = environment_with(&sets);
        let text = String::from_utf16_lossy(&block);
        let paths: Vec<&str> = text
            .split('\0')
            .filter(|set| set.to_ascii_uppercase().starts_with("PATH="))
            .collect();
        assert_eq!(paths, ["pAtH=only"]);
        assert!(text.ends_with("\0\0"));
    }
}
