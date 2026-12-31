//! Opening a file in its own application: one the window shows nothing of, such as an
//! application itself, an installer or an e-book.

use std::path::PathBuf;

/// Opens the file or folder at `path` in its own application, as a double click in the system's
/// file manager does. Nothing here waits for it. `unopened` is called, off the window's thread,
/// when no application took it and the system did not say so itself.
pub fn open_in_application(path: PathBuf, unopened: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        if let Err(error) = open(&path) {
            eprintln!("open\t{} was not opened: {error}", path.display());
            // Windows asks which application to use where it knows of none, and says what else
            // went wrong.
            if !cfg!(target_os = "windows") {
                unopened();
            }
        }
    });
}

#[cfg(target_os = "windows")]
use super::windows::open;

#[cfg(not(target_os = "windows"))]
fn open(path: &std::path::Path) -> std::io::Result<()> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let ended = std::process::Command::new(opener).arg(path).status()?;
    if ended.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("{opener}: {ended}")))
    }
}
