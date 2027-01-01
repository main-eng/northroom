//! Explorer integration: files on the clipboard (`CF_HDROP` plus paths as text, as Explorer's
//! Copy writes them), revealing files in their folder and opening one in its own application.

use crate::platform::portable::{drop_files_block, group_by_folder, windows_path_text};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, CLIPBOARD_FORMAT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{Error, HSTRING, Owned, Result, w};

/// Puts `paths` on the clipboard as files, plus the paths as text (one per line) for terminals
/// and text fields.
pub fn write_files(paths: &[PathBuf]) {
    let names: Vec<String> = paths.iter().map(|path| windows_path_text(path)).collect();
    let files = drop_files_block(&names);
    let text: Vec<u8> = names
        .join("\r\n")
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    if let Err(error) = replace_clipboard(&[(CF_HDROP, &files), (CF_UNICODETEXT, &text)]) {
        eprintln!("clipboard\tthe files were not copied: {error}");
    }
}

/// Replaces the clipboard contents with every format in one session, so a reader sees all of
/// them or none.
fn replace_clipboard(formats: &[(CLIPBOARD_FORMAT, &[u8])]) -> Result<()> {
    // SAFETY: no owner window, as GPUI's clipboard does; closed below.
    unsafe { OpenClipboard(None) }?;
    let placed = (|| {
        // SAFETY: the clipboard is open in this session.
        unsafe { EmptyClipboard() }?;
        formats
            .iter()
            .try_for_each(|&(format, bytes)| place_on_clipboard(format, bytes))
    })();
    // SAFETY: the session opened above.
    let closed = unsafe { CloseClipboard() };
    placed.and(closed)
}

/// Gives the clipboard a global memory block holding `bytes` as `format`.
fn place_on_clipboard(format: CLIPBOARD_FORMAT, bytes: &[u8]) -> Result<()> {
    // SAFETY: the block is `bytes.len()` long and locked while written; once the clipboard
    // takes it, the clipboard frees it.
    unsafe {
        let block = Owned::new(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?);
        let at = GlobalLock(*block);
        if at.is_null() {
            return Err(Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast::<u8>(), bytes.len());
        // Releasing the last lock returns an error whose code is success; ignore it.
        let _ = GlobalUnlock(*block);
        SetClipboardData(u32::from(format.0), Some(HANDLE(block.0)))?;
        std::mem::forget(block);
    }
    Ok(())
}

/// `ShellExecuteW` returns more than this when it opened the file.
const SHELL_FAILED_MOST: usize = 32;

/// Opens the file at `path` in its own application, or starts it when it is one, as a double click
/// in Explorer does: from the folder it is in, where many programs look for their files. Windows
/// itself asks which application to use when it knows of none, checks a program that came from the
/// web, and says what went wrong, all of which this waits for: call it on a thread with no window.
pub fn open(path: &Path) -> Result<()> {
    let file = HSTRING::from(windows_path_text(path));
    let folder = HSTRING::from(path.parent().map(windows_path_text).unwrap_or_default());
    super::with_the_shell(|| {
        // SAFETY: NUL-terminated texts that outlive the call.
        let opened =
            unsafe { ShellExecuteW(None, w!("open"), &file, None, &folder, SW_SHOWNORMAL) };
        if opened.0 as usize > SHELL_FAILED_MOST {
            Ok(())
        } else {
            Err(Error::from_thread())
        }
    })
}

/// Selects `paths` in Explorer, one window per parent folder. Explorer may take a while to open,
/// and nothing here waits for it.
pub fn reveal(paths: &[PathBuf]) {
    let paths = paths.to_vec();
    std::thread::spawn(move || super::with_the_shell(|| select(&paths)));
}

fn select(paths: &[PathBuf]) {
    for (folder, items) in group_by_folder(paths) {
        if let Err(error) = select_in_folder(folder, &items) {
            eprintln!("reveal\t{} was not shown: {error}", folder.display());
        }
    }
}

/// Opens `folder` in Explorer with `items` selected.
fn select_in_folder(folder: &Path, items: &[&Path]) -> Result<()> {
    let folder = ItemIdList::of(folder)?;
    let items = items
        .iter()
        .map(|item| ItemIdList::of(item))
        .collect::<Result<Vec<_>>>()?;
    let selected: Vec<*const ITEMIDLIST> = items.iter().map(|item| item.0.cast_const()).collect();
    // SAFETY: the lists outlive the call; COM is this thread's (`with_the_shell`).
    unsafe { SHOpenFolderAndSelectItems(folder.0, Some(&selected), 0) }
}

/// A shell item ID list for a path, freed on drop.
struct ItemIdList(*mut ITEMIDLIST);

impl ItemIdList {
    fn of(path: &Path) -> Result<Self> {
        let path = HSTRING::from(windows_path_text(path));
        // SAFETY: a NUL-terminated path that outlives the call.
        let list = unsafe { ILCreateFromPathW(&path) };
        if list.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Self(list))
        }
    }
}

impl Drop for ItemIdList {
    fn drop(&mut self) {
        // SAFETY: this value is the list's only owner.
        unsafe { ILFree(Some(self.0)) };
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    #[test]
    fn a_program_starts_from_the_folder_it_is_in() {
        let folder = std::env::temp_dir().join(format!("nr-open-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let program = folder.join("Say where.cmd");
        // Renamed once written, so it is never read half said.
        let says = "@cd > where.tmp\r\n@ren where.tmp where.txt\r\n";
        std::fs::write(&program, says).expect("program");
        super::open(&program).expect("started");
        let said = folder.join("where.txt");
        let waited = Instant::now();
        while !said.exists() && waited.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let said = std::fs::read_to_string(said).expect("it ran in its own folder");
        let named = folder.file_name().expect("name").to_string_lossy();
        assert!(said.trim().ends_with(&*named), "{said}");
        // The program is in its folder until it has ended, a moment after it said where it is.
        let ends = Instant::now();
        while let Err(error) = std::fs::remove_dir_all(&folder) {
            assert!(ends.elapsed() < Duration::from_secs(20), "{error}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
