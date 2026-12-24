//! Which computer's drive the window shows (ADR-0032): this one's, or another's, kept here as a
//! folder (`remote::reach`). Each is a drive of its own (`Columns`), with its tree, tabs, Home
//! and sessions, and the one shown is the app's `columns`. The others are put aside as they were
//! left, so showing one again asks nothing of anybody.
//!
//! What serves other devices, and what this computer's own sessions keep, is of this computer's
//! drive whichever the window shows (`with_own`).

use crate::columns::{Columns, Opening};
use crate::ffi::with_columns;
use crate::terminal::launch::Elsewhere;
use crate::Relock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The drives that are open and not shown, by their computers' keys; this computer's own has
/// none.
#[derive(Default)]
pub(crate) struct Aside(HashMap<Option<String>, Columns>);

/// The key of the computer whose drive the window shows; `None` for this one.
pub(crate) fn shown() -> Option<String> {
    with_columns(|columns| columns.computer().map(str::to_owned)).flatten()
}

/// Runs `action` on the drive of the computer with `key`, or on this one's. `None` when it is
/// not open.
pub(crate) fn with_drive<T>(
    key: Option<&str>,
    action: impl FnOnce(&mut Columns) -> T,
) -> Option<T> {
    // Held while the drive is used, so it is not put aside or shown meanwhile.
    let mut aside = crate::started()?.aside.relock();
    if shown().as_deref() == key {
        return with_columns(action);
    }
    aside.0.get_mut(&key.map(str::to_owned)).map(action)
}

/// Runs `action` on this computer's own drive. `None` before one is open.
pub(crate) fn with_own<T>(action: impl FnOnce(&mut Columns) -> T) -> Option<T> {
    with_drive(None, action)
}

/// Runs `action` on the drive session `id` is one of.
pub(crate) fn with_drive_of<T>(id: &str, action: impl FnOnce(&mut Columns) -> T) -> Option<T> {
    let far = Elsewhere::of(id);
    with_drive(far.as_ref().map(|far| far.computer.as_str()), action)
}

/// Shows the drive of the computer with `key`, or this one's. False when that computer has none
/// here. The window's tree, tabs, Home and sessions are its from then on.
pub(crate) fn show(key: Option<&str>) -> bool {
    let app = crate::app();
    {
        let mut aside = app.aside.relock();
        if shown().as_deref() == key {
            return true;
        }
        let next = aside.0.remove(&key.map(str::to_owned));
        let next = next.or_else(|| crate::ffi::open_drive_there(key?));
        let mut columns = app.columns.relock();
        let (Some(mut next), Some(mut before)) = (next, columns.take()) else {
            return false;
        };
        before.keep_tabs();
        next.sits_as(&before);
        *columns = Some(next);
        aside.0.insert(before.computer().map(str::to_owned), before);
    }
    crate::ffi::another_drive_shows();
    true
}

/// Shows the session `id` in the window, and first the drive of the computer it runs on.
pub(crate) fn go_to(id: &str) {
    match Elsewhere::of(id) {
        Some(far) => show_far(&far),
        None => {
            show(None);
            with_columns(|columns| columns.show_session(id));
        }
    }
    crate::ffi::watch_open_columns();
}

/// Shows `far`, a session of another computer, in that computer's drive.
fn show_far(far: &Elsewhere) {
    if show(Some(&far.computer)) {
        with_columns(|columns| columns.show_far_session(far, &title_of(far)));
    }
}

/// What `far` is called where nothing says more of it.
fn title_of(far: &Elsewhere) -> String {
    let language = crate::ffi::interface_language();
    let label = crate::strings::text(language, crate::strings::key::TERMINAL_SHELL_LABEL);
    crate::remote::app::session(far).map_or_else(|| label.to_owned(), |far| far.name)
}

/// The computer with `key` started `session`, which this one asked it for: it shows as one started
/// here does, unless the person has gone to another computer since, when it waits in that one's.
pub(crate) fn started(key: &str, session: &str) {
    let far = Elsewhere {
        computer: key.to_owned(),
        session: session.to_owned(),
    };
    let title = title_of(&far);
    with_drive(Some(key), |columns| columns.show_far_session(&far, &title));
    // The drive's lists and tabs changed off the shell's thread.
    crate::notify_changed();
}

/// These sessions of the computer with `key` ended there: they end here too, with their tabs.
pub(crate) fn ended(key: &str, sessions: &[String]) {
    for session in sessions {
        let far = Elsewhere {
            computer: key.to_owned(),
            session: session.clone(),
        };
        let id = far.id();
        with_drive(Some(key), |columns| columns.end_session(&id));
        let shown = crate::app().sessions.relock().remove(&id);
        if let Some(shown) = shown {
            shown.leave();
        }
    }
    crate::notify_changed();
}

/// Opens the file at `path`, on this computer, in this computer's drive, which the window shows
/// from then on when the file is to be in `Front`.
pub(crate) fn open_here(path: &Path, opening: Opening) -> crate::workspace::DriveResult<()> {
    if opening == Opening::Front {
        show(None);
    }
    let opened = with_own(|columns| columns.open_from_outside(path, opening)).unwrap_or(Ok(()));
    if opened.is_ok() {
        note_opened(path);
    }
    opened
}

/// The files other programs and agents opened in this computer's drive since the app was, for
/// the computers that show that drive (`Tell::Opened`). It is as long as those are many.
static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The file at `path` was opened in this computer's drive by another program or an agent.
pub(crate) fn note_opened(path: &Path) {
    OPENED.relock().push(path.to_owned());
}

/// The files opened since there had been `count`, and how many there are now.
pub(crate) fn opened_since(count: usize) -> (Vec<PathBuf>, usize) {
    let opened = OPENED.relock();
    let since = opened.get(count..).unwrap_or_default();
    (since.to_vec(), opened.len())
}

/// A program or an agent of the computer with `key` opened the file kept here at `path`: it waits
/// in a tab of that computer's drive here too.
pub(crate) fn opened_there(key: &str, path: &Path) {
    let opened = with_drive(Some(key), |columns| {
        columns.open_from_outside(path, Opening::Behind)
    });
    if let Some(Err(why)) = opened {
        eprintln!("a file opened on another computer was not opened here: {why:?}");
    }
    crate::notify_changed();
}

/// The computer with `key` was forgotten: its drive goes, and the window shows this one's if it
/// showed that.
pub(crate) fn forget(key: &str) {
    if shown().as_deref() == Some(key) {
        show(None);
    }
    let mut aside = crate::app().aside.relock();
    aside.0.remove(&Some(key.to_owned()));
}

/// Keeps the open tabs of every drive for the next launch.
pub(crate) fn keep_tabs() {
    let mut aside = crate::app().aside.relock();
    with_columns(Columns::keep_tabs);
    aside.0.values_mut().for_each(Columns::keep_tabs);
}
